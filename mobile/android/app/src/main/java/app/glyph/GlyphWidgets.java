package app.glyph;

import android.app.PendingIntent;
import android.app.SearchManager;
import android.appwidget.AppWidgetManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Shader;
import android.os.PowerManager;
import android.net.Uri;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.view.View;
import android.widget.RemoteViews;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Draws the home screen widgets (GlyphWidget) from what plays now and from
 * the user's library (Liked Songs + playlists).
 *
 * PlaybackService hands every update from Rust to onState (main thread), and
 * MainActivity hands library updates to onLibrary. Widgets are only redrawn
 * when something they show changed; while a song plays and the screen is on,
 * only the progress bar moves, every few seconds.
 */
final class GlyphWidgets {

    private GlyphWidgets() {
    }

    private static final String PREFS = "widgets";
    /** Side of the cover bitmap: sharp on the widget, small enough for the binder. */
    private static final int ART_PX = 300;
    /** Side of the small playlist tile thumbnails. */
    private static final int TILE_ART_PX = 128;
    /** While a song plays (and the screen is on), the progress bar moves this often. */
    private static final long PROGRESS_MS = 10_000;

    private static final Class<?>[] PLAYER_KINDS = new Class<?>[]{
            GlyphWidget.Player.class, GlyphWidget.Mini.class, GlyphWidget.Cover.class
    };
    private static final Class<?>[] LIBRARY_KINDS = new Class<?>[]{
            GlyphWidget.Playlists.class, GlyphWidget.Liked.class
    };

    /** What the player widgets show. live: Glyph runs and plays (or paused) this song. */
    static final class Snapshot {
        final String title, artist, cover;
        final boolean playing, liked, live;
        final long positionMs, durationMs;

        Snapshot(String title, String artist, String cover, boolean playing, boolean liked, long positionMs,
                 long durationMs, boolean live) {
            this.title = title == null ? "" : title;
            this.artist = artist == null ? "" : artist;
            this.cover = cover == null ? "" : cover;
            this.playing = playing;
            this.liked = liked;
            this.positionMs = positionMs;
            this.durationMs = durationMs;
            this.live = live;
        }

        /** Everything but the position: a change redraws the widgets. */
        String key() {
            return title + '\u0000' + artist + '\u0000' + cover + '\u0000' + playing + '\u0000' + liked + '\u0000'
                    + durationMs + '\u0000' + live;
        }

        int permille() {
            return durationMs <= 0 ? 0 : (int) Math.max(0, Math.min(1000, positionMs * 1000 / durationMs));
        }
    }

    /** One playlist entry shown in the Playlists widget. */
    static final class PlaylistEntry {
        final String name, cover;
        final int count;

        PlaylistEntry(String name, int count, String cover) {
            this.name = name == null ? "" : name;
            this.count = Math.max(0, count);
            this.cover = cover == null ? "" : cover;
        }
    }

    /** What the Playlists and Liked Songs widgets show. */
    static final class LibrarySummary {
        final int likedCount;
        final List<PlaylistEntry> playlists;

        LibrarySummary(int likedCount, List<PlaylistEntry> playlists) {
            this.likedCount = Math.max(0, likedCount);
            this.playlists = playlists == null ? new ArrayList<>() : playlists;
        }

        String key() {
            StringBuilder sb = new StringBuilder().append(likedCount);
            for (PlaylistEntry p : playlists) {
                sb.append('\u0000').append(p.name).append('\u0001').append(p.count).append('\u0001').append(p.cover);
            }
            return sb.toString();
        }
    }

    /** The song Glyph plays now, null while it has none (or is not running). */
    private static Snapshot now;
    /** Debug builds only (WidgetPreview): shown instead, until Rust reports again. */
    private static Snapshot preview;
    private static LibrarySummary libraryNow, libraryPreview;
    private static String shownKey, savedSong, shownLibraryKey;
    private static long progressAt;

    /** The current cover, decoded once per song and corner radius. */
    private static String artPath;
    private static final Map<Float, Bitmap> ART = new HashMap<>();

    /** From PlaybackService.update (main thread): the player's state changed. */
    static void onState(Context ctx, String title, String artist, String cover, boolean playing, boolean liked,
                        long positionMs, long durationMs) {
        Context app = ctx.getApplicationContext();
        Snapshot s = title == null || title.isEmpty() ? null
                : new Snapshot(title, artist, cover, playing, liked, positionMs, durationMs, true);
        now = s;
        preview = null;
        if (s != null) {
            remember(app, s);
        }
        String key = s == null ? "" : s.key();
        long t = SystemClock.uptimeMillis();
        if (!key.equals(shownKey)) {
            shownKey = key;
            progressAt = t;
            refreshKinds(app, PLAYER_KINDS);
        } else if (s != null && s.playing && s.durationMs > 0 && t - progressAt >= PROGRESS_MS && interactive(app)) {
            progressAt = t;
            progress(app, s);
        }
    }

    /**
     * From MainActivity.gpuiEmitEvent("glyph://library", json) (off UI thread):
     * updates the cached Liked Songs count and top playlists for the library widgets.
     */
    static void onLibrary(Context ctx, String payloadJson) {
        if (payloadJson == null || payloadJson.isEmpty()) {
            return;
        }
        // Most events carry neither part (every song start is one): nothing to parse then.
        if (!payloadJson.contains("\"liked\"") && !payloadJson.contains("\"playlists\"")) {
            return;
        }
        try {
            JSONObject root = new JSONObject(payloadJson);
            JSONObject src = root.optJSONObject("__patch");
            boolean isPatch = src != null;
            if (!isPatch) {
                src = root;
            }
            boolean hasLiked = src.has("liked");
            boolean hasPlaylists = src.has("playlists");
            if (!hasLiked && !hasPlaylists) {
                return;
            }
            PlaybackService.libraryChanged();
            Context app = ctx.getApplicationContext();
            LibrarySummary prev = currentLibrary(app);
            int likedCount = hasLiked
                    ? (src.optJSONArray("liked") != null ? src.optJSONArray("liked").length() : prev.likedCount)
                    : prev.likedCount;
            List<PlaylistEntry> list = prev.playlists;
            if (hasPlaylists) {
                JSONArray arr = src.optJSONArray("playlists");
                list = new ArrayList<>();
                if (arr != null) {
                    for (int i = 0; i < arr.length() && list.size() < 3; i++) {
                        JSONObject p = arr.optJSONObject(i);
                        if (p == null) {
                            continue;
                        }
                        String name = p.optString("name", "").trim();
                        if (name.isEmpty()) {
                            continue;
                        }
                        JSONArray tracks = p.optJSONArray("tracks");
                        int count = tracks == null ? 0 : tracks.length();
                        String cover = localCover(p.optString("cover", ""));
                        list.add(new PlaylistEntry(name, count, cover));
                    }
                }
            }
            LibrarySummary next = new LibrarySummary(likedCount, list);
            String key = next.key();
            if (key.equals(shownLibraryKey)) {
                return;
            }
            shownLibraryKey = key;
            libraryNow = next;
            libraryPreview = null;
            rememberLibrary(app, next);
            refreshKinds(app, LIBRARY_KINDS);
        } catch (Exception ignored) {
            // Malformed or partial payload: keep the last known library summary.
        }
    }

    private static String localCover(String raw) {
        if (raw == null || raw.isEmpty()) {
            return "";
        }
        if (raw.startsWith("file://")) {
            return raw.substring(7);
        }
        if (raw.startsWith("https://glyph.localhost/__asset__?")) {
            // Host::asset_url in glyph-android: the page's address of a local file.
            String path = Uri.parse(raw).getQueryParameter("path");
            return path == null ? "" : path;
        }
        return raw.startsWith("/") ? raw : "";
    }

    /** Debug builds (WidgetPreview): show this instead of the real playback state. */
    static void preview(Context ctx, Snapshot s) {
        preview = s;
        shownKey = null;
        refreshKinds(ctx.getApplicationContext(), PLAYER_KINDS);
    }

    /** Debug builds (WidgetPreview): show these playlists instead of the real library. */
    static void previewLibrary(Context ctx, LibrarySummary lib) {
        libraryPreview = lib;
        shownLibraryKey = null;
        refreshKinds(ctx.getApplicationContext(), LIBRARY_KINDS);
    }

    /** Redraws every placed widget. */
    static void refresh(Context ctx) {
        Context app = ctx.getApplicationContext();
        refreshKinds(app, PLAYER_KINDS);
        refreshKinds(app, LIBRARY_KINDS);
    }

    private static void refreshKinds(Context app, Class<?>[] kinds) {
        AppWidgetManager manager = AppWidgetManager.getInstance(app);
        if (manager == null) {
            return;
        }
        for (Class<?> kind : kinds) {
            int[] ids;
            try {
                ids = manager.getAppWidgetIds(new ComponentName(app, kind));
            } catch (RuntimeException e) {
                continue;
            }
            if (ids != null && ids.length > 0) {
                render(app, manager, kind, ids);
            }
        }
    }

    /** Draws these widgets of one kind. */
    static void render(Context ctx, AppWidgetManager manager, Class<?> kind, int[] ids) {
        try {
            Context app = ctx.getApplicationContext();
            RemoteViews views = (kind == GlyphWidget.Playlists.class || kind == GlyphWidget.Liked.class)
                    ? buildLibrary(app, kind, currentLibrary(app))
                    : buildPlayer(app, kind, current(app));
            manager.updateAppWidget(ids, views);
        } catch (RuntimeException ignored) {
            // The launcher went away (or refused the update): the next one tries again.
        }
    }

    /** Opens Glyph (a widget tap while it does not run). May be refused from the background. */
    static void openApp(Context ctx) {
        try {
            ctx.startActivity(openIntent(ctx));
        } catch (RuntimeException ignored) {
            // The widget opens Glyph itself from now on (refresh).
        }
    }

    /** Moves only the progress bar of the player widgets. */
    private static void progress(Context ctx, Snapshot s) {
        AppWidgetManager manager = AppWidgetManager.getInstance(ctx);
        try {
            int[] ids = manager.getAppWidgetIds(new ComponentName(ctx, GlyphWidget.Player.class));
            if (ids == null || ids.length == 0) {
                return;
            }
            RemoteViews v = new RemoteViews(ctx.getPackageName(), R.layout.widget_player);
            v.setProgressBar(R.id.widget_progress, 1000, s.permille(), false);
            manager.partiallyUpdateAppWidget(ids, v);
        } catch (RuntimeException ignored) {
            // The next full update draws it.
        }
    }

    private static Snapshot current(Context ctx) {
        if (preview != null) {
            return preview;
        }
        if (now != null) {
            return now;
        }
        SharedPreferences p = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        return new Snapshot(p.getString("title", ""), p.getString("artist", ""), p.getString("cover", ""), false,
                false, 0, 0, false);
    }

    private static LibrarySummary currentLibrary(Context ctx) {
        if (libraryPreview != null) {
            return libraryPreview;
        }
        if (libraryNow != null) {
            return libraryNow;
        }
        SharedPreferences p = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        int liked = p.getInt("liked_count", 0);
        List<PlaylistEntry> list = new ArrayList<>();
        try {
            JSONArray arr = new JSONArray(p.getString("playlists_json", "[]"));
            for (int i = 0; i < arr.length() && list.size() < 3; i++) {
                JSONObject o = arr.optJSONObject(i);
                if (o != null) {
                    list.add(new PlaylistEntry(o.optString("n", ""), o.optInt("c", 0), o.optString("a", "")));
                }
            }
        } catch (Exception ignored) {
        }
        return new LibrarySummary(liked, list);
    }

    /** Keeps the song for when Glyph is closed. */
    private static void remember(Context ctx, Snapshot s) {
        String song = s.title + '\u0000' + s.artist + '\u0000' + s.cover;
        if (song.equals(savedSong)) {
            return;
        }
        savedSong = song;
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                .putString("title", s.title)
                .putString("artist", s.artist)
                .putString("cover", s.cover)
                .apply();
    }

    private static void rememberLibrary(Context ctx, LibrarySummary lib) {
        try {
            JSONArray arr = new JSONArray();
            for (PlaylistEntry e : lib.playlists) {
                JSONObject o = new JSONObject();
                o.put("n", e.name);
                o.put("c", e.count);
                o.put("a", e.cover);
                arr.put(o);
            }
            ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                    .putInt("liked_count", lib.likedCount)
                    .putString("playlists_json", arr.toString())
                    .apply();
        } catch (Exception ignored) {
        }
    }

    private static RemoteViews buildPlayer(Context ctx, Class<?> kind, Snapshot s) {
        boolean player = kind == GlyphWidget.Player.class, mini = kind == GlyphWidget.Mini.class;
        RemoteViews v = new RemoteViews(ctx.getPackageName(),
                player ? R.layout.widget_player : mini ? R.layout.widget_mini : R.layout.widget_cover);
        PendingIntent open = PendingIntent.getActivity(ctx, 0, openIntent(ctx),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        v.setOnClickPendingIntent(R.id.widget_root, open);

        boolean song = !s.title.isEmpty();
        if (player || mini) {
            v.setTextViewText(R.id.widget_title, song ? s.title : "Glyph");
            v.setTextViewText(R.id.widget_artist, song ? s.artist : ctx.getString(R.string.widget_idle));
        }
        // Corner radius relative to the cover's side; the Cover widget clips its
        // full-bleed art to the launcher's widget outline itself.
        Bitmap art = art(s.cover, player ? 0.1f : mini ? 0.16f : 0f);
        if (art != null) {
            v.setImageViewBitmap(R.id.widget_art, art);
        } else {
            v.setImageViewResource(R.id.widget_art, R.drawable.widget_art_placeholder);
        }

        v.setImageViewResource(R.id.widget_toggle, s.playing ? R.drawable.widget_pause : R.drawable.widget_play);
        v.setContentDescription(R.id.widget_toggle, ctx.getString(s.playing ? R.string.widget_pause : R.string.widget_play));
        v.setOnClickPendingIntent(R.id.widget_toggle, button(ctx, kind, GlyphWidget.ACTION_TOGGLE, s, open));
        v.setOnClickPendingIntent(R.id.widget_next, button(ctx, kind, GlyphWidget.ACTION_NEXT, s, open));
        if (player) {
            v.setOnClickPendingIntent(R.id.widget_previous, button(ctx, kind, GlyphWidget.ACTION_PREVIOUS, s, open));
            v.setImageViewResource(R.id.widget_like, s.liked ? R.drawable.widget_heart_fill : R.drawable.widget_heart);
            v.setContentDescription(R.id.widget_like, ctx.getString(s.liked ? R.string.widget_unlike : R.string.widget_like));
            v.setOnClickPendingIntent(R.id.widget_like, button(ctx, kind, GlyphWidget.ACTION_LIKE, s, open));
            boolean bar = song && s.durationMs > 0;
            v.setViewVisibility(R.id.widget_progress, bar ? View.VISIBLE : View.INVISIBLE);
            v.setProgressBar(R.id.widget_progress, 1000, bar ? s.permille() : 0, false);
        }
        return v;
    }

    private static RemoteViews buildLibrary(Context ctx, Class<?> kind, LibrarySummary lib) {
        PendingIntent playLiked = playLikedIntent(ctx, 10);
        if (kind == GlyphWidget.Liked.class) {
            RemoteViews v = new RemoteViews(ctx.getPackageName(), R.layout.widget_liked);
            v.setTextViewText(R.id.widget_liked_title, ctx.getString(R.string.widget_liked_label));
            v.setTextViewText(R.id.widget_liked_count,
                    lib.likedCount > 0 ? ctx.getString(R.string.widget_songs_count, lib.likedCount) : "Glyph");
            v.setOnClickPendingIntent(R.id.widget_root, playLiked);
            v.setOnClickPendingIntent(R.id.widget_liked_play, playLiked);
            return v;
        }

        // Playlists (4 x 2): Liked Songs in tile 0, top 3 playlists in tiles 1..3 (or Recently played fallback).
        RemoteViews v = new RemoteViews(ctx.getPackageName(), R.layout.widget_playlists);
        PendingIntent open = PendingIntent.getActivity(ctx, 0, openIntent(ctx),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        v.setOnClickPendingIntent(R.id.widget_root, open);
        v.setOnClickPendingIntent(R.id.widget_search, searchIntent(ctx, 11));

        v.setTextViewText(R.id.widget_tile_title_0, ctx.getString(R.string.widget_liked_label));
        v.setTextViewText(R.id.widget_tile_sub_0,
                lib.likedCount > 0 ? ctx.getString(R.string.widget_songs_count, lib.likedCount) : "Glyph");
        v.setOnClickPendingIntent(R.id.widget_tile_0, playLiked);

        int[] tiles = {R.id.widget_tile_1, R.id.widget_tile_2, R.id.widget_tile_3};
        int[] arts = {R.id.widget_tile_art_1, R.id.widget_tile_art_2, R.id.widget_tile_art_3};
        int[] titles = {R.id.widget_tile_title_1, R.id.widget_tile_title_2, R.id.widget_tile_title_3};
        int[] subs = {R.id.widget_tile_sub_1, R.id.widget_tile_sub_2, R.id.widget_tile_sub_3};

        for (int i = 0; i < 3; i++) {
            if (i < lib.playlists.size()) {
                PlaylistEntry entry = lib.playlists.get(i);
                v.setViewVisibility(tiles[i], View.VISIBLE);
                v.setTextViewText(titles[i], entry.name);
                v.setTextViewText(subs[i],
                        entry.count > 0 ? ctx.getString(R.string.widget_songs_count, entry.count) : "");
                Bitmap bmp = decode(entry.cover, TILE_ART_PX, 0.22f);
                if (bmp != null) {
                    v.setImageViewBitmap(arts[i], bmp);
                } else {
                    v.setImageViewResource(arts[i], R.drawable.widget_art_placeholder);
                }
                v.setOnClickPendingIntent(tiles[i], playPlaylistIntent(ctx, entry.name, 20 + i));
            } else if (i == 0) {
                v.setViewVisibility(tiles[i], View.VISIBLE);
                v.setTextViewText(titles[i], ctx.getString(R.string.widget_recent));
                v.setTextViewText(subs[i], "Glyph");
                v.setImageViewResource(arts[i], R.drawable.widget_art_placeholder);
                v.setOnClickPendingIntent(tiles[i], playPlaylistIntent(ctx, "recent", 20));
            } else {
                v.setViewVisibility(tiles[i], View.INVISIBLE);
            }
        }
        return v;
    }

    /** A button's tap: to the media session while Glyph plays a song, otherwise open Glyph. */
    private static PendingIntent button(Context ctx, Class<?> kind, String action, Snapshot s, PendingIntent open) {
        if (!s.live) {
            return open;
        }
        Intent i = new Intent(ctx, kind).setAction(action);
        return PendingIntent.getBroadcast(ctx, 0, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static PendingIntent playLikedIntent(Context ctx, int reqCode) {
        Intent i = openIntent(ctx)
                .setAction(MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH)
                .putExtra(SearchManager.QUERY, "liked");
        return PendingIntent.getActivity(ctx, reqCode, i,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static PendingIntent playPlaylistIntent(Context ctx, String name, int reqCode) {
        Intent i = openIntent(ctx)
                .setAction(MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH)
                .putExtra("android.intent.extra.playlist", name)
                .putExtra(SearchManager.QUERY, name);
        return PendingIntent.getActivity(ctx, reqCode, i,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static PendingIntent searchIntent(Context ctx, int reqCode) {
        Intent i = openIntent(ctx)
                .setAction(Intent.ACTION_SEARCH)
                .putExtra(SearchManager.QUERY, "");
        return PendingIntent.getActivity(ctx, reqCode, i,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static Intent openIntent(Context ctx) {
        return new Intent(ctx, MainActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
    }

    private static boolean interactive(Context ctx) {
        PowerManager pm = ctx.getSystemService(PowerManager.class);
        return pm == null || pm.isInteractive();
    }

    /** The cover file as a square bitmap with round corners (radius: part of the side), null without one. */
    private static Bitmap art(String path, float radius) {
        if (path == null || path.isEmpty()) {
            return null;
        }
        if (!path.equals(artPath)) {
            artPath = path;
            ART.clear();
        }
        if (ART.containsKey(radius)) {
            return ART.get(radius);
        }
        Bitmap b = decode(path, ART_PX, radius);
        ART.put(radius, b);
        return b;
    }

    static Bitmap decode(String path, int sizePx, float radius) {
        if (path == null || path.isEmpty()) {
            return null;
        }
        try {
            BitmapFactory.Options bounds = new BitmapFactory.Options();
            bounds.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(path, bounds);
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
                return null;
            }
            int sample = 1;
            while (Math.min(bounds.outWidth, bounds.outHeight) / (sample * 2) >= sizePx) {
                sample *= 2;
            }
            BitmapFactory.Options opts = new BitmapFactory.Options();
            opts.inSampleSize = sample;
            Bitmap src = BitmapFactory.decodeFile(path, opts);
            if (src == null) {
                return null;
            }
            // Centre square, scaled to sizePx, corners cut round.
            int side = Math.min(src.getWidth(), src.getHeight());
            float k = sizePx / (float) side;
            Matrix m = new Matrix();
            m.setTranslate(-(src.getWidth() - side) / 2f, -(src.getHeight() - side) / 2f);
            m.postScale(k, k);
            BitmapShader shader = new BitmapShader(src, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP);
            shader.setLocalMatrix(m);
            Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
            paint.setShader(shader);
            Bitmap out = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888);
            float r = sizePx * radius;
            new Canvas(out).drawRoundRect(new RectF(0, 0, sizePx, sizePx), r, r, paint);
            src.recycle();
            return out;
        } catch (Exception | OutOfMemoryError e) {
            return null;
        }
    }
}
