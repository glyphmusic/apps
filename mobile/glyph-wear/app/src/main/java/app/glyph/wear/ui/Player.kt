package app.glyph.wear.ui

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.SystemClock
import android.util.LruCache
import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.rotary.onRotaryScrollEvent
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.wear.compose.material3.Icon
import androidx.wear.compose.material3.ScreenScaffold
import app.glyph.wear.Live
import app.glyph.wear.R
import app.glyph.wear.Remote
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

// ---------------------------------------------------------------- player

@Composable
fun PlayerScreen(remote: Remote, id: String, onVolume: () -> Unit, onBack: () -> Unit) {
    val devices by remote.devices.collectAsStateWithLifecycle()
    val notice by remote.notice.collectAsStateWithLifecycle()
    val live = devices.list.firstOrNull { it.output.device.id == id }

    // The position runs on between reports.
    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(live?.state?.playing) {
        while (live?.state?.playing == true) {
            now = SystemClock.elapsedRealtime()
            delay(500)
        }
    }

    val volume = rememberVolumeControl(remote, id, live)
    val cover = rememberCover(remote, live?.state?.track?.coverUrl)

    ScreenScaffold {
        Box(
            Modifier
                .fillMaxSize()
                .onRotaryScrollEvent { volume.rotate(it.verticalScrollPixels) }
                .focusRequester(volume.focus)
                .focusable()
        ) {
            CoverBackground(cover)
            if (live == null || !live.output.online) {
                Gone(devices.loaded, live?.output?.device?.name, onBack)
            } else {
                val s = live.state
                val duration = s.durationMs ?: s.track?.durationMs
                val progress = if (duration != null && duration > 0) live.positionMs(now) / duration.toFloat() else 0f
                ProgressRing(progress.coerceIn(0f, 1f), visible = s.track != null)
                VolumeArc(volume.shown, visible = volume.turning)
                PlayerBody(live, remote, onVolume)
            }
            Notice(notice?.let { stringResource(problemText(it)) }, Modifier.align(Alignment.BottomCenter).padding(bottom = 18.dp))
        }
    }
    LaunchedEffect(Unit) { volume.focus.requestFocus() }
}

@Composable
private fun PlayerBody(live: Live, remote: Remote, onVolume: () -> Unit) {
    val s = live.state
    val o = live.output
    val id = o.device.id
    val track = s.track
    val small = isSmallWatch()
    Column(
        Modifier.fillMaxSize().padding(horizontal = 18.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Spacer(Modifier.height(if (small) 10.dp else 14.dp))
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.widthIn(max = 140.dp)) {
            Icon(painterResource(platformIcon(o.device.platform)), contentDescription = null, tint = G.faint, modifier = Modifier.size(12.dp))
            Spacer(Modifier.width(4.dp))
            GText(o.device.name, size = 11.sp, color = G.faint, maxLines = 1)
        }
        Spacer(Modifier.height(4.dp))
        AnimatedContent(
            targetState = track?.let { it.title to it.artist },
            transitionSpec = { fadeIn(tween(250)) togetherWith fadeOut(tween(150)) },
            label = "track",
        ) { t ->
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                GText(
                    t?.first ?: stringResource(R.string.nothing_playing),
                    size = if (small) 15.sp else 16.sp,
                    weight = FontWeight.SemiBold,
                    maxLines = 1,
                    modifier = Modifier.widthIn(max = if (small) 130.dp else 156.dp).basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 1500),
                )
                GText(
                    t?.second ?: stringResource(R.string.nothing_playing_body),
                    size = 12.5.sp,
                    color = G.dim,
                    maxLines = if (t == null) 2 else 1,
                    lineHeight = 16.sp,
                    modifier = Modifier.widthIn(max = 150.dp),
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        if (!s.available) {
            // In a Jam the app takes no commands: say so instead of showing dead buttons.
            GText(
                stringResource(R.string.state_busy),
                size = 13.sp,
                weight = FontWeight.Medium,
                color = G.dim,
                modifier = Modifier.clip(G.corner(30.dp)).background(G.panel).padding(horizontal = 14.dp, vertical = 7.dp),
            )
            return@Column
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            val side = if (small) 36.dp else 40.dp
            val gap = if (small) 8.dp else 10.dp
            GIconButton(R.drawable.ic_skip_back, stringResource(R.string.previous), { remote.previous(id) }, size = side, iconSize = 20.dp)
            Spacer(Modifier.width(gap))
            PlayButton(s.playing, { remote.togglePlay(id) }, size = if (small) 50.dp else 56.dp)
            Spacer(Modifier.width(gap))
            GIconButton(R.drawable.ic_skip_forward, stringResource(R.string.next), { remote.next(id) }, size = side, iconSize = 20.dp)
        }
        Spacer(Modifier.height(if (small) 6.dp else 8.dp))
        GButton(
            label = "${(s.volume * 100).roundToInt()}%",
            icon = if (s.volume <= 0.001f) R.drawable.ic_volume_x else R.drawable.ic_volume_2,
            onClick = onVolume,
            height = if (small) 28.dp else 30.dp,
            contentDescription = stringResource(R.string.volume),
        )
    }
}

@Composable
private fun Gone(loaded: Boolean, name: String?, onBack: () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(horizontal = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        if (!loaded) {
            Spinner()
        } else {
            Icon(painterResource(R.drawable.ic_wifi_off), contentDescription = null, tint = G.dim, modifier = Modifier.size(22.dp))
            Spacer(Modifier.height(6.dp))
            if (name != null) GText(name, size = 15.sp, weight = FontWeight.SemiBold, maxLines = 1)
            GText(stringResource(R.string.device_gone), size = 13.sp, color = G.dim, lineHeight = 17.sp)
            Spacer(Modifier.height(8.dp))
            GButton(stringResource(R.string.devices), R.drawable.ic_chevron_left, onBack, height = 36.dp)
        }
    }
}

/** The song's progress around the edge of the round screen. */
@Composable
private fun ProgressRing(progress: Float, visible: Boolean) {
    val shown by animateFloatAsState(progress, tween(450), label = "progress")
    val a by animateFloatAsState(if (visible) 1f else 0f, tween(300), label = "ring")
    Canvas(Modifier.fillMaxSize().alpha(a)) {
        val w = 4.dp.toPx()
        val inset = w / 2 + 2.dp.toPx()
        val tl = Offset(inset, inset)
        val sz = Size(size.width - inset * 2, size.height - inset * 2)
        drawArc(G.text.copy(alpha = 0.12f), 0f, 360f, false, tl, sz, style = Stroke(w))
        if (shown > 0f) drawArc(G.accent, -90f, 360f * shown, false, tl, sz, style = Stroke(w, cap = StrokeCap.Round))
    }
}

/** While the bezel turns: the volume as an arc on the right edge. */
@Composable
private fun VolumeArc(volume: Float, visible: Boolean) {
    val a by animateFloatAsState(if (visible) 1f else 0f, tween(if (visible) 120 else 400), label = "vol")
    if (a <= 0f) return
    Canvas(Modifier.fillMaxSize().alpha(a)) {
        val w = 6.dp.toPx()
        val inset = w / 2 + 9.dp.toPx()
        val tl = Offset(inset, inset)
        val sz = Size(size.width - inset * 2, size.height - inset * 2)
        // 60° arc centred on 3 o'clock, filled from the bottom up.
        drawArc(G.text.copy(alpha = 0.18f), 30f, -60f, false, tl, sz, style = Stroke(w, cap = StrokeCap.Round))
        if (volume > 0f) drawArc(G.text, 30f, -60f * volume, false, tl, sz, style = Stroke(w, cap = StrokeCap.Round))
    }
}

/** The cover, dim and soft, as the page background. */
@Composable
private fun CoverBackground(cover: ImageBitmap?) {
    GlowBackground(strength = if (cover == null) 0.9f else 0.35f) {
        AnimatedContent(cover, transitionSpec = { fadeIn(tween(500)) togetherWith fadeOut(tween(500)) }, label = "cover") { c ->
            if (c != null) {
                Box(Modifier.fillMaxSize()) {
                    Image(
                        c,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize().blur(18.dp).alpha(0.5f),
                    )
                    Canvas(Modifier.fillMaxSize()) {
                        drawRect(Brush.radialGradient(listOf(Color.Black.copy(alpha = 0.3f), Color.Black.copy(alpha = 0.78f)), radius = size.width * 0.7f))
                    }
                }
            } else Box(Modifier.fillMaxSize())
        }
    }
}

// ---------------------------------------------------------------- volume

@Composable
fun VolumeScreen(remote: Remote, id: String) {
    val devices by remote.devices.collectAsStateWithLifecycle()
    val live = devices.list.firstOrNull { it.output.device.id == id }
    val volume = rememberVolumeControl(remote, id, live)
    val shown by animateFloatAsState(volume.shown, tween(150), label = "v")
    ScreenScaffold {
        GlowBackground(strength = 0.6f) {
            Box(
                Modifier
                    .fillMaxSize()
                    .onRotaryScrollEvent { volume.rotate(it.verticalScrollPixels) }
                    .focusRequester(volume.focus)
                    .focusable(),
                contentAlignment = Alignment.Center,
            ) {
                Canvas(Modifier.fillMaxSize()) {
                    val w = 6.dp.toPx()
                    val inset = w / 2 + 6.dp.toPx()
                    val tl = Offset(inset, inset)
                    val sz = Size(size.width - inset * 2, size.height - inset * 2)
                    // 270° gauge with the gap at the bottom.
                    drawArc(G.text.copy(alpha = 0.12f), 135f, 270f, false, tl, sz, style = Stroke(w, cap = StrokeCap.Round))
                    if (shown > 0f) drawArc(G.accent, 135f, 270f * shown, false, tl, sz, style = Stroke(w, cap = StrokeCap.Round))
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    GText(stringResource(R.string.volume), size = 12.sp, color = G.faint)
                    GText("${(volume.shown * 100).roundToInt()}%", size = 30.sp, weight = FontWeight.SemiBold)
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        GIconButton(R.drawable.ic_minus, stringResource(R.string.volume_down), { volume.step(-0.05f) }, size = 44.dp)
                        Spacer(Modifier.width(14.dp))
                        GIconButton(R.drawable.ic_plus, stringResource(R.string.volume_up), { volume.step(0.05f) }, size = 44.dp)
                    }
                    Spacer(Modifier.height(8.dp))
                    GText(stringResource(R.string.volume_hint), size = 11.sp, color = G.faint, modifier = Modifier.fillMaxWidth().padding(horizontal = 40.dp))
                }
            }
        }
    }
    LaunchedEffect(Unit) { volume.focus.requestFocus() }
}

class VolumeControl(
    val focus: FocusRequester,
    private val get: () -> Float,
    private val set: (Float) -> Unit,
    private val tick: () -> Unit,
) {
    var shown by mutableFloatStateOf(get())
    var turning by mutableStateOf(false)
    var lastTurn = 0L
    private var carry = 0f

    fun sync() {
        if (!turning) shown = get()
    }

    /** One bezel click or crown notch is one step of 4 %; fast spins go further. */
    fun rotate(px: Float): Boolean {
        carry += px
        val steps = (carry / STEP_PX).toInt()
        if (steps == 0) return true
        carry -= steps * STEP_PX
        apply(shown + steps * 0.04f)
        return true
    }

    fun step(delta: Float) = apply(shown + delta)

    private fun apply(v: Float) {
        val next = ((v.coerceIn(0f, 1f) * 100).roundToInt() / 100f)
        if (next != shown) tick()
        shown = next
        turning = true
        lastTurn = SystemClock.elapsedRealtime()
        set(next)
    }

    companion object {
        const val STEP_PX = 64f
    }
}

@Composable
fun rememberVolumeControl(remote: Remote, id: String, live: Live?): VolumeControl {
    val view = LocalView.current
    val control = remember(id) {
        VolumeControl(
            focus = FocusRequester(),
            get = { remote.device(id)?.state?.volume ?: 0f },
            set = { remote.setVolume(id, it) },
            tick = { view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK) },
        )
    }
    LaunchedEffect(live?.state?.volume) { control.sync() }
    LaunchedEffect(control.lastTurn) {
        if (control.turning) {
            delay(1_200)
            control.turning = false
            control.sync()
        }
    }
    return control
}

// ---------------------------------------------------------------- covers

private val covers = object : LruCache<String, Bitmap>(6 * 1024 * 1024) {
    override fun sizeOf(key: String, value: Bitmap) = value.byteCount
}

@Composable
fun rememberCover(remote: Remote, url: String?): ImageBitmap? {
    val state by produceState<ImageBitmap?>(covers.get(url.orEmpty())?.asImageBitmap(), url) {
        if (url.isNullOrBlank()) {
            value = null
            return@produceState
        }
        covers.get(url)?.let {
            value = it.asImageBitmap()
            return@produceState
        }
        val bmp = withContext(Dispatchers.IO) {
            runCatching {
                val bytes = remote.api.bytes(url) ?: return@runCatching null
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                var sample = 1
                while (bounds.outWidth / (sample * 2) >= 240) sample *= 2
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
            }.getOrNull()
        }
        if (bmp != null) covers.put(url, bmp)
        value = bmp?.asImageBitmap()
    }
    return state
}
