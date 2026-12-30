package com.lambvespers.game;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.MessageDigest;

/**
 * 血羔晚祷 · LAMB VESPERS —— 原生 Android 外壳 v1.8.0（离线优先 + 后台静默更新 + Rust 原生引擎内核，单 Activity，零第三方依赖）
 *
 * · 原生 GLES 渲染（v1.8.0）：底层 NativeGLView（SurfaceView）由 C++17 多线程渲染器（liblvglcpp.so，Worker 池 + GL 线程）
 *   或 Rust 自研 OpenGL ES 2.0 管线（liblvengine.so，rust/lvengine/src/glrender.rs）经 EGL 直接光栅化游戏主画布，
 *   JS 侧 Canvas2D 记录代理把每帧压成文本指令流经 JNI 提交；WebView 改为透明，仅承载 DOM HUD
 * · Rust 原生引擎：APK 内置 liblvengine.so（arm64-v8a / armeabi-v7a，rust/lvengine 编译），
 *   经 LVNativeBridge（JNI）注入 WebView 的 window.LVNative；LVEngine 的固定时间步时钟、帧率上限节流、
 *   动态分辨率 DRS、帧时间遥测、剖析器、场景上下文全部由 Rust 原生代码执行（liblvengine.so / 内嵌 lvengine.wasm），JS 侧只保留渲染、DOM 与调用原生内核的薄胶水层，没有任何 JS 引擎回退
 * · 离线优先秒开：启动直接加载 APK 内置的完整版（assets/index.html，内嵌 LVEngine v1.7.0 引擎（导航流场+寻路 / 摄像机 / 输入映射 / 补间动画 / 碰撞求解 / 程序化噪声 / 转向群集 / 有限状态机 / 离屏图层与跨桥打包内核）），
 *   不等待网络、不弹任何提示；有已下载并通过校验的线上更新时优先加载更新（同为 file:// 源，本地存档共用）
 * · 后台静默更新：原生线程在后台拉取 GitHub Pages 最新页面，超时按国内网络给足（连接 12s / 读取 20s），
 *   不阻塞启动、成功与否都不打扰玩家；下载内容做完整性校验（大小 / 含 LVEngine / 结尾闭合 / MD5 比对）
 *   后写入 files/update/index.html，下次启动自动生效；新 APK 覆盖安装后若内置版更新则自动回到内置版
 * · 横屏锁定（sensorLandscape，正反横屏均可）、沉浸式全屏、刘海/挖孔屏铺满、屏幕常亮
 * · 系统返回键：先作为 ESC 交给游戏（关面板 / 暂停 / 返回上一级），在最外层菜单时切到后台而不是杀进程
 * · 切到后台自动暂停并把暂停菜单留住，同时挂起 WebView 定时器省电；回到前台恢复
 * · 关闭长按菜单、文字选择、缩放、过滚动回弹，保留 localStorage（本地存档）
 */
public class MainActivity extends Activity {

    /** 内置完整版游戏（随仓库 index.html 同步构建进 assets） */
    private static final String GAME_URL = "file:///android_asset/index.html";
    /** 线上最新页面（GitHub Pages；仅由原生后台线程做静默更新检查，WebView 本身不直接加载它） */
    private static final String ONLINE_URL = "https://qwertyuio12378.github.io/lamb-vespers/index.html";
    /** 国内网络到 GitHub Pages 链路波动大：连接 / 读取超时给足，且全程后台、不阻塞、不提示 */
    private static final int CONNECT_TIMEOUT_MS = 12000;
    private static final int READ_TIMEOUT_MS = 20000;
    /** 两次后台检查的最小间隔（6 小时），避免每次启动都耗流量 */
    private static final long CHECK_INTERVAL_MS = 6L * 60 * 60 * 1000;
    private static final long MIN_HTML_BYTES = 200000;          // 完整页面约 1.6 MB，低于此视为截断
    private static final int MAX_HTML_BYTES = 32 * 1024 * 1024;  // v2.0.3：页面已 14MB+，旧 4MB 上限会让后台静默更新永远被拒；放到 32MB
    private static final String PREFS = "lv_shell";
    private static final int BG_COLOR = 0xFF040605;

    private WebView webView;
    private FrameLayout root;
    private SharedPreferences prefs;
    private File updateFile;

    /** 页面加载完成后注入：暴露原生返回键要调用的入口，并给 <html> 打上 native-app 标记 */
    private static final String JS_INJECT =
            "(function(){try{" +
            "if(window.__LVNATIVE__)return;window.__LVNATIVE__=true;" +
            "document.documentElement.classList.add('native-app');" +
            "window.__lvNativeBack=function(){try{" +
            "var st=(typeof appState!=='undefined')?appState:'none';" +
            "var ev=new KeyboardEvent('keydown',{key:'Escape',code:'Escape',keyCode:27,which:27,bubbles:true,cancelable:true});" +
            "window.dispatchEvent(ev);" +
            "if(st==='menu'||st==='none'||st==='win'||st==='dead')return 'exit';" +
            "return 'handled';" +
            "}catch(e){return 'exit';}};" +
            "}catch(e){}})();";

    /** 切后台：局内自动暂停 + 清空按键状态，避免回来时还在挨打 */
    private static final String JS_AUTOPAUSE =
            "(function(){try{" +
            "if(typeof appState!=='undefined'&&appState==='playing'&&typeof G!=='undefined'&&G&&G.state==='playing'&&typeof togglePause==='function'){togglePause();}" +
            "window.dispatchEvent(new Event('blur'));" +
            "}catch(e){}})();";

    @SuppressLint("SetJavaScriptEnabled")
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        getWindow().setStatusBarColor(Color.BLACK);
        getWindow().setNavigationBarColor(Color.BLACK);
        if (Build.VERSION.SDK_INT >= 21) {
            getWindow().setStatusBarColor(Color.TRANSPARENT);
            getWindow().setNavigationBarColor(Color.TRANSPARENT);
        }
        setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);

        prefs = getSharedPreferences(PREFS, MODE_PRIVATE);
        updateFile = new File(new File(getFilesDir(), "update"), "index.html");

        root = new FrameLayout(this);
        root.setBackgroundColor(BG_COLOR);
        root.setLayoutParams(new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        // v1.8.0 原生 GLES2 渲染：底层 SurfaceView 由 C++ 多线程（默认）/ Rust 自研 GLES2 管线绘制，上层 WebView 透明只叠 DOM HUD
        NativeGLView glView = new NativeGLView(this);
        glView.setLayoutParams(new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        // v2.0.7：默认先隐藏，不创建 EGL Surface/GL 线程；仅当页面选择「原生 GLES」渲染路径时由 JS 调 glSetVisible(true) 启动
        glView.setVisibility(View.INVISIBLE);
        root.addView(glView);
        LVNativeBridge.glView = glView;

        webView = new WebView(this);
        // v2.0.8：默认渲染路径是 WebView Canvas（页面自身有不透明底色），WebView 背景改不透明 #040605：
        // 透明 WebView 会让 Chromium 走带 alpha 的离屏层 + SurfaceFlinger 整屏混合（网页 Chrome 不透明页没有这笔开销）；
        // 仅当切到原生 GLES（glSetVisible(true)）时才在 UI 线程切回透明，让底层 SurfaceView 透上来。
        webView.setBackgroundColor(BG_COLOR);
        LVNativeBridge.webView = webView;
        webView.setOverScrollMode(View.OVER_SCROLL_NEVER);
        webView.setVerticalScrollBarEnabled(false);
        webView.setHorizontalScrollBarEnabled(false);
        webView.setLongClickable(false);
        webView.setHapticFeedbackEnabled(false);
        webView.setOnLongClickListener(new View.OnLongClickListener() {
            @Override
            public boolean onLongClick(View v) {
                return true; // 长按不弹系统菜单、不震动
            }
        });
        // v1.8.6：不再给 WebView 套 View 级 LAYER_TYPE_HARDWARE 硬件层 —— Chromium 自己已走 GPU 合成，
        // 额外包一层会把整张透明 WebView 再拷进一张全屏 FBO，叠在 SurfaceView 上合成时白吃带宽。

        WebSettings s = webView.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setAllowFileAccess(true);            // 内置页面 / 已下载更新都走 file://
        s.setAllowContentAccess(false);
        s.setAllowFileAccessFromFileURLs(false);
        s.setAllowUniversalAccessFromFileURLs(false);
        s.setBlockNetworkLoads(true);          // 页面本身不加载网络资源（更新检查由原生后台线程负责）
        s.setLoadsImagesAutomatically(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setSupportZoom(false);
        s.setBuiltInZoomControls(false);
        s.setDisplayZoomControls(false);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        s.setTextZoom(100);                    // 忽略系统字体缩放，防止 HUD 错位
        s.setDefaultTextEncodingName("utf-8");
        s.setCacheMode(WebSettings.LOAD_NO_CACHE);

        webView.setWebViewClient(new WebViewClient() {
            private boolean allowedUrl(String url) {
                return url != null && (url.startsWith("file://") || url.startsWith("about:"));
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                String url = request.getUrl() != null ? request.getUrl().toString() : "";
                return !allowedUrl(url);
            }

            @SuppressWarnings("deprecation")
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, String url) {
                return !allowedUrl(url);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                view.evaluateJavascript(JS_INJECT, null);
            }
        });
        webView.setWebChromeClient(new WebChromeClient());

        root.addView(webView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(root);

        // Rust 原生引擎桥（liblvengine.so）：必须在 loadUrl 之前注入，页面脚本一加载就能拿到 window.LVNative
        webView.addJavascriptInterface(new LVNativeBridge(), "LVNative");

        // 离线优先：立即加载（内置完整版 或 已校验的线上更新），永不等待网络、不弹提示
        webView.loadUrl(pickStartUrl());
        // 后台静默检查线上更新（超时给足连接 12s / 读取 20s），不阻塞、不打扰
        checkUpdateInBackground();
    }

    // ---------------------------------------------------------------- 离线优先 + 后台静默更新

    /** 启动页：有通过校验的已下载更新（且下载时对应的内置版与当前一致）则用它，否则用内置版 */
    private String pickStartUrl() {
        try {
            if (updateFile != null && updateFile.isFile() && updateFile.length() >= MIN_HTML_BYTES) {
                String bundleHash = assetHash();
                if (bundleHash != null && bundleHash.equals(prefs.getString("update_bundle_hash", ""))) {
                    return "file://" + updateFile.getAbsolutePath();
                }
            }
        } catch (Throwable ignored) { }
        return GAME_URL;
    }

    /** 内置 index.html 的 MD5 */
    private String assetHash() {
        InputStream in = null;
        try {
            in = getAssets().open("index.html");
            return md5Hex(in);
        } catch (Throwable t) {
            return null;
        } finally {
            if (in != null) try { in.close(); } catch (Exception ignored) { }
        }
    }

    /** 后台线程静默检查更新：每 6 小时最多一次；成功则写好更新文件下次启动生效，失败什么都不做 */
    private void checkUpdateInBackground() {
        final long now = System.currentTimeMillis();
        if (now - prefs.getLong("last_check", 0L) < CHECK_INTERVAL_MS) return;
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                try { doUpdateCheck(); } catch (Throwable ignored) { }
                prefs.edit().putLong("last_check", now).apply();
            }
        });
        t.setDaemon(true);
        t.start();
    }

    private void doUpdateCheck() throws Exception {
        byte[] online = fetchOnlineHtml();
        if (online == null || online.length < MIN_HTML_BYTES) return;
        String text = new String(online, "UTF-8");
        // 基本完整性校验：防被劫持 / 截断的错误页面写入生效
        if (text.indexOf("LVEngine") < 0 || text.indexOf("</html>") < 0) return;
        String oh = md5Hex(online);
        String bundleHash = assetHash();
        if (bundleHash == null) return;
        // 当前生效页的哈希：有可用更新文件用更新文件，否则用内置版
        String activeHash = bundleHash;
        if (updateFile.isFile() && updateFile.length() >= MIN_HTML_BYTES
                && bundleHash.equals(prefs.getString("update_bundle_hash", ""))) {
            InputStream in = null;
            try { in = new FileInputStream(updateFile); activeHash = md5Hex(in); }
            finally { if (in != null) try { in.close(); } catch (Exception ignored) { } }
        }
        if (oh.equals(activeHash)) return;                 // 已是最新
        if (oh.equals(bundleHash)) {                       // 线上与内置一致：清掉旧更新文件，回到内置版
            if (updateFile.exists()) updateFile.delete();
            prefs.edit().remove("update_bundle_hash").apply();
            return;
        }
        File dir = updateFile.getParentFile();
        if (dir != null && !dir.exists()) dir.mkdirs();
        File tmp = new File(dir, "index.tmp");
        FileOutputStream fo = new FileOutputStream(tmp);
        try { fo.write(online); fo.getFD().sync(); } finally { fo.close(); }
        if (tmp.length() >= MIN_HTML_BYTES && tmp.renameTo(updateFile)) {
            prefs.edit().putString("update_bundle_hash", bundleHash).apply();
        } else {
            tmp.delete();
        }
    }

    /** 拉取线上页面（连接 12s / 读取 20s 超时）；任何异常返回 null，完全静默 */
    private byte[] fetchOnlineHtml() {
        HttpURLConnection c = null;
        InputStream in = null;
        try {
            c = (HttpURLConnection) new URL(ONLINE_URL + "?t=" + System.currentTimeMillis()).openConnection();
            c.setConnectTimeout(CONNECT_TIMEOUT_MS);
            c.setReadTimeout(READ_TIMEOUT_MS);
            c.setInstanceFollowRedirects(true);
            c.setRequestProperty("Cache-Control", "no-cache");
            if (c.getResponseCode() != 200) return null;
            in = c.getInputStream();
            ByteArrayOutputStream bo = new ByteArrayOutputStream(1 << 20);
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) > 0) {
                bo.write(buf, 0, n);
                if (bo.size() > MAX_HTML_BYTES) return null;
            }
            return bo.toByteArray();
        } catch (Throwable t) {
            return null;
        } finally {
            if (in != null) try { in.close(); } catch (Exception ignored) { }
            if (c != null) try { c.disconnect(); } catch (Exception ignored) { }
        }
    }

    private static String md5Hex(InputStream in) throws Exception {
        MessageDigest md = MessageDigest.getInstance("MD5");
        byte[] buf = new byte[16384];
        int n;
        while ((n = in.read(buf)) > 0) md.update(buf, 0, n);
        return hex(md.digest());
    }

    private static String md5Hex(byte[] data) throws Exception {
        return hex(MessageDigest.getInstance("MD5").digest(data));
    }

    private static String hex(byte[] d) {
        StringBuilder sb = new StringBuilder(d.length * 2);
        for (int i = 0; i < d.length; i++) {
            int v = d[i] & 255;
            if (v < 16) sb.append('0');
            sb.append(Integer.toHexString(v));
        }
        return sb.toString();
    }

    // ---------------------------------------------------------------- 沉浸式全屏

    private void enterImmersive() {
        Window w = getWindow();
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            w.setAttributes(lp);
        }
        if (Build.VERSION.SDK_INT >= 30) {
            w.setDecorFitsSystemWindows(false);
            WindowInsetsController c = w.getInsetsController();
            if (c != null) {
                c.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            View d = w.getDecorView();
            d.setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            enterImmersive();
            LVNativeBridge.reapplyGlFrameRate();
        }
    }

    // ---------------------------------------------------------------- 生命周期

    @Override
    protected void onResume() {
        super.onResume();
        if (webView != null) {
            webView.resumeTimers();
            webView.onResume();
        }
        enterImmersive();
    }

    @Override
    protected void onPause() {
        if (webView != null) {
            final WebView wv = webView;
            wv.onPause();
            wv.evaluateJavascript(JS_AUTOPAUSE, new ValueCallback<String>() {
                @Override
                public void onReceiveValue(String value) {
                    // JS 已执行（含自动暂停），再统一挂起定时器，防止后台继续跑主循环 / 出声
                    wv.pauseTimers();
                }
            });
        }
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (webView != null) {
            root.removeView(webView);
            webView.destroy();
            webView = null;
        }
        NativeGLView gv = LVNativeBridge.glView;
        LVNativeBridge.glView = null;
        if (gv != null && root != null) {
            try { root.removeView(gv); } catch (Throwable ignored) { }
        }
        super.onDestroy();
    }

    // ---------------------------------------------------------------- 返回键

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (webView == null) {
            moveTaskToBack(true);
            return;
        }
        webView.evaluateJavascript(
                "(window.__lvNativeBack?window.__lvNativeBack():'exit')",
                new ValueCallback<String>() {
                    @Override
                    public void onReceiveValue(String value) {
                        if (value == null || value.contains("exit")) {
                            // 已在最外层菜单：退到后台，保留现场，不直接杀进程
                            moveTaskToBack(true);
                        }
                    }
                });
    }
}