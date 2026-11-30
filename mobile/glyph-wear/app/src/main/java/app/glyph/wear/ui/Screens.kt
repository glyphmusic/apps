package app.glyph.wear.ui

import android.content.Intent
import android.net.Uri
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.wear.compose.foundation.lazy.ScalingLazyColumn
import androidx.wear.compose.foundation.lazy.rememberScalingLazyListState
import androidx.wear.compose.material3.Icon
import androidx.wear.compose.material3.ListHeader
import androidx.wear.compose.material3.ScreenScaffold
import androidx.wear.remote.interactions.RemoteActivityHelper
import app.glyph.wear.Auth
import app.glyph.wear.BuildConfig
import app.glyph.wear.Live
import app.glyph.wear.R
import app.glyph.wear.Remote
import kotlinx.coroutines.guava.await
import kotlinx.coroutines.launch

// ---------------------------------------------------------------- welcome

@Composable
fun WelcomeScreen(onSignIn: () -> Unit) {
    val small = isSmallWatch()
    ScreenScaffold {
        GlowBackground {
            Column(
                Modifier.fillMaxSize().padding(start = 22.dp, end = 22.dp, top = if (small) 26.dp else 20.dp, bottom = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Icon(painterResource(R.drawable.ic_glyph), contentDescription = null, tint = G.accent, modifier = Modifier.size(if (small) 24.dp else 34.dp))
                Spacer(Modifier.height(if (small) 2.dp else 6.dp))
                GText(stringResource(R.string.app_name), size = if (small) 17.sp else 20.sp, weight = FontWeight.SemiBold)
                Spacer(Modifier.height(if (small) 2.dp else 4.dp))
                GText(stringResource(R.string.welcome_body), size = if (small) 12.sp else 13.sp, color = G.dim, lineHeight = if (small) 15.sp else 17.sp)
                Spacer(Modifier.height(if (small) 8.dp else 12.dp))
                GButton(stringResource(R.string.sign_in), null, onSignIn, primary = true, height = if (small) 40.dp else 44.dp)
            }
        }
    }
}

// ---------------------------------------------------------------- pairing

@Composable
fun PairScreen(remote: Remote) {
    val auth by remote.auth.collectAsStateWithLifecycle()
    val pairing = auth as? Auth.Pairing
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var opened by remember { mutableStateOf(false) }
    val list = rememberScalingLazyListState(initialCenterItemIndex = 0)
    DisposableEffect(Unit) { onDispose { remote.cancelPairing() } }
    val showsCode = pairing?.code != null && !pairing.expired

    ScreenScaffold(scrollState = list) { padding ->
        GlowBackground(strength = 0.7f) {
            // Starts at the top (not centred) so the code is read first and the time stays visible.
            ScalingLazyColumn(
                state = list,
                autoCentering = null,
                contentPadding = PaddingValues(start = 10.dp, end = 10.dp, top = 34.dp, bottom = 40.dp),
                verticalArrangement = Arrangement.spacedBy(
                    if (showsCode) 4.dp else 8.dp,
                    if (showsCode) Alignment.Top else Alignment.CenterVertically,
                ),
                modifier = Modifier.fillMaxSize(),
            ) {
                when {
                    pairing == null || (pairing.code == null && pairing.problem == null) -> item {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Spinner()
                            Spacer(Modifier.height(8.dp))
                            GText(stringResource(R.string.code_loading), size = 13.sp, color = G.dim)
                        }
                    }
                    pairing.problem != null && pairing.code == null -> item {
                        ProblemCard(pairing.problem, pairing.detail, onRetry = { remote.startPairing() })
                    }
                    pairing.expired -> {
                        item { Icon(painterResource(R.drawable.ic_circle_alert), contentDescription = null, tint = G.dim, modifier = Modifier.size(24.dp)) }
                        item { GText(stringResource(R.string.code_expired), size = 14.sp, color = G.text) }
                        item { GButton(stringResource(R.string.new_code), R.drawable.ic_refresh_cw, { remote.startPairing() }, primary = true) }
                    }
                    else -> {
                        item { GText(stringResource(R.string.code_title), size = 13.sp, color = G.dim, modifier = Modifier.padding(horizontal = 18.dp)) }
                        item {
                            GText(
                                pairing.code.orEmpty(),
                                size = 26.sp,
                                weight = FontWeight.SemiBold,
                                color = G.text,
                                maxLines = 1,
                                modifier = Modifier.padding(vertical = 2.dp),
                            )
                        }
                        item { GText(stringResource(R.string.code_hint), size = 12.sp, color = G.faint, lineHeight = 16.sp, modifier = Modifier.padding(horizontal = 10.dp)) }
                        if (pairing.deviceLimit) {
                            item { GText(stringResource(R.string.device_limit), size = 12.sp, color = G.accent, lineHeight = 16.sp) }
                        }
                        if (pairing.problem != null) {
                            item { ProblemCard(pairing.problem, pairing.detail, onRetry = { remote.startPairing() }) }
                        } else {
                            item {
                                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 4.dp)) {
                                    Spinner(size = 14.dp)
                                    Spacer(Modifier.width(8.dp))
                                    GText(stringResource(R.string.code_waiting), size = 12.sp, color = G.dim)
                                }
                            }
                        }
                        if (!pairing.url.isNullOrBlank()) item {
                            GButton(
                                stringResource(if (opened) R.string.opened_on_phone else R.string.open_on_phone),
                                R.drawable.ic_external_link,
                                onClick = {
                                    scope.launch {
                                        // Opens the sign-in page on the paired phone.
                                        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(pairing.url))
                                            .addCategory(Intent.CATEGORY_BROWSABLE)
                                        opened = runCatching { RemoteActivityHelper(context).startRemoteActivity(intent).await() }.isSuccess
                                    }
                                },
                                height = 40.dp,
                                modifier = Modifier.padding(top = 4.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- devices

@Composable
fun DevicesScreen(remote: Remote, onOpen: (String) -> Unit, onSettings: () -> Unit) {
    val devices by remote.devices.collectAsStateWithLifecycle()
    val list = rememberScalingLazyListState()
    ScreenScaffold(scrollState = list) { padding ->
        GlowBackground(strength = 0.6f) {
            ScalingLazyColumn(state = list, contentPadding = padding, modifier = Modifier.fillMaxSize()) {
                item { ListHeader { GText(stringResource(R.string.devices), size = 15.sp, weight = FontWeight.SemiBold) } }
                when {
                    !devices.loaded -> item { Spinner(Modifier.padding(12.dp)) }
                    devices.list.isEmpty() && devices.problem != null -> item {
                        ProblemCard(devices.problem!!, devices.detail, onRetry = { remote.refreshNow() })
                    }
                    devices.list.isEmpty() -> item {
                        Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(horizontal = 8.dp)) {
                            Icon(painterResource(R.drawable.ic_music_2), contentDescription = null, tint = G.faint, modifier = Modifier.size(24.dp))
                            Spacer(Modifier.height(6.dp))
                            GText(stringResource(R.string.no_devices_title), size = 14.sp, weight = FontWeight.Medium)
                            Spacer(Modifier.height(2.dp))
                            GText(stringResource(R.string.no_devices_body), size = 12.sp, color = G.faint, lineHeight = 16.sp)
                        }
                    }
                    else -> {
                        if (devices.problem != null) item {
                            ProblemCard(devices.problem!!, devices.detail, onRetry = { remote.refreshNow() })
                        }
                        devices.list.forEach { live ->
                            item(key = live.output.device.id) { DeviceRow(live) { onOpen(live.output.device.id) } }
                        }
                    }
                }
                item {
                    GCard(
                        title = stringResource(R.string.settings),
                        subtitle = null,
                        icon = R.drawable.ic_settings,
                        onClick = onSettings,
                        modifier = Modifier.padding(top = 6.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun DeviceRow(live: Live, onClick: () -> Unit) {
    val o = live.output
    val s = o.state
    val subtitle = when {
        !o.online -> stringResource(R.string.state_offline)
        !s.available -> stringResource(R.string.state_busy)
        s.track != null && s.playing -> trackLine(s.track.title, s.track.artist)
        s.track != null -> stringResource(R.string.state_paused) + " · " + s.track.title
        else -> stringResource(R.string.state_ready)
    }
    GCard(
        title = o.device.name,
        subtitle = subtitle,
        icon = platformIcon(o.device.platform),
        onClick = onClick,
        active = o.online && s.available && s.playing,
        muted = !o.online || !s.available,
        subtitleColor = if (o.online && s.playing) G.dim else G.faint,
    )
}

private fun trackLine(title: String, artist: String) = if (artist.isBlank()) title else "$title · $artist"

// ---------------------------------------------------------------- settings

@Composable
fun SettingsScreen(remote: Remote, onSignOut: () -> Unit) {
    val auth by remote.auth.collectAsStateWithLifecycle()
    val handle = (auth as? Auth.SignedIn)?.handle.orEmpty()
    val list = rememberScalingLazyListState()
    ScreenScaffold(scrollState = list) { padding ->
        GlowBackground(strength = 0.5f) {
            ScalingLazyColumn(state = list, contentPadding = padding, modifier = Modifier.fillMaxSize()) {
                item { ListHeader { GText(stringResource(R.string.settings), size = 15.sp, weight = FontWeight.SemiBold) } }
                item {
                    GCard(
                        title = stringResource(R.string.signed_in_as, handle),
                        subtitle = stringResource(R.string.account),
                        icon = R.drawable.ic_user_round,
                        onClick = null,
                    )
                }
                item { GCard(title = stringResource(R.string.sign_out), subtitle = null, icon = R.drawable.ic_log_out, onClick = onSignOut) }
                item {
                    GText(
                        stringResource(R.string.version, BuildConfig.VERSION_NAME),
                        size = 11.sp,
                        color = G.faint,
                        modifier = Modifier.padding(top = 8.dp),
                    )
                }
            }
        }
    }
}

@Composable
fun SignOutScreen(onConfirm: () -> Unit, onCancel: () -> Unit) {
    val list = rememberScalingLazyListState()
    ScreenScaffold(scrollState = list) { padding ->
        GlowBackground(strength = 0.4f) {
            ScalingLazyColumn(state = list, contentPadding = padding, modifier = Modifier.fillMaxSize()) {
                item { Icon(painterResource(R.drawable.ic_log_out), contentDescription = null, tint = G.dim, modifier = Modifier.size(24.dp)) }
                item { GText(stringResource(R.string.sign_out_ask), size = 15.sp, weight = FontWeight.SemiBold) }
                item { GText(stringResource(R.string.sign_out_body), size = 12.sp, color = G.faint, lineHeight = 16.sp, modifier = Modifier.padding(horizontal = 12.dp)) }
                item { GButton(stringResource(R.string.yes), R.drawable.ic_check, onConfirm, primary = true, modifier = Modifier.padding(top = 4.dp)) }
                item { GButton(stringResource(R.string.no), null, onCancel) }
            }
        }
    }
}

// ---------------------------------------------------------------- bits

/** Small round spinner (spinners may stay round, DESIGN.md). */
@Composable
fun Spinner(modifier: Modifier = Modifier, size: androidx.compose.ui.unit.Dp = 22.dp) {
    val t = rememberInfiniteTransition(label = "spin")
    val angle by t.animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart), label = "a")
    Canvas(modifier.size(size)) {
        val w = size.toPx() * 0.12f
        drawArc(G.ghost, 0f, 360f, false, style = Stroke(w))
        drawArc(G.accent, angle, 100f, false, style = Stroke(w, cap = StrokeCap.Round))
    }
}

/** A short message that fades in at the bottom and leaves by itself. */
@Composable
fun Notice(text: String?, modifier: Modifier = Modifier) {
    val alpha by animateFloatAsState(if (text != null) 1f else 0f, tween(220), label = "notice")
    var last by remember { mutableStateOf("") }
    if (text != null) last = text
    AnimatedVisibility(text != null, enter = fadeIn(tween(200)), exit = fadeOut(tween(250)), modifier = modifier) {
        Box(
            Modifier
                .padding(horizontal = 34.dp)
                .clip(G.corner(30.dp))
                .background(G.panel)
                .padding(horizontal = 10.dp, vertical = 6.dp)
        ) {
            GText(last, size = 11.5.sp, color = G.text.copy(alpha = alpha), lineHeight = 14.sp, maxLines = 3)
        }
    }
}
