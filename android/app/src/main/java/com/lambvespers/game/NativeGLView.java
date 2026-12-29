package com.lambvespers.game;

import android.content.Context;
import android.graphics.PixelFormat;
import android.os.Build;
import android.util.Log;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

/**
 * v1.8.0 —— 独立 SurfaceView 承载 C++ 多线程 / Rust GLES2 原生渲染器的 EGL 窗口。
 *
 * 层级：FrameLayout(root) → NativeGLView（底层，GPU 画面）→ WebView（上层，仅 DOM HUD，背景透明）。
 * 生命周期回调全部在主线程，转交 LVNativeBridge.onGlSurface*（根据当前后端启动 C++ 多线程或 Rust EGL 渲染线程）。
 * 撤离 3D 过场或原生初始化失败时，JS 会切回真实 Canvas2D 并调用 glSetVisible(false) 把本 View 置为 INVISIBLE。
 */
public class NativeGLView extends SurfaceView implements SurfaceHolder.Callback {

    private static final String TAG = "LVNativeGL";
    private volatile boolean destroyed = false;
    private int fixedW = 0, fixedH = 0;
    // v2.0.6：JS 主画布 backing 像素尺寸（canvas.width/height）。原生 EGL 缓冲直接与它 1:1 对齐，
    // 不再按物理屏 0.8× 猜分辨率（高 DPI 机上原生像素数可达网页画布的 2~3 倍，白烧 Mali 填充率又糊）。
    private volatile int viewW = 0, viewH = 0;
    // v2.0.1：动态分辨率联动 —— JS 侧 Rust DRS 降档时同步下调原生 EGL 缓冲倍率（默认 1.0，最低 0.8），
    // 让 DRS 真正降低原生 GL 填充率（原来 DRS 只缩 JS 画布，原生 1920 缓冲不变，中端 GPU 降档无效）。
    private volatile float renderScale = 1f;
    // v2.0.3：帧率上限 → 面板刷新率联动（默认 60fps 对应 60Hz 面板）。高刷屏（120/144Hz）上 60fps 隔帧提交
    // 与 SurfaceView 的 60fps 展示节拍存在半拍相位抖动（一帧 8.3ms / 一帧 25ms 交替），肉眼就是「卡/抖」。
    // 通过 Surface.setFrameRate(FIXED_SOURCE) 请求面板切到与帧率上限整除的刷新率，WebView rAF 同步整拍，消除抖动。
    private volatile int frameRateCap = 60;

    public NativeGLView(Context context) {
        super(context);
        setFocusable(false);
        setFocusableInTouchMode(false);
        setClickable(false);
        setLongClickable(false);
        getHolder().setFormat(PixelFormat.RGBA_8888);
        getHolder().addCallback(this);
        // v1.8.0：默认可见，让 SurfaceView 在 Activity 启动时即创建 Surface（否则 INVISIBLE 永远收不到 surfaceCreated，
        // 原生 GL 线程无法启动，45 帧后只能落到 Canvas2D）。2D 回退时由 JS glSetVisible(false) 隐藏。
        setVisibility(VISIBLE);
    }

    /** v2.0.3：按 JS 帧率上限请求面板刷新率（API 30+；低版本或设备不支持时静默忽略，不影响渲染） */
    public void applyFrameRate(int capFps) {
        frameRateCap = capFps;
        if (Build.VERSION.SDK_INT < 30) return;
        Surface sf = null;
        try { sf = getHolder().getSurface(); } catch (Throwable ignored) { }
        if (sf == null || !sf.isValid()) return;
        float target;
        if (capFps <= 0) target = 0f;            // 不限：交还系统默认刷新率
        else if (capFps <= 30) target = 60f;     // 30fps 整除 60Hz
        else if (capFps <= 45) target = 90f;     // 45fps 整除 90Hz
        else if (capFps <= 60) target = 60f;     // 60fps → 60Hz（消除高刷屏隔帧相位抖动）
        else target = 120f;
        try {
            if (Build.VERSION.SDK_INT >= 31) {
                sf.setFrameRate(target, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE, Surface.CHANGE_FRAME_RATE_ALWAYS);
            } else {
                sf.setFrameRate(target, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE);
            }
        } catch (Throwable ignored) { }
    }

    /** v2.0.6：与 JS 主画布 1:1 对齐（canvas.width×canvas.height），渲染像素数与网页版完全一致。
     *  注意：JS canvas.backing 已包含画质档 / 场景缩放 / Rust DRS 系数（view.dpr = base × quality × scenes.scale），
     *  因此此时绝不能再叠加 renderScale（否则 DRS 0.85 被平方成 0.72，既比网页糊又白降清晰度）；
     *  仅当 JS 画布尺寸尚未上报时才退回旧物理屏 0.8× 估算，并在该回退路径应用 renderScale。 */
    private void applyFixedSize(SurfaceHolder holder) {
        int vw = getWidth(), vh = getHeight();
        if (vw < 16 || vh < 16) { vw = viewW; vh = viewH; }
        if (vw < 16 || vh < 16) return;
        int bw, bh;
        if (viewW >= 16 && viewH >= 16) {
            bw = viewW; bh = viewH;
            if (bw > vw) { bw = vw; bh = Math.max(1, Math.round(bh * (float) vw / viewW)); }
            if (bh > vh) { bh = vh; bw = Math.max(1, Math.round(bw * (float) vh / viewH)); }
        } else {
            float rs = renderScale;
            if (rs < 0.8f) rs = 0.8f; else if (rs > 1f) rs = 1f;
            int baseW = Math.max(640, Math.min(1920, Math.round(vw * 0.8f)));
            if (baseW > vw) baseW = vw;
            bw = Math.max(320, Math.round(baseW * rs));
            if (bw > vw) bw = vw;
            bh = Math.max(1, Math.round(bw * (float) vh / vw));
        }
        if (bw == fixedW && bh == fixedH) return;
        fixedW = bw; fixedH = bh;
        try { holder.setFixedSize(bw, bh); } catch (Throwable ignored) { }
    }

    /** v2.0.6：JS 上报主画布 backing 尺寸（resizeView / 质量切换 / DRS 重设画布时同步），原生缓冲随之 1:1 对齐。 */
    public void setViewSize(int w, int h) {
        if (w < 16 || h < 16) return;
        if (w == viewW && h == viewH) return;
        viewW = w; viewH = h;
        post(new Runnable() {
            @Override
            public void run() {
                try { applyFixedSize(getHolder()); } catch (Throwable ignored) { }
            }
        });
    }

    /** v2.0.1：JS 动态分辨率 DRS 降档时同步下调原生缓冲分辨率（主线程更新，变化 ≥2% 才重建缓冲） */
    public void setRenderScale(float s) {
        float v = s;
        if (v < 0.8f) v = 0.8f; else if (v > 1f) v = 1f;
        if (Math.abs(v - renderScale) < 0.02f) return;
        renderScale = v;
        post(new Runnable() {
            @Override
            public void run() {
                try { applyFixedSize(getHolder()); } catch (Throwable ignored) { }
            }
        });
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        destroyed = false;
        try {
            applyFixedSize(holder);
            applyFrameRate(LVNativeBridge.getGlFpsCap());
            boolean ok = LVNativeBridge.onGlSurfaceCreated(holder.getSurface(), Math.max(1, getWidth()), Math.max(1, getHeight()));
            setVisibility(ok ? VISIBLE : INVISIBLE);
            Log.i(TAG, "surfaceCreated " + getWidth() + "x" + getHeight() + " ok=" + ok);
        } catch (Throwable t) {
            Log.e(TAG, "surfaceCreated failed", t);
            setVisibility(INVISIBLE);
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (destroyed) return;
        try {
            applyFixedSize(holder);
            applyFrameRate(LVNativeBridge.getGlFpsCap());
            LVNativeBridge.onGlSurfaceResize(Math.max(1, width), Math.max(1, height));
        } catch (Throwable t) {
            Log.e(TAG, "surfaceChanged failed", t);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        destroyed = true;
        try {
            LVNativeBridge.onGlSurfaceDestroyed();
        } catch (Throwable t) {
            Log.e(TAG, "surfaceDestroyed failed", t);
        }
    }
}
