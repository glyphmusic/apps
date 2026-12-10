package app.glyph.wear

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.wear.tiles.TileService
import app.glyph.wear.tile.PlayerTileService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.util.UUID

/** Why something failed, as the UI says it. */
enum class Problem { Offline, SignedOut, Unavailable, RateLimited, Generic }

sealed interface Auth {
    data object Loading : Auth
    data object SignedOut : Auth
    /** A sign-in code waits for approval on another device. */
    data class Pairing(
        val code: String?,
        val url: String?,
        val expired: Boolean = false,
        val deviceLimit: Boolean = false,
        val problem: Problem? = null,
        val detail: String? = null,
    ) : Auth
    data class SignedIn(val handle: String) : Auth
}

/** A device's state plus when it arrived, so the position can run on. */
data class Live(val output: Output, val at: Long = SystemClock.elapsedRealtime()) {
    val state get() = output.state
    fun positionMs(now: Long = SystemClock.elapsedRealtime()): Long {
        val s = output.state
        val run = if (s.playing && output.online) now - at else 0
        val p = s.positionMs + run
        val d = s.durationMs ?: s.track?.durationMs
        return if (d != null && d > 0) p.coerceIn(0, d) else p.coerceAtLeast(0)
    }
}

data class Devices(
    val list: List<Live> = emptyList(),
    /** First answer from the server arrived. */
    val loaded: Boolean = false,
    val problem: Problem? = null,
    val detail: String? = null,
)

/**
 * Everything the watch knows: the sign-in, the account's Glyph devices and
 * their playback. One instance for the app ([GlyphWearApp.remote]); the UI and
 * the tile read its flows and call its methods.
 */
class Remote(private val context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences("glyph", Context.MODE_PRIVATE)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val tokenLock = Mutex()

    val api = Api(
        base = prefs.getString(K_SERVER, null) ?: DEFAULT_SERVER,
        installId = prefs.getString(K_INSTALL, null) ?: UUID.randomUUID().toString().also { prefs.edit().putString(K_INSTALL, it).apply() },
        userAgent = "GlyphWatch/${BuildConfig.VERSION_NAME} (Wear OS ${Build.VERSION.RELEASE})",
    )

    private val _auth = MutableStateFlow<Auth>(Auth.Loading)
    val auth: StateFlow<Auth> = _auth.asStateFlow()

    private val _devices = MutableStateFlow(Devices())
    val devices: StateFlow<Devices> = _devices.asStateFlow()

    /** A short message after a failed command (cleared after a few seconds). */
    private val _notice = MutableStateFlow<Problem?>(null)
    val notice: StateFlow<Problem?> = _notice.asStateFlow()

    /** Device the player screen and the tile show. */
    val lastDevice: String? get() = prefs.getString(K_LAST, null)

    private var pairing: Job? = null
    private var loop: Job? = null
    private var socket: WebSocket? = null
    private var socketOpen = false
    private var socketReady = false
    /** A failed live line is tried again after this (elapsedRealtime). */
    private var liveRetryAt = 0L
    private var foreground = false
    private val pokes = MutableStateFlow(0)
    /** Optimistic play/pause and volume until the device confirms. */
    private val optimistic = HashMap<String, Pair<PlayState, Long>>()
    private var volumeJob: Job? = null

    init {
        val handle = prefs.getString(K_HANDLE, null)
        _auth.value = if (prefs.getString(K_REFRESH, null) != null && handle != null) Auth.SignedIn(handle) else Auth.SignedOut
    }

    // ------------------------------------------------------------ sign-in

    fun startPairing() {
        pairing?.cancel()
        _auth.value = Auth.Pairing(code = null, url = null)
        pairing = scope.launch {
            val start = try {
                api.loginStart(deviceName())
            } catch (e: Exception) {
                _auth.value = Auth.Pairing(null, null, problem = problemOf(e), detail = e.message)
                return@launch
            }
            _auth.value = Auth.Pairing(start.userCode, start.url)
            val until = SystemClock.elapsedRealtime() + start.expiresInS * 1000
            var failures = 0
            while (isActive) {
                delay(2_500)
                if (SystemClock.elapsedRealtime() > until) {
                    _auth.value = Auth.Pairing(start.userCode, start.url, expired = true)
                    return@launch
                }
                val poll = try {
                    api.loginPoll(start).also { failures = 0 }
                } catch (e: Exception) {
                    if (++failures >= 4) {
                        _auth.value = Auth.Pairing(start.userCode, start.url, problem = problemOf(e), detail = e.message)
                        return@launch
                    }
                    continue
                }
                when (poll.status) {
                    "pending" -> {}
                    "device_limit" -> _auth.update { (it as? Auth.Pairing)?.copy(deviceLimit = true) ?: it }
                    "expired" -> {
                        _auth.value = Auth.Pairing(start.userCode, start.url, expired = true)
                        return@launch
                    }
                    "done" -> {
                        poll.session?.let { signedIn(it) }
                        return@launch
                    }
                }
            }
        }
    }

    fun cancelPairing() {
        pairing?.cancel()
        if (_auth.value is Auth.Pairing) _auth.value = Auth.SignedOut
    }

    private fun signedIn(s: Session) {
        store(s)
        _auth.value = Auth.SignedIn(s.account.handle)
        _devices.value = Devices()
        startLoop()
        updateTile()
    }

    private fun store(s: Session) {
        prefs.edit()
            .putString(K_ACCESS, s.accessToken)
            .putString(K_REFRESH, s.refreshToken)
            .putLong(K_EXPIRES, System.currentTimeMillis() + (s.accessExpiresInS - 60).coerceAtLeast(30) * 1000)
            .putString(K_HANDLE, s.account.handle.ifEmpty { prefs.getString(K_HANDLE, "") })
            .apply()
    }

    fun signOut() {
        val token = prefs.getString(K_ACCESS, null)
        scope.launch {
            if (token != null) runCatching { api.signOut(token) }
        }
        clearSession()
    }

    private fun clearSession() {
        stopLoop()
        prefs.edit().remove(K_ACCESS).remove(K_REFRESH).remove(K_EXPIRES).remove(K_HANDLE).remove(K_LAST).apply()
        optimistic.clear()
        _devices.value = Devices()
        _auth.value = Auth.SignedOut
        updateTile()
    }

    private fun deviceName(): String {
        val name = runCatching { Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) }.getOrNull()
        return (name?.takeIf { it.isNotBlank() } ?: Build.MODEL ?: "Watch").take(60)
    }

    /** A valid access token, refreshed when it runs out. Null: signed out. */
    suspend fun token(): String? = tokenLock.withLock {
        val access = prefs.getString(K_ACCESS, null)
        if (access != null && System.currentTimeMillis() < prefs.getLong(K_EXPIRES, 0)) return access
        val refresh = prefs.getString(K_REFRESH, null) ?: return null
        try {
            val s = api.refresh(refresh)
            store(s)
            s.accessToken
        } catch (e: ApiException) {
            if (e.status == 401 || e.status == 403) {
                scope.launch { clearSession() }
                null
            } else throw e
        }
    }

    /** Runs [block] with a token; one retry with a fresh token after a 401. */
    private suspend fun <T> authed(block: suspend (String) -> T): T {
        val token = token() ?: throw ApiException(401, "signed_out", "")
        return try {
            block(token)
        } catch (e: ApiException) {
            if (e.status != 401) throw e
            prefs.edit().putLong(K_EXPIRES, 0).apply()
            block(token() ?: throw e)
        }
    }

    // ------------------------------------------------------------ devices

    /** The app is on screen: keep the device list fresh. */
    fun setForeground(on: Boolean) {
        foreground = on
        if (on) startLoop() else stopLoop()
    }

    fun refreshNow() {
        _devices.update { it.copy(problem = null) }
        pokes.value++
        if (loop?.isActive != true) startLoop()
    }

    private fun startLoop() {
        if (!foreground || _auth.value !is Auth.SignedIn || loop?.isActive == true) return
        loop = scope.launch {
            var failures = 0
            while (isActive && _auth.value is Auth.SignedIn) {
                val ok = pollOnce()
                failures = if (ok) 0 else failures + 1
                if (ok && !socketOpen) connectLive()
                // Live line open: states arrive by themselves, polling only keeps the watch present.
                val wait = when {
                    !ok -> (2_000L shl failures.coerceAtMost(4)).coerceAtMost(30_000)
                    socketOpen -> 20_000L
                    else -> 4_000L
                }
                val seen = pokes.value
                val until = SystemClock.elapsedRealtime() + wait
                while (isActive && SystemClock.elapsedRealtime() < until && pokes.value == seen) delay(150)
            }
        }
    }

    private fun stopLoop() {
        loop?.cancel()
        loop = null
        socket?.close(1000, null)
        socket = null
        socketOpen = false
        socketReady = false
    }

    /** One poll; false when it failed (the problem is shown). */
    suspend fun pollOnce(): Boolean = try {
        val poll = authed { api.poll(it) }
        val now = SystemClock.elapsedRealtime()
        val list = poll.devices
            .filter { !it.device.current && it.device.platform != "wearos" }
            .map { Live(withOptimistic(it), now) }
            .sortedWith(DEVICE_ORDER)
        _devices.value = Devices(list, loaded = true)
        updateTile()
        true
    } catch (e: Exception) {
        val p = problemOf(e)
        if (p == Problem.SignedOut && prefs.getString(K_REFRESH, null) == null) clearSession()
        _devices.update { it.copy(problem = p, detail = e.message, loaded = true) }
        false
    }

    private fun connectLive() {
        if (socket != null || SystemClock.elapsedRealtime() < liveRetryAt) return
        liveRetryAt = SystemClock.elapsedRealtime() + 60_000
        scope.launch {
            val token = runCatching { token() }.getOrNull() ?: return@launch
            socket = runCatching { api.live(token, object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    scope.launch { socketOpen = true; liveRetryAt = 0 }
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    val msg = runCatching { json.decodeFromString<LiveMessage>(text) }.getOrNull() ?: return
                    scope.launch { onLive(msg) }
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = dropped(webSocket)
                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = dropped(webSocket)
            }) }.getOrNull()
            // Keepalive: the server closes quiet lines.
            val ws = socket
            while (isActive && socket === ws && ws != null) {
                delay(45_000)
                if (socket === ws) ws.send(Api.LIVE_PING)
            }
        }
    }

    private fun dropped(ws: WebSocket) {
        scope.launch {
            if (socket === ws) {
                socket = null
                socketOpen = false
                socketReady = false
                pokes.value++
            }
        }
    }

    private fun onLive(msg: LiveMessage) {
        when (msg.t) {
            "ready" -> socketReady = true
            "state" -> {
                val id = msg.device ?: return
                val state = msg.state ?: return
                _devices.update { d ->
                    val list = d.list.map { l ->
                        if (l.output.device.id == id) Live(withOptimistic(l.output.copy(online = true, state = state))) else l
                    }
                    if (list.none { it.output.device.id == id }) pokes.value++
                    d.copy(list = list)
                }
                updateTile()
            }
            "gone", "wake" -> pokes.value++
        }
    }

    // ------------------------------------------------------------ commands

    fun select(id: String) {
        prefs.edit().putString(K_LAST, id).apply()
        updateTile()
    }

    fun device(id: String?): Live? = _devices.value.list.firstOrNull { it.output.device.id == id }

    fun togglePlay(id: String) {
        val live = device(id) ?: return
        val playing = !live.state.playing
        // Keep the position where it is right now.
        setOptimistic(id) { it.copy(playing = playing, positionMs = live.positionMs()) }
        send(id, if (playing) Command.Play else Command.Pause)
    }

    fun next(id: String) = send(id, Command.Next)

    fun previous(id: String) = send(id, Command.Previous)

    /** Sets the volume at once on screen; the command goes out when the turning pauses. */
    fun setVolume(id: String, volume: Float) {
        val v = volume.coerceIn(0f, 1f)
        setOptimistic(id) { it.copy(volume = v) }
        volumeJob?.cancel()
        volumeJob = scope.launch {
            delay(120)
            send(id, Command.Volume(v))
        }
    }

    private fun setOptimistic(id: String, change: (PlayState) -> PlayState) {
        val live = device(id) ?: return
        val next = change(live.state)
        optimistic[id] = next to SystemClock.elapsedRealtime()
        _devices.update { d -> d.copy(list = d.list.map { if (it.output.device.id == id) Live(it.output.copy(state = next)) else it }) }
    }

    /** While a command is on its way, the device may still report the old state. */
    private fun withOptimistic(o: Output): Output {
        val (state, at) = optimistic[o.device.id] ?: return o
        if (SystemClock.elapsedRealtime() - at > OPTIMISTIC_MS) {
            optimistic.remove(o.device.id)
            return o
        }
        val s = o.state
        if (s.playing == state.playing && kotlin.math.abs(s.volume - state.volume) < 0.01f) {
            optimistic.remove(o.device.id)
            return o
        }
        return o.copy(state = s.copy(playing = state.playing, volume = state.volume))
    }

    private fun send(id: String, command: Command) {
        val ws = socket
        val target = device(id)?.output
        if (
            socketReady && socketOpen && ws != null &&
            target?.online == true && target.state.available && target.state.liveCommands &&
            ws.send(Api.liveSendFrame(id, command))
        ) {
            return
        }
        scope.launch {
            try {
                authed { api.command(it, id, command) }
            } catch (e: Exception) {
                optimistic.remove(id)
                flash(problemOf(e))
                pokes.value++
                return@launch
            }
            // Next/previous: the new song shows quickly even without a live line.
            if (command == Command.Next || command == Command.Previous) {
                delay(900)
                if (!socketOpen) pokes.value++
            }
        }
    }

    /** For the tile: sends [command] and waits for the server; false when it failed. */
    suspend fun commandNow(id: String, command: Command): Boolean = try {
        authed { api.command(it, id, command) }
        true
    } catch (e: Exception) {
        false
    }

    private fun flash(p: Problem) {
        _notice.value = p
        scope.launch {
            delay(3_500)
            if (_notice.value == p) _notice.value = null
        }
    }

    fun updateTile() {
        runCatching { TileService.getUpdater(context).requestUpdate(PlayerTileService::class.java) }
    }

    companion object {
        val DEFAULT_SERVER: String = BuildConfig.SERVER
        private const val OPTIMISTIC_MS = 6_000L
        private const val K_SERVER = "server"
        private const val K_INSTALL = "install_id"
        private const val K_ACCESS = "access"
        private const val K_REFRESH = "refresh"
        private const val K_EXPIRES = "access_expires"
        private const val K_HANDLE = "handle"
        private const val K_LAST = "last_device"

        /** Controllable first, then playing ones, then by name. */
        val DEVICE_ORDER: Comparator<Live> = compareByDescending<Live> { it.output.online && it.state.available }
            .thenByDescending { it.output.online }
            .thenByDescending { it.state.playing }
            .thenBy { it.output.device.name.lowercase() }

        fun problemOf(e: Throwable): Problem = when (e) {
            is ApiException -> when {
                e.status == 401 || e.code == "signed_out" -> Problem.SignedOut
                e.code == "device_unavailable" || e.status == 409 -> Problem.Unavailable
                e.status == 429 || e.code == "rate_limited" -> Problem.RateLimited
                else -> Problem.Generic
            }
            is IOException -> Problem.Offline
            else -> Problem.Generic
        }
    }
}
