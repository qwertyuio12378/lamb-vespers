package com.lambvespers.game;

import android.webkit.JavascriptInterface;

/**
 * LVEngine Rust 原生内核的 JS 桥（v1.3.8）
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
 * · liblvengine.so 加载失败（缺对应 ABI 等）时 ok() 返回 false，页面自动改用内嵌的 lvengine.wasm（同一份 Rust 内核）继续运行（引擎内核没有 JS 实现）
 */
public final class LVNativeBridge {

    private static final boolean LOADED;

    static {
        boolean ok = false;
        try {
            System.loadLibrary("lvengine");
            ok = true;
        } catch (Throwable t) {
            ok = false;
        }
        LOADED = ok;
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

    // ---------------------------------------------------------------- JNI（Rust: rust/lvengine/src/jni_api.rs）

    private static native String nativeVersion();

    private static native void nativeInit();

    private static native void nativeResync(double nowMs);

    private static native void nativeSetRunning(int running);

    private static native int nativeSetScene(int sceneId, int playing);

    private static native int nativeSetDrs(int enabled);

    private static native int nativeDrsReset();

    private static native String nativeTick(double nowMs, int fpsCap, double prevU, double prevR, double prevP);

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
}