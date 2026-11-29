package app.glyph;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;
import android.util.Log;

/**
 * Keeps Glyph awake for a moment after the share sheet was closed while it
 * still read a link or files: without a window Android freezes the app a few
 * seconds later and the read stopped. Shows "Add to Glyph / Reading the
 * link…"; ends when Rust posts the result ({@link Notifications}, channel
 * `share`) or after Android's short-service time.
 */
public class ShareWorkService extends Service {
    private static final int ID = 4901;
    static final String CHANNEL = "share";

    /** Starts it while the sheet is still on screen (Android allows that then). */
    static void start(Context ctx, String title, String text, String channelName) {
        Intent i = new Intent(ctx, ShareWorkService.class)
                .putExtra("title", title)
                .putExtra("text", text)
                .putExtra("channel", channelName);
        try {
            ctx.startForegroundService(i);
        } catch (Exception e) {
            Log.w("glyph", "share work service: " + e);
        }
    }

    static void stop(Context ctx) {
        ctx.stopService(new Intent(ctx, ShareWorkService.class));
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String title = intent != null ? intent.getStringExtra("title") : null;
        String text = intent != null ? intent.getStringExtra("text") : null;
        String channelName = intent != null ? intent.getStringExtra("channel") : null;
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm != null && nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(new NotificationChannel(CHANNEL,
                    channelName != null ? channelName : "Glyph", NotificationManager.IMPORTANCE_DEFAULT));
        }
        Notification n = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_stat_glyph)
                .setContentTitle(title != null ? title : "Glyph")
                .setContentText(text != null ? text : "")
                .setProgress(0, 0, true)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setColor(0xFFF472B6)
                .build();
        try {
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE);
            } else {
                startForeground(ID, n);
            }
        } catch (Exception e) {
            Log.w("glyph", "share work service: " + e);
            stopSelf();
        }
        return START_NOT_STICKY;
    }

    /** Android's time for a short service is up. */
    @Override
    public void onTimeout(int startId) {
        stopSelf();
    }

    @Override
    public void onTimeout(int startId, int fgsType) {
        stopSelf();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
