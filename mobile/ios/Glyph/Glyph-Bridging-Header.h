#import <stdint.h>
#import <stdbool.h>

typedef void (*GlyphEmitFn)(const char *event, const char *payload);
typedef void (*GlyphCompleteFn)(int64_t id, bool ok, const char *payload);
typedef void (*GlyphOpenUrlFn)(const char *url);
typedef void (*GlyphClipboardFn)(const char *text);
typedef void (*GlyphShareTextFn)(const char *text, const char *title);
typedef void (*GlyphShareImageFn)(const uint8_t *png, uintptr_t len, const char *name, bool save);
typedef void (*GlyphPickFn)(bool folder, const char *mimes);
typedef void (*GlyphNotifyFn)(const char *json);
typedef void (*GlyphNowPlayingFn)(const char *title, const char *artist, bool playing, bool buffering, int64_t position_ms, int64_t duration_ms, const char *cover, bool liked);
typedef bool (*GlyphResetFn)(void);
typedef void (*GlyphActivateAudioFn)(void);

void glyph_ios_set_callbacks(
    GlyphEmitFn emit,
    GlyphCompleteFn complete,
    GlyphOpenUrlFn open_url,
    GlyphClipboardFn clipboard,
    GlyphShareTextFn share_text,
    GlyphShareImageFn share_image,
    GlyphPickFn pick,
    GlyphNotifyFn notify,
    GlyphNowPlayingFn now_playing,
    GlyphResetFn reset,
    GlyphActivateAudioFn activate_audio
);
void glyph_ios_init(const char *data_dir, const char *cache_dir, const char *device_id);
void glyph_ios_invoke(int64_t id, const char *cmd, const char *args_json);
void glyph_ios_media_event(int32_t kind, int64_t value);
void glyph_ios_audio_event(int32_t kind);
void glyph_ios_set_online(bool online);
void glyph_ios_set_hidden(bool hidden);
void glyph_ios_handle_url(const char *url);
void glyph_ios_file_picked(const char *path);
