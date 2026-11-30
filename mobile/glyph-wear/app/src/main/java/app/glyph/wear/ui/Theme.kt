package app.glyph.wear.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.wear.compose.material3.Icon
import androidx.wear.compose.material3.Text
import app.glyph.wear.Problem
import app.glyph.wear.R
import kotlinx.coroutines.launch

// Glyph's look on the watch: the same tokens as glyph-ui/src/app.css and the
// rules in DESIGN.md (flat UI, glow only in the background, rounded-square
// buttons, round play button, no upper-case labels).

object G {
    val bg = Color(0xFF030303)
    val accent = Color(0xFFFF5FD2)
    val onAccent = Color(0xFF0D0D0D)
    val text = Color(0xFFF2F2F2)
    val dim = Color(0xB8F2F2F2)
    val faint = Color(0x8FF2F2F2)
    val ghost = Color(0x38F2F2F2)
    /** Solid panel fill on the black page (no outlines). */
    val panel = Color(0xFF171717)
    val panelPressed = Color(0xFF242424)
    val danger = Color(0xFFFF6B6B)

    val inter = FontFamily(
        Font(R.font.inter_regular, FontWeight.Normal),
        Font(R.font.inter_medium, FontWeight.Medium),
        Font(R.font.inter_semibold, FontWeight.SemiBold),
    )

    /** Corner by height (DESIGN.md): under 28 dp 6, 28-38 8, 40-44 10, 46 and up 12. */
    fun corner(height: Dp): Shape = RoundedCornerShape(
        when {
            height < 28.dp -> 6.dp
            height <= 38.dp -> 8.dp
            height <= 44.dp -> 10.dp
            else -> 12.dp
        }
    )
}

/** Small round watches (about 40 mm, under 210 dp wide) get tighter sizes. */
@Composable
fun isSmallWatch(): Boolean = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp < 210

@Composable
fun GText(
    text: String,
    modifier: Modifier = Modifier,
    size: TextUnit = 13.5.sp,
    weight: FontWeight = FontWeight.Normal,
    color: Color = G.text,
    align: TextAlign = TextAlign.Center,
    maxLines: Int = Int.MAX_VALUE,
    lineHeight: TextUnit = TextUnit.Unspecified,
) {
    Text(
        text = text,
        modifier = modifier,
        color = color,
        textAlign = align,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        style = TextStyle(fontFamily = G.inter, fontSize = size, fontWeight = weight, lineHeight = lineHeight),
    )
}

/** The page: black with a soft pink glow from the top, as on the phone. */
@Composable
fun GlowBackground(strength: Float = 1f, content: @Composable BoxScope.() -> Unit) {
    Box(
        Modifier
            .fillMaxSize()
            .background(G.bg)
    ) {
        Canvas(Modifier.fillMaxSize()) {
            drawRect(
                Brush.radialGradient(
                    0f to G.accent.copy(alpha = 0.20f * strength),
                    0.55f to G.accent.copy(alpha = 0.05f * strength),
                    1f to Color.Transparent,
                    center = Offset(size.width / 2, -size.height * 0.08f),
                    radius = size.width * 0.95f,
                )
            )
        }
        content()
    }
}

/** Press feedback: shrink a little and spring back (DESIGN.md "every press answers"). */
@Composable
private fun Modifier.press(source: MutableInteractionSource): Modifier {
    val pressed by source.collectIsPressedAsState()
    val s = remember { Animatable(1f) }
    LaunchedEffect(pressed) {
        if (pressed) s.animateTo(0.92f, tween(90))
        else s.animateTo(1f, spring(dampingRatio = Spring.DampingRatioMediumBouncy, stiffness = Spring.StiffnessMedium))
    }
    return this.scale(s.value)
}

/** Rounded-square button with an icon and optional label. */
@Composable
fun GButton(
    label: String?,
    @DrawableRes icon: Int?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    height: Dp = 44.dp,
    contentDescription: String? = label,
    enabled: Boolean = true,
) {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val haptic = LocalHapticFeedback.current
    val shape = G.corner(height)
    val bg = when {
        primary -> if (pressed) G.accent.copy(alpha = 0.85f) else G.accent
        else -> if (pressed) G.panelPressed else G.panel
    }
    val fg = if (primary) G.onAccent else G.text
    Row(
        modifier
            .press(source)
            .heightIn(min = height)
            .clip(shape)
            .background(if (enabled) bg else G.panel.copy(alpha = 0.5f))
            .clickable(source, indication = null, enabled = enabled, role = Role.Button) {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick()
            }
            .padding(horizontal = if (label == null) 0.dp else 14.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) {
            Icon(painterResource(icon), contentDescription = if (label == null) contentDescription else null, tint = fg, modifier = Modifier.size(20.dp))
        }
        if (icon != null && label != null) Spacer(Modifier.width(8.dp))
        if (label != null) GText(label, size = 14.sp, weight = FontWeight.Medium, color = fg, maxLines = 1)
    }
}

/** Square icon button (transport controls next to the play button). */
@Composable
fun GIconButton(@DrawableRes icon: Int, description: String, onClick: () -> Unit, size: Dp = 44.dp, iconSize: Dp = 22.dp, modifier: Modifier = Modifier) {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val haptic = LocalHapticFeedback.current
    Box(
        modifier
            .press(source)
            .size(size)
            .clip(G.corner(size))
            .background(if (pressed) G.panelPressed else G.panel)
            .clickable(source, indication = null, role = Role.Button) {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick()
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), contentDescription = description, tint = G.text, modifier = Modifier.size(iconSize))
    }
}

/** The one round button: play / pause, filled pink. */
@Composable
fun PlayButton(playing: Boolean, onClick: () -> Unit, size: Dp = 56.dp, modifier: Modifier = Modifier) {
    val source = remember { MutableInteractionSource() }
    val haptic = LocalHapticFeedback.current
    val pop = remember { Animatable(1f) }
    val scope = rememberCoroutineScope()
    Box(
        modifier
            .press(source)
            .scale(pop.value)
            .size(size)
            .clip(CircleShape)
            .background(G.accent)
            .clickable(source, indication = null, role = Role.Button) {
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                scope.launch {
                    pop.snapTo(0.9f)
                    pop.animateTo(1f, spring(dampingRatio = 0.45f, stiffness = Spring.StiffnessMedium))
                }
                onClick()
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painterResource(if (playing) R.drawable.ic_pause else R.drawable.ic_play),
            contentDescription = stringResource(if (playing) R.string.pause else R.string.play),
            tint = G.onAccent,
            modifier = Modifier.size(size * 0.46f),
        )
    }
}

/** A list row: solid panel, icon, title and a quiet second line. */
@Composable
fun GCard(
    title: String,
    subtitle: String?,
    @DrawableRes icon: Int,
    onClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
    active: Boolean = false,
    muted: Boolean = false,
    subtitleColor: Color = G.faint,
) {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val haptic = LocalHapticFeedback.current
    Row(
        modifier
            .press(source)
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(G.corner(52.dp))
            .background(if (pressed) G.panelPressed else G.panel)
            .clickable(source, indication = null, enabled = onClick != null, role = Role.Button) {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onClick?.invoke()
            }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) {
            Icon(painterResource(icon), contentDescription = null, tint = if (active) G.accent else if (muted) G.faint else G.text, modifier = Modifier.size(20.dp))
        }
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            GText(title, size = 14.sp, weight = FontWeight.Medium, color = if (muted) G.dim else G.text, align = TextAlign.Start, maxLines = 1)
            if (subtitle != null) GText(subtitle, size = 12.sp, color = subtitleColor, align = TextAlign.Start, maxLines = 1)
        }
        if (active) {
            Spacer(Modifier.width(6.dp))
            Box(Modifier.size(7.dp).clip(CircleShape).background(G.accent))
        }
    }
}

/** Errors are a calm card: round alert icon, one plain sentence, details folded, try again. */
@Composable
fun ProblemCard(problem: Problem, detail: String?, onRetry: (() -> Unit)?, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    Column(
        modifier
            .fillMaxWidth()
            .clip(G.corner(60.dp))
            .background(G.panel)
            .padding(horizontal = 12.dp, vertical = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            painterResource(if (problem == Problem.Offline) R.drawable.ic_wifi_off else R.drawable.ic_circle_alert),
            contentDescription = null,
            tint = G.dim,
            modifier = Modifier.size(22.dp),
        )
        Spacer(Modifier.height(6.dp))
        GText(stringResource(problemText(problem)), size = 13.sp, color = G.text, lineHeight = 17.sp)
        if (!detail.isNullOrBlank()) {
            Spacer(Modifier.height(4.dp))
            GText(
                if (open) detail else stringResource(R.string.details),
                size = 11.sp,
                color = G.faint,
                modifier = Modifier.clickable { open = !open }.padding(4.dp),
            )
        }
        if (onRetry != null) {
            Spacer(Modifier.height(6.dp))
            GButton(stringResource(R.string.try_again), R.drawable.ic_refresh_cw, onRetry, primary = true, height = 36.dp)
        }
    }
}

fun problemText(p: Problem) = when (p) {
    Problem.Offline -> R.string.error_offline
    Problem.SignedOut -> R.string.error_signed_out
    Problem.Unavailable -> R.string.error_unavailable
    Problem.RateLimited -> R.string.error_rate_limited
    Problem.Generic -> R.string.error_generic
}

fun platformIcon(platform: String) = when (platform.lowercase()) {
    "android", "ios" -> R.drawable.ic_smartphone
    "macos" -> R.drawable.ic_laptop
    "windows", "linux" -> R.drawable.ic_monitor
    else -> R.drawable.ic_music_2
}
