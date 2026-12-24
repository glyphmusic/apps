package app.glyph;

import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.os.SystemClock;
import android.support.v4.media.MediaBrowserCompat;
import android.support.v4.media.session.MediaControllerCompat;
import android.util.Log;

import java.io.InputStream;

/**
 * Debug builds only: asks for what a car shows and logs the answer and how
 * long it took, or says something to Glyph as a voice assistant does.
 *   am broadcast -n app.glyph/.CarProbe --es cmd browse --es arg '{"k":"home"}'
 *   am broadcast -n app.glyph/.CarProbe --es cmd cover --es arg '{"k":"liked"}'
 *   am broadcast -n app.glyph/.CarProbe --es cmd say --es arg 'play Boston'
 *   am broadcast -n app.glyph/.CarProbe --es cmd stress
 *   am broadcast -n app.glyph/.CarProbe --es cmd pages --es arg off   (or on)
 */
public final class CarProbe extends BroadcastReceiver {

    private static MediaBrowserCompat browser;

    @Override
    public void onReceive(Context context, Intent intent) {
        Context app = context.getApplicationContext();
        String cmd = intent.getStringExtra("cmd"), arg = intent.getStringExtra("arg");
        if ("say".equals(cmd)) {
            say(app, arg);
            return;
        }
        if ("pages".equals(cmd)) {
            // "off": the car shows the media browser, as it does for apps not from the Play Store.
            app.getPackageManager().setComponentEnabledSetting(new ComponentName(app, CarScreens.class),
                    "off".equals(arg) ? PackageManager.COMPONENT_ENABLED_STATE_DISABLED
                            : PackageManager.COMPONENT_ENABLED_STATE_DEFAULT, PackageManager.DONT_KILL_APP);
            return;
        }
        if ("stress".equals(cmd)) {
            stress(app);
            return;
        }
        new Thread(() -> {
            long t = SystemClock.elapsedRealtime();
            String out;
            if ("cover".equals(cmd)) {
                try (InputStream in = app.getContentResolver().openInputStream(CarArt.uri(app, arg, "probe"))) {
                    int n = 0;
                    byte[] buf = new byte[16384];
                    for (int r; (r = in.read(buf)) > 0; ) {
                        n += r;
                    }
                    out = n + " bytes";
                } catch (Exception e) {
                    out = "failed: " + e;
                }
            } else {
                out = CarLibrary.call(app, cmd, arg);
            }
            long ms = SystemClock.elapsedRealtime() - t;
            Log.i("CarProbe", cmd + " " + arg + " took " + ms + " ms, " + out.length() + " chars: "
                    + out.substring(0, Math.min(3000, out.length())));
        }).start();
    }

    /** 400 requests from 8 threads at once, as when somebody scrolls and taps wildly. */
    private static void stress(Context app) {
        String[][] asks = {{"browse", CarLibrary.HOME}, {"browse", CarLibrary.LIBRARY}, {"browse", "{\"k\":\"recent\"}"},
                {"queue", ""}, {"labels", ""}, {"art", "{\"k\":\"liked\"}"}, {"browse", "{\"k\":\"trending\"}"}, {"notice", ""}};
        java.util.concurrent.ConcurrentLinkedQueue<Long> times = new java.util.concurrent.ConcurrentLinkedQueue<>();
        java.util.concurrent.CountDownLatch done = new java.util.concurrent.CountDownLatch(asks.length);
        long start = SystemClock.elapsedRealtime();
        for (int i = 0; i < asks.length; i++) {
            int first = i;
            new Thread(() -> {
                for (int n = 0; n < 50; n++) {
                    String[] a = asks[(first + n) % asks.length];
                    long t = SystemClock.elapsedRealtimeNanos();
                    CarLibrary.call(app, a[0], a[1]);
                    times.add((SystemClock.elapsedRealtimeNanos() - t) / 1000);
                }
                done.countDown();
            }).start();
        }
        new Thread(() -> {
            try {
                boolean all = done.await(60, java.util.concurrent.TimeUnit.SECONDS);
                java.util.List<Long> sorted = new java.util.ArrayList<>(times);
                java.util.Collections.sort(sorted);
                int n = sorted.size();
                Log.i("CarProbe", "stress finished=" + all + " answers=" + n + " in " + (SystemClock.elapsedRealtime() - start)
                        + " ms, median " + sorted.get(n / 2) + " us, 95% " + sorted.get(n * 95 / 100) + " us, slowest " + sorted.get(n - 1) + " us");
            } catch (InterruptedException ignored) {
            }
        }).start();
    }

    private static void say(Context app, String words) {
        browser = new MediaBrowserCompat(app, new ComponentName(app, PlaybackService.class),
                new MediaBrowserCompat.ConnectionCallback() {
                    @Override
                    public void onConnected() {
                        new MediaControllerCompat(app, browser.getSessionToken()).getTransportControls()
                                .playFromSearch(words, new Bundle());
                        Log.i("CarProbe", "said " + words);
                    }
                }, null);
        browser.connect();
    }
}
