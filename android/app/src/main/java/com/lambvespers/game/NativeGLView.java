package com.lambvespers.game;

import android.content.Context;
import android.graphics.PixelFormat;
import android.util.Log;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

/**
 * v1.7.0 —— 独立 SurfaceView 承载 Rust 自研 GLES2 渲染器的 EGL 窗口。
 *
 * 层级：FrameLayout(root) → NativeGLView（底层，GPU 画面）→ WebView（上层，仅 DOM HUD，背景透明）。
 * 生命周期回调全部在主线程，直接转交 LVNativeBridge 的 nativeGlSurface*（Rust glrender 线程负责 EGL 创建与绘制）。
 * 撤离 3D 过场或原生初始化失败时，JS 会切回真实 Canvas2D 并调用 glSetVisible(false) 把本 View 置为 INVISIBLE。
 */
public class NativeGLView extends SurfaceView implements SurfaceHolder.Callback {

    private static final String TAG = "LVNativeGL";
    private volatile boolean destroyed = false;

    public NativeGLView(Context context) {
        super(context);
        setFocusable(false);
        setFocusableInTouchMode(false);
        setClickable(false);
        setLongClickable(false);
        getHolder().setFormat(PixelFormat.RGBA_8888);
        getHolder().addCallback(this);
        setVisibility(INVISIBLE);
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        destroyed = false;
        try {
            boolean ok = LVNativeBridge.nativeGlSurfaceCreated(holder.getSurface(), Math.max(1, getWidth()), Math.max(1, getHeight()));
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
            LVNativeBridge.nativeGlSurfaceResize(Math.max(1, width), Math.max(1, height));
        } catch (Throwable t) {
            Log.e(TAG, "surfaceChanged failed", t);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        destroyed = true;
        try {
            LVNativeBridge.nativeGlSurfaceDestroyed();
        } catch (Throwable t) {
            Log.e(TAG, "surfaceDestroyed failed", t);
        }
    }
}
