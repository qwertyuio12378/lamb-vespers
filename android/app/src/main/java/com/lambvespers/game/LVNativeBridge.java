package com.lambvespers.game;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.util.Base64;
import android.view.Surface;
import android.webkit.JavascriptInterface;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * LVEngine Rust 原生内核的 JS 桥（v1.6.6）
 *
 * 链路：WebView JS（window.LVNative） → 本类 @JavascriptInterface 方法 → JNI（liblvengine.so，Rust 实现）
 *
 * · 每帧只做 1 次桥调用：tick(now, fpsCap, prevU, prevR, prevP) → 返回紧凑 JSON
 *   （固定时间步时钟 / 帧率上限节流 / 动态分辨率 DRS 状态机 / 帧时间遥测 / 剖析器都在 Rust 里跑）
 * · 其余（drsStats / pacing / profiler / overlay / selftest / info / rngStats）只在面板、调试或自检时按需调用
 * · rngSeed / rngNext：引擎随机源（SplitMix64，状态在 Rust 内核里），震屏等每帧少量调用
 * · crc32：内容校验和（Rust hash.rs，存档信封校验用），每次存档读写调用一次
 * · 碰撞查询（v1.3.8）：colBegin/colAddBox/colAddCircle/colEnd 上传静态碰撞体世界（每次切图一次）；
 *   queryClear（线段通道）/ queryRay（射线）+ hitT/hitNx/hitNy/hitId 供视线、走位、子弹命中判定调用
 * · 导航流场（v1.4.0）：navBuild 从碰撞世界烘焙可走性网格；navFlow 以目标为中心做有界 BFS 流场；
 *   navDir 返回打包方向（高 16 位 x、低 16 位 y，各为 round(v·32767) 补码），navBlockedAt/navDistAt 调试查询
 * · 摄像机（v1.4.0）：camConfigure 设视口/世界尺寸；camStep 每帧做边界钳制 + 指数平滑 + 震屏衰减 + 偏移采样；
 *   camSnap 落位、camShake/camPunch 加震屏 / 冲击缩放、camReset 清特效
 * · 输入映射（v1.4.0）：inputBind 自定义键位（独占 / 追加）、inputKeyDown/Up 喂物理键、inputDown/Pressed/Released
 *   查动作按住 / 按下边沿 / 松开边沿、inputEndFrame 每帧清边沿、inputStick 做摇杆死区 + 曲线整形
 * · 补间动画（v1.5.0，Rust anim.rs）：animStart 建补间（from→to / 时长 / 14 种缓动 / 延迟 / 往返 / 循环 / 分组），
 *   animTick 推进，animValue/animProgress/animDone 查值，animCancel* 取消，animDump/animStats 调试
 * · 碰撞求解（v1.5.0，Rust physics.rs）：physMove 圆体分步位移 + 两遍顺序推出 + 边界钳制（返回 JSON），
 *   physOverlap 最深穿透查询，physStats 统计
 * · A* 寻路（v1.5.0，Rust nav.rs）：navFindPath 网格 A*（8 邻域禁切角 · 最优代价）+ LOS 拉直（返回 JSON 路点），
 *   navPathStats 寻路统计
 * · 程序化噪声 / 转向群集 / 有限状态机（v1.6.0，Rust noise.rs / steer.rs / fsm.rs）：noise* 7 个 + steer* 16 个 + fsm* 17 个 @JavascriptInterface
 * · 性能快路径（v1.6.1，零 JSON）：tickFast（打包位标志：bit30 成功 · bit0 resized · bit1 skipped · bit2 active · bits4..19 steps）+ tickField(i) 取数值；
 *   camStepFast(dt,tx,ty) + camField(i)（8 个字段：x/y/ox/oy/trauma/punch/zoom/steps）；inputDownIdx / inputPressedIdx / inputReleasedIdx（按 inputStats().actions 下标查询）
 * · 跨桥打包（v1.6.3）：tickPack(now,fpsCap,pu,pr,pp) 一次返回 12 字段（steps/dt/rawDt/rawMs/fps/drs/resized/active/skipped/downMask/pressedMask/releasedMask，跳过帧不清输入边沿）；
 *   camStepPack(dt,tx,ty) 一次返回 8 字段（x/y/ox/oy/trauma/punch/zoom/steps）；inputStickPack(x,y,dz,curve) 一次返回 "x,y,len"；
 *   输入动作按住/按下/松开改由 tickPack 的 32 位位掩码快照下发（动作下标 = inputStats().actions 登记顺序），不再逐动作过桥
 * · liblvengine.so 加载失败（缺对应 ABI 等）时 ok() 返回 false，页面自动改用内嵌的 lvengine.wasm（同一份 Rust 内核）继续运行（引擎内核没有 JS 实现）
 */
public final class LVNativeBridge {

    private static final boolean LOADED;
    /** v1.8.0：C++17 多线程 GLES2 渲染库单独加载（与 Rust liblvengine.so 并存） */
    private static final boolean CPP_LOADED;

    /** v1.7.0：底层原生 GL SurfaceView（由 MainActivity 注入；glSetVisible 在 UI 线程切换其可见性） */
    public static volatile NativeGLView glView;
    /** v2.0.8：主 WebView 引用（glSetVisible 在 UI 线程同步切换其不透明/透明背景） */
    public static volatile android.webkit.WebView webView;

    // v1.8.0 原生渲染后端路由（默认 auto 优先 C++ 多线程；可在设置里切换 rust）
    private static Surface glSurface;
    private static int glW = 1, glH = 1;
    private static String glPreferred = "auto";
    private static volatile int glFpsCap = 60;   // v2.0.3：JS 帧率上限（0/30/45/60/120），联动面板刷新率
    private static String glActive = "";
    private static int glEpoch = 0;       // v1.8.5：每次停止/切换后端自增，后台纹理任务发现过期直接丢弃

    // v1.8.5：异步纹理上传队列（JS toBlob → 本队列单线程解码 PNG/Bitmap → 原生 GL 上传队列）
    private static final class TexUploadTask {
        final int ticket, id, w, h;
        final String b64, backend;
        final int epoch;
        TexUploadTask(int ticket, int id, int w, int h, String b64, String backend, int epoch) {
            this.ticket = ticket; this.id = id; this.w = w; this.h = h; this.b64 = b64; this.backend = backend; this.epoch = epoch;
        }
    }
    private static final ArrayBlockingQueue<TexUploadTask> GL_ASYNC_Q = new ArrayBlockingQueue<TexUploadTask>(64);
    private static final AtomicInteger GL_ASYNC_SEQ = new AtomicInteger(0);
    private static volatile int GL_ASYNC_DONE = 0;
    private static volatile int GL_ASYNC_FAILURES = 0;

    static {
        boolean ok = false;
        try {
            System.loadLibrary("lvengine");
            ok = true;
        } catch (Throwable t) {
            ok = false;
        }
        LOADED = ok;
        boolean cpp = false;
        try {
            System.loadLibrary("lvglcpp");
            cpp = true;
        } catch (Throwable t) {
            cpp = false;
        }
        CPP_LOADED = cpp;
        try {
            Thread up = new Thread(new Runnable() {
                @Override public void run() { asyncUploadLoop(); }
            }, "lv-tex-upload");
            up.setDaemon(true);
            up.start();
        } catch (Throwable ignored) { }
    }

    /** v1.8.5：后台纹理解码线程 —— PNG base64 → Bitmap(ARGB_8888) → RGBA 字节 → active 后端原生上传队列；单线程保持 FIFO */
    private static void asyncUploadLoop() {
        // v1.8.6：纹理解码/上传是后台辅助工作，降到 BACKGROUND 优先级，避免与 WebView 主线程/GL 线程抢大核
        try { android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND); } catch (Throwable ignored) { }
        for (;;) {
            TexUploadTask t;
            try { t = GL_ASYNC_Q.take(); } catch (InterruptedException ie) { continue; }
            boolean ok = false, stale = false;
            try {
                synchronized (LVNativeBridge.class) {
                    if (t.epoch != glEpoch || !t.backend.equals(glActive)) stale = true;
                }
                if (!stale) {
                    Bitmap bmp = null;
                    try {
                        byte[] png = Base64.decode(t.b64, Base64.DEFAULT);
                        BitmapFactory.Options opt = new BitmapFactory.Options();
                        opt.inPreferredConfig = Bitmap.Config.ARGB_8888;
                        opt.inScaled = false;
                        opt.inPremultiplied = true;
                        bmp = BitmapFactory.decodeByteArray(png, 0, png.length, opt);
                        if (bmp != null) {
                            int bw = bmp.getWidth(), bh = bmp.getHeight();
                            if (bw > 0 && bh > 0) {
                                if (bmp.getConfig() != Bitmap.Config.ARGB_8888) {
                                    Bitmap conv = bmp.copy(Bitmap.Config.ARGB_8888, true);
                                    if (conv != null) { bmp.recycle(); bmp = conv; }
                                }
                                byte[] px = new byte[bw * bh * 4];
                                bmp.copyPixelsToBuffer(ByteBuffer.wrap(px).order(ByteOrder.LITTLE_ENDIAN));
                                if ("cpp".equals(t.backend)) ok = nativeCppGlUploadTex(t.id, bw, bh, px);
                                else if ("rust".equals(t.backend)) ok = nativeGlUploadTex(t.id, bw, bh, px);
                            }
                        }
                    } finally {
                        if (bmp != null) { try { bmp.recycle(); } catch (Throwable ignored) { } }
                    }
                }
            } catch (Throwable ignored) { ok = false; }
            if (!ok && !stale) GL_ASYNC_FAILURES++;
            GL_ASYNC_DONE = t.ticket;
        }
    }

    /** 原生库是否可用（供原生代码/日志查询） */
    public static boolean isLoaded() {
        return LOADED;
    }

    // ---------------------------------------------------------------- @JavascriptInterface（window.LVNative）

    @JavascriptInterface
    public boolean ok() {
        return LOADED;
    }

    @JavascriptInterface
    public String version() {
        return LOADED ? nativeVersion() : "";
    }

    @JavascriptInterface
    public void init() {
        if (LOADED) nativeInit();
    }

    @JavascriptInterface
    public void resync(double nowMs) {
        if (LOADED) nativeResync(nowMs);
    }

    @JavascriptInterface
    public void setRunning(boolean running) {
        if (LOADED) nativeSetRunning(running ? 1 : 0);
    }

    /** 场景切换：返回 1 表示 DRS 被重置且需要 resizeView */
    @JavascriptInterface
    public int setScene(int sceneId, boolean playing) {
        return LOADED ? nativeSetScene(sceneId, playing ? 1 : 0) : 0;
    }

    /** 开关动态分辨率：返回 1 表示状态发生变化 */
    @JavascriptInterface
    public int setDrs(boolean enabled) {
        return LOADED ? nativeSetDrs(enabled ? 1 : 0) : 0;
    }

    /** 重置 DRS 档位：返回 1 表示需要 resizeView */
    @JavascriptInterface
    public int drsReset() {
        return LOADED ? nativeDrsReset() : 0;
    }

    /** 每帧一次：结算上一帧工时 + 推进时钟 + 固定步数 + 节流；返回 JSON（skip=1 表示本帧被帧率上限跳过） */
    @JavascriptInterface
    public String tick(double nowMs, int fpsCap, double prevU, double prevR, double prevP) {
        return LOADED ? nativeTick(nowMs, fpsCap, prevU, prevR, prevP) : "";
    }

    // ---------------------------------------------------------------- v1.6.1 性能快路径（零 JSON 每帧通道）
    private final double[] tickOut = new double[5];
    private final double[] camOut = new double[8];

    /**
     * v1.6.1 每帧 tick 的零 JSON 快路径：返回打包 i32（bit0 resized / bit1 skipped / bit2 active / bits4..19 steps），
     * 其余数值写入预分配 double[5] 后由 tickField(i) 读取（0 dt / 1 rawDt / 2 rawMs / 3 fps / 4 drs）。
     */
    @JavascriptInterface
    public int tickFast(double nowMs, int fpsCap, double prevU, double prevR, double prevP) {
        return LOADED ? nativeTickFast(nowMs, fpsCap, prevU, prevR, prevP, tickOut) : 0;
    }

    @JavascriptInterface
    public double tickField(int i) {
        return (LOADED && i >= 0 && i < tickOut.length) ? tickOut[i] : 0.0;
    }

    /**
     * v1.6.3 每帧单次过桥打包：tick 结果 + 输入动作按下/边沿位掩码，返回逗号分隔一行
     * "steps,dt,rawDt,rawMs,fps,drs,resized,active,skipped,downMask,pressedMask,releasedMask"。
     * 替代 tickFast + 5×tickField + N×inputDownIdx + inputEndFrame 多次过桥（APK 上每帧 20+ 次 → 2 次）。
     */
    @JavascriptInterface
    public String tickPack(double nowMs, int fpsCap, double prevU, double prevR, double prevP) {
        return LOADED ? nativeTickPack(nowMs, fpsCap, prevU, prevR, prevP) : "";
    }

    @JavascriptInterface
    public String drsStats() {
        return LOADED ? nativeDrsStats() : "{}";
    }

    @JavascriptInterface
    public String pacing() {
        return LOADED ? nativePacing() : "{}";
    }

    @JavascriptInterface
    public String profiler() {
        return LOADED ? nativeProfiler() : "{}";
    }

    @JavascriptInterface
    public String overlay() {
        return LOADED ? nativeOverlay() : "{}";
    }

    @JavascriptInterface
    public String selftest() {
        return LOADED ? nativeSelftest() : "[]";
    }

    @JavascriptInterface
    public String info() {
        return LOADED ? nativeInfo() : "{}";
    }

    /** 引擎随机源播种（SplitMix64） */
    @JavascriptInterface
    public void rngSeed(double seed) {
        if (LOADED) nativeRngSeed(seed);
    }

    /** 引擎随机源下一个 [0,1) 随机数 */
    @JavascriptInterface
    public double rngNext() {
        return LOADED ? nativeRngNext() : 0.0;
    }

    @JavascriptInterface
    public String rngStats() {
        return LOADED ? nativeRngStats() : "{}";
    }

    /** 内容校验和：字符串 UTF-8 字节的 CRC32（按 int 位模式返回，JS 侧 >>> 0 还原为 u32） */
    @JavascriptInterface
    public int crc32(String text) {
        return LOADED ? nativeCrc32(text == null ? "" : text) : 0;
    }

    // ---------------------------------------------------------------- 碰撞查询（v1.3.8，Rust query.rs）

    /** 开始登记静态碰撞体世界（cell=maxPad 网格参数，w/h=世界尺寸） */
    @JavascriptInterface
    public void colBegin(double cell, double maxPad, double w, double h) {
        if (LOADED) nativeColBegin(cell, maxPad, w, h);
    }

    /** 登记矩形：kind 0=墙（skipWalls 跳过）/ 1=矩形道具；返回 1 成功 */
    @JavascriptInterface
    public int colAddBox(int kind, int id, double x0, double y0, double x1, double y1) {
        return LOADED ? nativeColAddBox(kind, id, x0, y0, x1, y1) : 0;
    }

    /** 登记圆形道具；返回 1 成功 */
    @JavascriptInterface
    public int colAddCircle(int id, double cx, double cy, double r) {
        return LOADED ? nativeColAddCircle(id, cx, cy, r) : 0;
    }

    /** 结束登记：返回碰撞体数量（>0 即就绪） */
    @JavascriptInterface
    public int colEnd() {
        return LOADED ? nativeColEnd() : 0;
    }

    /** 线段通道：1 畅通 / 0 被阻挡（flags bit0=1 跳过墙） */
    @JavascriptInterface
    public int queryClear(double x0, double y0, double x1, double y1, double pad, int flags) {
        return LOADED ? nativeQueryClear(x0, y0, x1, y1, pad, flags) : 1;
    }

    /** 射线：1 命中 / 0 未命中（命中详情用 hitT/hitNx/hitNy/hitId 读取；flags bit0=1 跳过墙） */
    @JavascriptInterface
    public int queryRay(double x0, double y0, double dx, double dy, double range, int flags) {
        return LOADED ? nativeQueryRay(x0, y0, dx, dy, range, flags) : 0;
    }

    @JavascriptInterface
    public double hitT() {
        return LOADED ? nativeHitT() : 0.0;
    }

    @JavascriptInterface
    public double hitNx() {
        return LOADED ? nativeHitNx() : 0.0;
    }

    @JavascriptInterface
    public double hitNy() {
        return LOADED ? nativeHitNy() : 0.0;
    }

    @JavascriptInterface
    public int hitId() {
        return LOADED ? nativeHitId() : -1;
    }

    @JavascriptInterface
    public String queryStats() {
        return LOADED ? nativeQueryStats() : "{}";
    }

    // ---------------------------------------------------------------- 导航流场（v1.4.0，Rust nav.rs）

    /** 从当前碰撞世界烘焙导航网格（cell 格边长、pad 膨胀、w×h 世界尺寸）；返回阻挡格数，-1 失败 */
    @JavascriptInterface
    public int navBuild(double cell, double pad, double w, double h) {
        return LOADED ? nativeNavBuild(cell, pad, w, h) : -1;
    }

    /** 以 (tx, ty) 为目标重算流场（maxD <= 0 不限层数）；返回本轮访问格数 */
    @JavascriptInterface
    public int navFlow(double tx, double ty, int maxD) {
        return LOADED ? nativeNavFlow(tx, ty, maxD) : 0;
    }

    /** 某点的流场方向：打包 int（高 16 位 x、低 16 位 y，round(v·32767) 补码） */
    @JavascriptInterface
    public int navDir(double x, double y) {
        return LOADED ? nativeNavDir(x, y) : 0;
    }

    @JavascriptInterface
    public double navDirX() {
        return LOADED ? nativeNavDirX() : 0.0;
    }

    @JavascriptInterface
    public double navDirY() {
        return LOADED ? nativeNavDirY() : 0.0;
    }

    /** 格 (cx, cy) 是否阻挡：1 阻挡 / 0 自由 */
    @JavascriptInterface
    public int navBlockedAt(int cx, int cy) {
        return LOADED ? nativeNavBlockedAt(cx, cy) : 1;
    }

    /** 格 (cx, cy) 当前流场距离（-1 未访问） */
    @JavascriptInterface
    public int navDistAt(int cx, int cy) {
        return LOADED ? nativeNavDistAt(cx, cy) : -1;
    }

    @JavascriptInterface
    public String navStats() {
        return LOADED ? nativeNavStats() : "{}";
    }

    @JavascriptInterface
    public double navFocusX() {
        return LOADED ? nativeNavFocusX() : -9999.0;
    }

    @JavascriptInterface
    public double navFocusY() {
        return LOADED ? nativeNavFocusY() : -9999.0;
    }

    // ---------------------------------------------------------------- 2D 摄像机（v1.4.0，Rust camera.rs）

    /** 配置视口与摄像机视野尺寸（逻辑像素）；返回 1 成功 */
    @JavascriptInterface
    public int camConfigure(double vw, double vh, double w, double h) {
        return LOADED ? nativeCamConfigure(vw, vh, w, h) : 0;
    }

    @JavascriptInterface
    public void camSnap(double x, double y) {
        if (LOADED) nativeCamSnap(x, y);
    }

    @JavascriptInterface
    public void camReset() {
        if (LOADED) nativeCamReset();
    }

    @JavascriptInterface
    public void camShake(double v) {
        if (LOADED) nativeCamShake(v);
    }

    @JavascriptInterface
    public void camPunch(double v) {
        if (LOADED) nativeCamPunch(v);
    }

    /** 每帧步进：钳制目标 → 指数平滑 → 衰减 → 采样偏移；返回状态 JSON {x,y,ox,oy,trauma,punch,zoom,steps} */
    @JavascriptInterface
    public String camStep(double dt, double tx, double ty) {
        return LOADED ? nativeCamStep(dt, tx, ty) : "{}";
    }

    /**
     * v1.6.1 摄像机步进的零 JSON 快路径：返回 1 成功；数值写入预分配 double[8]
     * （0 x / 1 y / 2 ox / 3 oy / 4 trauma / 5 punch / 6 zoom / 7 steps），由 camField(i) 读取。
     */
    @JavascriptInterface
    public int camStepFast(double dt, double tx, double ty) {
        return LOADED ? nativeCamStepFast(dt, tx, ty, camOut) : 0;
    }

    @JavascriptInterface
    public double camField(int i) {
        return (LOADED && i >= 0 && i < camOut.length) ? camOut[i] : 0.0;
    }

    /** v1.6.3 摄像机单次过桥打包："x,y,ox,oy,trauma,punch,zoom,steps"（替代 camStepFast + 8×camField） */
    @JavascriptInterface
    public String camStepPack(double dt, double tx, double ty) {
        return LOADED ? nativeCamStepPack(dt, tx, ty) : "";
    }

    @JavascriptInterface
    public String camStats() {
        return LOADED ? nativeCamStats() : "{}";
    }

    @JavascriptInterface
    public double camZoom() {
        return LOADED ? nativeCamZoom() : 1.0;
    }

    // ---------------------------------------------------------------- 输入映射（v1.4.0，Rust input.rs）

    /** 绑定动作 → 物理键码（append=false 独占替换、true 追加，且同一键从其它动作移除）；1 新绑定 / 0 已有 / -1 失败 */
    @JavascriptInterface
    public int inputBind(String action, String code, boolean append) {
        return LOADED ? nativeInputBind(action == null ? "" : action, code == null ? "" : code, append ? 1 : 0) : -1;
    }

    @JavascriptInterface
    public int inputUnbind(String action) {
        return LOADED ? nativeInputUnbind(action == null ? "" : action) : 0;
    }

    @JavascriptInterface
    public int inputKeyDown(String code) {
        return LOADED ? nativeInputKeyDown(code == null ? "" : code) : -1;
    }

    @JavascriptInterface
    public int inputKeyUp(String code) {
        return LOADED ? nativeInputKeyUp(code == null ? "" : code) : 0;
    }

    @JavascriptInterface
    public void inputClear() {
        if (LOADED) nativeInputClear();
    }

    @JavascriptInterface
    public void inputEndFrame() {
        if (LOADED) nativeInputEndFrame();
    }

    @JavascriptInterface
    public int inputDown(String action) {
        return LOADED ? nativeInputDown(action == null ? "" : action) : 0;
    }

    @JavascriptInterface
    public int inputPressed(String action) {
        return LOADED ? nativeInputPressed(action == null ? "" : action) : 0;
    }

    @JavascriptInterface
    public int inputReleased(String action) {
        return LOADED ? nativeInputReleased(action == null ? "" : action) : 0;
    }

    /** v1.6.1 输入查询的零字符串快路径：按下标（= 动作登记顺序）直接查询 */
    @JavascriptInterface
    public int inputDownIdx(int idx) {
        return LOADED ? nativeInputDownIdx(idx) : 0;
    }

    @JavascriptInterface
    public int inputPressedIdx(int idx) {
        return LOADED ? nativeInputPressedIdx(idx) : 0;
    }

    @JavascriptInterface
    public int inputReleasedIdx(int idx) {
        return LOADED ? nativeInputReleasedIdx(idx) : 0;
    }

    @JavascriptInterface
    public void inputClearBindings() {
        if (LOADED) nativeInputClearBindings();
    }

    /** 摇杆整形：屏幕坐标 (x 右, y 下) + 死区 + 曲线；结果用 stickX/stickY/stickLen 读取（游戏坐标 y 向上） */
    @JavascriptInterface
    public int inputStick(double x, double y, double dz, double curve) {
        return LOADED ? nativeInputStick(x, y, dz, curve) : 0;
    }

    /** v1.6.3 摇杆单次过桥打包：整形并直接返回 "x,y,len"（替代 inputStick + stickX/Y/Len 4 次过桥） */
    @JavascriptInterface
    public String inputStickPack(double x, double y, double dz, double curve) {
        return LOADED ? nativeInputStickPack(x, y, dz, curve) : "";
    }

    @JavascriptInterface
    public double stickX() {
        return LOADED ? nativeInputStickX() : 0.0;
    }

    @JavascriptInterface
    public double stickY() {
        return LOADED ? nativeInputStickY() : 0.0;
    }

    @JavascriptInterface
    public double stickLen() {
        return LOADED ? nativeInputStickLen() : 0.0;
    }

    @JavascriptInterface
    public String inputStats() {
        return LOADED ? nativeInputStats() : "{}";
    }
    // ---------------------------------------------------------------- 补间动画 / 碰撞求解 / A* 寻路（v1.5.0）

    /** 缓动求值：easeId 0..13，t ∈ [0,1] */
    @JavascriptInterface
    public double animEase(int easeId, double t) {
        return LOADED ? nativeAnimEase(easeId, t) : 0.0;
    }

    /** 新建补间：返回 id（>=1）或 -1（参数非法 / 池满 512） */
    @JavascriptInterface
    public int animStart(double from, double to, double dur, int easeId, double delay, boolean yoyo, int loops, int group) {
        return LOADED ? nativeAnimStart(from, to, dur, easeId, delay, yoyo ? 1 : 0, loops, group) : -1;
    }

    /** 推进 dt 秒：返回本次完结的补间数 */
    @JavascriptInterface
    public int animTick(double dt) {
        return LOADED ? nativeAnimTick(dt) : 0;
    }

    @JavascriptInterface
    public double animValue(int id) {
        return LOADED ? nativeAnimValue(id) : Double.NaN;
    }

    @JavascriptInterface
    public double animProgress(int id) {
        return LOADED ? nativeAnimProgress(id) : Double.NaN;
    }

    /** 1 已完成 / 0 进行中 / -1 不存在 */
    @JavascriptInterface
    public int animDone(int id) {
        return LOADED ? nativeAnimDone(id) : -1;
    }

    @JavascriptInterface
    public int animCancel(int id) {
        return LOADED ? nativeAnimCancel(id) : 0;
    }

    @JavascriptInterface
    public int animCancelGroup(int group) {
        return LOADED ? nativeAnimCancelGroup(group) : 0;
    }

    @JavascriptInterface
    public int animCancelAll() {
        return LOADED ? nativeAnimCancelAll() : 0;
    }

    @JavascriptInterface
    public int animActive() {
        return LOADED ? nativeAnimActive() : 0;
    }

    @JavascriptInterface
    public String animDump() {
        return LOADED ? nativeAnimDump() : "{\"tweens\":[]}";
    }

    @JavascriptInterface
    public String animStats() {
        return LOADED ? nativeAnimStats() : "{}";
    }

    /** 移动圆体：返回结果 JSON {ok,x,y,hit,pushes,steps,dist}；参数非法 / 碰撞世界未装载 → ok=0 */
    @JavascriptInterface
    public String physMove(double x, double y, double r, double dx, double dy, double maxStep, double w, double h, double margin) {
        return LOADED ? nativePhysMove(x, y, r, dx, dy, maxStep, w, h, margin) : "{\"ok\":0}";
    }

    /** 最深穿透：返回 {hit,nx,ny,depth,id,kind} */
    @JavascriptInterface
    public String physOverlap(double x, double y, double r) {
        return LOADED ? nativePhysOverlap(x, y, r) : "{\"hit\":false}";
    }

    @JavascriptInterface
    public String physStats() {
        return LOADED ? nativePhysStats() : "{}";
    }

    /** A* 寻路：返回 {ok,len,rawLen,steps,expanded,start,goal,waypoints}；maxExpand<=0 用默认 120000 */
    @JavascriptInterface
    public String navFindPath(double x0, double y0, double x1, double y1, int maxExpand) {
        return LOADED ? nativeNavFindPath(x0, y0, x1, y1, maxExpand) : "{\"ok\":0,\"reason\":\"not_ready\",\"len\":0,\"rawLen\":0,\"steps\":0,\"expanded\":0,\"waypoints\":[]}";
    }

    @JavascriptInterface
    public String navPathStats() {
        return LOADED ? nativeNavPathStats() : "{}";
    }

    // —— 程序化噪声（v1.6.0，Rust noise.rs）——

    @JavascriptInterface
    public double noiseValue(double x, double y, int seed) {
        return LOADED ? nativeNoiseValue(x, y, seed, 0, 0, 0) : 0;
    }

    @JavascriptInterface
    public double noisePerlin(double x, double y, int seed) {
        return LOADED ? nativeNoisePerlin(x, y, seed, 0, 0, 0) : 0;
    }

    @JavascriptInterface
    public double noiseFbm(double x, double y, int seed, int octaves, double lacunarity, double gain) {
        return LOADED ? nativeNoiseFbm(x, y, seed, octaves, lacunarity, gain) : 0;
    }

    @JavascriptInterface
    public double noiseRidged(double x, double y, int seed, int octaves, double lacunarity, double gain) {
        return LOADED ? nativeNoiseRidged(x, y, seed, octaves, lacunarity, gain) : 0;
    }

    @JavascriptInterface
    public double noiseBillow(double x, double y, int seed, int octaves, double lacunarity, double gain) {
        return LOADED ? nativeNoiseBillow(x, y, seed, octaves, lacunarity, gain) : 0;
    }

    @JavascriptInterface
    public double noiseWorley(double x, double y, int seed) {
        return LOADED ? nativeNoiseWorley(x, y, seed) : 0;
    }

    @JavascriptInterface
    public String noiseStats() {
        return LOADED ? nativeNoiseStats() : "{}";
    }

    // —— 转向与群集（v1.6.0，Rust steer.rs）——

    @JavascriptInterface
    public int steerAdd(double x, double y, double vx, double vy, double maxSpeed, double maxForce, int group) {
        return LOADED ? nativeSteerAdd(x, y, vx, vy, maxSpeed, maxForce, group) : -1;
    }

    @JavascriptInterface
    public int steerRemove(int id) {
        return LOADED ? nativeSteerRemove(id) : 0;
    }

    @JavascriptInterface
    public int steerClear() {
        return LOADED ? nativeSteerClear() : 0;
    }

    @JavascriptInterface
    public int steerCount() {
        return LOADED ? nativeSteerCount() : 0;
    }

    @JavascriptInterface
    public int steerSetTarget(int id, double tx, double ty) {
        return LOADED ? nativeSteerSetTarget(id, tx, ty) : 0;
    }

    @JavascriptInterface
    public int steerSetFlags(int id, int flags) {
        return LOADED ? nativeSteerSetFlags(id, flags) : 0;
    }

    @JavascriptInterface
    public int steerSetParams(int id, double radius, double arriveSlow, double avoidLook) {
        return LOADED ? nativeSteerSetParams(id, radius, arriveSlow, avoidLook) : 0;
    }

    @JavascriptInterface
    public int steerSeed(double s) {
        return LOADED ? nativeSteerSeed(s) : 0;
    }

    @JavascriptInterface
    public int steerStep(double dt) {
        return LOADED ? nativeSteerStep(dt) : -1;
    }

    @JavascriptInterface
    public double steerX(int id) {
        return LOADED ? nativeSteerX(id) : Double.NaN;
    }

    @JavascriptInterface
    public double steerY(int id) {
        return LOADED ? nativeSteerY(id) : Double.NaN;
    }

    @JavascriptInterface
    public double steerVx(int id) {
        return LOADED ? nativeSteerVx(id) : Double.NaN;
    }

    @JavascriptInterface
    public double steerVy(int id) {
        return LOADED ? nativeSteerVy(id) : Double.NaN;
    }

    @JavascriptInterface
    public String steerAgent(int id) {
        return LOADED ? nativeSteerAgent(id) : "{}";
    }

    @JavascriptInterface
    public String steerDump() {
        return LOADED ? nativeSteerDump() : "{\"agents\":[]}";
    }

    @JavascriptInterface
    public String steerStats() {
        return LOADED ? nativeSteerStats() : "{}";
    }

    // —— 有限状态机（v1.6.0，Rust fsm.rs）——

    @JavascriptInterface
    public int fsmCreate() {
        return LOADED ? nativeFsmCreate() : -1;
    }

    @JavascriptInterface
    public int fsmDestroy(int mid) {
        return LOADED ? nativeFsmDestroy(mid) : 0;
    }

    @JavascriptInterface
    public int fsmClear(int mid) {
        return LOADED ? nativeFsmClear(mid) : 0;
    }

    @JavascriptInterface
    public int fsmAddState(int mid, double timeout) {
        return LOADED ? nativeFsmAddState(mid, timeout) : -1;
    }

    @JavascriptInterface
    public int fsmAddTransition(int mid, int from, int to, int event, int var, int op, double threshold) {
        return LOADED ? nativeFsmAddTransition(mid, from, to, event, var, op, threshold) : -1;
    }

    @JavascriptInterface
    public int fsmAddVar(int mid, double init) {
        return LOADED ? nativeFsmAddVar(mid, init) : -1;
    }

    @JavascriptInterface
    public int fsmSetVar(int mid, int vid, double val) {
        return LOADED ? nativeFsmSetVar(mid, vid, val) : 0;
    }

    @JavascriptInterface
    public double fsmGetVar(int mid, int vid) {
        return LOADED ? nativeFsmGetVar(mid, vid) : Double.NaN;
    }

    @JavascriptInterface
    public int fsmSetState(int mid, int sid) {
        return LOADED ? nativeFsmSetState(mid, sid) : -1;
    }

    @JavascriptInterface
    public int fsmFire(int mid, int event) {
        return LOADED ? nativeFsmFire(mid, event) : -1;
    }

    @JavascriptInterface
    public int fsmTick(int mid, double dt) {
        return LOADED ? nativeFsmTick(mid, dt) : -1;
    }

    @JavascriptInterface
    public int fsmCurrent(int mid) {
        return LOADED ? nativeFsmCurrent(mid) : -1;
    }

    @JavascriptInterface
    public double fsmStateTime(int mid) {
        return LOADED ? nativeFsmStateTime(mid) : Double.NaN;
    }

    @JavascriptInterface
    public int fsmStateCount(int mid) {
        return LOADED ? nativeFsmStateCount(mid) : -1;
    }

    @JavascriptInterface
    public String fsmMachine(int mid) {
        return LOADED ? nativeFsmMachine(mid) : "{}";
    }

    @JavascriptInterface
    public String fsmDump() {
        return LOADED ? nativeFsmDump() : "{\"machines\":[]}";
    }

    @JavascriptInterface
    public String fsmStats() {
        return LOADED ? nativeFsmStats() : "{}";
    }


    // ---------------------------------------------------------------- 原生 GLES2 渲染器桥（v1.7 Rust glrender.rs + v1.8 C++ 多线程 liblvglcpp.so）
    // 统一路由：surfaceCreated / resize / destroyed 由 NativeGLView 调用；glSetBackend 在 C++/Rust 间切换并重启 EGL 线程；
    // glFrame / glUploadTex / glReady / glStats 等按当前 active 后端转发；两者都坏时由 JS 回退真实 Canvas2D。

    private static synchronized String resolveGlTargetLocked(String mode) {
        boolean cppOk = CPP_LOADED;
        if (cppOk) {
            try { cppOk = nativeCppGlCapable() != 0; } catch (Throwable t) { cppOk = false; }
        }
        boolean rustOk = LOADED;
        if (rustOk) {
            try { rustOk = nativeGlCapable() != 0; } catch (Throwable t) { rustOk = false; }
        }
        if ("cpp".equals(mode)) return cppOk ? "cpp" : (rustOk ? "rust" : "");
        if ("rust".equals(mode)) return rustOk ? "rust" : (cppOk ? "cpp" : "");
        return cppOk ? "cpp" : (rustOk ? "rust" : "");
    }

    private static synchronized void stopGlTargetLocked() {
        glEpoch++;
        if ("cpp".equals(glActive)) {
            try { nativeCppGlSurfaceDestroyed(); } catch (Throwable ignored) { }
        } else if ("rust".equals(glActive)) {
            try { nativeGlSurfaceDestroyed(); } catch (Throwable ignored) { }
        }
        glActive = "";
    }

    private static synchronized boolean startGlTargetLocked(String target) {
        stopGlTargetLocked();
        if (target == null || target.isEmpty() || glSurface == null || !glSurface.isValid()) {
            return false;
        }
        boolean ok = false;
        if ("cpp".equals(target)) {
            try { ok = nativeCppGlSurfaceCreated(glSurface, glW, glH); } catch (Throwable t) { ok = false; }
        } else if ("rust".equals(target)) {
            try { ok = nativeGlSurfaceCreated(glSurface, glW, glH); } catch (Throwable t) { ok = false; }
        }
        if (ok) glActive = target; else glActive = "";
        return ok;
    }

    /** NativeGLView.surfaceCreated → 启动当前选择的后端（默认 auto → C++） */
    public static synchronized boolean onGlSurfaceCreated(Surface surface, int w, int h) {
        glSurface = surface;
        glW = Math.max(1, w);
        glH = Math.max(1, h);
        String target = resolveGlTargetLocked(glPreferred);
        return startGlTargetLocked(target);
    }

    public static synchronized void onGlSurfaceResize(int w, int h) {
        glW = Math.max(1, w);
        glH = Math.max(1, h);
        if ("cpp".equals(glActive)) {
            try { nativeCppGlSurfaceResize(glW, glH); } catch (Throwable ignored) { }
        } else if ("rust".equals(glActive)) {
            try { nativeGlSurfaceResize(glW, glH); } catch (Throwable ignored) { }
        }
    }

    public static synchronized void onGlSurfaceDestroyed() {
        stopGlTargetLocked();
        glSurface = null;
    }

    /** 原生 GL 渲染器能力探测（任一后端可用即为 1） */
    @JavascriptInterface
    public synchronized int glCapable() {
        return resolveGlTargetLocked("auto").isEmpty() ? 0 : 1;
    }

    /** v1.8.0：C++ 多线程渲染后端能力 */
    @JavascriptInterface
    public synchronized int glCppCapable() {
        if (!CPP_LOADED) return 0;
        try { return nativeCppGlCapable() != 0 ? 1 : 0; } catch (Throwable t) { return 0; }
    }

    /** v1.8.0：Rust GLES 渲染后端能力 */
    @JavascriptInterface
    public synchronized int glRustCapable() {
        if (!LOADED) return 0;
        try { return nativeGlCapable() != 0 ? 1 : 0; } catch (Throwable t) { return 0; }
    }

    /** v1.8.0：切换原生渲染后端（auto / cpp / rust），销毁旧 EGL 线程并在同一 Surface 上启动新后端；返回实际 active 后端 */
    @JavascriptInterface
    public synchronized String glSetBackend(String mode) {
        if (!"cpp".equals(mode) && !"rust".equals(mode)) mode = "auto";
        glPreferred = mode;
        if (glSurface == null || !glSurface.isValid()) return "";
        String target = resolveGlTargetLocked(mode);
        startGlTargetLocked(target);
        return glActive;
    }

    @JavascriptInterface
    public synchronized String glActiveBackend() {
        return glActive;
    }

    @JavascriptInterface
    public synchronized int glReady() {
        if ("cpp".equals(glActive)) {
            try { return nativeCppGlReady(); } catch (Throwable t) { return 0; }
        }
        if ("rust".equals(glActive)) {
            try { return nativeGlReady(); } catch (Throwable t) { return 0; }
        }
        return 0;
    }

    @JavascriptInterface
    public synchronized int glAvailable() {
        if ("cpp".equals(glActive)) {
            try { return nativeCppGlAvailable(); } catch (Throwable t) { return 1; }
        }
        if ("rust".equals(glActive)) {
            try { return nativeGlAvailable(); } catch (Throwable t) { return 1; }
        }
        // 尚无 active 后端（Surface 正在创建/切换中）：不要立刻判死，由 JS 45 帧看门狗兜底
        return 1;
    }

    @JavascriptInterface
    public synchronized int glGeneration() {
        if ("cpp".equals(glActive)) {
            try { return nativeCppGlGeneration(); } catch (Throwable t) { return 0; }
        }
        if ("rust".equals(glActive)) {
            try { return nativeGlGeneration(); } catch (Throwable t) { return 0; }
        }
        return 0;
    }

    @JavascriptInterface
    public synchronized String glStats() {
        if ("cpp".equals(glActive)) {
            try { return nativeCppGlStats(); } catch (Throwable t) { return "{}"; }
        }
        if ("rust".equals(glActive)) {
            try { return nativeGlStats(); } catch (Throwable t) { return "{}"; }
        }
        return "{\"ready\":false,\"backend\":\"none\",\"error\":\"no active gl backend\"}";
    }

    /** 上传一张纹理：PNG base64 → Bitmap(ARGB_8888, premultiplied) → RGBA 字节 → active 后端纹理队列 */
    @JavascriptInterface
    public synchronized int glUploadTex(int id, int w, int h, String b64png) {
        if (b64png == null || w <= 0 || h <= 0) return 0;
        if (!"cpp".equals(glActive) && !"rust".equals(glActive)) return 0;
        Bitmap bmp = null;
        try {
            byte[] png = Base64.decode(b64png, Base64.DEFAULT);
            BitmapFactory.Options opt = new BitmapFactory.Options();
            opt.inPreferredConfig = Bitmap.Config.ARGB_8888;
            opt.inScaled = false;
            opt.inPremultiplied = true;
            bmp = BitmapFactory.decodeByteArray(png, 0, png.length, opt);
            if (bmp == null) return 0;
            int bw = bmp.getWidth(), bh = bmp.getHeight();
            if (bw <= 0 || bh <= 0) return 0;
            if (bmp.getConfig() != Bitmap.Config.ARGB_8888) {
                Bitmap conv = bmp.copy(Bitmap.Config.ARGB_8888, true);
                if (conv == null) return 0;
                bmp.recycle(); bmp = conv;
            }
            // v1.8.3：直接包装堆数组（小端 RGBA），省掉每次上传的 DirectByteBuffer 分配与二次拷贝，降低 GC/闪退压力
            byte[] px = new byte[bw * bh * 4];
            bmp.copyPixelsToBuffer(ByteBuffer.wrap(px).order(ByteOrder.LITTLE_ENDIAN));
            if ("cpp".equals(glActive)) return nativeCppGlUploadTex(id, bw, bh, px) ? 1 : 0;
            return nativeGlUploadTex(id, bw, bh, px) ? 1 : 0;
        } catch (Throwable t) {
            return 0;
        } finally {
            if (bmp != null) { try { bmp.recycle(); } catch (Throwable ignored) { } }
        }
    }

    /** v1.8.5：异步上传纹理 —— 仅入队并返回 ticket（>0）；解码与原生上传在 lv-tex-upload 线程完成，JS 用 glAsyncDone/glAsyncFailures 轮询 */
    @JavascriptInterface
    public int glUploadTexAsync(int id, int w, int h, String b64png) {
        if (id <= 0 || b64png == null || b64png.isEmpty() || w <= 0 || h <= 0) return 0;
        String backend; int epoch;
        synchronized (LVNativeBridge.class) { backend = glActive; epoch = glEpoch; }
        if (!"cpp".equals(backend) && !"rust".equals(backend)) return 0;
        int ticket = GL_ASYNC_SEQ.incrementAndGet();
        if (!GL_ASYNC_Q.offer(new TexUploadTask(ticket, id, w, h, b64png, backend, epoch))) {
            GL_ASYNC_SEQ.decrementAndGet();
            return 0;
        }
        return ticket;
    }

    /** v1.8.5：异步上传进度（已完成的最大 ticket；失败计数单独查询） */
    @JavascriptInterface
    public int glAsyncDone() { return GL_ASYNC_DONE; }

    @JavascriptInterface
    public int glAsyncFailures() { return GL_ASYNC_FAILURES; }

    /** v1.8.5：在原生 GL 线程删除指定纹理（纹理 ID 可安全回收复用，不会闪出旧内容） */
    @JavascriptInterface
    public int glReleaseTex(int id) {
        if (id <= 0) return 0;
        String backend;
        synchronized (LVNativeBridge.class) { backend = glActive; }
        try {
            if ("cpp".equals(backend)) return nativeCppGlReleaseTex(id) ? 1 : 0;
            if ("rust".equals(backend)) return nativeGlReleaseTex(id) ? 1 : 0;
        } catch (Throwable t) { }
        return 0;
    }

    /** v1.8.5：每帧状态合并查询（bit0 ready · bit1 available · bits3+ generation），替代 3 次独立桥调用 */
    @JavascriptInterface
    public synchronized int glStatus() {
        int ready = 0, avail = 1, gen = 0;
        try {
            if ("cpp".equals(glActive)) {
                ready = nativeCppGlReady(); avail = nativeCppGlAvailable(); gen = nativeCppGlGeneration();
            } else if ("rust".equals(glActive)) {
                ready = nativeGlReady(); avail = nativeGlAvailable(); gen = nativeGlGeneration();
            }
        } catch (Throwable t) { ready = 0; }
        return ((gen & 0x1fffffff) << 3) | ((avail != 0 ? 1 : 0) << 1) | (ready != 0 ? 1 : 0);
    }

    /** 提交一帧记录指令流（纯文本协议，见 src/native_render.js） */
    @JavascriptInterface
    public synchronized int glFrame(String frame) {
        if (frame == null) return 0;
        try {
            if ("cpp".equals(glActive)) return nativeCppGlFrame(frame) ? 1 : 0;
            if ("rust".equals(glActive)) return nativeGlFrame(frame) ? 1 : 0;
            return 0;
        } catch (Throwable t) { return 0; }
    }

    /** v2.0.6：JS 主画布 backing 尺寸（canvas.width/height）同步给 NativeGLView，原生 EGL 缓冲与其 1:1 对齐 */
    @JavascriptInterface
    public void glSetViewSize(final int w, final int h) {
        final NativeGLView v = glView;
        if (v == null) return;
        try { v.setViewSize(w, h); } catch (Throwable ignored) { }
    }

    /** v2.0.1：动态分辨率联动 —— DRS 缩放同步给 NativeGLView 的原生 EGL 缓冲（0.8~1.0，非原生路径无副作用） */
    @JavascriptInterface
    public void glSetSurfaceScale(final float scale) {
        final NativeGLView v = glView;
        if (v == null) return;
        try { v.setRenderScale(scale); } catch (Throwable ignored) { }
    }

    /** 底层原生 SurfaceView 显隐（2D 回退时隐藏，原生渲染时显示；显隐会触发 Surface 生命周期从而停/启 GL 线程） */
    /** v2.0.3：帧率上限 → 面板刷新率联动（60fps 时请求 60Hz，消除高刷屏隔帧相位抖动） */
    @JavascriptInterface
    public synchronized void glSetFrameRate(int capFps) {
        if (capFps < 0) capFps = 0;
        if (capFps > 240) capFps = 240;
        glFpsCap = capFps;
        final NativeGLView v = glView;
        if (v == null) return;
        final int cap = capFps;
        v.post(new Runnable() {
            @Override public void run() {
                try { v.applyFrameRate(cap); } catch (Throwable ignored) { }
            }
        });
    }

    public static int getGlFpsCap() { return glFpsCap; }

    /** 窗口重新获得焦点时重发一次刷新率请求（部分系统在切回前台后会恢复默认刷新率） */
    public static void reapplyGlFrameRate() {
        final NativeGLView v = glView;
        if (v == null) return;
        final int cap = glFpsCap;
        v.post(new Runnable() {
            @Override public void run() {
                try { v.applyFrameRate(cap); } catch (Throwable ignored) { }
            }
        });
    }

    @JavascriptInterface
    public void glSetVisible(final boolean visible) {
        final NativeGLView v = glView;
        final android.webkit.WebView wv = webView;
        if (v == null) return;
        v.post(new Runnable() {
            @Override
            public void run() {
                try { v.setVisibility(visible ? NativeGLView.VISIBLE : NativeGLView.INVISIBLE); } catch (Throwable ignored) { }
                try { if (wv != null) wv.setBackgroundColor(visible ? 0x00000000 : 0xFF040605); } catch (Throwable ignored) { }
            }
        });
    }

    // ---------------------------------------------------------------- JNI（Rust: rust/lvengine/src/jni_api.rs）

    private static native String nativeVersion();

    private static native void nativeInit();

    private static native void nativeResync(double nowMs);

    private static native void nativeSetRunning(int running);

    private static native int nativeSetScene(int sceneId, int playing);

    private static native int nativeSetDrs(int enabled);

    private static native int nativeDrsReset();

    private static native String nativeTick(double nowMs, int fpsCap, double prevU, double prevR, double prevP);
    private static native int nativeTickFast(double nowMs, int fpsCap, double prevU, double prevR, double prevP, double[] out);
    private static native double nativeTickField(int i);
    private static native int nativeCamStepFast(double dt, double tx, double ty, double[] out);
    private static native double nativeCamField(int i);
    private static native String nativeTickPack(double nowMs, int fpsCap, double prevU, double prevR, double prevP);
    private static native String nativeCamStepPack(double dt, double tx, double ty);
    private static native String nativeInputStickPack(double x, double y, double dz, double curve);
    private static native int nativeInputDownIdx(int idx);
    private static native int nativeInputPressedIdx(int idx);
    private static native int nativeInputReleasedIdx(int idx);

    private static native String nativeDrsStats();

    private static native String nativePacing();

    private static native String nativeProfiler();

    private static native String nativeOverlay();

    private static native String nativeSelftest();

    private static native String nativeInfo();

    private static native void nativeRngSeed(double seed);

    private static native double nativeRngNext();

    private static native String nativeRngStats();

    private static native int nativeCrc32(String text);

    private static native void nativeColBegin(double cell, double maxPad, double w, double h);

    private static native int nativeColAddBox(int kind, int id, double x0, double y0, double x1, double y1);

    private static native int nativeColAddCircle(int id, double cx, double cy, double r);

    private static native int nativeColEnd();

    private static native int nativeQueryClear(double x0, double y0, double x1, double y1, double pad, int flags);

    private static native int nativeQueryRay(double x0, double y0, double dx, double dy, double range, int flags);

    private static native double nativeHitT();

    private static native double nativeHitNx();

    private static native double nativeHitNy();

    private static native int nativeHitId();

    private static native String nativeQueryStats();
    // —— 导航流场（v1.4.0）——
    private static native int nativeNavBuild(double cell, double pad, double w, double h);

    private static native int nativeNavFlow(double tx, double ty, int maxD);

    private static native int nativeNavDir(double x, double y);

    private static native double nativeNavDirX();

    private static native double nativeNavDirY();

    private static native int nativeNavBlockedAt(int cx, int cy);

    private static native int nativeNavDistAt(int cx, int cy);

    private static native String nativeNavStats();

    private static native double nativeNavFocusX();

    private static native double nativeNavFocusY();

    // —— 摄像机（v1.4.0）——
    private static native int nativeCamConfigure(double vw, double vh, double w, double h);

    private static native void nativeCamSnap(double x, double y);

    private static native void nativeCamReset();

    private static native void nativeCamShake(double v);

    private static native void nativeCamPunch(double v);

    private static native String nativeCamStep(double dt, double tx, double ty);

    private static native String nativeCamStats();

    private static native double nativeCamZoom();

    // —— 输入映射（v1.4.0）——
    private static native int nativeInputBind(String action, String code, int append);

    private static native int nativeInputUnbind(String action);

    private static native int nativeInputKeyDown(String code);

    private static native int nativeInputKeyUp(String code);

    private static native void nativeInputClear();

    private static native void nativeInputEndFrame();

    private static native int nativeInputDown(String action);

    private static native int nativeInputPressed(String action);

    private static native int nativeInputReleased(String action);

    private static native void nativeInputClearBindings();

    private static native int nativeInputStick(double x, double y, double dz, double curve);

    private static native double nativeInputStickX();

    private static native double nativeInputStickY();

    private static native double nativeInputStickLen();

    private static native String nativeInputStats();

    // —— 补间动画（v1.5.0，Rust anim.rs）——
    private static native double nativeAnimEase(int easeId, double t);

    private static native int nativeAnimStart(double from, double to, double dur, int easeId, double delay, int yoyo, int loops, int group);

    private static native int nativeAnimTick(double dt);

    private static native double nativeAnimValue(int id);

    private static native double nativeAnimProgress(int id);

    private static native int nativeAnimDone(int id);

    private static native int nativeAnimCancel(int id);

    private static native int nativeAnimCancelGroup(int group);

    private static native int nativeAnimCancelAll();

    private static native int nativeAnimActive();

    private static native String nativeAnimDump();

    private static native String nativeAnimStats();

    // —— 碰撞求解（v1.5.0，Rust physics.rs）——
    private static native String nativePhysMove(double x, double y, double r, double dx, double dy, double maxStep, double w, double h, double margin);

    private static native String nativePhysOverlap(double x, double y, double r);

    private static native String nativePhysStats();

    // —— A* 寻路（v1.5.0，Rust nav.rs）——
    private static native String nativeNavFindPath(double x0, double y0, double x1, double y1, int maxExpand);

    private static native String nativeNavPathStats();

    // —— 程序化噪声（v1.6.0，Rust noise.rs）——
    private static native double nativeNoiseValue(double x, double y, int seed, int octaves, double lacunarity, double gain);

    private static native double nativeNoisePerlin(double x, double y, int seed, int octaves, double lacunarity, double gain);

    private static native double nativeNoiseFbm(double x, double y, int seed, int octaves, double lacunarity, double gain);

    private static native double nativeNoiseRidged(double x, double y, int seed, int octaves, double lacunarity, double gain);

    private static native double nativeNoiseBillow(double x, double y, int seed, int octaves, double lacunarity, double gain);

    private static native double nativeNoiseWorley(double x, double y, int seed);

    private static native String nativeNoiseStats();

    // —— 转向与群集（v1.6.0，Rust steer.rs）——
    private static native int nativeSteerAdd(double x, double y, double vx, double vy, double maxSpeed, double maxForce, int group);

    private static native int nativeSteerRemove(int id);

    private static native int nativeSteerClear();

    private static native int nativeSteerCount();

    private static native int nativeSteerSetTarget(int id, double tx, double ty);

    private static native int nativeSteerSetFlags(int id, int flags);

    private static native int nativeSteerSetParams(int id, double radius, double arriveSlow, double avoidLook);

    private static native int nativeSteerSeed(double s);

    private static native int nativeSteerStep(double dt);

    private static native double nativeSteerX(int id);

    private static native double nativeSteerY(int id);

    private static native double nativeSteerVx(int id);

    private static native double nativeSteerVy(int id);

    private static native String nativeSteerAgent(int id);

    private static native String nativeSteerDump();

    private static native String nativeSteerStats();

    // —— 有限状态机（v1.6.0，Rust fsm.rs）——
    private static native int nativeFsmCreate();

    private static native int nativeFsmDestroy(int mid);

    private static native int nativeFsmClear(int mid);

    private static native int nativeFsmAddState(int mid, double timeout);

    private static native int nativeFsmAddTransition(int mid, int from, int to, int event, int var, int op, double threshold);

    private static native int nativeFsmAddVar(int mid, double init);

    private static native int nativeFsmSetVar(int mid, int vid, double val);

    private static native double nativeFsmGetVar(int mid, int vid);

    private static native int nativeFsmSetState(int mid, int sid);

    private static native int nativeFsmFire(int mid, int event);

    private static native int nativeFsmTick(int mid, double dt);

    private static native int nativeFsmCurrent(int mid);

    private static native double nativeFsmStateTime(int mid);

    private static native int nativeFsmStateCount(int mid);

    private static native String nativeFsmMachine(int mid);

    private static native String nativeFsmDump();

    private static native String nativeFsmStats();

    // —— 原生 GLES2 渲染器（v1.7.0，Rust glrender.rs）——
    private static native int nativeGlCapable();

    static native boolean nativeGlSurfaceCreated(android.view.Surface surface, int w, int h);

    static native void nativeGlSurfaceResize(int w, int h);

    static native void nativeGlSurfaceDestroyed();

    private static native boolean nativeGlUploadTex(int id, int w, int h, byte[] pixels);

    private static native boolean nativeGlReleaseTex(int id);

    private static native boolean nativeGlFrame(String frame);

    private static native int nativeGlReady();

    private static native int nativeGlAvailable();

    private static native int nativeGlGeneration();

    private static native String nativeGlStats();

    // —— v1.8.0 C++17 多线程 GLES2 渲染器（android/app/src/main/cpp/lvgl_cpp.cpp，liblvglcpp.so）——
    private static native int nativeCppGlCapable();

    static native boolean nativeCppGlSurfaceCreated(android.view.Surface surface, int w, int h);

    static native void nativeCppGlSurfaceResize(int w, int h);

    static native void nativeCppGlSurfaceDestroyed();

    private static native boolean nativeCppGlUploadTex(int id, int w, int h, byte[] pixels);

    private static native boolean nativeCppGlReleaseTex(int id);

    private static native boolean nativeCppGlFrame(String frame);

    private static native int nativeCppGlReady();

    private static native int nativeCppGlAvailable();

    private static native int nativeCppGlGeneration();

    private static native String nativeCppGlStats();
}
