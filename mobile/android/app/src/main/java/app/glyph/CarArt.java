package app.glyph;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.Binder;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.text.TextPaint;
import android.text.TextUtils;

import androidx.annotation.NonNull;
import androidx.core.content.ContextCompat;
import androidx.core.graphics.ColorUtils;
import androidx.core.graphics.PathParser;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * The covers of a car's pages (CarLibrary, CarScreens). glyph_app::car says
 * what a cover is made of: the song's picture, four of them for a playlist, or
 * Glyph's own covers, drawn as glyph-ui/src/lib/brand/mix-cover.ts does.
 * Android Auto loads them by address, one by one, as they come on screen.
 */
public final class CarArt extends ContentProvider {

    private static final int PX = 400;
    private static final int CELLS = 14;
    private static final String RAMP = ".:-=+*#%@";
    /** Hue of Glyph's own pink. */
    private static final float BRAND_HUE = 318f;

    // assets/icons/ui: heart (filled), history, list-music.
    private static final String HEART = "M12.7 20.1c-.4 .3 -1 .3 -1.4 0C8.7 18.2 2.5 13.9 2.5 8.6a5 5 0 0 1 5 -5.1"
            + "c2 0 3.4 1 4.5 2.6 1.1 -1.6 2.5 -2.6 4.5 -2.6a5 5 0 0 1 5 5.1c0 5.3 -6.2 9.6 -8.8 11.5Z";
    private static final String HISTORY = "M4.9 16.1A8.2 8.2 0 1 0 4.9 7.9M4.4 3.7L4.4 6.9Q4.4 8.2 5.7 8.2L8.9 8.2"
            + "M12 7.5V12l3 2";
    private static final String LIST = "M3 6h12M3 12h9M3 18h7.5M20.5 17.5V5M18 20a2.5 2.5 0 1 0 0 -5 2.5 2.5 0 0 0 0 5Z";

    private static final String SHUFFLE = "M2.5 18H5c2.2 0 3.4 -1.4 4.6 -3l4.8 -6c1.2 -1.6 2.4 -3 4.6 -3h1M17.6 3L19.75 5.15Q20.6 6 19.75 6.85L17.6 9"
            + "M2.5 6H5c1.6 0 2.7 .7 3.7 1.8M20 18H17c-1.6 0 -2.7 -.7 -3.7 -1.8M17.6 15L19.75 17.15Q20.6 18 19.75 18.85L17.6 21";
    private static final String SEARCH = "M10.5 4a6.5 6.5 0 1 0 0 13a6.5 6.5 0 1 0 0 -13M15.1 15.1L20 20";
    private static final String PLAY = "M9.14 5.79L17.36 10.71Q19.5 12 17.36 13.29L9.14 18.21Q7 19.5 7 17L7 7Q7 4.5 9.14 5.79Z";
    private static final String DOWNLOAD = "M7.5 10.5L11.01 14.01Q12 15 12.99 14.01L16.5 10.5M12 3.5V14.3"
            + "M3.5 15.5V17a4 4 0 0 0 4 4h9a4 4 0 0 0 4 -4v-1.5";

    /** Raise it when the drawing changes: cars keep covers by their address. */
    private static final String DRAWING = "2";

    /** The pictures' version is part of the address, so a new cover is loaded again. */
    static Uri uri(Context ctx, String mediaId, String version) {
        return new Uri.Builder().scheme("content").authority(ctx.getPackageName() + ".carart")
                .appendPath(mediaId).appendQueryParameter("v", DRAWING + "-" + version).build();
    }

    @Override
    public ParcelFileDescriptor openFile(@NonNull Uri uri, @NonNull String mode) throws FileNotFoundException {
        Context ctx = getContext();
        String id = uri.getLastPathSegment();
        if (ctx == null || id == null || !"r".equals(mode)
                || !CarLibrary.mayBrowse(ctx, getCallingPackage(), Binder.getCallingUid())) {
            throw new FileNotFoundException();
        }
        // The address names an entry of the list, never a file.
        Bitmap art = art(ctx, id);
        return openPipeHelper(uri, "image/png", null, art, (out, u, type, opts, bitmap) -> {
            try (FileOutputStream s = new FileOutputStream(out.getFileDescriptor())) {
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, s);
            } catch (IOException ignored) {
                // The car stopped reading.
            }
        });
    }

    private static Bitmap art(Context ctx, String id) {
        JSONObject o;
        try {
            o = new JSONObject(CarLibrary.call(ctx, "art", id));
        } catch (JSONException e) {
            o = new JSONObject();
        }
        JSONArray files = o.optJSONArray("files");
        if (files != null) {
            Bitmap b = mosaic(files);
            if (b != null) {
                return b;
            }
        }
        JSONObject mix = o.optJSONObject("mix");
        if (mix != null) {
            return drawMix(ctx, (float) mix.optDouble("hue"), mix.optString("seed"), mix.optString("label"));
        }
        return draw(id, o.optString("tile", "track"));
    }

    /** One picture, or four in a square (three and two: the first ones twice), as ListCover.svelte. */
    private static Bitmap mosaic(JSONArray files) {
        List<Bitmap> found = new ArrayList<>();
        for (int i = 0; i < files.length() && i < 4; i++) {
            Bitmap b = GlyphWidgets.decode(files.optString(i), files.length() < 2 ? PX : PX / 2, 0f);
            if (b != null) {
                found.add(b);
            }
        }
        if (found.isEmpty()) {
            return null;
        }
        if (found.size() == 1) {
            return found.get(0);
        }
        Bitmap out = Bitmap.createBitmap(PX, PX, Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(out);
        Paint p = new Paint(Paint.FILTER_BITMAP_FLAG);
        for (int i = 0; i < 4; i++) {
            // Two covers: diagonal, so no row shows the same one twice.
            Bitmap b = found.get(found.size() == 2 ? (i == 1 || i == 2 ? 1 : 0) : i % found.size());
            int x = i % 2 * PX / 2, y = i / 2 * PX / 2;
            c.drawBitmap(b, null, new Rect(x, y, x + PX / 2, y + PX / 2), p);
        }
        return out;
    }

    /** A mix: its letters over the whole cover, the mark on top, what it is about at the bottom. */
    private static Bitmap drawMix(Context ctx, float hue, String name, String label) {
        Bitmap bmp = Bitmap.createBitmap(PX, PX, Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(bmp);
        c.drawColor(ColorUtils.HSLToColor(new float[]{hue, 0.42f, 0.09f}));
        long[] seed = {hash(name)};
        float[][] blobs = new float[3][];
        for (int i = 0; i < blobs.length; i++) {
            blobs[i] = new float[]{(float) (0.15 + next(seed) * 0.8), (float) (next(seed) * 0.6),
                    (float) (0.14 + next(seed) * 0.18)};
        }
        letters(c, blobs, ColorUtils.HSLToColor(new float[]{hue, 0.7f, 0.64f}), false);
        Drawable mark = ContextCompat.getDrawable(ctx, R.drawable.ic_stat_glyph);
        if (mark != null) {
            mark.mutate().setTint(0xffffffff);
            mark.setBounds(PX * 7 / 100, PX * 7 / 100, PX * 21 / 100, PX * 21 / 100);
            mark.draw(c);
        }
        TextPaint t = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        t.setColor(0xffffffff);
        t.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
        t.setTextSize(PX * 0.135f);
        t.setLetterSpacing(-0.03f);
        float room = PX * 0.86f, wide = t.measureText(label);
        if (wide > room) {
            t.setTextSize(Math.max(PX * 0.085f, t.getTextSize() * room / wide));
        }
        c.drawText(TextUtils.ellipsize(label, t, room, TextUtils.TruncateAt.END).toString(), PX * 0.07f, PX * 0.91f, t);
        return bmp;
    }

    private static Bitmap draw(String id, String tile) {
        boolean liked = "liked".equals(tile);
        boolean grey = "recent".equals(tile) || "track".equals(tile) || "search".equals(tile);
        boolean brand = liked || "downloads".equals(tile) || "play".equals(tile) || "shuffle".equals(tile);
        long[] seed = {hash(id)};
        float hue = brand ? BRAND_HUE : (float) (next(seed) * 360);
        float sat = grey ? 0f : 1f;
        Bitmap bmp = Bitmap.createBitmap(PX, PX, Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(bmp);
        c.drawColor(ColorUtils.HSLToColor(new float[]{hue, 0.5f * sat, 0.13f}));

        float[][] blobs = new float[3][];
        for (int i = 0; i < blobs.length; i++) {
            blobs[i] = new float[]{(float) (0.1 + next(seed) * 0.8), (float) (0.1 + next(seed) * 0.8),
                    (float) (0.2 + next(seed) * 0.2)};
        }
        letters(c, blobs, ColorUtils.HSLToColor(new float[]{hue, 0.75f * sat, 0.66f}), true);

        String shape = liked ? HEART : "recent".equals(tile) ? HISTORY : "downloads".equals(tile) ? DOWNLOAD
                : "play".equals(tile) ? PLAY : "shuffle".equals(tile) ? SHUFFLE
                : "search".equals(tile) ? SEARCH : LIST;
        Path icon = PathParser.createPathFromPathData(shape);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setColor(grey ? 0xffe6e6e6 : ColorUtils.HSLToColor(new float[]{hue, 0.9f, 0.8f}));
        p.setStyle(liked || "play".equals(tile) ? Paint.Style.FILL_AND_STROKE : Paint.Style.STROKE);
        p.setStrokeWidth(2f);
        p.setStrokeCap(Paint.Cap.ROUND);
        p.setStrokeJoin(Paint.Join.ROUND);
        float k = PX * 0.36f / 24f;
        c.translate(PX / 2f - 12 * k, PX / 2f - 12 * k);
        c.scale(k, k);
        c.drawPath(icon, p);
        return bmp;
    }

    /** The field of letters: denser where a blob is; `icon` leaves the middle free, else the bottom fades for a label. */
    private static void letters(Canvas c, float[][] blobs, int ink, boolean icon) {
        float step = PX / (float) CELLS;
        Paint text = new Paint(Paint.ANTI_ALIAS_FLAG);
        text.setTypeface(Typeface.create(Typeface.MONOSPACE, Typeface.BOLD));
        text.setTextSize(step * 0.95f);
        text.setTextAlign(Paint.Align.CENTER);
        float baseline = -(text.ascent() + text.descent()) / 2f;
        for (int gy = 0; gy < CELLS; gy++) {
            for (int gx = 0; gx < CELLS; gx++) {
                float x = (gx + 0.5f) / CELLS, y = (gy + 0.5f) / CELLS;
                if (icon && Math.hypot(x - 0.5, y - 0.5) < 0.26) {
                    continue;
                }
                double v = 0;
                for (float[] b : blobs) {
                    v += Math.exp(-((x - b[0]) * (x - b[0]) + (y - b[1]) * (y - b[1])) / (b[2] * b[2]));
                }
                v = Math.min(1, v * 0.85);
                if (!icon) {
                    v *= 1 - 0.8 * Math.max(0, (y - 0.55) / 0.45);
                }
                if (v < 0.06) {
                    continue;
                }
                text.setColor(ColorUtils.setAlphaComponent(ink, (int) (255 * (icon ? 0.2 + v * 0.55 : 0.3 + v * 0.6))));
                int ch = Math.min(RAMP.length() - 1, (int) (v * RAMP.length()));
                c.drawText(RAMP, ch, ch + 1, (gx + 0.5f) * step, (gy + 0.5f) * step + baseline, text);
            }
        }
    }

    /** FNV-1a, stirred: names that differ in a letter get another colour. */
    private static long hash(String s) {
        int h = 0x811c9dc5;
        for (int i = 0; i < s.length(); i++) {
            h = (h ^ s.charAt(i)) * 16777619;
        }
        h = (h ^ (h >>> 16)) * 0x85ebca6b;
        h ^= h >>> 13;
        return (h & 0xffffffffL) % 2147483646L + 1;
    }

    /** The same small generator mix-cover.ts uses: one name, one picture. */
    private static double next(long[] s) {
        s[0] = s[0] * 16807 % 2147483647L;
        return s[0] / 2147483647.0;
    }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(@NonNull Uri uri) { return "image/png"; }
    @Override public Cursor query(@NonNull Uri uri, String[] p, String s, String[] a, String o) { return null; }
    @Override public Uri insert(@NonNull Uri uri, ContentValues v) { return null; }
    @Override public int delete(@NonNull Uri uri, String s, String[] a) { return 0; }
    @Override public int update(@NonNull Uri uri, ContentValues v, String s, String[] a) { return 0; }
    @Override public Bundle call(@NonNull String m, String a, Bundle e) { return null; }
}
