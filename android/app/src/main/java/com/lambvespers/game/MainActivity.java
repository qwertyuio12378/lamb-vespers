package com.lambvespers.game;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.pm.ActivityInfo;
import android.graphics.Color;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.SslErrorHandler;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.Toast;

import java.net.HttpURLConnection;
import java.net.URL;

/**
 * 血羔晚祷 · LAMB VESPERS —— 原生 Android 外壳 v1.2.0（在线页面版，单 Activity，零第三方依赖）
 *
 * · 在线页面优先：启动时先在后台快速探测 GitHub Pages 是否可达（HEAD，1.3s 超时），可达则带时间戳参数
 *   加载线上最新页面（绕过 WebView 对 HTML 的 HTTP 缓存，更新网页后 App 无需重装即生效）
 * · 内置完整版兜底：探测失败 / 加载超时（9s 看门狗）/ HTTP 错误 / 证书错误时，立即切到 assets/ 内嵌的
 *   离线完整版——该离线版与线上同步构建（LVEngine 引擎、满帧优化等全部一致），断网也能玩到最新内容
 * · 横屏锁定（sensorLandscape，正反横屏均可）、沉浸式全屏、刘海/挖孔屏铺满、屏幕常亮
 * · 系统返回键：先作为 ESC 交给游戏（关面板 / 暂停 / 返回上一级），在最外层菜单时切到后台而不是杀进程
 * · 切到后台自动暂停并把暂停菜单留住，同时挂起 WebView 定时器省电；回到前台恢复
 * · 关闭长按菜单、文字选择、缩放、过滚动回弹，保留 localStorage（本地存档）
 */
public class MainActivity extends Activity {

    /** 线上游戏页面（GitHub Pages 托管） */
    private static final String ONLINE_URL = "https://qwertyuio12378.github.io/lamb-vespers/";
    private static final String ONLINE_ORIGIN = "https://qwertyuio12378.github.io/lamb-vespers";
    /** 断网 / 超时兜底：assets 内嵌离线完整版（随仓库 index.html 同步构建） */
    private static final String FALLBACK_URL = "file:///android_asset/index.html";
    private static final int BG_COLOR = 0xFF040605;

    /** 连通性探测最长等待：到点还没结果就直接先用内置完整版进入游戏，不让玩家干等 */
    private static final long PROBE_WAIT_MS = 1700;
    /** 线上页面加载看门狗：超过这个时间还没加载完就切到内置完整版（内容与线上一致） */
    private static final long ONLINE_TIMEOUT_MS = 9000;

    private WebView webView;
    private FrameLayout root;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private volatile boolean fallbackTried = false;
    private volatile boolean showingFallback = false;
    private volatile boolean onlineLoaded = false;
    private volatile boolean loadingOnline = false;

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

        root = new FrameLayout(this);
        root.setBackgroundColor(BG_COLOR);
        root.setLayoutParams(new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        webView = new WebView(this);
        webView.setBackgroundColor(BG_COLOR);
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
        webView.setLayerType(View.LAYER_TYPE_HARDWARE, null);

        WebSettings s = webView.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setAllowFileAccess(true);            // 兜底离线版从 file:///android_asset 加载
        s.setAllowContentAccess(false);
        s.setAllowFileAccessFromFileURLs(false);
        s.setAllowUniversalAccessFromFileURLs(false);
        s.setBlockNetworkLoads(false);         // 在线页面需要联网加载
        s.setLoadsImagesAutomatically(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setSupportZoom(false);
        s.setBuiltInZoomControls(false);
        s.setDisplayZoomControls(false);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        s.setTextZoom(100);                    // 忽略系统字体缩放，防止 HUD 错位
        s.setDefaultTextEncodingName("utf-8");
        s.setCacheMode(WebSettings.LOAD_DEFAULT);

        webView.setWebViewClient(new WebViewClient() {
            private boolean allowedUrl(String url) {
                return url != null && (url.startsWith(ONLINE_ORIGIN) || url.startsWith(ONLINE_URL)
                        || url.startsWith("file:///android_asset/") || url.startsWith("about:"));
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
                if (url != null && url.startsWith(ONLINE_ORIGIN)) onlineLoaded = true;
                view.evaluateJavascript(JS_INJECT, null);
            }

            @Override
            public void onReceivedSslError(WebView view, SslErrorHandler sslHandler, SslError error) {
                sslHandler.cancel();
                if (error != null && error.getUrl() != null && error.getUrl().startsWith(ONLINE_ORIGIN)) {
                    switchToFallback("安全连接失败");
                }
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
                super.onReceivedError(view, request, error);
                if (Build.VERSION.SDK_INT >= 21 && request != null && request.isForMainFrame()) {
                    switchToFallback("网络不可用");
                }
            }

            @SuppressWarnings("deprecation")
            @Override
            public void onReceivedError(WebView view, int errorCode, String description, String failingUrl) {
                super.onReceivedError(view, errorCode, description, failingUrl);
                if (Build.VERSION.SDK_INT < 21) switchToFallback("网络不可用");
            }

            @Override
            public void onReceivedHttpError(WebView view, WebResourceRequest request, android.webkit.WebResourceResponse errorResponse) {
                super.onReceivedHttpError(view, request, errorResponse);
                if (request != null && request.isForMainFrame() && errorResponse != null && errorResponse.getStatusCode() >= 400) {
                    switchToFallback("页面访问失败 (" + errorResponse.getStatusCode() + ")");
                }
            }
        });
        webView.setWebChromeClient(new WebChromeClient());

        root.addView(webView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(root);

        startLoad();
    }

    /** 启动加载：后台快速探测线上服务器 → 可达走线上最新版，不可达/超时直接用内置完整版 */
    private void startLoad() {
        final Thread probe = new Thread(new Runnable() {
            @Override
            public void run() {
                boolean ok = false;
                HttpURLConnection c = null;
                try {
                    c = (HttpURLConnection) new URL(ONLINE_URL + "?probe=" + System.currentTimeMillis()).openConnection();
                    c.setConnectTimeout(1300);
                    c.setReadTimeout(1300);
                    c.setInstanceFollowRedirects(false);
                    c.setRequestMethod("HEAD");
                    int code = c.getResponseCode();
                    ok = (code >= 200 && code < 400) || code == 405;
                } catch (Exception e) {
                    ok = false;
                } finally {
                    if (c != null) {
                        try { c.disconnect(); } catch (Exception ignored) { }
                    }
                }
                final boolean reachable = ok;
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        if (isFinishing() || webView == null || fallbackTried || showingFallback) return;
                        if (reachable) loadOnline();
                        else switchToFallback("未连接到线上服务器");
                    }
                });
            }
        });
        probe.setDaemon(true);
        probe.start();
        // 看门狗①：探测线程卡住（如 DNS 挂起）迟迟不返回 → 不干等，直接用内置完整版进入
        handler.postDelayed(new Runnable() {
            @Override
            public void run() {
                if (!onlineLoaded && !loadingOnline && !fallbackTried && !showingFallback) switchToFallback("连接超时");
            }
        }, PROBE_WAIT_MS);
    }

    /** 加载线上最新页面：带时间戳参数绕过 HTML 的 HTTP 缓存，并挂 9 秒加载看门狗 */
    private void loadOnline() {
        if (webView == null || fallbackTried || showingFallback || loadingOnline) return;
        loadingOnline = true;
        webView.loadUrl(ONLINE_URL + "?v=" + System.currentTimeMillis());
        handler.postDelayed(new Runnable() {
            @Override
            public void run() {
                if (!onlineLoaded && !fallbackTried && !showingFallback) switchToFallback("加载超时");
            }
        }, ONLINE_TIMEOUT_MS);
    }

    /** 主框架加载失败 / 超时：回退到 assets 内嵌离线完整版（只尝试一次，避免死循环） */
    private void switchToFallback(final String reason) {
        if (fallbackTried || showingFallback || webView == null) return;
        fallbackTried = true;
        showingFallback = true;
        webView.post(new Runnable() {
            @Override
            public void run() {
                if (webView == null) return;
                webView.stopLoading();
                webView.loadUrl(FALLBACK_URL);
                try {
                    Toast.makeText(MainActivity.this, reason + "，已切换到内置离线版", Toast.LENGTH_SHORT).show();
                } catch (Exception ignored) {
                }
            }
        });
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
        if (hasFocus) enterImmersive();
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
        handler.removeCallbacksAndMessages(null);
        if (webView != null) {
            root.removeView(webView);
            webView.destroy();
            webView = null;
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