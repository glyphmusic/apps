package app.glyph;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.SearchManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.support.v4.media.MediaBrowserCompat;
import android.support.v4.media.MediaDescriptionCompat;
import android.support.v4.media.MediaMetadataCompat;
import android.support.v4.media.session.MediaControllerCompat;
import android.support.v4.media.session.MediaSessionCompat;
import android.support.v4.media.session.PlaybackStateCompat;

import androidx.annotation.NonNull;
import androidx.annotation.Nullable;
import androidx.car.app.connection.CarConnection;
import androidx.core.app.NotificationCompat;
import androidx.lifecycle.LiveData;
import androidx.lifecycle.Observer;
import androidx.media.MediaBrowserServiceCompat;
import androidx.media.MediaSessionManager.RemoteUserInfo;
import androidx.media.VolumeProviderCompat;
import androidx.media.app.NotificationCompat.MediaStyle;
import androidx.media.session.MediaButtonReceiver;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/**
 * Keeps Glyph alive while it plays in the background and shows the media
 * notification / lock-screen controls. Audio itself plays in Rust (AAudio);
 * this only mirrors the state and forwards button presses.
 *
 * The song's cover is the session's artwork (Android draws it behind the
 * media controls) and an add button puts the song into Liked Songs, as in
 * Spotify. Rust sends the position every few seconds; only what changed is
 * handed to the system (a new bitmap or notification on every update made
 * the system UI work for nothing).
 *
 * While it plays the service stays in the foreground and holds a CPU and a
 * Wi-Fi lock: between two songs (finding and buffering the next one) and
 * while a network device plays, no audio runs here to keep the phone
 * awake, and a cached app gets frozen. A pause gives up the foreground only
 * after a moment, so a short stop between songs never loses it (getting it
 * back from the background is not allowed on newer Android).
 *
 * While a network device plays, the session is a remote one: the volume
 * keys (also on the lock screen) set the device's volume.
 *
 * Audio focus ("Pause when other apps play"): while Glyph plays it holds
 * the focus, so another app that starts playing takes it and Rust pauses
 * (glyph_app::other_audio). A short interruption (a voice message, a
 * navigation prompt) hands the focus back when it ends, and Glyph plays on.
 * A video or another music app keeps it: then Glyph stays paused until the
 * user presses play. (Counting the other apps' players to guess when they
 * stop was tried and made Glyph start again at random: Android also lists
 * paused players, and apps swap them between clips.) Giving up the focus
 * ourselves (paused for long, the service stopped by the system) is no sign
 * the other app is done: Rust only forgets the interruption then, it never
 * plays on (that made Glyph start minutes later in the middle of a video).
 *
 * Rust reaches this class directly (the core* methods), not through the
 * activity: Android often closes the activity while another app is in front,
 * and the media controls must still follow what plays.
 *
 * Voice assistants (Google Assistant, Bixby) and Android Auto find the
 * session through the media browser, also while nothing
 * plays: they press its buttons (pause, play on, next) or ask it to play
 * what was said (onPlayFromSearch, see Voice.java and glyph_app::voice).
 * Android Auto also gets a list to pick from (CarLibrary); others an empty one.
 * Bound that way the service runs without being started; only a started
 * one goes into the foreground.
 */
public class PlaybackService extends MediaBrowserServiceCompat {

    static {
        System.loadLibrary("glyph_android");
        try {
            System.loadLibrary("glyph_discord_bridge");
        } catch (UnsatisfiedLinkError e) {
            android.util.Log.w("glyph", "Discord Social SDK bridge is not available", e);
        }
    }

    private static final String CHANNEL = "playback";
    private static final int NOTIFICATION_ID = 1;
    /** Custom actions / intent actions of configurable extra buttons. */
    private static final String ACTION_LIKE = "app.glyph.LIKE", ACTION_DOWNLOAD = "app.glyph.DOWNLOAD",
            ACTION_SHUFFLE = "app.glyph.SHUFFLE", ACTION_REPEAT = "app.glyph.REPEAT",
            ACTION_SPEED = "app.glyph.SPEED";
    /** Longest side of the artwork bitmap (the system scales it anyway). */
    private static final int ART_PX = 720;

    // Codes for nativeMediaKey (see glyph-android: nativeMediaKey).
    static final int KEY_PLAY = 0, KEY_PAUSE = 1, KEY_TOGGLE = 2, KEY_NEXT = 3, KEY_PREVIOUS = 4, KEY_STOP = 5,
            KEY_LIKE = 6, KEY_SHUFFLE = 7, KEY_REPEAT = 8, KEY_DOWNLOAD = 9, KEY_SPEED = 12;

    static native void nativeMediaKey(int code);

    /** Volume 0..100 for the network device playing now. */
    static native void nativeVolume(int volume);

    /** The seek bar of the media player was dragged to this point (ms). */
    static native void nativeSeekTo(long ms);

    /**
     * Another app plays sound now, whether it is music, and whether that is
     * sure (Android will hand the focus back); see glyph_app::other_audio.
     */
    static native void nativeOtherAudio(boolean active, boolean music, boolean sure);

    /** Glyph gave up the focus itself: forget the interruption, never play on for it. */
    static native void nativeOtherAudioForget();

    /**
     * A voice request ("glyph-voice:" payload, Voice.java). False while
     * Glyph's core is not running yet.
     */
    static native boolean nativeVoice(String payload);

    /** One request of the car's screen as JSON (glyph_app::car). Blocks: worker threads only. */
    static native String nativeCar(String cmd, String arg);

    /** Starts the shared Rust core without opening an Activity. */
    static native void nativeInitService(Context context, String filesDir);
    private static native void nativeDiscordSetPresence(
            String appId, String title, String artist, String album, String coverUrl,
            boolean playing, long positionMs, long durationMs, String partyId,
            int partyMembers, int partyMax, String joinUrl);
    private static native void nativeDiscordClearPresence();
    private static native void nativeDiscordRunCallbacks();

    /** Official Discord Social SDK RPC calls used while the Activity is gone. */
    public static void gpuiDiscordSetPresence(String appId, String title, String artist,
            String album, String coverUrl, boolean playing, long positionMs,
            long durationMs, String partyId, int partyMembers, int partyMax,
            String joinUrl) {
        nativeDiscordSetPresence(appId, title, artist, album, coverUrl, playing,
                positionMs, durationMs, partyId, partyMembers, partyMax, joinUrl);
    }

    public static void gpuiDiscordClearPresence() {
        nativeDiscordClearPresence();
    }

    public static void gpuiDiscordRunCallbacks() {
        nativeDiscordRunCallbacks();
    }

    /** Actions the session always offers: what the assistants ask for. */
    private static final long VOICE_ACTIONS = PlaybackStateCompat.ACTION_PLAY_FROM_SEARCH
            | PlaybackStateCompat.ACTION_PREPARE_FROM_SEARCH
            | PlaybackStateCompat.ACTION_PLAY_FROM_MEDIA_ID;

    /** Setting "Pause when other apps play" (from Rust). Off: no audio focus, Glyph plays along. */
    private static boolean pauseForOthers = true;

    /** How long a pause keeps the foreground (and the locks). */
    private static final long PAUSE_GRACE_MS = 15_000;
    /** Volume steps of the device (5 % each, as Android does for Cast). */
    private static final int VOLUME_STEPS = 20, VOLUME_STEP = 100 / VOLUME_STEPS;
    /** After a volume key, the device's echo of an older volume is ignored this long. */
    private static final long VOLUME_SETTLE_MS = 1_500;

    private static String title = "", artist = "", coverPath = "";
    private static boolean playing = false, buffering = false, liked = false, jamActive = false;
    private static long positionMs = 0, positionUpdatedAt = 0, durationMs = 0;
    /** Settings > Playback: selected extra actions. */
    private static int buttonMask = 1;
    private static int shuffleMode = 0;
    private static final int[] SHUFFLE_ICONS = {
        R.drawable.ic_shuffle, R.drawable.ic_shuffle_on, R.drawable.ic_shuffle_smart
    };
    /** Repeat: 0 off, 1 the whole queue, 2 this song. */
    private static int repeatMode = 0;
    // Indexed by glyph_app::system::MediaSpeed.
    private static final int[] SPEED_ICONS = {
        R.drawable.ic_speed_normal, R.drawable.ic_speed_up, R.drawable.ic_speed_down, R.drawable.ic_speed_custom
    };
    private static int speedMode;
    /** Volume of the network device playing now, -1 when the phone plays. */
    private static int remoteVolume = -1;
    private static long volumeKeyAt;

    /** Android Auto runs: the session also carries the queue and more buttons. */
    private boolean inCar;
    private final Observer<Integer> carConnection = type -> {
        boolean now = type != null && type != CarConnection.CONNECTION_TYPE_NOT_CONNECTED;
        if (now != inCar) {
            inCar = now;
            if (!title.isEmpty()) {
                metaKey = null;
                apply(false);
            }
        }
    };
    private LiveData<Integer> carType;
    /** A song that still loads after this long is shown as failed in the car (nobody can look at the phone). */
    private static final long CAR_PATIENCE_MS = 30_000;
    private String loadingKey, stuckKey, stuckText = "";
    private final Runnable voiceNotice = this::askNotice;
    private final Runnable stuck = () -> {
        String key = loadingKey;
        CarLibrary.labels(this, l -> {
            if (instance == this && inCar && buffering && key != null && key.equals(loadingKey)) {
                stuckKey = key;
                stuckText = l.optString("failed");
                apply(false);
            }
        });
    };

    /** The running service (main thread only). */
    private static PlaybackService instance;

    private MediaSessionCompat session;
    private Bitmap art;
    private String artPath = "";
    private String metaKey, notificationKey;
    /** Kept stable across track changes so HyperOS SystemUI does not re-sort or collapse the card. */
    private long notificationWhen;
    private boolean foreground;
    /** Started (startForegroundService), not only bound by an assistant. */
    private boolean started;
    /** prepareFromSearch: played on the next play. */
    private String preparedQuery;
    private Bundle preparedExtras;
    private VolumeProviderCompat volumeProvider;
    private PowerManager.WakeLock wakeLock;
    private WifiManager.WifiLock wifiLock;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable leaveForeground = this::leaveForeground;

    private AudioManager audio;
    private AudioFocusRequest focusRequest;
    /** Glyph is in the focus stack (also during a short interruption). */
    private boolean hasFocus;
    /** Another app has the focus now. */
    private boolean focusLost;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    // ---- From Rust (any thread, also while the activity is gone) ----

    static void coreNowPlaying(Context app, String t, String a, boolean p, boolean loading, long pos, long dur, String cover,
                               boolean like, int remote) {
        MAIN.post(() -> update(app, t, a, p, loading, pos, dur, cover, like, remote));
    }

    static void corePauseForOthers(boolean on) {
        MAIN.post(() -> setPauseForOthers(on));
    }

    static void coreMediaButtons(int buttons, int shuffle, int repeat, int speed) {
        MAIN.post(() -> setButtons(buttons, shuffle, repeat, speed));
    }

    static void coreJamActive(Context app, boolean active) {
        MAIN.post(() -> setJamActive(app, active));
    }

    /**
     * From Rust (coreNowPlaying), on the main thread: start,
     * update or stop the service. remote: the network device's volume, -1
     * when the phone plays.
     */
    static void update(Context ctx, String t, String a, boolean p, boolean loading, long pos, long dur, String cover, boolean like,
                       int remote) {
        boolean has = t != null && !t.isEmpty();
        title = has ? t : "";
        artist = a == null ? "" : a;
        playing = p;
        buffering = loading;
        positionMs = pos;
        positionUpdatedAt = SystemClock.elapsedRealtime();
        durationMs = dur;
        coverPath = cover == null ? "" : cover;
        liked = like;
        if (remote < 0 || SystemClock.uptimeMillis() - volumeKeyAt > VOLUME_SETTLE_MS) {
            remoteVolume = remote;
        }
        syncService(ctx);
        GlyphWidgets.onState(ctx, title, artist, coverPath, playing || buffering, liked, positionMs, durationMs);
    }

    /**
     * A button of a home screen widget (GlyphWidget), as if pressed in the
     * media notification. False while Glyph has no song here (not running):
     * then the widget opens Glyph.
     */
    static boolean widgetAction(String action) {
        if (title.isEmpty()) {
            return false;
        }
        int key;
        switch (action) {
            case GlyphWidget.ACTION_TOGGLE:
                key = playing || buffering ? KEY_PAUSE : KEY_PLAY;
                break;
            case GlyphWidget.ACTION_NEXT:
                key = KEY_NEXT;
                break;
            case GlyphWidget.ACTION_PREVIOUS:
                key = KEY_PREVIOUS;
                break;
            case GlyphWidget.ACTION_LIKE:
                key = KEY_LIKE;
                break;
            default:
                return false;
        }
        if (instance == null || key == KEY_LIKE) {
            nativeMediaKey(key);
            return true;
        }
        // Through the session: it goes into the foreground at once (allowed
        // right after a widget tap), as for the notification's buttons.
        MediaControllerCompat.TransportControls controls = instance.session.getController().getTransportControls();
        if (key == KEY_PAUSE) {
            controls.pause();
        } else if (key == KEY_PLAY) {
            controls.play();
        } else if (key == KEY_NEXT) {
            controls.skipToNext();
        } else {
            controls.skipToPrevious();
        }
        return true;
    }

    /**
     * From Rust: which extra buttons the media player shows (the add
     * button, or shuffle + repeat) and whether shuffle / repeat are on.
     */
    static void setButtons(int buttons, int shuffle, int repeat, int speed) {
        if (buttonMask == buttons && shuffleMode == shuffle && repeatMode == repeat && speedMode == speed) {
            return;
        }
        boolean reordered = shuffleMode != shuffle;
        buttonMask = buttons;
        shuffleMode = shuffle;
        repeatMode = repeat;
        speedMode = speed;
        if (instance != null) {
            instance.apply(false);
            if (reordered && instance.inCar) {
                instance.syncQueue();
            }
        }
    }

    /** From Rust: the setting "Pause when other apps play". */
    static void setPauseForOthers(boolean on) {
        if (pauseForOthers == on) {
            return;
        }
        pauseForOthers = on;
        if (instance != null) {
            instance.syncFocus();
        }
    }

    /** Keeps the service running in the foreground with CPU/Wi-Fi locks whenever a Jam is active. */
    static void setJamActive(Context ctx, boolean active) {
        if (jamActive == active) {
            return;
        }
        jamActive = active;
        syncService(ctx);
    }

    private static void syncService(Context ctx) {
        Intent i = new Intent(ctx, PlaybackService.class);
        if (title.isEmpty() && !jamActive) {
            // An assistant may keep it bound (alive): leave the foreground anyway.
            if (instance != null) {
                instance.halt();
            }
            ctx.stopService(i);
            return;
        }
        if (instance != null && instance.started) {
            instance.apply(false);
            return;
        }
        try {
            if (Build.VERSION.SDK_INT >= 26) {
                ctx.startForegroundService(i);
            } else {
                ctx.startService(i);
            }
        } catch (Exception ignored) {
            // Starting a foreground service from the background is not
            // allowed on newer Android; the next update from the foreground
            // starts it.
        }
    }

    /** The volume keys control a network device right now. */
    static boolean remoteVolumeActive() {
        return remoteVolume >= 0;
    }

    /**
     * A volume key while the activity is in front (direction +1 / -1). Goes
     * through the session, so the system shows its volume panel for the
     * device; without the service the device gets the new volume directly.
     */
    static void volumeKey(int direction) {
        if (remoteVolume < 0) {
            return;
        }
        if (instance != null && instance.volumeProvider != null) {
            instance.session.getController().adjustVolume(direction, AudioManager.FLAG_SHOW_UI);
        } else {
            setRemoteStep(Math.round(remoteVolume / (float) VOLUME_STEP) + direction);
        }
    }

    private static void setRemoteStep(int step) {
        int s = Math.max(0, Math.min(VOLUME_STEPS, step));
        remoteVolume = s * VOLUME_STEP;
        volumeKeyAt = SystemClock.uptimeMillis();
        if (instance != null && instance.volumeProvider != null) {
            instance.volumeProvider.setCurrentVolume(s);
        }
        nativeVolume(remoteVolume);
    }

    @Override
    public void onCreate() {
        super.onCreate();
        nativeInitService(getApplicationContext(), getFilesDir().getAbsolutePath());
        instance = this;
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW);
            ch.setShowBadge(false);
            getSystemService(NotificationManager.class).createNotificationChannel(ch);
        }
        session = new MediaSessionCompat(this, "Glyph");
        session.setCallback(new MediaSessionCompat.Callback() {
            @Override public void onPlay() {
                if (preparedQuery != null) {
                    String q = preparedQuery;
                    Bundle x = preparedExtras;
                    preparedQuery = null;
                    preparedExtras = null;
                    voice(q, x);
                    return;
                }
                if (title.isEmpty()) {
                    // "Play music on Glyph" with nothing loaded: Rust picks (glyph_app::voice).
                    voice("", null);
                    return;
                }
                promoteFromMediaAction();
                nativeMediaKey(KEY_PLAY);
            }
            @Override public void onPlayFromSearch(String query, Bundle extras) {
                preparedQuery = null;
                preparedExtras = null;
                voice(query, extras);
            }
            @Override public void onPlayFromMediaId(String mediaId, Bundle extras) {
                preparedQuery = null;
                preparedExtras = null;
                CarLibrary.ask(PlaybackService.this, "play", mediaId, null);
            }
            @Override public void onSkipToQueueItem(long id) {
                for (CarLibrary.QueueSong s : carQueue) {
                    if (s.place == id && id > 0) {
                        promoteFromMediaAction();
                        s.play(PlaybackService.this);
                    }
                }
            }
            @Override public void onPrepareFromSearch(String query, Bundle extras) {
                preparedQuery = query == null ? "" : query;
                preparedExtras = extras;
            }
            @Override public void onPause() { nativeMediaKey(KEY_PAUSE); }
            @Override public void onSkipToNext() {
                promoteFromMediaAction();
                nativeMediaKey(KEY_NEXT);
            }
            @Override public void onSkipToPrevious() {
                promoteFromMediaAction();
                nativeMediaKey(KEY_PREVIOUS);
            }
            @Override public void onStop() { nativeMediaKey(KEY_STOP); }
            @Override public void onSeekTo(long pos) {
                // Shown at once (no jump back until Rust reports the new point).
                positionMs = Math.max(0, durationMs > 0 ? Math.min(pos, durationMs) : pos);
                positionUpdatedAt = SystemClock.elapsedRealtime();
                apply(false);
                nativeSeekTo(positionMs);
            }
            @Override public void onCustomAction(String action, android.os.Bundle extras) {
                if (ACTION_LIKE.equals(action)) {
                    nativeMediaKey(KEY_LIKE);
                } else if (ACTION_SHUFFLE.equals(action)) {
                    nativeMediaKey(KEY_SHUFFLE);
                } else if (ACTION_REPEAT.equals(action)) {
                    nativeMediaKey(KEY_REPEAT);
                } else if (ACTION_DOWNLOAD.equals(action)) {
                    nativeMediaKey(KEY_DOWNLOAD);
                } else if (ACTION_SPEED.equals(action)) {
                    nativeMediaKey(KEY_SPEED);
                }
            }
        });
        // Before anything plays (only bound by an assistant): ready for "play ...".
        session.setPlaybackState(idleState());
        session.setActive(true);
        setSessionToken(session.getSessionToken());
        carType = new CarConnection(getApplicationContext()).getType();
        carType.observeForever(carConnection);
        audio = getSystemService(AudioManager.class);
        IntentFilter noisyFilter = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(noisy, noisyFilter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            registerReceiver(noisy, noisyFilter);
        }
    }

    /**
     * Headphones pulled out or the Bluetooth device the music played on
     * disconnected: pause, so the song does not go on out loud from the
     * phone speaker. Not while a network device plays.
     */
    private final BroadcastReceiver noisy = new BroadcastReceiver() {
        @Override public void onReceive(Context ctx, Intent intent) {
            if (AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(intent.getAction())
                    && (playing || buffering) && remoteVolume < 0) {
                nativeMediaKey(KEY_PAUSE);
            }
        }
    };

    // ---- Audio focus (see the class comment) ----

    /** Takes or gives up the focus as playback and the setting say. */
    private void syncFocus() {
        if (audio == null) {
            return;
        }
        boolean want = pauseForOthers && remoteVolume < 0 && (playing || buffering);
        if (!pauseForOthers || remoteVolume >= 0) {
            abandonFocus();
        } else if (want && !hasFocus) {
            if (focusRequest == null) {
                focusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                        .setAudioAttributes(new AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_MEDIA)
                                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                .build())
                        // Rust pauses itself; ducking stays the system's job.
                        .setWillPauseWhenDucked(false)
                        .setOnAudioFocusChangeListener(this::onFocusChange, handler)
                        .build();
            }
            int r;
            try {
                r = audio.requestAudioFocus(focusRequest);
            } catch (Exception e) {
                r = AudioManager.AUDIOFOCUS_REQUEST_FAILED;
            }
            if (r == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                hasFocus = true;
                forgetOther();
            }
        }
    }

    private void abandonFocus() {
        if (hasFocus && audio != null && focusRequest != null) {
            try {
                audio.abandonAudioFocusRequest(focusRequest);
            } catch (Exception ignored) {
                // Gone anyway.
            }
        }
        hasFocus = false;
        forgetOther();
    }

    /** Glyph let go of (or took back) the focus itself: nothing to play on for. */
    private void forgetOther() {
        if (focusLost) {
            focusLost = false;
            nativeOtherAudioForget();
        }
    }

    private void otherStopped() {
        if (focusLost) {
            focusLost = false;
            nativeOtherAudio(false, false, false);
        }
    }

    private void onFocusChange(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_GAIN:
                hasFocus = true;
                otherStopped();
                // SystemUI may have selected the other app's session while it
                // had the focus. Re-announce Glyph so its controls come back
                // even when playback never changed state (ducking).
                refreshSession();
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                // Comes back with AUDIOFOCUS_GAIN when the other app is done.
                focusLost = true;
                nativeOtherAudio(true, false, true);
                break;
            case AudioManager.AUDIOFOCUS_LOSS:
                // For good: Android will not say when the other app is done,
                // so Glyph stays paused until the user presses play.
                hasFocus = false;
                focusLost = true;
                nativeOtherAudio(true, false, false);
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK:
                // The other app can take the media controls while Glyph keeps
                // playing at a lower volume. Refresh on its next focus gain.
                session.setActive(true);
                break;
            default:
                break;
        }
    }

    /** Re-announce the current session after another app briefly owned audio focus. */
    private void refreshSession() {
        if (session == null) {
            return;
        }
        session.setActive(true);
        if (!title.isEmpty()) {
            // Force a notification update as well. Older SystemUI versions
            // keep the previous app's transport card until it is notified.
            notificationKey = null;
            apply(false);
        }
    }

    /**
     * Promotes to foreground synchronously inside a MediaSession user callback so Android 12+
     * does not reject background startForeground/network work before Rust ticks.
     */
    private void promoteFromMediaAction() {
        if (!started && !title.isEmpty()) {
            // Only bound (by an assistant): start for real; onStartCommand goes foreground.
            try {
                if (Build.VERSION.SDK_INT >= 26) {
                    startForegroundService(new Intent(this, PlaybackService.class));
                } else {
                    startService(new Intent(this, PlaybackService.class));
                }
            } catch (Exception ignored) {
                // Not allowed right now; the next update from Rust tries again.
            }
            return;
        }
        if (!foreground && !title.isEmpty()) {
            buffering = true;
            apply(true);
        }
    }

    /**
     * What an assistant asked to play goes to Rust; before Glyph's core runs
     * (the assistant woke only this service) the app opens with it.
     */
    private void voice(String query, Bundle extras) {
        if (inCar) {
            // The search behind it takes a moment: look every second.
            handler.removeCallbacks(voiceNotice);
            for (int s = 1; s <= 16; s++) {
                handler.postDelayed(voiceNotice, s * 1000L);
            }
        }
        String payload = Voice.fromSession(query, extras);
        if (payload == null) {
            return;
        }
        // A media browser can wake only this service after the process was
        // killed. Initialize Rust headlessly and retry before considering the
        // Activity fallback, which would visibly interrupt another app.
        nativeInitService(getApplicationContext(), getFilesDir().getAbsolutePath());
        if (nativeVoice(payload)) {
            return;
        }
        Intent open = new Intent(this, MainActivity.class)
                .setAction(MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        if (extras != null) {
            open.putExtras(extras);
        }
        open.putExtra(SearchManager.QUERY, query == null ? "" : query);
        try {
            startActivity(open);
        } catch (Exception ignored) {
            // Opening an app from the background may be refused.
        }
    }

    /** A voice request that found nothing says so on the car's screen. */
    private void askNotice() {
        CarLibrary.notice(this, text -> {
            if (instance != this || !inCar || CarScreens.say(text) || !title.isEmpty()) {
                return;
            }
            session.setPlaybackState(new PlaybackStateCompat.Builder()
                    .setActions(VOICE_ACTIONS | PlaybackStateCompat.ACTION_PLAY | PlaybackStateCompat.ACTION_PLAY_PAUSE)
                    .setState(PlaybackStateCompat.STATE_ERROR, 0, 0f)
                    .setErrorMessage(PlaybackStateCompat.ERROR_CODE_APP_ERROR, text).build());
        });
    }

    /** The session's state while nothing is loaded: ready for "play ...". */
    private static PlaybackStateCompat idleState() {
        return new PlaybackStateCompat.Builder()
                .setActions(VOICE_ACTIONS | PlaybackStateCompat.ACTION_PLAY | PlaybackStateCompat.ACTION_PLAY_PAUSE)
                .setState(PlaybackStateCompat.STATE_NONE, 0, 0f)
                .build();
    }

    /** Nothing to play any more (and no Jam): out of the foreground, also while still bound. */
    private void halt() {
        started = false;
        handler.removeCallbacks(leaveForeground);
        if (foreground) {
            stopForeground(STOP_FOREGROUND_REMOVE);
            foreground = false;
        }
        holdLocks(false);
        abandonFocus();
        metaKey = null;
        notificationKey = null;
        notificationWhen = 0L;
        positionMs = 0L;
        positionUpdatedAt = 0L;
        session.setPlaybackState(idleState());
    }

    // ---- Media browser: assistants find the session, a car also the library ----

    private static final String ROOT = "glyph";

    @Nullable
    @Override
    public BrowserRoot onGetRoot(@NonNull String clientPackageName, int clientUid, @Nullable Bundle rootHints) {
        return new BrowserRoot(ROOT, CarLibrary.rootStyle());
    }

    @Override
    public void onLoadChildren(@NonNull String parentId, @NonNull Result<List<MediaBrowserCompat.MediaItem>> result) {
        RemoteUserInfo caller = getCurrentBrowserInfo();
        if (!CarLibrary.mayBrowse(this, caller.getPackageName(), caller.getUid())) {
            result.sendResult(new ArrayList<>());
            return;
        }
        result.detach();
        Context app = getApplicationContext();
        CarLibrary.work(() -> {
            List<MediaBrowserCompat.MediaItem> items = ROOT.equals(parentId) ? CarLibrary.tabs(app)
                    : CarLibrary.items(app, "browse", parentId);
            handler.post(() -> result.sendResult(items));
        });
    }

    @Override
    public void onSearch(@NonNull String query, Bundle extras, @NonNull Result<List<MediaBrowserCompat.MediaItem>> result) {
        RemoteUserInfo caller = getCurrentBrowserInfo();
        if (!CarLibrary.mayBrowse(this, caller.getPackageName(), caller.getUid())) {
            result.sendResult(new ArrayList<>());
            return;
        }
        result.detach();
        Context app = getApplicationContext();
        CarLibrary.work(() -> {
            List<MediaBrowserCompat.MediaItem> items = CarLibrary.items(app, "search", query);
            handler.post(() -> result.sendResult(items));
        });
    }

    /** The library changed (any thread): a car that shows it loads it again. */
    static void libraryChanged() {
        new Handler(Looper.getMainLooper()).post(() -> {
            if (instance != null) {
                instance.notifyChildrenChanged(CarLibrary.HOME);
                instance.notifyChildrenChanged(CarLibrary.LIBRARY);
            }
            if (CarLibrary.onChange != null) {
                CarLibrary.onChange.run();
            }
        });
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        started = true;
        String action = intent == null ? null : intent.getAction();
        if (ACTION_LIKE.equals(action)) {
            // The extra buttons of the notification itself (Android 12 and older).
            nativeMediaKey(KEY_LIKE);
        } else if (ACTION_SHUFFLE.equals(action)) {
            nativeMediaKey(KEY_SHUFFLE);
        } else if (ACTION_REPEAT.equals(action)) {
            nativeMediaKey(KEY_REPEAT);
        } else if (ACTION_DOWNLOAD.equals(action)) {
            nativeMediaKey(KEY_DOWNLOAD);
        } else if (ACTION_SPEED.equals(action)) {
            nativeMediaKey(KEY_SPEED);
        } else {
            MediaButtonReceiver.handleIntent(session, intent);
        }
        // startForegroundService wants startForeground, also when paused.
        apply(true);
        return START_NOT_STICKY;
    }

    /**
     * Current playback position in ms, extrapolated from the last update from
     * Rust so button/metadata refreshes (repeat, shuffle, speed) do not jump
     * the system seekbar back to an older position.
     */
    private static long currentPositionMs() {
        long pos = positionMs;
        if (playing && !buffering && positionUpdatedAt > 0L) {
            pos += Math.max(0L, SystemClock.elapsedRealtime() - positionUpdatedAt);
            if (durationMs > 0L) {
                pos = Math.min(pos, durationMs);
            }
        }
        return Math.max(0L, pos);
    }

    /** Hands the current state to the session and the notification. */
    private void apply(boolean mustStartForeground) {
        // Android can move another app's session to the front while it owns
        // audio focus. Keep Glyph eligible for the system media controls when
        // playback continues or resumes.
        session.setActive(true);
        applyVolume();
        syncFocus();
        String meta = title + '\u0000' + artist + '\u0000' + durationMs + '\u0000' + coverPath;
        if (!meta.equals(metaKey)) {
            metaKey = meta;
            MediaMetadataCompat.Builder m = new MediaMetadataCompat.Builder()
                    .putString(MediaMetadataCompat.METADATA_KEY_TITLE, title)
                    .putString(MediaMetadataCompat.METADATA_KEY_DISPLAY_TITLE, title)
                    .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, artist)
                    .putString(MediaMetadataCompat.METADATA_KEY_DISPLAY_SUBTITLE, artist)
                    .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, durationMs);
            Bitmap cover = artwork();
            if (cover != null) {
                m.putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, cover);
                m.putBitmap(MediaMetadataCompat.METADATA_KEY_ART, cover);
                m.putBitmap(MediaMetadataCompat.METADATA_KEY_DISPLAY_ICON, cover);
            }
            session.setMetadata(m.build());
            if (inCar) {
                syncQueue();
            }
        }
        List<Extra> extras = extraButtons();
        PlaybackStateCompat.Builder state = new PlaybackStateCompat.Builder()
                .setActions(VOICE_ACTIONS | PlaybackStateCompat.ACTION_PLAY | PlaybackStateCompat.ACTION_PAUSE
                        | PlaybackStateCompat.ACTION_PLAY_PAUSE | PlaybackStateCompat.ACTION_SKIP_TO_NEXT
                        | PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS | PlaybackStateCompat.ACTION_STOP
                        // The seek bar can be dragged (only with a known length).
                        | (durationMs > 0 ? PlaybackStateCompat.ACTION_SEEK_TO : 0));
        // Android 13+ draws its media controls from the session: the custom
        // actions are the extra buttons (the add button, or shuffle + repeat).
        for (Extra e : inCar ? carButtons() : extras) {
            state.addCustomAction(new PlaybackStateCompat.CustomAction.Builder(e.action, e.label, e.icon).build());
        }
        String loading = inCar && buffering ? meta : null;
        if (!Objects.equals(loading, loadingKey)) {
            loadingKey = loading;
            stuckKey = null;
            handler.removeCallbacks(stuck);
            if (loading != null) {
                handler.postDelayed(stuck, CAR_PATIENCE_MS);
            }
        }
        boolean failed = stuckKey != null;
        if (failed) {
            state.setErrorMessage(PlaybackStateCompat.ERROR_CODE_APP_ERROR, stuckText);
        }
        session.setPlaybackState(state
                .setState(failed ? PlaybackStateCompat.STATE_ERROR : buffering ? PlaybackStateCompat.STATE_BUFFERING
                        : playing ? PlaybackStateCompat.STATE_PLAYING : PlaybackStateCompat.STATE_PAUSED,
                        currentPositionMs(), playing && !buffering ? 1f : 0f)
                .build());

        boolean active = playing || buffering || jamActive;
        String key = meta + '\u0000' + playing + '\u0000' + buffering + '\u0000' + liked + '\u0000' + jamActive
                + '\u0000' + buttonMask + '\u0000' + shuffleMode + '\u0000' + repeatMode + '\u0000' + speedMode;
        // Paused (and not in a Jam): the grace timer already runs (or the foreground is gone).
        if (!mustStartForeground && key.equals(notificationKey) && (foreground || !active)) {
            return;
        }
        notificationKey = key;
        Notification n = buildNotification(extras);
        if (active || mustStartForeground) {
            handler.removeCallbacks(leaveForeground);
            if (!foreground || mustStartForeground) {
                try {
                    if (Build.VERSION.SDK_INT >= 29) {
                        startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
                    } else {
                        startForeground(NOTIFICATION_ID, n);
                    }
                    foreground = true;
                } catch (Exception e) {
                    // Not allowed from the background on newer Android: at least
                    // keep the notification current.
                    getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, n);
                }
            } else {
                getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, n);
            }
            holdLocks(true);
        }
        if (!active) {
            getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, n);
            if (foreground) {
                // Paused, or between two songs: let go a bit later.
                handler.removeCallbacks(leaveForeground);
                handler.postDelayed(leaveForeground, PAUSE_GRACE_MS);
            } else {
                holdLocks(false);
            }
        }
    }

    /** Still paused after the grace time: the notification may be swiped away, the phone may sleep. */
    private void leaveForeground() {
        if (playing || buffering || jamActive) {
            return;
        }
        if (foreground) {
            stopForeground(STOP_FOREGROUND_DETACH);
            foreground = false;
        }
        holdLocks(false);
        // Paused for a while: the focus is free for other apps again.
        if (!focusLost) {
            abandonFocus();
        }
    }

    /**
     * Keeps the CPU awake while playing (and Wi-Fi on Android 9 and older).
     * On Android 10+ (API 29+), acquiring WIFI_MODE_FULL_LOW_LATENCY disables
     * 802.11 power-save in firmware and heats the phone / drains battery during
     * buffered background playback; a foreground service with a partial CPU
     * wake lock keeps buffered HTTP streaming and media controls alive without it.
     */
    @SuppressWarnings("deprecation")
    private void holdLocks(boolean hold) {
        try {
            if (hold) {
                if (wakeLock == null) {
                    wakeLock = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "glyph:playback");
                    wakeLock.setReferenceCounted(false);
                }
                if (!wakeLock.isHeld()) {
                    wakeLock.acquire();
                }
                if (Build.VERSION.SDK_INT < 29) {
                    if (wifiLock == null) {
                        WifiManager wm = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
                        if (wm != null) {
                            wifiLock = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "glyph:playback");
                            wifiLock.setReferenceCounted(false);
                        }
                    }
                    if (wifiLock != null && !wifiLock.isHeld()) {
                        wifiLock.acquire();
                    }
                }
            } else {
                if (wakeLock != null && wakeLock.isHeld()) {
                    wakeLock.release();
                }
                if (wifiLock != null && wifiLock.isHeld()) {
                    wifiLock.release();
                }
            }
        } catch (Exception ignored) {
            // Locks are a help, not a must.
        }
    }

    /** A network device plays: a remote session whose volume is the device's. */
    private void applyVolume() {
        if (remoteVolume < 0) {
            if (volumeProvider != null) {
                volumeProvider = null;
                session.setPlaybackToLocal(AudioManager.STREAM_MUSIC);
            }
            return;
        }
        int step = Math.round(remoteVolume / (float) VOLUME_STEP);
        if (volumeProvider == null) {
            volumeProvider = new VolumeProviderCompat(VolumeProviderCompat.VOLUME_CONTROL_ABSOLUTE, VOLUME_STEPS, step) {
                @Override
                public void onSetVolumeTo(int volume) {
                    setRemoteStep(volume);
                }

                @Override
                public void onAdjustVolume(int direction) {
                    if (direction == AudioManager.ADJUST_RAISE || direction == AudioManager.ADJUST_LOWER) {
                        setRemoteStep(getCurrentVolume() + direction);
                    } else if (direction == AudioManager.ADJUST_MUTE) {
                        setRemoteStep(0);
                    }
                }
            };
            session.setPlaybackToRemote(volumeProvider);
        } else if (step != volumeProvider.getCurrentVolume()) {
            volumeProvider.setCurrentVolume(step);
        }
    }

    /** The cover file as a bitmap, decoded once per song. */
    private Bitmap artwork() {
        if (Objects.equals(coverPath, artPath)) {
            return art;
        }
        artPath = coverPath;
        art = null;
        if (coverPath.isEmpty()) {
            return null;
        }
        try {
            BitmapFactory.Options bounds = new BitmapFactory.Options();
            bounds.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(coverPath, bounds);
            int sample = 1;
            while (Math.max(bounds.outWidth, bounds.outHeight) / (sample * 2) >= ART_PX) {
                sample *= 2;
            }
            BitmapFactory.Options opts = new BitmapFactory.Options();
            opts.inSampleSize = sample;
            Bitmap decoded = BitmapFactory.decodeFile(coverPath, opts);
            int side = decoded == null ? 0 : Math.max(decoded.getWidth(), decoded.getHeight());
            if (side > ART_PX) {
                float k = ART_PX / (float) side;
                art = Bitmap.createScaledBitmap(decoded, Math.max(1, Math.round(decoded.getWidth() * k)),
                        Math.max(1, Math.round(decoded.getHeight() * k)), true);
                decoded.recycle();
            } else {
                art = decoded;
            }
        } catch (Exception | OutOfMemoryError ignored) {
            art = null;
        }
        return art;
    }

    /** One extra button of the media player: custom action, label and icon. */
    private static final class Extra {
        final String action, label;
        final int icon;

        Extra(String action, String label, int icon) {
            this.action = action;
            this.label = label;
            this.icon = icon;
        }
    }

    /** The extra buttons picked in Settings > Playback, in their current state. */
    /** A car has room for the buttons of the app's player, whatever the notification shows. */
    private static List<Extra> carButtons() {
        List<Extra> out = new ArrayList<>();
        for (int bit : new int[]{1, 4, 8}) {
            out.addAll(extraButtons(bit));
        }
        return out;
    }

    /** What comes next, for the car's queue button. */
    /** The queue as the car shows it (main thread only). */
    private List<CarLibrary.QueueSong> carQueue = new ArrayList<>();

    private void syncQueue() {
        CarLibrary.queue(this, songs -> {
            List<MediaSessionCompat.QueueItem> items = new ArrayList<>();
            for (CarLibrary.QueueSong s : songs) {
                items.add(new MediaSessionCompat.QueueItem(new MediaDescriptionCompat.Builder()
                        .setMediaId("queue:" + s.place).setTitle(s.title).setSubtitle(s.artist).build(), s.place));
            }
            if (instance == this) {
                carQueue = songs;
                session.setQueue(items);
            }
        });
    }

    private static List<Extra> extraButtons() {
        return extraButtons(buttonMask);
    }

    private static List<Extra> extraButtons(int buttonMask) {
        List<Extra> out = new ArrayList<>();
        if ((buttonMask & 1) != 0) out.add(new Extra(ACTION_LIKE, liked ? "Remove from Liked Songs" : "Add to Liked Songs", liked ? R.drawable.ic_liked : R.drawable.ic_like));
        if ((buttonMask & 2) != 0) out.add(new Extra(ACTION_DOWNLOAD, "Save for offline playback", R.drawable.ic_download));
        if ((buttonMask & 4) != 0) out.add(new Extra(ACTION_SHUFFLE, shuffleMode == 0 ? "Shuffle on" : shuffleMode == 2 ? "Smart shuffle off" : "Shuffle off", SHUFFLE_ICONS[shuffleMode]));
        if ((buttonMask & 8) != 0) out.add(new Extra(ACTION_REPEAT, repeatMode == 0 ? "Repeat all" : repeatMode == 1 ? "Repeat one" : "Repeat off", repeatMode == 2 ? R.drawable.ic_repeat_one : repeatMode == 1 ? R.drawable.ic_repeat_on : R.drawable.ic_repeat));
        if ((buttonMask & 16) != 0) out.add(new Extra(ACTION_SPEED, "Playback speed", SPEED_ICONS[speedMode]));
        // Android exposes two custom slots beside previous and next.
        return out.size() > 2 ? new ArrayList<>(out.subList(0, 2)) : out;
    }

    private Notification buildNotification(List<Extra> extras) {
        Intent open = new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent content = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        if (title.isEmpty()) {
            return new NotificationCompat.Builder(this, CHANNEL)
                    .setSmallIcon(R.drawable.ic_stat_glyph)
                    .setContentTitle("Glyph Jam")
                    .setContentText("Jam active")
                    .setContentIntent(content)
                    .setOngoing(true)
                    .setOnlyAlertOnce(true)
                    .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
                    .build();
        }
        // Android 12 and older: the first extra button left of "previous",
        // a second one right of "next".
        List<NotificationCompat.Action> extraActions = new ArrayList<>();
        for (int i = 0; i < extras.size(); i++) {
            Extra e = extras.get(i);
            Intent intent = new Intent(this, PlaybackService.class).setAction(e.action);
            extraActions.add(new NotificationCompat.Action(e.icon, e.label,
                    PendingIntent.getService(this, 1 + i, intent, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT)));
        }
        NotificationCompat.Action prev = new NotificationCompat.Action(android.R.drawable.ic_media_previous, "Previous",
                MediaButtonReceiver.buildMediaButtonPendingIntent(this, PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS));
        NotificationCompat.Action toggle = playing || buffering
                ? new NotificationCompat.Action(android.R.drawable.ic_media_pause, "Pause",
                        MediaButtonReceiver.buildMediaButtonPendingIntent(this, PlaybackStateCompat.ACTION_PAUSE))
                : new NotificationCompat.Action(android.R.drawable.ic_media_play, "Play",
                        MediaButtonReceiver.buildMediaButtonPendingIntent(this, PlaybackStateCompat.ACTION_PLAY));
        NotificationCompat.Action next = new NotificationCompat.Action(android.R.drawable.ic_media_next, "Next",
                MediaButtonReceiver.buildMediaButtonPendingIntent(this, PlaybackStateCompat.ACTION_SKIP_TO_NEXT));
        if (notificationWhen == 0L) {
            notificationWhen = System.currentTimeMillis();
        }
        NotificationCompat.Builder b = new NotificationCompat.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_stat_glyph)
                .setWhen(notificationWhen)
                .setShowWhen(false)
                .setContentTitle(title)
                .setContentText(artist)
                .setLargeIcon(artwork())
                .setContentIntent(content)
                .setCategory(NotificationCompat.CATEGORY_TRANSPORT)
                .setOngoing(playing || buffering)
                .setOnlyAlertOnce(true)
                .setVisibility(NotificationCompat.VISIBILITY_PUBLIC);
        int first = extraActions.isEmpty() ? 0 : 1;
        if (first == 1) {
            b.addAction(extraActions.get(0));
        }
        b.addAction(prev).addAction(toggle).addAction(next);
        for (int i = 1; i < extraActions.size(); i++) {
            b.addAction(extraActions.get(i));
        }
        return b.setStyle(new MediaStyle().setMediaSession(session.getSessionToken())
                        .setShowActionsInCompactView(first, first + 1, first + 2))
                .build();
    }

    @Override
    public void onDestroy() {
        carType.removeObserver(carConnection);
        handler.removeCallbacks(stuck);
        handler.removeCallbacks(voiceNotice);
        instance = null;
        try {
            unregisterReceiver(noisy);
        } catch (IllegalArgumentException ignored) {
            // Not registered.
        }
        handler.removeCallbacks(leaveForeground);
        holdLocks(false);
        abandonFocus();
        session.setActive(false);
        session.release();
        super.onDestroy();
    }
}
