package app.glyph;

import android.content.ContentResolver;
import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;
import android.support.v4.media.MediaBrowserCompat.MediaItem;
import android.support.v4.media.MediaDescriptionCompat;

import androidx.media.utils.MediaConstants;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * What a car shows of Glyph, from glyph_app::car: for the media browser
 * (PlaybackService, every Android Auto) and for Glyph's own pages (CarScreens).
 */
final class CarLibrary {

    /** Entries of the core, see Node in crates/glyph-app/src/car.rs. */
    static final String HOME = "{\"k\":\"home\"}", LIBRARY = "{\"k\":\"library\"}",
            SEARCHES = "{\"k\":\"searches\"}";
    private static final String GEARHEAD = "com.google.android.projection.gearhead";
    /** SHA-256 of the certificate Google signs Android Auto with (the oldest one, newer keys descend from it). */
    private static final String GEARHEAD_CERT = "fdb00c43dbde8b51cb312aa81d3b5fa17713adb94b28f598d77f8eb89daceedf";

    private static final ExecutorService WORK = Executors.newFixedThreadPool(3, r -> new Thread(r, "car"));
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** CarScreens' open page loads again (main thread only). */
    static Runnable onChange;

    private CarLibrary() {
    }

    static final class Entry {
        final String id, kind, title, subtitle, group, version;

        Entry(JSONObject o) {
            id = o.optString("id");
            kind = o.optString("kind");
            title = o.optString("title");
            subtitle = o.optString("sub");
            group = o.optString("group");
            version = o.optString("v");
        }

        boolean isList() {
            return "list".equals(kind);
        }

        /** "Play" and "Shuffle play" above a list's songs. */
        boolean isButton() {
            return "play".equals(kind) || "shuffle".equals(kind);
        }
    }

    static final class Page {
        final String empty;
        final List<Entry> entries = new ArrayList<>();

        Page(JSONObject o) {
            String none = o.optString("empty");
            empty = none.isEmpty() ? "Glyph" : none;
            JSONArray items = o.optJSONArray("items");
            for (int i = 0; items != null && i < items.length(); i++) {
                Entry e = new Entry(items.optJSONObject(i));
                if (!e.title.isEmpty()) {
                    entries.add(e);
                }
            }
        }
    }

    static final class QueueSong {
        /** 0 plays now, 1 is next. */
        final int place;
        final String key, title, artist;

        QueueSong(JSONObject o) {
            place = o.optInt("i");
            key = o.optString("key");
            title = o.optString("title");
            artist = o.optString("sub");
        }

        /** Plays this song, also when the queue changed since the car got its list. */
        void play(Context ctx) {
            if (place > 0) {
                ask(ctx, "jump", (place - 1) + " " + key, null);
            }
        }
    }

    interface Then<T> {
        void run(T value);
    }

    /** Asks the core and waits; never on the main thread. */
    static String call(Context ctx, String cmd, String arg) {
        Context app = ctx.getApplicationContext();
        PlaybackService.nativeInitService(app, app.getFilesDir().getAbsolutePath());
        String json = PlaybackService.nativeCar(cmd, arg == null ? "" : arg);
        return json == null ? "null" : json;
    }

    private static JSONObject object(String json) {
        try {
            return new JSONObject(json);
        } catch (Exception e) {
            return new JSONObject();
        }
    }

    static Page page(Context ctx, String cmd, String arg) {
        return new Page(object(call(ctx, cmd, arg)));
    }

    /** Asks on a worker; the answer comes on the main thread. */
    static void ask(Context ctx, String cmd, String arg, Then<Page> then) {
        WORK.execute(() -> {
            Page p = page(ctx, cmd, arg);
            if (then != null) {
                MAIN.post(() -> then.run(p));
            }
        });
    }

    static void labels(Context ctx, Then<JSONObject> then) {
        WORK.execute(() -> {
            JSONObject o = object(call(ctx, "labels", ""));
            MAIN.post(() -> then.run(o));
        });
    }

    static void queue(Context ctx, Then<List<QueueSong>> then) {
        WORK.execute(() -> {
            List<QueueSong> out = new ArrayList<>();
            try {
                JSONArray rows = new JSONArray(call(ctx, "queue", ""));
                for (int i = 0; i < rows.length(); i++) {
                    out.add(new QueueSong(rows.getJSONObject(i)));
                }
            } catch (Exception ignored) {
                // No queue.
            }
            MAIN.post(() -> then.run(out));
        });
    }

    /** "Nothing found for ..." after a voice request; not called when there is nothing to say. */
    static void notice(Context ctx, Then<String> then) {
        WORK.execute(() -> {
            JSONObject o = object(call(ctx, "notice", ""));
            if (!o.isNull("text")) {
                MAIN.post(() -> then.run(o.optString("text")));
            }
        });
    }

    static void work(Runnable r) {
        WORK.execute(r);
    }

    /**
     * The service is open to every app (assistants need it), the names of the
     * playlists are not: only Android Auto itself, the system and Glyph.
     */
    static boolean mayBrowse(Context ctx, String packageName, int uid) {
        if (uid == Process.myUid() || uid == Process.SYSTEM_UID) {
            return true;
        }
        if (Build.VERSION.SDK_INT < 28 || packageName == null) {
            return false;
        }
        PackageManager pm = ctx.getPackageManager();
        try {
            ApplicationInfo app = pm.getApplicationInfo(packageName, 0);
            if (app.uid != uid) {
                return false;
            }
            if (GEARHEAD.equals(packageName)) {
                return pm.hasSigningCertificate(packageName, bytes(GEARHEAD_CERT), PackageManager.CERT_INPUT_SHA256);
            }
            // Cars with Android built in: their media app holds this system permission.
            return pm.checkPermission(android.Manifest.permission.MEDIA_CONTENT_CONTROL, packageName)
                    == PackageManager.PERMISSION_GRANTED;
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        }
    }

    /** Covers side by side by default; songs of a list stand below each other. */
    static Bundle rootStyle() {
        Bundle b = style(MediaConstants.DESCRIPTION_EXTRAS_VALUE_CONTENT_STYLE_GRID_ITEM);
        b.putBoolean(MediaConstants.BROWSER_SERVICE_EXTRAS_KEY_SEARCH_SUPPORTED, true);
        return b;
    }

    private static Bundle style(int songs) {
        Bundle b = new Bundle();
        b.putInt(MediaConstants.DESCRIPTION_EXTRAS_KEY_CONTENT_STYLE_BROWSABLE,
                MediaConstants.DESCRIPTION_EXTRAS_VALUE_CONTENT_STYLE_GRID_ITEM);
        b.putInt(MediaConstants.DESCRIPTION_EXTRAS_KEY_CONTENT_STYLE_PLAYABLE, songs);
        return b;
    }

    /** The app's tabs (search is a button of the car itself). */
    static List<MediaItem> tabs(Context ctx) {
        JSONObject l = object(call(ctx, "labels", ""));
        List<MediaItem> out = new ArrayList<>();
        out.add(tab(ctx, HOME, l.optString("home", "Home"), R.drawable.car_home));
        out.add(tab(ctx, LIBRARY, l.optString("library", "Library"), R.drawable.car_library));
        return out;
    }

    private static MediaItem tab(Context ctx, String id, String title, int icon) {
        Uri uri = new Uri.Builder().scheme(ContentResolver.SCHEME_ANDROID_RESOURCE).authority(ctx.getPackageName())
                .appendPath(String.valueOf(icon)).build();
        return new MediaItem(new MediaDescriptionCompat.Builder().setMediaId(id).setTitle(title).setIconUri(uri)
                .setExtras(style(MediaConstants.DESCRIPTION_EXTRAS_VALUE_CONTENT_STYLE_GRID_ITEM)).build(),
                MediaItem.FLAG_BROWSABLE);
    }

    static List<MediaItem> items(Context ctx, String cmd, String arg) {
        List<MediaItem> out = new ArrayList<>();
        // The media browser's covers are bigger: three fill a row. One row of
        // recent songs, then the mixes.
        String first = null;
        int row = 0;
        for (Entry e : page(ctx, cmd, arg).entries) {
            if (HOME.equals(arg)) {
                first = first == null ? e.group : first;
                if (e.group.equals(first) && ++row > 3) {
                    continue;
                }
            }
            Bundle extras = e.isList() ? style(MediaConstants.DESCRIPTION_EXTRAS_VALUE_CONTENT_STYLE_LIST_ITEM) : new Bundle();
            if (!e.group.isEmpty()) {
                extras.putString(MediaConstants.DESCRIPTION_EXTRAS_KEY_CONTENT_STYLE_GROUP_TITLE, e.group);
            }
            MediaDescriptionCompat d = new MediaDescriptionCompat.Builder()
                    .setMediaId(e.id)
                    .setTitle(e.title)
                    .setSubtitle(e.subtitle)
                    .setIconUri(CarArt.uri(ctx, e.id, e.version))
                    .setExtras(extras)
                    .build();
            out.add(new MediaItem(d, e.isList() ? MediaItem.FLAG_BROWSABLE : MediaItem.FLAG_PLAYABLE));
        }
        return out;
    }

    private static byte[] bytes(String hex) {
        byte[] out = new byte[hex.length() / 2];
        for (int i = 0; i < out.length; i++) {
            out[i] = (byte) Integer.parseInt(hex.substring(2 * i, 2 * i + 2), 16);
        }
        return out;
    }
}
