package com.lambvespers.game;

import android.webkit.JavascriptInterface;

/**
 * LVEngine Rust 原生内核的 JS 桥（v1.3.7）
 *
 * 链路：WebView JS（window.LVNative） → 本类 @JavascriptInterface 方法 → JNI（liblvengine.so，Rust 实现）
 *
 * · 每帧只做 1 次桥调用：tick(now, fpsCap, prevU, prevR, prevP) → 返回紧凑 JSON
 *   （固定时间步时钟 / 帧率上限节流 / 动态分辨率 DRS 状态机 / 帧时间遥测 / 剖析器都在 Rust 里跑）
 * · 其余（drsStats / pacing / profiler / overlay / selftest / info / rngStats）只在面板、调试或自检时按需调用
 * · rngSeed / rngNext：引擎随机源（SplitMix64，状态在 Rust 内核里），震屏等每帧少量调用
 * · crc32：内容校验和（Rust hash.rs，存档信封校验用），每次存档读写调用一次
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
}