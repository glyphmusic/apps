package app.glyph;

import android.Manifest;
import android.app.ActivityManager;
import android.app.PendingIntent;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.ShortcutInfo;
import android.content.pm.ShortcutManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.drawable.Icon;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.util.Log;
import android.view.Display;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.appcompat.app.AppCompatActivity;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Hosts the Svelte UI inside a WebView and bridges it to the Rust core/audio
 * library (libglyph_android.so), while driving Android-specific features:
 * PlaybackService media controls, network status, insets, APK self-updates,
 * deep links, share intents, clipboard, and hardware/remote volume keys.
 */
public class MainActivity extends AppCompatActivity {

    static {
        System.loadLibrary("glyph_android");
    }

    private static final String APP_ORIGIN = "https://glyph.localhost";
    private static final String APP_HOST = "glyph.localhost";
    private static final String ASSET_PREFIX = "/__asset__";

    /** Result of a PackageInstaller session, delivered back to this activity. */
    private static final String ACTION_INSTALL_STATUS = "app.glyph.INSTALL_STATUS";
    private static final int DEFAULT_ACCENT = 0xff5fd2;
    private static final String[] LAUNCHER_THEMES = {
            "glyph", "ember", "ocean", "forest", "violet", "crimson", "mono"
    };
    private static final String[] LAUNCHER_ALIASES = {
            "app.glyph.LauncherGlyph",
            "app.glyph.LauncherEmber",
            "app.glyph.LauncherOcean",
            "app.glyph.LauncherForest",
            "app.glyph.LauncherViolet",
            "app.glyph.LauncherCrimson",
            "app.glyph.LauncherMono"
    };
    private static final int[] LAUNCHER_ACCENTS = {
            0xff5fd2, 0xff8a3d, 0x4da3ff, 0x3ddc84, 0xb07cff, 0xff4d5e, 0xe8e8e8
    };

    private native void nativeInit(MainActivity activity, String filesDir, boolean sheet);
    private native void nativeDetach(MainActivity activity);
    private native void nativeInvoke(long id, String cmd, String argsJson);
    private native void nativeInsets(int top, int right, int bottom, int left,
                                     int imeTop, int imeRight, int imeBottom, int imeLeft);
    /** A glyph:// link is waiting; Rust takes it with gpuiTakeOpenUrl. */
    private native void nativeUrlWaiting();
    private native void nativeConnectivity(boolean online);
    private native void nativeResumed();
    /** The page goes to the background: Rust holds library events until nativeResumed. */
    private native void nativePaused();
    /** Library patches were dropped: Rust sends the whole library again. */
    private native void nativeLibraryResend();
    /** The file chosen in gpuiPickFile (a copy in the cache), or null. */
    private static native void nativeFilePicked(String path);
    /** Discord token captured from the in-app Discord login WebView. */
    private static native void nativeDiscordToken(String token);

    /** Started activities (MainActivity / ShareActivity) on the main thread; pauseTimers only when 0. */
    private static int visibleActivities;
    private static boolean webTimersPaused;
    private boolean countedVisible;
    private volatile boolean activityPaused;
    /** The page has been in the background (onStop): check it is still alive on return. */
    private boolean checkOnResume;
    /** Bumped for every health check, so an old check's timeout does nothing. */
    private int healthSeq;
    private static final long HEALTH_TIMEOUT_MS = 4000L;
    private static final int MAX_PENDING_EVENTS = 128;
    private static final int MAX_MAIN_FRAME_RETRIES = 3;
    private static final ExecutorService THEME_EXECUTOR = Executors.newSingleThreadExecutor();

    private ConnectivityManager connectivity;
    private ConnectivityManager.NetworkCallback networkCallback;
    private SensorManager sensorManager;
    private Sensor accelerometer;
    private static final float SHAKE_THRESHOLD_G = 1.35f;
    private static final long SHAKE_WINDOW_MS = 900L;
    private static final long SHAKE_MIN_GAP_MS = 110L;
    private static final long SHAKE_COOLDOWN_MS = 2500L;
    private final long[] shakePeaks = new long[3];
    private int shakePeakCount;
    private long lastShakePeakMs;
    private long lastShakeTriggerMs;
    private final SensorEventListener shakeListener = new SensorEventListener() {
        @Override
        public void onSensorChanged(SensorEvent event) {
            if (activityPaused || !pageReady || webView == null) {
                return;
            }
            long now = System.currentTimeMillis();
            if (now - lastShakeTriggerMs < SHAKE_COOLDOWN_MS) {
                return;
            }
            float gx = event.values[0] / SensorManager.GRAVITY_EARTH;
            float gy = event.values[1] / SensorManager.GRAVITY_EARTH;
            float gz = event.values[2] / SensorManager.GRAVITY_EARTH;
            float deltaG = Math.abs((float) Math.sqrt(gx * gx + gy * gy + gz * gz) - 1.0f);
            if (deltaG < SHAKE_THRESHOLD_G || now - lastShakePeakMs < SHAKE_MIN_GAP_MS) {
                return;
            }
            lastShakePeakMs = now;
            int kept = 0;
            for (int i = 0; i < shakePeakCount; i++) {
                if (now - shakePeaks[i] <= SHAKE_WINDOW_MS) {
                    shakePeaks[kept++] = shakePeaks[i];
                }
            }
            shakePeakCount = kept;
            if (shakePeakCount < shakePeaks.length) {
                shakePeaks[shakePeakCount++] = now;
            }
            if (shakePeakCount >= shakePeaks.length) {
                shakePeakCount = 0;
                lastShakeTriggerMs = now;
                runOnUiThread(() -> {
                    if (webView != null && pageReady && !activityPaused) {
                        webView.evaluateJavascript("window.__glyphShake&&window.__glyphShake();", null);
                    }
                });
            }
        }

        @Override
        public void onAccuracyChanged(Sensor sensor, int accuracy) {
        }
    };
    private WebView webView;
    private WebView embedView;
    private boolean playerRateRequested;
    private boolean pageReady;
    private boolean thermalLimited;
    private Runnable stopThermalWatch;
    private boolean showingFallbackError;
    /** The next page load is a self-restart (restartUi): the page shows "Glyph is restarting". */
    private boolean restartingLoad;
    private boolean mainFrameErrorThisLoad;
    private int mainFrameRetries;
    private int readyPageToken;
    private final AtomicInteger nextPageToken = new AtomicInteger(0);
    private final AtomicInteger latestPageToken = new AtomicInteger(0);
    private String lastInsetsJs;
    private final List<String> pendingInvokes = new ArrayList<>();
    private final List<String> pendingEvents = new ArrayList<>();
    /**
     * Events that only describe the current state: while the page cannot take
     * them (app in the background, page loading) only the newest of each is
     * kept. Before, every library/queue/player update piled up in the frozen
     * page and ran all at once on return, which froze the app.
     */
    private final LinkedHashMap<String, String> pendingLatest = new LinkedHashMap<>();
    private static final Set<String> LATEST_ONLY = new HashSet<>(Arrays.asList(
            "glyph://player", "glyph://queue", "glyph://devices",
            "glyph://config", "glyph://account", "glyph://home", "glyph://jam",
            "glyph://sleep", "glyph://import_progress", "glyph://backend", "glyph://update",
            "glyph://mcp_approvals", "glyph://search", "glyph://discord"));
    /**
     * Library events that waited: a whole library replaces everything before
     * it, a patch (only the changed parts) must follow the ones before it.
     */
    private final List<String> pendingLibrary = new ArrayList<>();
    private static final int MAX_PENDING_LIBRARY = 64;
    private final Handler themeHandler = new Handler(Looper.getMainLooper());
    private int lastAccentRgb = -1;
    private String pendingAlias;
    private final Runnable applyAliasRunnable = () -> applyLauncherAliasNow(pendingAlias);

    private ValueCallback<Uri[]> fileChooserCallback;
    private final ActivityResultLauncher<Intent> fileChooserLauncher =
            registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
                if (fileChooserCallback == null) {
                    return;
                }
                Uri[] uris = WebChromeClient.FileChooserParams.parseResult(result.getResultCode(), result.getData());
                fileChooserCallback.onReceiveValue(uris);
                fileChooserCallback = null;
            });

    /** Link the app was opened with (jam invite, playlist), until Rust takes it. */
    private String openUrl;

    /** Downloaded update waiting for the "install unknown apps" permission. */
    private String pendingApk;

    private void reportConnectivity() {
        if (connectivity == null) {
            return;
        }
        NetworkCapabilities caps = connectivity.getNetworkCapabilities(connectivity.getActiveNetwork());
        nativeConnectivity(caps != null && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET));
    }

    /**
     * The share sheet over another app ({@link ShareActivity}): the same
     * page, see-through, showing only the "Add to Glyph" sheet.
     */
    protected boolean isSheet() {
        return false;
    }

    /** Back with nothing left to close: the app goes to the background, a sheet ends. */
    private void leave() {
        if (isSheet()) {
            closeSheetNow("");
        } else {
            moveTaskToBack(true);
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        super.onCreate(savedInstanceState);
        if (isSheet()) {
            applyTransition(true, android.R.anim.fade_in, 0);
        }

        // Before nativeInit: the renderer starts and the page is fetched while
        // Rust loads the config and the library on this thread. The page's
        // scripts cannot call Rust too early: showing the page needs this
        // thread, so they only run once onCreate has returned.
        setupWebView();
        nativeInit(this, getFilesDir().getAbsolutePath(), isSheet());

        connectivity = getSystemService(ConnectivityManager.class);
        if (connectivity != null) {
            networkCallback = new ConnectivityManager.NetworkCallback() {
                @Override public void onAvailable(Network network) { reportConnectivity(); }
                @Override public void onLost(Network network) { reportConnectivity(); }
                @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities caps) { reportConnectivity(); }
                // Android blocks the network of apps in the background and lifts
                // that later without any other call: without this, the app kept
                // saying "No connection" while the internet worked.
                @Override public void onBlockedStatusChanged(Network network, boolean blocked) { reportConnectivity(); }
            };
            connectivity.registerDefaultNetworkCallback(networkCallback);
            reportConnectivity();
        }

        if (!isSheet()) {
            sensorManager = getSystemService(SensorManager.class);
            if (sensorManager != null) {
                accelerometer = sensorManager.getDefaultSensor(Sensor.TYPE_ACCELEROMETER);
            }
        }

        if (isSheet()) {
            showSheetPlaceholder();
        }

        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                if (webView == null || !pageReady) {
                    leave();
                    return;
                }
                webView.evaluateJavascript(
                        "(function(){return !!(window.__glyphBack&&window.__glyphBack());})()",
                        value -> {
                            if (!"true".equals(value)) {
                                leave();
                            }
                        });
            }
        });

        if (isSheet()) {
            takeShare(getIntent());
            return;
        }
        takeLink(getIntent());

        // The playback notification needs this on Android 13+.
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 1);
        }
        // New versions and releases also while Glyph is closed (Settings > Notifications).
        Notifications.schedule(getApplicationContext());
    }

    private void setupWebView() {
        WebView view = new WebView(this);
        view.setBackgroundColor(isSheet() ? Color.TRANSPARENT : Color.BLACK);
        view.setLayoutParams(new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        if (Build.VERSION.SDK_INT >= 26) {
            // Keep the WebView renderer at important priority so aggressive OEM
            // schedulers (OriginOS, HyperOS) do not throttle UI frames on switch.
            view.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false);
        }

        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            WebView.setWebContentsDebuggingEnabled(true);
        }

        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        // The app is a fixed-size UI: no pinch / double-tap zoom and no
        // zoom-out to fit wide content, so the layout never shrinks or grows.
        settings.setSupportZoom(false);
        settings.setBuiltInZoomControls(false);
        settings.setDisplayZoomControls(false);
        settings.setUseWideViewPort(false);
        settings.setLoadWithOverviewMode(false);

        view.addJavascriptInterface(new Bridge(), "__GLYPH_ANDROID__");
        view.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onConsoleMessage(android.webkit.ConsoleMessage consoleMessage) {
                Log.d("glyph-web", consoleMessage.message() + " ["
                        + consoleMessage.sourceId() + ":" + consoleMessage.lineNumber() + "]");
                return true;
            }

            @Override
            public boolean onShowFileChooser(WebView wv, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (fileChooserCallback != null) {
                    fileChooserCallback.onReceiveValue(null);
                }
                fileChooserCallback = callback;
                try {
                    fileChooserLauncher.launch(params.createIntent());
                    return true;
                } catch (Exception e) {
                    fileChooserCallback = null;
                    return false;
                }
            }
        });
        view.setWebViewClient(new WebViewClient() {
            @Override
            public void onReceivedError(WebView wv, WebResourceRequest request, android.webkit.WebResourceError error) {
                if (wv != webView) {
                    return;
                }
                if (request != null && request.isForMainFrame()) {
                    String desc = error != null && error.getDescription() != null
                            ? error.getDescription().toString()
                            : "Unknown error";
                    int code = error != null ? error.getErrorCode() : -1;
                    Log.e("glyph-web", "Main frame error: " + desc + " code=" + code);
                    handleMainFrameFailure("Error " + code + ": " + desc);
                } else if (request != null) {
                    Log.w("glyph-web", "Resource error: " + error.getDescription() + " url=" + request.getUrl());
                }
            }

            @Override
            public void onReceivedHttpError(WebView wv, WebResourceRequest request, WebResourceResponse errorResponse) {
                if (wv != webView) {
                    return;
                }
                if (request != null && request.isForMainFrame() && errorResponse != null
                        && errorResponse.getStatusCode() >= 400) {
                    int status = errorResponse.getStatusCode();
                    Log.e("glyph-web", "Main frame HTTP error: status=" + status + " url=" + request.getUrl());
                    handleMainFrameFailure("HTTP " + status);
                }
            }

            @Override
            public boolean onRenderProcessGone(WebView wv, RenderProcessGoneDetail detail) {
                boolean crashed = detail != null && detail.didCrash();
                Log.e("glyph-web", "WebView renderer gone (didCrash=" + crashed + "); recreating");
                if (wv != webView) {
                    return true;
                }
                pageReady = false;
                mainFrameRetries = 0;
                restartUi(true);
                return true;
            }

            @Override
            public WebResourceResponse shouldInterceptRequest(WebView wv, WebResourceRequest request) {
                return interceptWebRequest(request);
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView wv, WebResourceRequest request) {
                Uri uri = request.getUrl();
                if (uri != null && APP_HOST.equalsIgnoreCase(uri.getHost())) {
                    return false;
                }
                if (uri != null) {
                    gpuiOpenUrl(uri.toString());
                }
                return true;
            }

            @Override
            public void onPageStarted(WebView wv, String url, android.graphics.Bitmap favicon) {
                if (wv != webView) {
                    return;
                }
                setPlayerFrameRate(false, false);
                mainFrameErrorThisLoad = false;
                if (readyPageToken < latestPageToken.get()) {
                    pageReady = false;
                }
            }

            @Override
            public void onPageFinished(WebView wv, String url) {
                if (wv != webView) {
                    return;
                }
                if (!mainFrameErrorThisLoad && !showingFallbackError && url != null && url.startsWith(APP_ORIGIN)) {
                    mainFrameRetries = 0;
                    int latest = latestPageToken.get();
                    if (latest > 0 && readyPageToken < latest) {
                        readyPageToken = latest;
                    }
                    pageReady = true;
                    flushPending();
                }
            }
        });

        ViewCompat.setOnApplyWindowInsetsListener(view, (v, insets) -> {
            Insets safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            Insets ime = insets.getInsets(WindowInsetsCompat.Type.ime());
            nativeInsets(safe.top, safe.right, safe.bottom, safe.left, ime.top, ime.right, ime.bottom, ime.left);
            applyCssInsets(safe, ime);
            return WindowInsetsCompat.CONSUMED;
        });

        webView = view;
        if (webTimersPaused && visibleActivities > 0) {
            view.resumeTimers();
            webTimersPaused = false;
        }
        setContentView(view);
        attachEmbed();
        ViewCompat.requestApplyInsets(view);
        loadAppPage();
    }

    private void loadAppPage() {
        if (webView == null) {
            return;
        }
        showingFallbackError = false;
        mainFrameErrorThisLoad = false;
        pageReady = false;
        boolean restarting = restartingLoad && !isSheet();
        restartingLoad = false;
        webView.loadUrl(APP_ORIGIN + "/index.html" + (restarting ? "?restarting=1" : "") + (isSheet() ? "#share" : ""));
    }

    /**
     * The one way the app reloads its page by itself (dead renderer, empty
     * app root, no answer after resume). The new page shows "Glyph is
     * restarting" until the UI is ready (glyph-ui restart.svelte.ts reads
     * `?restarting=1`), instead of a black screen.
     */
    private void restartUi(boolean recreate) {
        restartingLoad = true;
        if (recreate) {
            recreateWebView();
        } else {
            loadAppPage();
        }
    }

    /**
     * A WebView can come back from the background black: the renderer was
     * frozen or its GPU surface lost, or the page's script died, while the
     * activity itself is fine. Ask the page for a sign of life; no answer in
     * time recreates the WebView, an empty app root reloads the page. Before,
     * only clearing the cache or force-closing the app helped.
     */
    private void checkPageAlive() {
        if (webView == null || showingFallbackError || isFinishing() || isDestroyed() || activityPaused) {
            return;
        }
        final WebView wv = webView;
        final int seq = ++healthSeq;
        final boolean[] answered = {false};
        try {
            wv.evaluateJavascript(
                    "(function(){var a=document.getElementById('app');"
                            + "return (a&&a.childElementCount>0?'ok':'empty')+'|'+document.readyState;})()",
                    value -> {
                        answered[0] = true;
                        if (wv != webView || seq != healthSeq) {
                            return;
                        }
                        String v = value == null ? "" : value;
                        if (v.contains("empty") && v.contains("complete")) {
                            Log.w("glyph-web", "App root empty after resume; reloading page");
                            mainFrameRetries = 0;
                            restartUi(false);
                        } else {
                            // Alive: repaint once, in case the surface came back blank.
                            wv.invalidate();
                        }
                    });
        } catch (Throwable t) {
            Log.w("glyph-web", "Health check failed", t);
            restartUi(true);
            return;
        }
        themeHandler.postDelayed(() -> {
            if (!answered[0] && wv == webView && seq == healthSeq && !isFinishing() && !isDestroyed() && !activityPaused) {
                Log.w("glyph-web", "WebView did not answer after resume; recreating");
                mainFrameRetries = 0;
                restartUi(true);
            }
        }, HEALTH_TIMEOUT_MS);
    }

    private void recreateWebView() {
        if (isFinishing() || isDestroyed()) {
            return;
        }
        setPlayerFrameRate(false, false);
        WebView old = webView;
        webView = null;
        pageReady = false;
        pendingInvokes.clear();
        pendingEvents.clear();
        pendingLatest.clear();
        pendingLibrary.clear();
        if (old != null) {
            try {
                ViewParent parent = old.getParent();
                if (parent instanceof ViewGroup) {
                    ((ViewGroup) parent).removeView(old);
                }
                old.destroy();
            } catch (Throwable t) {
                Log.w("glyph-web", "Failed destroying dead WebView", t);
            }
        }
        setupWebView();
    }

    private void handleMainFrameFailure(String reason) {
        mainFrameErrorThisLoad = true;
        pageReady = false;
        if (isFinishing() || isDestroyed()) {
            return;
        }
        if (mainFrameRetries < MAX_MAIN_FRAME_RETRIES) {
            int attempt = ++mainFrameRetries;
            themeHandler.postDelayed(() -> {
                if (webView != null && !isFinishing() && !isDestroyed()) {
                    loadAppPage();
                }
            }, 250L * attempt);
        } else {
            showWebFallbackError(reason);
        }
    }

    private void showWebFallbackError(String reason) {
        if (webView == null || isFinishing() || isDestroyed()) {
            return;
        }
        showingFallbackError = true;
        pageReady = false;
        String safe = escapeHtml(reason == null || reason.isEmpty() ? "Unable to load interface." : reason);
        String html = "<!doctype html><html><head><meta charset='utf-8'>"
                + "<meta name='viewport' content='width=device-width,initial-scale=1'>"
                + "<style>html,body{margin:0;height:100%;background:#030303;color:#f5f5f5;"
                + "font-family:system-ui,-apple-system,sans-serif;display:flex;align-items:center;"
                + "justify-content:center;padding:24px;box-sizing:border-box}"
                + ".card{max-width:360px;width:100%;background:#111;border:1px solid #262626;"
                + "border-radius:16px;padding:20px;text-align:center}"
                + "h1{margin:0 0 8px;font-size:17px;font-weight:600}"
                + "p{margin:0 0 16px;font-size:13px;color:#a3a3a3;word-break:break-word}"
                + "a{display:inline-block;padding:10px 20px;border-radius:10px;background:#fff;"
                + "color:#000;text-decoration:none;font-size:14px;font-weight:600}"
                + ".code{margin:0 0 14px;font-family:ui-monospace,monospace;font-size:12px;color:#d4d4d4}"
                + ".help{display:inline-block;margin-left:8px;padding:10px 14px;border-radius:10px;background:#1f1f1f;color:#ff5fd2;text-decoration:none;font-size:13px;font-weight:500}</style></head>"
                + "<body><div class='card'><h1>Glyph</h1><p>" + safe + "</p>"
                + "<div class='code'>gx-mob-004</div>"
                + "<a href='" + APP_ORIGIN + "/index.html'>Retry</a>"
                + "<a class='help' href='https://errors.glyph.my/gx-mob-004'>Help</a></div></body></html>";
        webView.loadDataWithBaseURL(APP_ORIGIN + "/", html, "text/html", "utf-8", null);
    }

    private static String escapeHtml(String s) {
        StringBuilder out = new StringBuilder(s.length());
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '&': out.append("&amp;"); break;
                case '<': out.append("&lt;"); break;
                case '>': out.append("&gt;"); break;
                case '"': out.append("&quot;"); break;
                case '\'': out.append("&#39;"); break;
                default: out.append(c); break;
            }
        }
        return out.toString();
    }

    private void applyCssInsets(Insets safe, Insets ime) {
        float density = getResources().getDisplayMetrics().density;
        if (density <= 0f) {
            density = 1f;
        }
        String js = String.format(Locale.US,
                "(function(r){r.setProperty('--safe-top','%.2fpx');r.setProperty('--safe-right','%.2fpx');"
                        + "r.setProperty('--safe-bottom','%.2fpx');r.setProperty('--safe-left','%.2fpx');"
                        + "r.setProperty('--ime-bottom','%.2fpx');})(document.documentElement.style);",
                safe.top / density, safe.right / density, safe.bottom / density, safe.left / density,
                ime.bottom / density);
        lastInsetsJs = js;
        if (pageReady && webView != null) {
            webView.evaluateJavascript(js, null);
        }
    }

    // A WebView animation can run entirely on the compositor, without an
    // Android scroll or fling to tell the display that the page is moving.
    private void setPlayerFrameRate(boolean moving, boolean performance) {
        if (thermalLimited) moving = false;
        if (webView == null || isSheet() || Build.VERSION.SDK_INT < 31) return;
        if (!moving && !playerRateRequested) return;
        if (Build.VERSION.SDK_INT >= 35) {
            webView.setRequestedFrameRate(!moving ? View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
                    : performance ? View.REQUESTED_FRAME_RATE_CATEGORY_NORMAL
                    : View.REQUESTED_FRAME_RATE_CATEGORY_HIGH);
        } else {
            // Older versions only have a window preference. Never switch
            // resolution or ask for a mode change that can blank the screen.
            WindowManager.LayoutParams params = getWindow().getAttributes();
            float requested = 0f;
            if (moving) {
                Display display = webView.getDisplay();
                if (display == null || params.preferredDisplayModeId != 0 || params.preferredRefreshRate != 0f) return;
                Display.Mode mode = display.getMode();
                float current = mode.getRefreshRate();
                requested = current;
                for (float hz : mode.getAlternativeRefreshRates()) {
                    if (hz > requested && (!performance || hz <= 60.1f)) requested = hz;
                }
                if (requested == current) return;
            }
            params.preferredRefreshRate = requested;
            getWindow().setAttributes(params);
        }
        playerRateRequested = moving;
    }

    private final class Bridge {
        @JavascriptInterface
        public void playerMotion(boolean moving, boolean performance) {
            runOnUiThread(() -> {
                if (!activityPaused && !isDestroyed()) setPlayerFrameRate(moving, performance);
            });
        }

        @JavascriptInterface
        public void ready(int token) {
            runOnUiThread(() -> markBridgeReady(token));
        }

        @JavascriptInterface
        public void invoke(long id, String cmd, String argsJson) {
            nativeInvoke(id, cmd == null ? "" : cmd, argsJson == null ? "{}" : argsJson);
        }

        /**
         * A short vibration as feedback ("tick": a swipe passed the point
         * where it acts, "confirm": something was done, "hold": a long press).
         * Uses the system's touch feedback, so it follows the phone's own
         * vibration setting and needs no permission.
         */
        @JavascriptInterface
        public void haptic(String kind) {
            runOnUiThread(() -> {
                if (webView == null) return;
                int type;
                if ("confirm".equals(kind)) {
                    type = android.os.Build.VERSION.SDK_INT >= 30
                            ? android.view.HapticFeedbackConstants.CONFIRM
                            : android.view.HapticFeedbackConstants.VIRTUAL_KEY;
                } else if ("hold".equals(kind)) {
                    type = android.view.HapticFeedbackConstants.LONG_PRESS;
                } else {
                    type = android.view.HapticFeedbackConstants.CLOCK_TICK;
                }
                webView.performHapticFeedback(type);
            });
        }

        /** Share sheet: what was shared (JSON), or null. */
        @JavascriptInterface
        public String sharePayload() {
            return sharePayload;
        }

        /** Share sheet: done or closed; Android says `message` once it is gone. */
        @JavascriptInterface
        public void closeSheet(String message) {
            runOnUiThread(() -> closeSheetNow(message));
        }

        @JavascriptInterface
        public String commitFiles(String paths) {
            return commitSharedAudio(paths);
        }

        /** Share sheet: the page's own sheet is on screen. */
        @JavascriptInterface
        public void sheetShown() {
            runOnUiThread(MainActivity.this::hideSheetPlaceholder);
        }

        /** Share sheet: only the app can do this (a jam, a search): open it with what was shared. */
        @JavascriptInterface
        public void openInApp() {
            runOnUiThread(MainActivity.this::openShareInApp);
        }

        /** Share sheet: open the app with a search for the song that was found. */
        @JavascriptInterface
        public void searchInApp(String query) {
            runOnUiThread(() -> openTextInApp(query));
        }
    }

    /**
     * Share sheet: a plain sheet at the bottom right away, while the page
     * loads (a cold start takes a moment). Without it the screen only
     * dimmed and looked stuck. The page's own sheet slides in over it.
     */
    private View sheetPlaceholder;

    private void showSheetPlaceholder() {
        float dp = getResources().getDisplayMetrics().density;
        android.widget.LinearLayout panel = new android.widget.LinearLayout(this);
        panel.setOrientation(android.widget.LinearLayout.VERTICAL);
        android.graphics.drawable.GradientDrawable bg = new android.graphics.drawable.GradientDrawable();
        bg.setColor(0xff141414);
        float r = 16 * dp;
        bg.setCornerRadii(new float[]{r, r, r, r, 0, 0, 0, 0});
        panel.setBackground(bg);
        int pad = (int) (20 * dp);
        panel.setPadding(pad, (int) (10 * dp), pad, (int) (48 * dp));
        View handle = new View(this);
        android.graphics.drawable.GradientDrawable hb = new android.graphics.drawable.GradientDrawable();
        hb.setColor(0x40ffffff);
        hb.setCornerRadius(2 * dp);
        handle.setBackground(hb);
        android.widget.LinearLayout.LayoutParams hl = new android.widget.LinearLayout.LayoutParams((int) (36 * dp), (int) (4 * dp));
        hl.gravity = android.view.Gravity.CENTER_HORIZONTAL;
        hl.bottomMargin = (int) (16 * dp);
        panel.addView(handle, hl);
        android.widget.TextView title = new android.widget.TextView(this);
        title.setText("Glyph");
        title.setTextColor(0xf2ffffff);
        title.setTextSize(16);
        title.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        panel.addView(title);
        android.widget.ProgressBar bar = new android.widget.ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        bar.setIndeterminate(true);
        bar.setIndeterminateTintList(android.content.res.ColorStateList.valueOf(0x99ffffff));
        android.widget.LinearLayout.LayoutParams bl = new android.widget.LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        bl.topMargin = (int) (18 * dp);
        panel.addView(bar, bl);
        android.widget.FrameLayout.LayoutParams lp = new android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, android.view.Gravity.BOTTOM);
        addContentView(panel, lp);
        panel.setTranslationY(300 * dp);
        panel.animate().translationY(0).setDuration(220).start();
        sheetPlaceholder = panel;
    }

    /** The page is up: its own sheet takes over from the placeholder. */
    private void hideSheetPlaceholder() {
        View p = sheetPlaceholder;
        if (p == null) {
            return;
        }
        sheetPlaceholder = null;
        // Gives the page's sheet a moment to slide in first.
        p.animate().alpha(0f).setStartDelay(250).setDuration(150).withEndAction(() -> {
            ViewParent parent = p.getParent();
            if (parent instanceof ViewGroup) {
                ((ViewGroup) parent).removeView(p);
            }
        }).start();
    }

    private void markBridgeReady(int token) {
        if (token <= 0 || token < latestPageToken.get() || webView == null) {
            return;
        }
        showingFallbackError = false;
        mainFrameRetries = 0;
        readyPageToken = token;
        pageReady = true;
        flushPending();
    }

    private void flushPending() {
        if (webView == null) {
            return;
        }
        if (lastInsetsJs != null) {
            webView.evaluateJavascript(lastInsetsJs, null);
        }
        // In the background the page is frozen: keep everything until onResume.
        if (activityPaused) {
            return;
        }
        applyThermalLimit();
        if (!pendingInvokes.isEmpty()) {
            List<String> copy = new ArrayList<>(pendingInvokes);
            pendingInvokes.clear();
            for (String js : copy) {
                webView.evaluateJavascript(js, null);
            }
        }
        if (!pendingEvents.isEmpty()) {
            List<String> copy = new ArrayList<>(pendingEvents);
            pendingEvents.clear();
            for (String js : copy) {
                webView.evaluateJavascript(js, null);
            }
        }
        if (!pendingLatest.isEmpty()) {
            List<String> copy = new ArrayList<>(pendingLatest.values());
            pendingLatest.clear();
            for (String js : copy) {
                webView.evaluateJavascript(js, null);
            }
        }
        if (!pendingLibrary.isEmpty()) {
            List<String> copy = new ArrayList<>(pendingLibrary);
            pendingLibrary.clear();
            for (String js : copy) {
                webView.evaluateJavascript(js, null);
            }
        }
    }

    private void evalInvokeJs(String js) {
        runOnUiThread(() -> {
            if (webView != null && pageReady && !activityPaused) {
                webView.evaluateJavascript(js, null);
            } else if (!isFinishing() && !isDestroyed()) {
                pendingInvokes.add(js);
            }
        });
    }

    private void evalEventJs(String name, String js, boolean patch) {
        runOnUiThread(() -> {
            if (webView != null && pageReady && !activityPaused) {
                webView.evaluateJavascript(js, null);
            } else if (isFinishing() || isDestroyed()) {
                return;
            } else if ("glyph://library".equals(name)) {
                // A whole library makes the waiting ones useless; patches
                // keep their order. Too many: the next whole one is asked for.
                if (!patch) {
                    pendingLibrary.clear();
                }
                if (pendingLibrary.size() < MAX_PENDING_LIBRARY) {
                    pendingLibrary.add(js);
                } else {
                    pendingLibrary.clear();
                    libraryResendNeeded = true;
                }
            } else if (LATEST_ONLY.contains(name)) {
                pendingLatest.remove(name);
                pendingLatest.put(name, js);
            } else {
                if (pendingEvents.size() >= MAX_PENDING_EVENTS) {
                    pendingEvents.remove(0);
                }
                pendingEvents.add(js);
            }
        });
    }

    /** A library event with only the changed parts (`{"__patch":{..}}`). */
    private static boolean isLibraryPatch(String payloadJson) {
        return payloadJson != null && payloadJson.startsWith("{\"__patch\":");
    }

    /** Library patches were dropped while away: Rust sends one whole library on return. */
    private boolean libraryResendNeeded;

    private static String toSafeJsLiteral(String json) {
        if (json == null || json.isEmpty()) {
            return "null";
        }
        return json.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029");
    }

    /** Payloads above this many characters are handed to the page as text for JSON.parse. */
    private static final int JSON_TEXT_FROM = 16 * 1024;

    /**
     * A payload from Rust as a script expression. A large one (library,
     * queue, the startup snapshot) as JSON.parse("..."): the page reads that
     * several times faster than the same data as script source.
     */
    private static String toJsValue(String json) {
        String literal = toSafeJsLiteral(json);
        return literal.length() > JSON_TEXT_FROM ? "JSON.parse(" + JSONObject.quote(literal) + ")" : literal;
    }

    private WebResourceResponse interceptWebRequest(WebResourceRequest request) {
        Uri uri = request.getUrl();
        if (uri == null) {
            return null;
        }
        String host = uri.getHost();
        if ("asset.localhost".equalsIgnoreCase(host)) {
            String rawPath = uri.getPath();
            if (rawPath == null || rawPath.isEmpty()) {
                return textResponse(404, "Not Found");
            }
            return serveLocalAssetFile(Uri.decode(rawPath));
        }
        if (!APP_HOST.equalsIgnoreCase(host)) {
            return null;
        }
        String path = uri.getPath();
        if (path == null || path.isEmpty()) {
            path = "/index.html";
        }
        if (ASSET_PREFIX.equals(path)) {
            String filePath = uri.getQueryParameter("path");
            if (filePath == null || filePath.isEmpty()) {
                return textResponse(400, "Missing path");
            }
            return serveLocalAssetFile(filePath);
        }
        return serveUiAsset(path, request.isForMainFrame());
    }

    private WebResourceResponse serveLocalAssetFile(String filePath) {
        try {
            File root = getFilesDir().getCanonicalFile();
            File target = new File(filePath).getCanonicalFile();
            String rootPath = root.getPath();
            String targetPath = target.getPath();
            if (!targetPath.equals(rootPath) && !targetPath.startsWith(rootPath + File.separator)) {
                return textResponse(403, "Forbidden");
            }
            if (!target.isFile()) {
                return textResponse(404, "Not Found");
            }
            return new WebResourceResponse(mimeTypeFor(targetPath), null, new FileInputStream(target));
        } catch (IOException e) {
            return textResponse(404, "Not Found");
        }
    }

    private WebResourceResponse serveUiAsset(String rawPath, boolean mainFrame) {
        String rel = rawPath.startsWith("/") ? rawPath.substring(1) : rawPath;
        if (rel.isEmpty() || rel.endsWith("/")) {
            rel = rel + "index.html";
        }
        if (rel.contains("..")) {
            return textResponse(403, "Forbidden");
        }
        try {
            InputStream stream = getAssets().open("ui/" + rel);
            if ("index.html".equals(rel)) {
                return injectBridge(stream, mainFrame);
            }
            return new WebResourceResponse(mimeTypeFor(rel), "utf-8", stream);
        } catch (IOException notFound) {
            // Client-side route without file extension falls back to index.html.
            int slash = rel.lastIndexOf('/');
            String tail = slash >= 0 ? rel.substring(slash + 1) : rel;
            if (mainFrame && !tail.contains(".")) {
                try {
                    return injectBridge(getAssets().open("ui/index.html"), true);
                } catch (IOException ignored) {
                }
            }
            return textResponse(404, "Not Found");
        }
    }

    private WebResourceResponse injectBridge(InputStream stream, boolean mainFrame) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = stream.read(buf)) > 0) {
            out.write(buf, 0, n);
        }
        stream.close();
        int token = mainFrame ? nextPageToken.incrementAndGet() : 0;
        if (token > 0) {
            latestPageToken.set(token);
        }
        String html = out.toString(StandardCharsets.UTF_8.name());
        String script = "<script>" + tauriShimScript(token) + "</script>";
        int idx = html.indexOf("<head>");
        String patched = idx >= 0
                ? html.substring(0, idx + 6) + script + html.substring(idx + 6)
                : script + html;
        Map<String, String> headers = new HashMap<>();
        headers.put("Cache-Control", "no-store, no-cache, must-revalidate");
        return new WebResourceResponse("text/html", "utf-8", 200, "OK", headers,
                new ByteArrayInputStream(patched.getBytes(StandardCharsets.UTF_8)));
    }

    private static String tauriShimScript(int pageToken) {
        long initialReq = pageToken > 0 ? (long) pageToken * 1000000L + 1L : 1L;
        return "(function(){"
                + "if(window.__TAURI_INTERNALS__){"
                + (pageToken > 0 ? "try{window.__GLYPH_ANDROID__.ready(" + pageToken + ");}catch(_e){}" : "")
                + "return;}"
                + "var nextCb=1,nextReq=" + initialReq + ",cbs=new Map(),pending=new Map(),listeners=new Map();"
                + "window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:function(){}};"
                + "function runCb(id,arg){var fn=cbs.get(id);if(fn){try{fn(arg);}catch(e){console.error(e);}}}"
                + "function winNoop(cmd){"
                + "var dpr=window.devicePixelRatio||1;"
                + "if(cmd==='plugin:window|is_maximized'||cmd==='plugin:window|is_fullscreen'||cmd==='plugin:window|is_minimized')return false;"
                + "if(cmd==='plugin:window|is_focused'||cmd==='plugin:window|is_visible')return true;"
                + "if(cmd==='plugin:window|scale_factor')return dpr;"
                + "if(cmd==='plugin:window|inner_size'||cmd==='plugin:window|outer_size')return{width:Math.round(window.innerWidth*dpr),height:Math.round(window.innerHeight*dpr)};"
                + "return null;}"
                + "window.__glyphResolve=function(id,ok,payload){"
                + "var p=pending.get(id);if(!p)return;pending.delete(id);"
                + "if(ok)p.resolve(payload);else p.reject(typeof payload==='string'?payload:((payload&&payload.message)||String(payload)));};"
                + "window.__glyphEmit=function(name,payload){"
                + "var map=listeners.get(name);if(!map)return;"
                + "map.forEach(function(cbId,lid){runCb(cbId,{event:name,id:lid,payload:payload});});};"
                + "window.__TAURI_INTERNALS__={"
                + "metadata:{currentWindow:{label:'main'},currentWebview:{windowLabel:'main',label:'main'}},"
                + "callbacks:cbs,"
                + "transformCallback:function(cb,once){var id=nextCb++;cbs.set(id,function(d){if(once)cbs.delete(id);return cb&&cb(d);});return id;},"
                + "unregisterCallback:function(id){cbs.delete(id);},"
                + "convertFileSrc:function(path){if(!path)return '';if(/^(https?:|data:|blob:)/.test(path))return path;return 'https://glyph.localhost/__asset__?path='+encodeURIComponent(path);},"
                + "invoke:function(cmd,args){"
                + "if(cmd==='plugin:event|listen'){"
                + "var ev=args&&args.event,cbId=args&&args.handler;"
                + "var lid=nextCb++;if(!listeners.has(ev))listeners.set(ev,new Map());"
                + "listeners.get(ev).set(lid,cbId);return Promise.resolve(lid);}"
                + "if(cmd==='plugin:event|unlisten'){"
                + "var m=listeners.get(args&&args.event);if(m)m.delete(args&&args.eventId);return Promise.resolve(null);}"
                + "if(cmd==='plugin:event|emit'||cmd==='plugin:event|emit_to'){"
                + "window.__glyphEmit(args&&args.event,args&&args.payload);return Promise.resolve(null);}"
                + "if(cmd&&cmd.indexOf('plugin:')===0){return Promise.resolve(winNoop(cmd));}"
                + "return new Promise(function(resolve,reject){"
                + "var id=nextReq++;pending.set(id,{resolve:resolve,reject:reject});"
                + "try{window.__GLYPH_ANDROID__.invoke(id,cmd,JSON.stringify(args===undefined?{}:args));}"
                + "catch(e){pending.delete(id);reject(e);}"
                + "});}"
                + "};"
                + (pageToken > 0 ? "try{window.__GLYPH_ANDROID__.ready(" + pageToken + ");}catch(_e){}" : "")
                + "})();";
    }

    private static WebResourceResponse textResponse(int code, String msg) {
        return new WebResourceResponse("text/plain", "utf-8", code, msg, null,
                new ByteArrayInputStream(msg.getBytes(StandardCharsets.UTF_8)));
    }

    private static String mimeTypeFor(String path) {
        String lower = path.toLowerCase(Locale.US);
        if (lower.endsWith(".html")) return "text/html";
        if (lower.endsWith(".js") || lower.endsWith(".mjs")) return "application/javascript";
        if (lower.endsWith(".css")) return "text/css";
        if (lower.endsWith(".json")) return "application/json";
        if (lower.endsWith(".svg")) return "image/svg+xml";
        if (lower.endsWith(".png")) return "image/png";
        if (lower.endsWith(".jpg") || lower.endsWith(".jpeg")) return "image/jpeg";
        if (lower.endsWith(".webp")) return "image/webp";
        if (lower.endsWith(".gif")) return "image/gif";
        if (lower.endsWith(".mp4") || lower.endsWith(".m4v")) return "video/mp4";
        if (lower.endsWith(".webm")) return "video/webm";
        if (lower.endsWith(".woff2")) return "font/woff2";
        if (lower.endsWith(".woff")) return "font/woff";
        if (lower.endsWith(".ttf")) return "font/ttf";
        if (lower.endsWith(".otf")) return "font/otf";
        if (lower.endsWith(".wasm")) return "application/wasm";
        if (lower.endsWith(".mp3")) return "audio/mpeg";
        if (lower.endsWith(".flac")) return "audio/flac";
        if (lower.endsWith(".ogg") || lower.endsWith(".opus")) return "audio/ogg";
        if (lower.endsWith(".m4a")) return "audio/mp4";
        return "application/octet-stream";
    }

    /** singleTask: a link opened while the app runs arrives here. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (ACTION_INSTALL_STATUS.equals(intent.getAction())) {
            installStatus(intent);
            return;
        }
        setIntent(intent);
        if (isSheet()) {
            takeShare(intent);
            return;
        }
        takeLink(intent);
    }

    // ------------------------------------------------------------ share sheet

    /** What was shared to the sheet: {"text":..}, {"files":[..]} or {"loading":"files"}. */
    private volatile String sharePayload;
    private Intent shareIntent;
    private volatile boolean sheetClosing;

    /** Share sheet: reads the intent and hands it to the page. */
    private void takeShare(Intent intent) {
        if (intent == null) {
            closeSheetNow("");
            return;
        }
        cancelAudio();
        shareIntent = intent;
        List<Uri> audio = audioUris(intent);
        try {
            if (!audio.isEmpty()) {
                AudioJob job = new AudioJob(getCacheDir());
                audioJob = job;
                sharePayload = new JSONObject().put("loading", "files").toString();
                pushShare();
                new Thread(() -> {
                    org.json.JSONArray paths = new org.json.JSONArray();
                    for (String path : copyAudioFiles(audio, job)) {
                        paths.put(path);
                    }
                    String json;
                    try {
                        // None could be read: the sheet says so instead of waiting.
                        json = paths.length() == 0
                                ? new JSONObject().put("error", "files").toString()
                                : new JSONObject().put("files", paths).toString();
                    } catch (org.json.JSONException e) {
                        return;
                    }
                    runOnUiThread(() -> {
                        if (audioJob != job || job.cancelled || sheetClosing) {
                            job.discard();
                            return;
                        }
                        sharePayload = json;
                        pushShare();
                    });
                }, "glyph-share-files").start();
                return;
            }
            CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
            if (text == null || text.length() == 0) {
                closeSheetNow("");
                return;
            }
            sharePayload = new JSONObject().put("text", text.toString()).toString();
        } catch (org.json.JSONException e) {
            closeSheetNow("");
            return;
        }
        pushShare();
    }

    /** A page that already runs gets a new share right away. */
    private void pushShare() {
        if (webView != null && pageReady && sharePayload != null) {
            webView.evaluateJavascript("window.__glyphShare&&window.__glyphShare("
                    + toSafeJsLiteral(sharePayload) + ");", null);
        }
    }

    private static final String INTERNAL_SHARE = java.util.UUID.randomUUID().toString();
    private static final long SHARE_LIMIT = 128L << 20;
    private static final long KEEP_FREE = 256L << 20;
    private volatile AudioJob audioJob;

    private static final class AudioJob {
        final File dir;
        volatile boolean cancelled;
        volatile InputStream input;
        long remaining = SHARE_LIMIT;

        AudioJob(File root) {
            dir = new File(root, "share-" + java.util.UUID.randomUUID());
        }

        void discard() {
            cancelled = true;
            InputStream active = input;
            if (active != null) {
                new Thread(() -> {
                    try { active.close(); } catch (IOException ignored) {}
                }, "glyph-cancel-copy").start();
            }
            File[] files = dir.listFiles();
            if (files != null) for (File f : files) f.delete();
            dir.delete();
        }
    }

    private synchronized void cancelAudio() {
        AudioJob job = audioJob;
        audioJob = null;
        if (job != null) job.discard();
    }

    // The bridge may only commit readable files in this sheet's own staging directory.
    private synchronized String commitSharedAudio(String paths) {
        AudioJob job = audioJob;
        if (!isSheet() || job == null || job.cancelled || sheetClosing) return null;
        try {
            org.json.JSONArray selected = new org.json.JSONArray(paths);
            if (selected.length() == 0 || selected.length() > MAX_OPENED_FILES) return null;
            Set<File> keep = new HashSet<>();
            File dest = new File(new File(getFilesDir(), "opened"), job.dir.getName());
            org.json.JSONArray result = new org.json.JSONArray();
            for (int i = 0; i < selected.length(); i++) {
                File f = new File(selected.getString(i));
                if (!job.dir.equals(f.getParentFile()) || !f.isFile() || !keep.add(f)) return null;
                result.put(new File(dest, f.getName()).getAbsolutePath());
            }
            File[] staged = job.dir.listFiles();
            if (staged == null) return null;
            for (File f : staged) if (!keep.contains(f) && !f.delete()) return null;
            File parent = dest.getParentFile();
            if (parent == null || (!parent.isDirectory() && !parent.mkdirs())) return null;
            if (!job.dir.renameTo(dest)) return null;
            audioJob = null;
            return result.toString();
        } catch (Exception e) {
            return null;
        }
    }

    private void closeSheetNow(String message) {
        if (sheetClosing || isFinishing()) {
            return;
        }
        sheetClosing = true;
        cancelAudio();
        if (message != null && !message.isEmpty()) {
            android.widget.Toast.makeText(getApplicationContext(), message, android.widget.Toast.LENGTH_SHORT).show();
        }
        finish();
        applyTransition(false, 0, android.R.anim.fade_out);
    }

    @SuppressWarnings("deprecation")
    private void applyTransition(boolean open, int enterAnim, int exitAnim) {
        if (Build.VERSION.SDK_INT >= 34) {
            overrideActivityTransition(open ? OVERRIDE_TRANSITION_OPEN : OVERRIDE_TRANSITION_CLOSE, enterAnim, exitAnim);
        } else {
            overridePendingTransition(enterAnim, exitAnim);
        }
    }

    /** Hands what was shared to the app itself and ends the sheet. */
    private void openShareInApp() {
        if (shareIntent != null) openTextInApp(shareIntent.getCharSequenceExtra(Intent.EXTRA_TEXT));
    }

    private void openTextInApp(CharSequence text) {
        if (!isSheet() || text == null || text.length() == 0) return;
        Intent i = new Intent(this, MainActivity.class);
        i.setAction(INTERNAL_SHARE);
        i.putExtra(Intent.EXTRA_TEXT, text.toString());
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            startActivity(i);
        } catch (Exception e) {
            Log.w("glyph", "opening the app failed", e);
        }
        closeSheetNow("");
    }

    // The listener reports the current status on registration. Keep the
    // latest value for a page that is still starting or has been recreated.
    private void watchThermalStatus() {
        if (Build.VERSION.SDK_INT < 29 || isSheet() || stopThermalWatch != null) return;
        PowerManager power = getSystemService(PowerManager.class);
        if (power == null) return;
        thermalLimited = power.getCurrentThermalStatus() >= PowerManager.THERMAL_STATUS_MODERATE;
        PowerManager.OnThermalStatusChangedListener listener = status -> {
            boolean limited = status >= PowerManager.THERMAL_STATUS_MODERATE;
            if (thermalLimited == limited) return;
            thermalLimited = limited;
            if (limited) setPlayerFrameRate(false, false);
            applyThermalLimit();
        };
        try {
            power.addThermalStatusListener(listener);
            stopThermalWatch = () -> power.removeThermalStatusListener(listener);
        } catch (RuntimeException e) {
            Log.w("glyph", "Thermal status unavailable", e);
        }
    }

    private void applyThermalLimit() {
        if (!pageReady || activityPaused || webView == null || isSheet()) return;
        webView.evaluateJavascript("window.__glyphThermalLimited=" + thermalLimited
                + ";window.dispatchEvent(new Event('glyph-thermal'));", null);
    }

    @Override
    protected void onStart() {
        super.onStart();
        watchThermalStatus();
        if (!countedVisible) {
            countedVisible = true;
            visibleActivities++;
        }
        if (webTimersPaused && webView != null) {
            webView.resumeTimers();
            webTimersPaused = false;
        }
    }

    /** Back from the permission screen: go on with the update once allowed. */
    @Override
    protected void onResume() {
        activityPaused = false;
        super.onResume();
        if (webView != null) {
            if (webTimersPaused) {
                webView.resumeTimers();
                webTimersPaused = false;
            }
            webView.onResume();
            // Hand over what waited while the app was in the background.
            if (pageReady) {
                flushPending();
            }
        }
        nativeResumed();
        if (libraryResendNeeded) {
            libraryResendNeeded = false;
            nativeLibraryResend();
        }
        if (checkOnResume) {
            checkOnResume = false;
            // Give the WebView a moment to wake its renderer before asking.
            themeHandler.postDelayed(this::checkPageAlive, 600L);
        }
        if (connectivity != null) {
            reportConnectivity();
        }
        if (sensorManager != null && accelerometer != null) {
            sensorManager.registerListener(shakeListener, accelerometer, SensorManager.SENSOR_DELAY_UI);
        }
        if (pendingApk != null && getPackageManager().canRequestPackageInstalls()) {
            String path = pendingApk;
            pendingApk = null;
            installApk(path);
        }
    }

    @Override
    protected void onPause() {
        if (sensorManager != null) {
            sensorManager.unregisterListener(shakeListener);
        }
        shakePeakCount = 0;
        super.onPause();
    }

    @Override
    protected void onStop() {
        activityPaused = true;
        if (stopThermalWatch != null) {
            try {
                stopThermalWatch.run();
            } catch (RuntimeException e) {
                Log.w("glyph", "Could not remove thermal listener", e);
            }
            stopThermalWatch = null;
        }
        setPlayerFrameRate(false, false);
        if (countedVisible) {
            countedVisible = false;
            visibleActivities = Math.max(0, visibleActivities - 1);
        }
        if (visibleActivities == 0) {
            nativePaused();
        }
        if (isSheet() && !isChangingConfigurations()) {
            // The sheet belongs to the moment of sharing: once it is out of
            // sight it is done.
            closeSheetNow("");
        }
        checkOnResume = true;
        if (webView != null) {
            webView.onPause();
            if (visibleActivities == 0 && !webTimersPaused) {
                // onPause alone does not suspend JS setTimeout/setInterval loops
                // (Glow canvas, clock, ink polling) in Android WebView.
                webView.pauseTimers();
                webTimersPaused = true;
            }
        }
        super.onStop();
        if (pendingAlias != null) {
            themeHandler.removeCallbacks(applyAliasRunnable);
            applyLauncherAliasNow(pendingAlias);
        }
    }

    @Override
    protected void onDestroy() {
        if (embedView != null) {
            if (embedView.getParent() instanceof ViewGroup) ((ViewGroup) embedView.getParent()).removeView(embedView);
            embedView.destroy();
            embedView = null;
        }
        cancelAudio();
        if (countedVisible) {
            countedVisible = false;
            visibleActivities = Math.max(0, visibleActivities - 1);
            if (visibleActivities == 0) {
                nativePaused();
            }
        }
        themeHandler.removeCallbacksAndMessages(null);
        if (connectivity != null && networkCallback != null) {
            try {
                connectivity.unregisterNetworkCallback(networkCallback);
            } catch (Exception ignored) {
            }
            networkCallback = null;
        }
        if (webView != null) {
            try {
                ViewParent parent = webView.getParent();
                if (parent instanceof ViewGroup) {
                    ((ViewGroup) parent).removeView(webView);
                }
                webView.destroy();
            } catch (Throwable ignored) {
            }
            webView = null;
        }
        nativeDetach(this);
        super.onDestroy();
    }

    /** Writes the APK into an installer session; the system then asks the user. */
    private void installApk(String path) {
        new Thread(() -> {
            File apk = new File(path);
            try {
                PackageInstaller installer = getPackageManager().getPackageInstaller();
                PackageInstaller.SessionParams params =
                        new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
                params.setAppPackageName(getPackageName());
                int id = installer.createSession(params);
                try (PackageInstaller.Session session = installer.openSession(id)) {
                    try (InputStream in = new FileInputStream(apk);
                         OutputStream out = session.openWrite("glyph.apk", 0, apk.length())) {
                        byte[] buf = new byte[1 << 16];
                        int n;
                        while ((n = in.read(buf)) > 0) {
                            out.write(buf, 0, n);
                        }
                        session.fsync(out);
                    }
                    // Mutable: the installer adds the status extras.
                    int flags = PendingIntent.FLAG_UPDATE_CURRENT
                            | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
                    Intent status = new Intent(this, MainActivity.class).setAction(ACTION_INSTALL_STATUS);
                    session.commit(PendingIntent.getActivity(this, 0, status, flags).getIntentSender());
                }
            } catch (Exception e) {
                Log.w("glyph", "installing the update failed", e);
            } finally {
                apk.delete();
            }
        }).start();
    }

    @SuppressWarnings("deprecation")
    private void installStatus(Intent intent) {
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirm = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm != null) {
                startActivity(confirm);
            }
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            Log.w("glyph", "update not installed: " + intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE));
        }
    }

    private void takeLink(Intent intent) {
        if (intent == null) {
            return;
        }
        if (Intent.ACTION_SEND.equals(intent.getAction()) || Intent.ACTION_SEND_MULTIPLE.equals(intent.getAction())
                || !audioUris(intent).isEmpty()) {
            // Exported share actions are handled exclusively by ShareActivity.
            return;
        }
        String url;
        if (Voice.isVoice(intent)) {
            // A voice assistant: "play ... on Glyph", "search for ... on Glyph".
            // Reopened from Recents, the old request is not run again.
            if ((intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
                return;
            }
            url = Voice.fromIntent(intent);
            if (url == null) {
                return;
            }
        } else if (INTERNAL_SHARE.equals(intent.getAction())) {
            // Shared from another app (a Spotify / YouTube link, a song name):
            // Rust treats it like text pasted into the search bar.
            CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
            if (text == null || text.length() == 0) {
                return;
            }
            url = "glyph-shared:" + text;
        } else if (Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getData() != null) {
            if (!"glyph".equalsIgnoreCase(intent.getScheme()) && !"https".equalsIgnoreCase(intent.getScheme())) return;
            url = intent.getData().toString();
        } else {
            return;
        }
        synchronized (this) {
            openUrl = url;
        }
        nativeUrlWaiting();
    }

    /** At most this many files from one "Open with" / share. */
    private static final int MAX_OPENED_FILES = 200;

    /**
     * Music files this intent hands over: "Open with" (VIEW of an audio
     * file) or "Share" of one or more audio files (SEND / SEND_MULTIPLE).
     */
    @SuppressWarnings("deprecation")
    private List<Uri> audioUris(Intent intent) {
        List<Uri> out = new ArrayList<>();
        String action = intent.getAction();
        String type = intent.getType();
        boolean audioType = type != null && type.startsWith("audio/");
        if (Intent.ACTION_VIEW.equals(action)) {
            Uri data = intent.getData();
            if (data != null && audioType && ("content".equals(data.getScheme()) || "file".equals(data.getScheme()))) {
                out.add(data);
            }
        } else if (Intent.ACTION_SEND.equals(action) && audioType) {
            Uri u = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (u != null) {
                out.add(u);
            }
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action) && audioType) {
            ArrayList<Uri> list = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (list != null) {
                for (Uri u : list) {
                    if (u != null && out.size() < MAX_OPENED_FILES) {
                        out.add(u);
                    }
                }
            }
        }
        return out;
    }

    private List<String> copyAudioFiles(List<Uri> uris, AudioJob job) {
        List<String> out = new ArrayList<>();
        if (job.cancelled || !job.dir.mkdirs()) return out;
        try {
            for (Uri uri : uris) {
                if (job.cancelled || job.remaining <= 0 || job.dir.getUsableSpace() <= KEEP_FREE) break;
                if (!"content".equals(uri.getScheme())) continue;
                try {
                    File f = copyOpened(uri, job);
                    if (f != null) out.add(f.getAbsolutePath());
                } catch (RuntimeException e) {
                    Log.w("glyph", "cannot read shared audio", e);
                }
            }
            return out;
        } finally {
            if (job.cancelled) job.discard();
        }
    }

    private File copyOpened(Uri uri, AudioJob job) {
        File dir = job.dir;
        String name = null;
        long size = -1;
        try (android.database.Cursor c = getContentResolver().query(uri,
                new String[] {android.provider.OpenableColumns.DISPLAY_NAME, android.provider.OpenableColumns.SIZE},
                null, null, null)) {
            if (c != null && c.moveToFirst()) {
                if (!c.isNull(0)) {
                    name = c.getString(0);
                }
                if (!c.isNull(1)) {
                    size = c.getLong(1);
                }
            }
        } catch (Exception e) {
            Log.i("glyph", "opened file: no name", e);
        }
        if (name == null) {
            name = uri.getLastPathSegment();
        }
        name = openedName(name, getContentResolver().getType(uri));
        if (name == null || size > job.remaining || job.cancelled) {
            return null;
        }
        File dest = new File(dir, name);
        if (dest.exists()) dest = new File(dir, java.util.UUID.randomUUID() + "-" + name);
        File tmp = new File(dir, name + ".part");
        try (InputStream in = getContentResolver().openInputStream(uri);
             OutputStream out = new java.io.FileOutputStream(tmp)) {
            job.input = in;
            if (in == null || job.cancelled) throw new IOException("share cancelled");
            byte[] buf = new byte[1 << 16];
            int n;
            while ((n = in.read(buf)) > 0) {
                if (job.cancelled || n > job.remaining || dir.getUsableSpace() < KEEP_FREE + n) {
                    job.remaining = 0;
                    throw new IOException("share cancelled or storage limit reached");
                }
                job.remaining -= n;
                out.write(buf, 0, n);
            }
        } catch (Exception e) {
            Log.w("glyph", "opened file not copied", e);
            //noinspection ResultOfMethodCallIgnored
            tmp.delete();
            return null;
        }
        job.input = null;
        if (!job.cancelled && tmp.renameTo(dest)) return dest;
        tmp.delete();
        return null;
    }

    /** Audio file endings Glyph plays (glyph_core::import::local::AUDIO_EXTS). */
    private static final Set<String> AUDIO_EXTS = new HashSet<>(Arrays.asList(
            "mp3", "flac", "ogg", "oga", "m4a", "mp4", "aac", "wav", "mka"));

    /**
     * A safe file name for an opened file: no folders, and an ending Glyph
     * plays (taken from the type when the name has none). Null: not audio.
     */
    private static String openedName(String raw, String mime) {
        String name = raw == null ? "" : raw;
        int slash = Math.max(name.lastIndexOf('/'), name.lastIndexOf('\\'));
        name = name.substring(slash + 1).replaceAll("[^\\p{L}\\p{N} ._()\\-]", "_").trim();
        if (name.startsWith(".")) {
            name = "_" + name;
        }
        if (name.length() > 120) {
            name = name.substring(name.length() - 120);
        }
        int dot = name.lastIndexOf('.');
        String ext = dot >= 0 ? name.substring(dot + 1).toLowerCase(java.util.Locale.ROOT) : "";
        if (AUDIO_EXTS.contains(ext)) {
            return name;
        }
        String byType = extForType(mime);
        if (byType == null) {
            return null;
        }
        return (name.isEmpty() ? "song" : name) + "." + byType;
    }

    private static String extForType(String mime) {
        if (mime == null) {
            return null;
        }
        switch (mime.toLowerCase(java.util.Locale.ROOT)) {
            case "audio/mpeg":
            case "audio/mp3":
                return "mp3";
            case "audio/flac":
            case "audio/x-flac":
                return "flac";
            case "audio/ogg":
            case "audio/vorbis":
            case "application/ogg":
                return "ogg";
            case "audio/mp4":
            case "audio/x-m4a":
            case "audio/m4a":
                return "m4a";
            case "audio/aac":
            case "audio/aacp":
                return "aac";
            case "audio/wav":
            case "audio/x-wav":
            case "audio/wave":
                return "wav";
            case "audio/x-matroska":
                return "mka";
            default:
                return null;
        }
    }

    /**
     * While a network device plays, the volume keys set its volume instead
     * of the phone's (in the background the remote media session does it).
     */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        if ((code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN)
                && PlaybackService.remoteVolumeActive()) {
            if (event.getAction() == KeyEvent.ACTION_DOWN) {
                PlaybackService.volumeKey(code == KeyEvent.KEYCODE_VOLUME_UP ? 1 : -1);
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    // ------------------------------------------------------------ called from Rust

    public void gpuiCompleteInvoke(long id, boolean ok, String payloadJson) {
        evalInvokeJs("window.__glyphResolve(" + id + "," + ok + "," + toJsValue(payloadJson) + ");");
    }

    // Only heard, never seen: the player keeps its size but sits left of the
    // screen (GONE or 1 px would make it stop). Also called after the page got a
    // new WebView: setContentView throws every other view out of the window.
    private void attachEmbed() {
        if (embedView == null || embedView.getParent() != null) return;
        float dp = getResources().getDisplayMetrics().density;
        int width = (int) (356 * dp);
        android.widget.FrameLayout.LayoutParams lp = new android.widget.FrameLayout.LayoutParams(width, (int) (200 * dp));
        lp.gravity = android.view.Gravity.TOP | android.view.Gravity.LEFT;
        embedView.setTranslationX(-2f * width);
        addContentView(embedView, lp);
    }

    // Keep third-party frames out of the WebView that owns the native bridge.
    @android.annotation.SuppressLint("SetJavaScriptEnabled")
    private void updateEmbed(String payload) {
        if (isSheet() || isFinishing() || isDestroyed()) return;
        try {
            JSONObject event = new JSONObject(payload);
            String url = event.optString("url");
            if (url.matches("http://127\\.0\\.0\\.1:[0-9]+/[a-f0-9]{32}/player\\.html\\?host=1")) {
                if (embedView == null) {
                    embedView = new WebView(this);
                    embedView.getSettings().setJavaScriptEnabled(true);
                    embedView.getSettings().setDomStorageEnabled(true);
                    embedView.getSettings().setMediaPlaybackRequiresUserGesture(false);
                    embedView.getSettings().setAllowFileAccess(false);
                    embedView.setWebViewClient(new WebViewClient() {
                        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                            return request.isForMainFrame();
                        }
                        // Both pages share one renderer. Unhandled here, Android
                        // would close the app; the next song opens a new player.
                        @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                            if (view.getParent() instanceof ViewGroup) ((ViewGroup) view.getParent()).removeView(view);
                            if (view == embedView) embedView = null;
                            view.destroy();
                            return true;
                        }
                    });
                    embedView.setFocusable(false);
                    embedView.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
                    attachEmbed();
                }
                embedView.loadUrl(url);
            }
            if (embedView != null) embedView.setVisibility(event.optBoolean("visible") ? View.VISIBLE : View.GONE);
        } catch (org.json.JSONException e) {
            Log.w("glyph-web", "Invalid player event", e);
        }
    }

    public void gpuiEmitEvent(String name, String payloadJson) {
        if ("glyph://embed".equals(name)) {
            runOnUiThread(() -> updateEmbed(payloadJson));
            return;
        }
        String ev = name == null ? "" : name;
        if (activityPaused && "glyph://spectrum".equals(ev)) {
            return;
        }
        if ("glyph://library".equals(ev)) {
            GlyphWidgets.onLibrary(this, payloadJson);
        }
        evalEventJs(ev, "window.__glyphEmit(" + JSONObject.quote(ev)
                + "," + toJsValue(payloadJson) + ");", isLibraryPatch(payloadJson));
    }

    public boolean gpuiClearAppData() {
        android.app.ActivityManager manager = (android.app.ActivityManager) getSystemService(ACTIVITY_SERVICE);
        return manager != null && manager.clearApplicationUserData();
    }

    public void gpuiOpenUrl(String url) {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (Exception ignored) {
            }
        });
    }

    /** True when Xiaomi's HyperOS rear-display service is installed on this phone. */
    public boolean gpuiHasHyperosRearScreen() {
        try {
            getPackageManager().getPackageInfo("com.xiaomi.subscreencenter", 0);
            return true;
        } catch (Exception ignored) {
            return false;
        }
    }

    /** True when running on a Vivo/iQOO phone with OriginOS (for Origin Island). */
    public boolean gpuiHasOriginOs() {
        try {
            Class<?> sp = Class.forName("android.os.SystemProperties");
            java.lang.reflect.Method get = sp.getMethod("get", String.class, String.class);
            String osName = (String) get.invoke(null, "ro.vivo.os.name", "");
            if (osName != null && osName.toLowerCase(java.util.Locale.ROOT).contains("origin")) {
                return true;
            }
            String displayId = (String) get.invoke(null, "ro.vivo.os.build.display.id", "");
            if (displayId != null && displayId.toLowerCase(java.util.Locale.ROOT).contains("originos")) {
                return true;
            }
        } catch (Exception ignored) {
        }
        return false;
    }

    /**
     * Installs a downloaded, verified update. Without the "install unknown
     * apps" permission it opens that setting first and goes on in onResume.
     */
    public void gpuiInstallApk(String path) {
        runOnUiThread(() -> {
            if (!getPackageManager().canRequestPackageInstalls()) {
                pendingApk = path;
                try {
                    startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                            Uri.parse("package:" + getPackageName())));
                } catch (Exception ignored) {
                }
                return;
            }
            installApk(path);
        });
    }

    /**
     * Opens a temporary full-screen WebView dialog to discord.com/login so the
     * user can sign in and capture their Discord token locally without manual
     * copying. Cookies and storage are cleared once the token is captured.
     */
    public void gpuiDiscordLogin() {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) {
                return;
            }
            android.app.Dialog dialog = new android.app.Dialog(this, android.R.style.Theme_Black_NoTitleBar_Fullscreen);
            android.widget.LinearLayout root = new android.widget.LinearLayout(this);
            root.setOrientation(android.widget.LinearLayout.VERTICAL);
            root.setBackgroundColor(Color.parseColor("#111214"));

            // Compact top bar with title and close button.
            android.widget.LinearLayout bar = new android.widget.LinearLayout(this);
            bar.setOrientation(android.widget.LinearLayout.HORIZONTAL);
            bar.setGravity(android.view.Gravity.CENTER_VERTICAL);
            int pad = Math.round(12 * getResources().getDisplayMetrics().density);
            bar.setPadding(pad, pad, pad, pad);
            bar.setBackgroundColor(Color.parseColor("#18191c"));

            android.widget.TextView title = new android.widget.TextView(this);
            title.setText("Discord");
            title.setTextColor(Color.WHITE);
            title.setTextSize(16f);
            android.widget.LinearLayout.LayoutParams tp = new android.widget.LinearLayout.LayoutParams(
                    0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            bar.addView(title, tp);

            android.widget.Button closeBtn = new android.widget.Button(this);
            closeBtn.setText("Close");
            closeBtn.setTextColor(Color.WHITE);
            closeBtn.setBackgroundColor(Color.TRANSPARENT);
            bar.addView(closeBtn);
            root.addView(bar, new android.widget.LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

            WebView loginWv = new WebView(this);
            WebSettings ws = loginWv.getSettings();
            ws.setJavaScriptEnabled(true);
            ws.setDomStorageEnabled(true);
            ws.setDatabaseEnabled(true);
            ws.setUserAgentString(
                    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36");
            root.addView(loginWv, new android.widget.LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

            final java.util.concurrent.atomic.AtomicBoolean captured = new java.util.concurrent.atomic.AtomicBoolean(false);
            Runnable cleanupAndClose = () -> {
                try {
                    loginWv.stopLoading();
                    loginWv.loadUrl("about:blank");
                    loginWv.clearHistory();
                    loginWv.clearCache(true);
                    loginWv.destroy();
                } catch (Exception ignored) {
                }
                if (dialog.isShowing()) {
                    dialog.dismiss();
                }
            };

            closeBtn.setOnClickListener(v -> cleanupAndClose.run());
            dialog.setOnCancelListener(d -> cleanupAndClose.run());

            final String hookJs =
                    "(function(){"
                    + "if(window.__glyphHooked)return;window.__glyphHooked=true;"
                    + "function send(t){if(!t)return;t=String(t).trim().replace(/^\"|\"$/g,'');"
                    + "if(t.length>20&&!t.startsWith('Bot ')&&!t.startsWith('Bearer ')&&t!=='null'&&t!=='undefined'){"
                    + "try{GlyphDiscordLogin.onToken(t);}catch(e){}}}"
                    + "var origSet=XMLHttpRequest.prototype.setRequestHeader;"
                    + "XMLHttpRequest.prototype.setRequestHeader=function(k,v){"
                    + "if(String(k).toLowerCase()==='authorization')send(v);"
                    + "return origSet.apply(this,arguments);};"
                    + "var origFetch=window.fetch;"
                    + "if(origFetch){window.fetch=function(u,init){"
                    + "try{var h=init&&init.headers;if(h){"
                    + "if(typeof h.get==='function'){send(h.get('Authorization')||h.get('authorization'));}"
                    + "else{send(h.Authorization||h.authorization);}"
                    + "}}catch(e){}return origFetch.apply(this,arguments);};}"
                    + "function checkStorage(){try{"
                    + "var f=document.createElement('iframe');f.style.display='none';document.body.appendChild(f);"
                    + "var t=f.contentWindow&&f.contentWindow.localStorage&&f.contentWindow.localStorage.token;"
                    + "f.remove();if(t)send(t);"
                    + "}catch(e){}}"
                    + "if(location.pathname.indexOf('/channels')===0||location.pathname.indexOf('/app')===0){checkStorage();}"
                    + "})();";

            loginWv.addJavascriptInterface(new Object() {
                @JavascriptInterface
                public void onToken(String raw) {
                    if (raw == null || raw.trim().isEmpty()) {
                        return;
                    }
                    if (!captured.compareAndSet(false, true)) {
                        return;
                    }
                    final String tok = raw.trim();
                    runOnUiThread(() -> {
                        nativeDiscordToken(tok);
                        cleanupAndClose.run();
                    });
                }
            }, "GlyphDiscordLogin");

            loginWv.setWebViewClient(new WebViewClient() {
                @Override
                public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                    Uri u = request.getUrl();
                    if (u != null && u.getHost() != null && u.getHost().endsWith("discord.com")
                            && u.getPath() != null && u.getPath().startsWith("/api/")) {
                        Map<String, String> headers = request.getRequestHeaders();
                        if (headers != null) {
                            String auth = headers.get("Authorization");
                            if (auth == null) {
                                auth = headers.get("authorization");
                            }
                            if (auth != null && auth.length() > 20
                                    && !auth.startsWith("Bot ") && !auth.startsWith("Bearer ")) {
                                if (captured.compareAndSet(false, true)) {
                                    final String tok = auth.trim();
                                    runOnUiThread(() -> {
                                        nativeDiscordToken(tok);
                                        cleanupAndClose.run();
                                    });
                                }
                            }
                        }
                    }
                    return super.shouldInterceptRequest(view, request);
                }

                @Override
                public void onPageStarted(WebView view, String url, Bitmap favicon) {
                    super.onPageStarted(view, url, favicon);
                    view.evaluateJavascript(hookJs, null);
                }

                @Override
                public void onPageFinished(WebView view, String url) {
                    super.onPageFinished(view, url);
                    view.evaluateJavascript(hookJs, null);
                }
            });

            dialog.setContentView(root);
            dialog.show();
            loginWv.loadUrl("https://discord.com/login");
        });
    }

    /**
     * Opens the system picker for one file (playlist picture, profile
     * picture, playlist import). The chosen file is copied into the cache,
     * because Rust reads a path; the answer goes to nativeFilePicked (null
     * when cancelled).
     */
    public void gpuiPickFile(String mimeTypes) {
        runOnUiThread(() -> {
            String[] mimes = mimeTypes == null || mimeTypes.isEmpty() ? new String[] {"*/*"} : mimeTypes.split(",");
            Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
            pick.addCategory(Intent.CATEGORY_OPENABLE);
            pick.setType(mimes.length == 1 ? mimes[0] : "*/*");
            if (mimes.length > 1) {
                pick.putExtra(Intent.EXTRA_MIME_TYPES, mimes);
            }
            try {
                filePickLauncher.launch(Intent.createChooser(pick, null));
            } catch (Exception e) {
                Log.w("glyph", "file picker unavailable", e);
                nativeFilePicked(null);
            }
        });
    }

    private final ActivityResultLauncher<Intent> filePickLauncher =
            registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
                Uri uri = result.getResultCode() == RESULT_OK && result.getData() != null ? result.getData().getData() : null;
                if (uri == null) {
                    nativeFilePicked(null);
                    return;
                }
                new Thread(() -> nativeFilePicked(copyPicked(uri)), "glyph-pick").start();
            });

    /** Copies a picked document into the cache, keeping its name (its extension tells the type). */
    private String copyPicked(Uri uri) {
        String name = null;
        try (android.database.Cursor c = getContentResolver().query(uri,
                new String[] {android.provider.OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) {
                name = c.getString(0);
            }
        } catch (Exception ignored) {
        }
        if (name == null || name.isEmpty()) {
            String ext = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(getContentResolver().getType(uri));
            name = "picked" + (ext == null ? "" : "." + ext);
        }
        name = name.replaceAll("[\\\\/:*?\"<>|]", "_");
        File dir = new File(getCacheDir(), "picked");
        File[] old = dir.listFiles();
        if (old != null) {
            for (File f : old) {
                f.delete();
            }
        }
        dir.mkdirs();
        File out = new File(dir, name);
        try (InputStream in = getContentResolver().openInputStream(uri);
             OutputStream os = new java.io.FileOutputStream(out)) {
            if (in == null) {
                return null;
            }
            byte[] buf = new byte[64 * 1024];
            int n;
            while ((n = in.read(buf)) > 0) {
                os.write(buf, 0, n);
            }
            return out.getAbsolutePath();
        } catch (Exception e) {
            Log.w("glyph", "cannot read the picked file", e);
            return null;
        }
    }

    /** Permission that lets Rust read songs in shared folders by path. */
    private static String audioPermission() {
        return Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_AUDIO : Manifest.permission.READ_EXTERNAL_STORAGE;
    }

    /**
     * Picks a music folder for "Local files" (system folder picker). The
     * answer goes to nativeFilePicked: the folder's path, null when
     * cancelled, or "" when reading music was not allowed or the folder has
     * no path (for example a cloud folder).
     */
    public void gpuiPickFolder() {
        runOnUiThread(() -> {
            if (checkSelfPermission(audioPermission()) == PackageManager.PERMISSION_GRANTED) {
                launchFolderPicker();
            } else {
                try {
                    audioPermissionLauncher.launch(audioPermission());
                } catch (Exception e) {
                    nativeFilePicked("");
                }
            }
        });
    }

    private void launchFolderPicker() {
        try {
            folderPickLauncher.launch(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE));
        } catch (Exception e) {
            Log.w("glyph", "folder picker unavailable", e);
            nativeFilePicked(null);
        }
    }

    private final ActivityResultLauncher<String> audioPermissionLauncher =
            registerForActivityResult(new ActivityResultContracts.RequestPermission(), granted -> {
                if (granted) {
                    launchFolderPicker();
                } else {
                    nativeFilePicked("");
                }
            });

    private final ActivityResultLauncher<Intent> folderPickLauncher =
            registerForActivityResult(new ActivityResultContracts.StartActivityForResult(), result -> {
                Uri uri = result.getResultCode() == RESULT_OK && result.getData() != null ? result.getData().getData() : null;
                if (uri == null) {
                    nativeFilePicked(null);
                    return;
                }
                String path = treePath(uri);
                nativeFilePicked(path == null ? "" : path);
            });

    /**
     * File path of a folder from the system picker: "primary:Music" is
     * /storage/emulated/0/Music, "1234-ABCD:Music" an SD card. Null for
     * folders of other apps (cloud drives), which have no path.
     */
    private static String treePath(Uri uri) {
        if (!"com.android.externalstorage.documents".equals(uri.getAuthority())) {
            return null;
        }
        String id;
        try {
            id = android.provider.DocumentsContract.getTreeDocumentId(uri);
        } catch (Exception e) {
            return null;
        }
        int colon = id.indexOf(':');
        if (colon < 0) {
            return null;
        }
        String volume = id.substring(0, colon);
        String rest = id.substring(colon + 1);
        String base = "primary".equalsIgnoreCase(volume)
                ? android.os.Environment.getExternalStorageDirectory().getAbsolutePath()
                : "/storage/" + volume;
        return rest.isEmpty() ? base : base + "/" + rest;
    }

    /** Opens the Android share sheet with a link or text (phone share menu, "More"). */
    public void gpuiShareText(String text, String title) {
        runOnUiThread(() -> {
            try {
                Intent send = new Intent(Intent.ACTION_SEND);
                send.setType("text/plain");
                send.putExtra(Intent.EXTRA_TEXT, text);
                if (title != null && !title.isEmpty()) {
                    send.putExtra(Intent.EXTRA_SUBJECT, title);
                }
                startActivity(Intent.createChooser(send, title == null || title.isEmpty() ? null : title));
            } catch (Exception ignored) {
            }
        });
    }

    /** Glyph's own notifications from Rust (`notify.rs`): one notice as JSON. */
    public void gpuiNotify(String json) {
        Notifications.post(getApplicationContext(), json);
    }

    public void gpuiSetClipboard(String text) {
        runOnUiThread(() -> {
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null) {
                cm.setPrimaryClip(ClipData.newPlainText("Glyph", text));
            }
        });
    }

    public String gpuiGetClipboard() {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            return readClipboardNow();
        }
        AtomicReference<String> out = new AtomicReference<>();
        CountDownLatch latch = new CountDownLatch(1);
        runOnUiThread(() -> {
            try {
                out.set(readClipboardNow());
            } finally {
                latch.countDown();
            }
        });
        try {
            latch.await(2, TimeUnit.SECONDS);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
        return out.get();
    }

    private String readClipboardNow() {
        ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null || !cm.hasPrimaryClip() || cm.getPrimaryClip() == null || cm.getPrimaryClip().getItemCount() == 0) {
            return null;
        }
        CharSequence text = cm.getPrimaryClip().getItemAt(0).coerceToText(this);
        return text == null ? null : text.toString();
    }

    /** ANDROID_ID; Rust only sends a salted hash of it (glyph_core::hardware). */
    public String gpuiAndroidId() {
        return Settings.Secure.getString(getContentResolver(), Settings.Secure.ANDROID_ID);
    }

    /** The link the app was opened with, once (null when there is none). */
    public synchronized String gpuiTakeOpenUrl() {
        String url = openUrl;
        openUrl = null;
        return url;
    }

    @SuppressWarnings("deprecation")
    public float gpuiRefreshRate() {
        Display d = getWindowManager().getDefaultDisplay();
        return d == null ? 60f : d.getRefreshRate();
    }

    /**
     * Updates Android Recents icon immediately and schedules launcher alias switch.
     * {@code png} is a plugin look's app icon (checked by Rust) or null; it is
     * shown in Recents, the launcher keeps the theme's icon.
     */
    public void gpuiSetThemeIcon(String themeId, int accentRgb, byte[] png) {
        if (isSheet()) {
            return;
        }
        int rgb = accentRgb & 0x00ffffff;
        runOnUiThread(() -> {
            if (png == null || !updateCustomTaskDescription(png)) {
                updateTaskDescription(rgb);
            }
            scheduleLauncherAlias(aliasForTheme(themeId, rgb));
            // Waits a moment: at start the look's icon comes a bit later,
            // so the home screen icon doesn't jump to Glyph's and back.
            pendingPinnedPng = png;
            themeHandler.removeCallbacks(refreshPinnedRunnable);
            themeHandler.postDelayed(refreshPinnedRunnable, 3000L);
        });
    }

    /**
     * Gives Glyph shortcuts already on the home screen the look's icon now
     * in use (Glyph's own when none), so the icon follows the look after the
     * first "add to home screen" without asking again.
     */
    private byte[] pendingPinnedPng;
    private final Runnable refreshPinnedRunnable = () -> refreshPinnedIcons(pendingPinnedPng);

    private void refreshPinnedIcons(byte[] png) {
        ShortcutManager sm = getSystemService(ShortcutManager.class);
        if (sm == null) {
            return;
        }
        try {
            Bitmap bmp = png == null ? null : BitmapFactory.decodeByteArray(png, 0, png.length);
            Icon icon = bmp != null ? Icon.createWithBitmap(bmp) : Icon.createWithResource(this, R.mipmap.ic_launcher);
            Intent open = new Intent(this, MainActivity.class).setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
            List<ShortcutInfo> update = new ArrayList<>();
            for (ShortcutInfo s : sm.getPinnedShortcuts()) {
                if (s.getId().startsWith("icon-")) {
                    update.add(new ShortcutInfo.Builder(this, s.getId()).setShortLabel("Glyph").setIcon(icon).setIntent(open).build());
                }
            }
            if (!update.isEmpty()) {
                sm.updateShortcuts(update);
            }
        } catch (RuntimeException e) {
            Log.w("Glyph", "pinned icon update failed", e);
        }
    }

    /**
     * Asks the launcher to add a Glyph shortcut with a plugin's app icon
     * ({@code png}, checked by Rust) to the home screen. Android doesn't let
     * an app swap its own launcher icon for any picture, but a pinned
     * shortcut can carry one. False when the launcher can't pin shortcuts.
     */
    public boolean gpuiPinIcon(String key, byte[] png) {
        ShortcutManager sm = getSystemService(ShortcutManager.class);
        if (sm == null || !sm.isRequestPinShortcutSupported() || png == null) {
            return false;
        }
        Bitmap bmp = BitmapFactory.decodeByteArray(png, 0, png.length);
        if (bmp == null) {
            return false;
        }
        Intent open = new Intent(this, MainActivity.class).setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
        ShortcutInfo info = new ShortcutInfo.Builder(this, "icon-" + key)
                .setShortLabel("Glyph")
                .setIcon(Icon.createWithBitmap(bmp))
                .setIntent(open)
                .build();
        try {
            return sm.requestPinShortcut(info, null);
        } catch (IllegalStateException e) {
            return false;
        }
    }

    /** Shows a plugin's app icon in Recents; false when it does not decode. */
    @SuppressWarnings("deprecation")
    private boolean updateCustomTaskDescription(byte[] png) {
        Bitmap bmp = BitmapFactory.decodeByteArray(png, 0, png.length);
        if (bmp == null) {
            return false;
        }
        // The tinted icon is drawn again once the plugin's icon goes.
        lastAccentRgb = -1;
        setTaskDescription(new ActivityManager.TaskDescription("Glyph", bmp));
        return true;
    }

    @SuppressWarnings("deprecation")
    private void updateTaskDescription(int rgb) {
        if (lastAccentRgb == rgb) {
            return;
        }
        lastAccentRgb = rgb;
        Bitmap bmp = tintLauncherBitmap(rgb);
        if (bmp != null) {
            setTaskDescription(new ActivityManager.TaskDescription("Glyph", bmp));
        }
    }

    private Bitmap tintLauncherBitmap(int rgb) {
        Bitmap src = BitmapFactory.decodeResource(getResources(), R.mipmap.ic_launcher);
        if (src == null) {
            return null;
        }
        if (rgb == DEFAULT_ACCENT) {
            return src;
        }
        Bitmap out = src.copy(Bitmap.Config.ARGB_8888, true);
        if (out == null) {
            return src;
        }
        int w = out.getWidth();
        int h = out.getHeight();
        int[] px = new int[w * h];
        out.getPixels(px, 0, w, 0, 0, w, h);
        float tr = (rgb >> 16) & 0xff;
        float tg = (rgb >> 8) & 0xff;
        float tb = rgb & 0xff;
        final float mix = 0.72f;
        float sr = (mix * tr + (1.0f - mix) * 255.0f) / 255.0f;
        float sg = (mix * tg + (1.0f - mix) * 255.0f) / 255.0f;
        float sb = (mix * tb + (1.0f - mix) * 255.0f) / 255.0f;
        for (int i = 0; i < px.length; i++) {
            int p = px[i];
            int a = (p >>> 24) & 0xff;
            if (a == 0) {
                continue;
            }
            float r = (p >> 16) & 0xff;
            float g = (p >> 8) & 0xff;
            float b = p & 0xff;
            if (r <= g || b <= g) {
                continue;
            }
            float intensity = Math.min(r, Math.min((r - g) / 0.3125f, (b - g) / 0.256f));
            if (intensity <= 0.5f) {
                continue;
            }
            float white = Math.max(0.0f, r - intensity);
            int nr = Math.min(255, Math.max(0, Math.round(white + intensity * sr)));
            int ng = Math.min(255, Math.max(0, Math.round(white + intensity * sg)));
            int nb = Math.min(255, Math.max(0, Math.round(white + intensity * sb)));
            px[i] = (a << 24) | (nr << 16) | (ng << 8) | nb;
        }
        out.setPixels(px, 0, w, 0, 0, w, h);
        return out;
    }

    private static String aliasForTheme(String themeId, int rgb) {
        if (themeId != null) {
            for (int i = 0; i < LAUNCHER_THEMES.length; i++) {
                if (LAUNCHER_THEMES[i].equals(themeId)) {
                    return LAUNCHER_ALIASES[i];
                }
            }
        }
        int r = (rgb >> 16) & 0xff;
        int g = (rgb >> 8) & 0xff;
        int b = rgb & 0xff;
        int bestIdx = 0;
        int bestDist = Integer.MAX_VALUE;
        for (int i = 0; i < LAUNCHER_ACCENTS.length; i++) {
            int c = LAUNCHER_ACCENTS[i];
            int dr = r - ((c >> 16) & 0xff);
            int dg = g - ((c >> 8) & 0xff);
            int db = b - (c & 0xff);
            int d = dr * dr + dg * dg + db * db;
            if (d < bestDist) {
                bestDist = d;
                bestIdx = i;
            }
        }
        return LAUNCHER_ALIASES[bestIdx];
    }

    private void scheduleLauncherAlias(String alias) {
        pendingAlias = alias;
        themeHandler.removeCallbacks(applyAliasRunnable);
        themeHandler.postDelayed(applyAliasRunnable, 1000L);
    }

    private void applyLauncherAliasNow(String targetAlias) {
        pendingAlias = null;
        if (targetAlias == null) {
            return;
        }
        final Context appCtx = getApplicationContext();
        THEME_EXECUTOR.execute(() -> {
            try {
                PackageManager pm = appCtx.getPackageManager();
                String pkg = appCtx.getPackageName();
                if (!isAliasEnabled(pm, pkg, targetAlias, LAUNCHER_ALIASES[0].equals(targetAlias))) {
                    pm.setComponentEnabledSetting(
                            new ComponentName(pkg, targetAlias),
                            PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
                            PackageManager.DONT_KILL_APP
                    );
                }
                for (int i = 0; i < LAUNCHER_ALIASES.length; i++) {
                    String cls = LAUNCHER_ALIASES[i];
                    if (cls.equals(targetAlias)) {
                        continue;
                    }
                    if (isAliasEnabled(pm, pkg, cls, i == 0)) {
                        pm.setComponentEnabledSetting(
                                new ComponentName(pkg, cls),
                                PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                                PackageManager.DONT_KILL_APP
                        );
                    }
                }
            } catch (Throwable t) {
                Log.w("GlyphTheme", "launcher alias update failed", t);
            }
        });
    }

    private static boolean isAliasEnabled(PackageManager pm, String pkg, String cls, boolean defaultEnabled) {
        int st = pm.getComponentEnabledSetting(new ComponentName(pkg, cls));
        if (st == PackageManager.COMPONENT_ENABLED_STATE_DEFAULT) {
            return defaultEnabled;
        }
        return st == PackageManager.COMPONENT_ENABLED_STATE_ENABLED;
    }
}
