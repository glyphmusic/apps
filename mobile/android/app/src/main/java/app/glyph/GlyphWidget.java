package app.glyph;

import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.Context;
import android.content.Intent;

/**
 * Home screen widgets: Player (4 x 2: cover, song, progress, like, previous,
 * play, next), Mini (4 x 1: cover, song, play, next) and Cover (2 x 2: the
 * cover with play and next). GlyphWidgets draws them from what
 * PlaybackService plays.
 *
 * While Glyph runs, the buttons come back here as broadcasts and go to the
 * media session, like the buttons of the media notification. While it does
 * not (no song in this process), every tap opens Glyph instead: only the
 * app can start playback.
 */
public abstract class GlyphWidget extends AppWidgetProvider {

    static final String ACTION_TOGGLE = "app.glyph.widget.TOGGLE", ACTION_NEXT = "app.glyph.widget.NEXT",
            ACTION_PREVIOUS = "app.glyph.widget.PREVIOUS", ACTION_LIKE = "app.glyph.widget.LIKE";

    @Override
    public void onUpdate(Context ctx, AppWidgetManager manager, int[] ids) {
        GlyphWidgets.render(ctx, manager, getClass(), ids);
    }

    @Override
    public void onReceive(Context ctx, Intent intent) {
        String action = intent.getAction();
        if (ACTION_TOGGLE.equals(action) || ACTION_NEXT.equals(action) || ACTION_PREVIOUS.equals(action)
                || ACTION_LIKE.equals(action)) {
            if (!PlaybackService.widgetAction(action)) {
                // Drawn while Glyph ran, but it is gone now: the widgets
                // switch to opening Glyph, and this tap tries that already.
                GlyphWidgets.refresh(ctx);
                GlyphWidgets.openApp(ctx);
            }
            return;
        }
        super.onReceive(ctx, intent);
    }

    /** 4 x 2: cover, song, progress and all controls. */
    public static final class Player extends GlyphWidget {
    }

    /** 4 x 1: cover, song, play and next. */
    public static final class Mini extends GlyphWidget {
    }

    /** 2 x 2: the cover with play and next. */
    public static final class Cover extends GlyphWidget {
    }

    /** 4 x 2: Liked Songs, top playlists and quick search. */
    public static final class Playlists extends GlyphWidget {
    }

    /** 2 x 2: one-tap start for Liked Songs. */
    public static final class Liked extends GlyphWidget {
    }
}
