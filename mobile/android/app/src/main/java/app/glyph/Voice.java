package app.glyph;

import android.app.SearchManager;
import android.content.Intent;
import android.os.Bundle;
import android.provider.MediaStore;

import org.json.JSONObject;

/**
 * Voice assistants (Google Assistant, Bixby, ...): "play my favourite songs
 * by X on Glyph", "search for X on Glyph". Turns what the assistant sends
 * (an intent, or the media session's play-from-search) into a
 * "glyph-voice:" payload that Rust reads (glyph_app::voice).
 */
final class Voice {

    /** Marks a voice request for Rust (glyph_app::voice::PREFIX). */
    static final String PREFIX = "glyph-voice:";
    /** Google Assistant: "search for X on Glyph". */
    static final String ACTION_GOOGLE_SEARCH = "com.google.android.gms.actions.SEARCH_ACTION";

    private Voice() {
    }

    /** An intent of a voice assistant, else false. */
    static boolean isVoice(Intent intent) {
        if (intent == null) {
            return false;
        }
        String a = intent.getAction();
        return MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH.equals(a)
                || ACTION_GOOGLE_SEARCH.equals(a)
                || Intent.ACTION_SEARCH.equals(a);
    }

    /** The payload of a voice intent, or null for any other intent. */
    static String fromIntent(Intent intent) {
        if (!isVoice(intent)) {
            return null;
        }
        boolean play = MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH.equals(intent.getAction());
        String query = intent.getStringExtra(SearchManager.QUERY);
        if (query == null) {
            // Some assistants send the words as "query" only.
            query = intent.getStringExtra("query");
        }
        return payload(play ? "play" : "search", query, intent.getExtras());
    }

    /** The payload of the media session's play-from-search. */
    static String fromSession(String query, Bundle extras) {
        return payload("play", query, extras);
    }

    private static String payload(String action, String query, Bundle extras) {
        try {
            JSONObject o = new JSONObject();
            o.put("do", action);
            o.put("query", query == null ? "" : query);
            if (extras != null) {
                put(o, "focus", extras, MediaStore.EXTRA_MEDIA_FOCUS);
                put(o, "artist", extras, MediaStore.EXTRA_MEDIA_ARTIST);
                put(o, "album", extras, MediaStore.EXTRA_MEDIA_ALBUM);
                put(o, "title", extras, MediaStore.EXTRA_MEDIA_TITLE);
                put(o, "playlist", extras, "android.intent.extra.playlist");
                put(o, "genre", extras, "android.intent.extra.genre");
            }
            return PREFIX + o;
        } catch (Exception e) {
            return null;
        }
    }

    private static void put(JSONObject o, String key, Bundle extras, String extra) throws Exception {
        Object v = extras.get(extra);
        if (v instanceof CharSequence && ((CharSequence) v).length() > 0) {
            o.put(key, v.toString());
        }
    }
}
