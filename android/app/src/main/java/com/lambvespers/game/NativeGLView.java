package com.lambvespers.game;

import android.content.Context;
import android.graphics.PixelFormat;
import android.util.Log;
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
    // v2.0.1：动态分辨率联动 —— JS 侧 Rust DRS 降档时同步下调原生 EGL 缓冲倍率（默认 1.0，最低 0.8），
    // 让 DRS 真正降低原生 GL 填充率（原来 DRS 只缩 JS 画布，原生 1920 缓冲不变，中端 GPU 降档无效）。
    private volatile float renderScale = 1f;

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

    /** v1.8.10：原生 EGL Surface 缓冲由 0.5× 物理像素提到 0.8×（1600 宽屏 800→1280，上限 1920），
     *  不再被 SurfaceFlinger 2× 放糊；与 JS 触屏 1.4× 基准 / DRS 0.85 下限配套，兼顾清晰度与填充率。 */
    private void applyFixedSize(SurfaceHolder holder) {
        int vw = getWidth(), vh = getHeight();
        if (vw < 16 || vh < 16) return;
        int baseW = Math.max(640, Math.min(1920, Math.round(vw * 0.8f)));
        if (baseW > vw) baseW = vw;
        float rs = renderScale;
        if (rs < 0.8f) rs = 0.8f; else if (rs > 1f) rs = 1f;
        int bw = Math.max(480, Math.round(baseW * rs));
        if (bw > vw) bw = vw;
        int bh = Math.max(1, Math.round(bw * (float) vh / vw));
        if (bw == fixedW && bh == fixedH) return;
        fixedW = bw; fixedH = bh;
        try { holder.setFixedSize(bw, bh); } catch (Throwable ignored) { }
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
