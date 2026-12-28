#include <jni.h>
#include <android/log.h>

#include <algorithm>
#include <cstdint>
#include <ctime>
#include <memory>
#include <mutex>
#include <string>

#if GLYPH_HAS_DISCORD_SOCIAL_SDK
#define DISCORDPP_IMPLEMENTATION
#if __has_include(<discord_partner_sdk/discordpp.h>)
#include <discord_partner_sdk/discordpp.h>
#else
#include <discordpp.h>
#endif
#endif

namespace {
constexpr char TAG[] = "glyph-discord";
std::mutex g_mutex;

#if GLYPH_HAS_DISCORD_SOCIAL_SDK
std::shared_ptr<discordpp::Client> g_client;
std::string g_application_id;

std::string string_or_empty(JNIEnv* env, jstring value) {
    if (!value) return {};
    const char* chars = env->GetStringUTFChars(value, nullptr);
    if (!chars) return {};
    std::string out(chars);
    env->ReleaseStringUTFChars(value, chars);
    return out;
}

uint64_t application_id(const std::string& value) {
    try { return std::stoull(value); } catch (...) { return 0; }
}

void ensure_client(const std::string& app_id) {
    if (g_client && g_application_id == app_id) return;
    g_client.reset();
    g_application_id = app_id;
    const uint64_t id = application_id(app_id);
    if (!id) return;
    g_client = std::make_shared<discordpp::Client>();
    // Android Rich Presence uses Discord's local RPC bridge. It does not use
    // a user token and it does not call Client::Connect().
    g_client->SetApplicationId(id);
}

void clear_presence() {
    if (!g_client) return;
    discordpp::Activity activity;
    g_client->UpdateRichPresence(activity, [](discordpp::ClientResult) {});
    discordpp::RunCallbacks();
}

void run_callbacks() {
    discordpp::RunCallbacks();
}
#endif
}

extern "C" JNIEXPORT void JNICALL
Java_app_glyph_MainActivity_nativeDiscordSetPresence(
    JNIEnv* env, jclass, jstring app_id, jstring title, jstring artist,
    jstring album, jstring cover_url, jboolean playing, jlong position_ms,
    jlong duration_ms, jstring party_id, jint party_members, jint party_max,
    jstring join_url) {
    std::lock_guard lock(g_mutex);
#if GLYPH_HAS_DISCORD_SOCIAL_SDK
    const std::string client_id = string_or_empty(env, app_id);
    ensure_client(client_id);
    if (!g_client) return;

    const std::string song = string_or_empty(env, title);
    if (song.empty()) {
        clear_presence();
        return;
    }

    discordpp::Activity activity;
    activity.SetType(discordpp::ActivityTypes::Playing);
    activity.SetName("Glyph");
    activity.SetDetails(song);

    const std::string artist_text = string_or_empty(env, artist);
    const std::string album_text = string_or_empty(env, album);
    if (!artist_text.empty() && !album_text.empty()) {
        activity.SetState(artist_text + " · " + album_text);
    } else if (!artist_text.empty()) {
        activity.SetState(artist_text);
    }

    if (playing) {
        discordpp::ActivityTimestamps timestamps;
        const int64_t now = static_cast<int64_t>(std::time(nullptr));
        const int64_t start = now - std::max<int64_t>(0, position_ms / 1000);
        timestamps.SetStart(static_cast<uint64_t>(start));
        if (duration_ms > 0) {
            timestamps.SetEnd(static_cast<uint64_t>(start + duration_ms / 1000));
        }
        activity.SetTimestamps(timestamps);
    }

    const std::string cover = string_or_empty(env, cover_url);
    if (!cover.empty()) {
        discordpp::ActivityAssets assets;
        assets.SetLargeImage(cover);
        if (!album_text.empty()) assets.SetLargeText(album_text);
        activity.SetAssets(assets);
    }

    const std::string id = string_or_empty(env, party_id);
    if (!id.empty() && party_max > 0) {
        discordpp::ActivityParty party;
        party.SetId(id);
        party.SetCurrentSize(static_cast<uint32_t>(std::max(0, party_members)));
        party.SetMaxSize(static_cast<uint32_t>(party_max));
        activity.SetParty(party);
    }

    const std::string join = string_or_empty(env, join_url);
    if (!join.empty()) {
        discordpp::ActivityButton button;
        button.SetLabel("Join Jam");
        button.SetUrl(join);
        activity.AddButton(button);
    }

    g_client->UpdateRichPresence(activity, [](discordpp::ClientResult result) {
        if (!result.Successful()) {
            __android_log_print(ANDROID_LOG_DEBUG, TAG,
                                "Rich Presence update failed: %s",
                                result.Error().c_str());
        }
    });
    discordpp::RunCallbacks();
#else
    (void)env; (void)app_id; (void)title; (void)artist; (void)album;
    (void)cover_url; (void)playing; (void)position_ms; (void)duration_ms;
    (void)party_id; (void)party_members; (void)party_max; (void)join_url;
    __android_log_print(ANDROID_LOG_WARN, TAG,
                        "discord_partner_sdk.aar is missing");
#endif
}

extern "C" JNIEXPORT void JNICALL
Java_app_glyph_MainActivity_nativeDiscordClearPresence(JNIEnv* env, jclass) {
    std::lock_guard lock(g_mutex);
#if GLYPH_HAS_DISCORD_SOCIAL_SDK
    (void)env;
    clear_presence();
#else
    (void)env;
#endif
}

extern "C" JNIEXPORT void JNICALL
Java_app_glyph_MainActivity_nativeDiscordRunCallbacks(JNIEnv* env, jclass) {
    std::lock_guard lock(g_mutex);
#if GLYPH_HAS_DISCORD_SOCIAL_SDK
    (void)env;
    run_callbacks();
#else
    (void)env;
#endif
}

// The playback service keeps Rust alive after MainActivity is destroyed. It
// uses the same bridge and SDK client, so presence can continue in background.
extern "C" JNIEXPORT void JNICALL
Java_app_glyph_PlaybackService_nativeDiscordSetPresence(
    JNIEnv* env, jclass cls, jstring app_id, jstring title, jstring artist,
    jstring album, jstring cover_url, jboolean playing, jlong position_ms,
    jlong duration_ms, jstring party_id, jint party_members, jint party_max,
    jstring join_url) {
    Java_app_glyph_MainActivity_nativeDiscordSetPresence(
        env, cls, app_id, title, artist, album, cover_url, playing, position_ms,
        duration_ms, party_id, party_members, party_max, join_url);
}

extern "C" JNIEXPORT void JNICALL
Java_app_glyph_PlaybackService_nativeDiscordClearPresence(JNIEnv* env, jclass cls) {
    Java_app_glyph_MainActivity_nativeDiscordClearPresence(env, cls);
}

extern "C" JNIEXPORT void JNICALL
Java_app_glyph_PlaybackService_nativeDiscordRunCallbacks(JNIEnv* env, jclass cls) {
    Java_app_glyph_MainActivity_nativeDiscordRunCallbacks(env, cls);
}
