package app.glyph;

import android.appwidget.AppWidgetManager;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.os.Build;

import java.util.ArrayList;
import java.util.List;

/**
 * Debug-only helper to preview home screen widgets with sample metadata/art
 * or request pinning a widget from adb.
 */
public final class WidgetPreview extends BroadcastReceiver {

    public static final String ACTION_PREVIEW = "app.glyph.debug.WIDGET_PREVIEW";
    public static final String ACTION_PIN = "app.glyph.debug.WIDGET_PIN";
    public static final String ACTION_LIBRARY = "app.glyph.debug.WIDGET_LIBRARY";

    @Override
    public void onReceive(Context ctx, Intent intent) {
        String action = intent.getAction();
        if (ACTION_PREVIEW.equals(action)) {
            if (intent.getBooleanExtra("clear", false)) {
                GlyphWidgets.preview(ctx, null);
                return;
            }
            String title = intent.getStringExtra("title");
            String artist = intent.getStringExtra("artist");
            String cover = intent.getStringExtra("cover");
            boolean playing = intent.getBooleanExtra("playing", true);
            boolean liked = intent.getBooleanExtra("liked", true);
            long pos = intent.getLongExtra("pos", 118_000L);
            long dur = intent.getLongExtra("dur", 214_000L);
            GlyphWidgets.preview(ctx, new GlyphWidgets.Snapshot(title, artist, cover, playing, liked, pos, dur, true));
        } else if (ACTION_LIBRARY.equals(action)) {
            if (intent.getBooleanExtra("clear", false)) {
                GlyphWidgets.previewLibrary(ctx, null);
                return;
            }
            int likedCount = intent.getIntExtra("liked", 142);
            List<GlyphWidgets.PlaylistEntry> list = new ArrayList<>();
            for (int i = 1; i <= 3; i++) {
                String n = intent.getStringExtra("p" + i + "_name");
                if (n != null && !n.isEmpty()) {
                    int c = intent.getIntExtra("p" + i + "_count", 0);
                    String a = intent.getStringExtra("p" + i + "_cover");
                    list.add(new GlyphWidgets.PlaylistEntry(n, c, a));
                }
            }
            GlyphWidgets.previewLibrary(ctx, new GlyphWidgets.LibrarySummary(likedCount, list));
        } else if (ACTION_PIN.equals(action) && Build.VERSION.SDK_INT >= 26) {
            String kind = intent.getStringExtra("kind");
            Class<?> cls = "mini".equals(kind) ? GlyphWidget.Mini.class
                    : "cover".equals(kind) ? GlyphWidget.Cover.class
                    : "playlists".equals(kind) ? GlyphWidget.Playlists.class
                    : "liked".equals(kind) ? GlyphWidget.Liked.class
                    : GlyphWidget.Player.class;
            AppWidgetManager mgr = AppWidgetManager.getInstance(ctx);
            if (mgr != null && mgr.isRequestPinAppWidgetSupported()) {
                mgr.requestPinAppWidget(new ComponentName(ctx, cls), null, null);
            }
        }
    }
}
