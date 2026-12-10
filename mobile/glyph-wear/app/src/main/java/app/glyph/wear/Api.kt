package app.glyph.wear

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

// Wire types of the Glyph server (crates/glyph-protocol in glyph-apps).
// Only the fields the watch needs; unknown fields are skipped.

@Serializable
data class Track(
    val id: String = "",
    val source: String = "",
    val title: String = "",
    val artist: String = "",
    val album: String? = null,
    @SerialName("duration_ms") val durationMs: Long? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
)

@Serializable
data class PlayState(
    val acknowledgements: Boolean = false,
    @SerialName("live_commands") val liveCommands: Boolean = false,
    val track: Track? = null,
    val playing: Boolean = false,
    @SerialName("position_ms") val positionMs: Long = 0,
    @SerialName("duration_ms") val durationMs: Long? = null,
    val volume: Float = 0f,
    val available: Boolean = false,
)

@Serializable
data class Device(
    val id: String,
    val name: String = "",
    val platform: String = "",
    val current: Boolean = false,
)

@Serializable
data class Output(val device: Device, val online: Boolean = false, val state: PlayState = PlayState())

@Serializable
data class Poll(val devices: List<Output> = emptyList())

@Serializable
data class LoginStart(
    @SerialName("login_id") val loginId: String,
    @SerialName("poll_secret") val pollSecret: String,
    @SerialName("user_code") val userCode: String,
    val url: String = "",
    @SerialName("expires_in_s") val expiresInS: Long = 600,
)

@Serializable
data class Account(val id: String = "", val handle: String = "")

@Serializable
data class Session(
    @SerialName("access_token") val accessToken: String,
    @SerialName("refresh_token") val refreshToken: String,
    @SerialName("access_expires_in_s") val accessExpiresInS: Long = 3600,
    @SerialName("device_id") val deviceId: String = "",
    val account: Account = Account(),
)

@Serializable
data class LoginPoll(val status: String, val session: Session? = null)

@Serializable
data class LiveMessage(val t: String, val device: String? = null, val state: PlayState? = null)

@Serializable
private data class ApiErrorBody(val code: String = "", val error_code: String? = null, val message: String = "")

/** A command for another Glyph app (`glyph_protocol::playback::Command`). */
sealed interface Command {
    fun json(): JsonObject
    data object Play : Command { override fun json() = action("play") }
    data object Pause : Command { override fun json() = action("pause") }
    data object Next : Command { override fun json() = action("next") }
    data object Previous : Command { override fun json() = action("previous") }
    data class Seek(val positionMs: Long) : Command {
        override fun json() = buildJsonObject { put("action", "seek"); put("position_ms", positionMs) }
    }
    data class Volume(val volume: Float) : Command {
        override fun json() = buildJsonObject { put("action", "volume"); put("volume", volume.coerceIn(0f, 1f)) }
    }
}

private fun action(name: String) = buildJsonObject { put("action", name) }

/** The server said no: HTTP status, legacy slug, and canonical `GX-AREA-NNN` code. */
class ApiException(
    val status: Int,
    val code: String,
    message: String,
    val errorCode: String? = null,
) : IOException("$status $code: $message" + (errorCode?.let { " ($it)" } ?: ""))

val json = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    encodeDefaults = true
    coerceInputValues = true
}

/** Plain HTTP calls to the Glyph server. Auth and retries live in [Remote]. */
class Api(private val base: String, private val installId: String, private val userAgent: String) {
    val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .pingInterval(30, TimeUnit.SECONDS)
        .retryOnConnectionFailure(true)
        .build()

    private val jsonType = "application/json".toMediaType()

    fun url(path: String) = if (path.contains("://")) path else base.trimEnd('/') + path

    private fun request(path: String, token: String?): Request.Builder =
        Request.Builder().url(url(path))
            .header("User-Agent", userAgent)
            .header("x-glyph-install-id", installId)
            .apply { if (token != null) header("Authorization", "Bearer $token") }

    private suspend fun call(req: Request): String = withContext(Dispatchers.IO) {
        val resp = http.newCall(req).await()
        resp.use {
            val body = it.body?.string().orEmpty()
            if (!it.isSuccessful) {
                val err = runCatching { json.decodeFromString<ApiErrorBody>(body) }.getOrNull()
                throw ApiException(
                    it.code,
                    err?.code?.ifEmpty { null } ?: it.code.toString(),
                    err?.message.orEmpty(),
                    err?.error_code?.ifEmpty { null }
                )
            }
            body
        }
    }

    private suspend fun post(path: String, body: String, token: String? = null): String =
        call(request(path, token).post(body.toRequestBody(jsonType)).build())

    suspend fun loginStart(deviceName: String): LoginStart = json.decodeFromString(
        post("/v1/account/login/start", buildJsonObject {
            put("device_name", deviceName)
            put("platform", "wearos")
        }.toString())
    )

    suspend fun loginPoll(start: LoginStart): LoginPoll = json.decodeFromString(
        post("/v1/account/login/poll", buildJsonObject {
            put("login_id", start.loginId)
            put("poll_secret", start.pollSecret)
        }.toString())
    )

    suspend fun refresh(refreshToken: String): Session = json.decodeFromString(
        post("/v1/account/token/refresh", buildJsonObject { put("refresh_token", refreshToken) }.toString())
    )

    /** Reports the watch (it never plays itself) and gets every device of the account. */
    suspend fun poll(token: String): Poll = json.decodeFromString(
        post("/v1/devices/playback/poll", json.encodeToString(PlayState.serializer(), WATCH_STATE), token)
    )

    suspend fun command(token: String, target: String, command: Command) {
        post("/v1/devices/playback/command", buildJsonObject {
            put("target", target)
            put("command", command.json())
        }.toString(), token)
    }

    suspend fun signOut(token: String) {
        post("/v1/devices/self/signout", "{}", token)
    }

    fun live(token: String, listener: WebSocketListener): WebSocket {
        val wsUrl = url("/v1/devices/playback/live").replaceFirst("https://", "wss://").replaceFirst("http://", "ws://")
        return http.newWebSocket(request(wsUrl, token).build(), listener)
    }

    suspend fun bytes(path: String): ByteArray? = withContext(Dispatchers.IO) {
        val req = Request.Builder().url(url(path)).header("User-Agent", userAgent).build()
        http.newCall(req).await().use { if (it.isSuccessful) it.body?.bytes() else null }
    }

    companion object {
        /** What the watch reports about itself: nothing playing, takes no commands. */
        val WATCH_STATE = PlayState(available = false, volume = 0f)
        const val LIVE_PING = "ping"

        fun liveSendFrame(target: String, command: Command): String = buildJsonObject {
            put("t", "send")
            put("target", target)
            put("command", command.json())
        }.toString()
    }
}

private suspend fun Call.await(): Response = suspendCancellableCoroutine { cont ->
    enqueue(object : Callback {
        override fun onResponse(call: Call, response: Response) = cont.resume(response)
        override fun onFailure(call: Call, e: IOException) {
            if (!cont.isCancelled) cont.resumeWithException(e)
        }
    })
    cont.invokeOnCancellation { runCatching { cancel() } }
}
