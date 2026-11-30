package app.glyph.wear.tile

import androidx.annotation.DrawableRes
import androidx.wear.protolayout.ActionBuilders
import androidx.wear.protolayout.ColorBuilders.argb
import androidx.wear.protolayout.DimensionBuilders.dp
import androidx.wear.protolayout.DimensionBuilders.expand
import androidx.wear.protolayout.DimensionBuilders.sp
import androidx.wear.protolayout.LayoutElementBuilders
import androidx.wear.protolayout.LayoutElementBuilders.Box
import androidx.wear.protolayout.LayoutElementBuilders.Column
import androidx.wear.protolayout.LayoutElementBuilders.FontStyle
import androidx.wear.protolayout.LayoutElementBuilders.Image
import androidx.wear.protolayout.LayoutElementBuilders.LayoutElement
import androidx.wear.protolayout.LayoutElementBuilders.Row
import androidx.wear.protolayout.LayoutElementBuilders.Spacer
import androidx.wear.protolayout.LayoutElementBuilders.Text
import androidx.wear.protolayout.ModifiersBuilders
import androidx.wear.protolayout.ResourceBuilders
import androidx.wear.protolayout.TimelineBuilders
import androidx.wear.tiles.RequestBuilders
import androidx.wear.tiles.TileBuilders
import androidx.wear.tiles.TileService
import app.glyph.wear.Auth
import app.glyph.wear.Command
import app.glyph.wear.MainActivity
import app.glyph.wear.R
import app.glyph.wear.remote
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.guava.future

/**
 * The Glyph tile: what plays on the last used device, with previous,
 * play / pause and next. Buttons send the command and redraw the tile.
 */
class PlayerTileService : TileService() {
    /** About 40 mm watches: smaller buttons so all three fit. */
    private var small = false
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onDestroy() {
        super.onDestroy()
        scope.cancel()
    }

    override fun onTileRequest(requestParams: RequestBuilders.TileRequest): ListenableFuture<TileBuilders.Tile> = scope.future {
        val remote = applicationContext.remote
        small = requestParams.deviceConfiguration.screenWidthDp < 210
        val root: LayoutElement = if (remote.auth.value !is Auth.SignedIn) {
            message(getString(R.string.tile_sign_in), null)
        } else {
            var id = remote.lastDevice
            val clicked = requestParams.currentState.lastClickableId
            if (id != null && clicked in listOf(TOGGLE, NEXT, PREV)) {
                if (remote.devices.value.list.isEmpty()) remote.pollOnce()
                val playing = remote.device(id)?.state?.playing == true
                val cmd = when (clicked) {
                    NEXT -> Command.Next
                    PREV -> Command.Previous
                    else -> if (playing) Command.Pause else Command.Play
                }
                if (remote.commandNow(id, cmd)) delay(if (cmd == Command.Play || cmd == Command.Pause) 500 else 1_100)
            }
            remote.pollOnce()
            val list = remote.devices.value.list
            if (remote.device(id) == null) id = list.firstOrNull { it.output.online && it.state.playing }?.output?.device?.id
            val live = remote.device(id)
            if (live == null) {
                message(getString(R.string.tile_pick), null)
            } else {
                player(
                    deviceId = live.output.device.id,
                    device = live.output.device.name,
                    title = live.state.track?.title ?: getString(R.string.nothing_playing),
                    artist = live.state.track?.artist.orEmpty(),
                    playing = live.state.playing,
                    status = when {
                        !live.output.online -> getString(R.string.state_offline)
                        !live.state.available -> getString(R.string.state_busy)
                        else -> null
                    },
                )
            }
        }
        TileBuilders.Tile.Builder()
            .setResourcesVersion(RES_VERSION)
            .setFreshnessIntervalMillis(5 * 60_000L)
            .setTileTimeline(TimelineBuilders.Timeline.fromLayoutElement(root))
            .build()
    }

    override fun onTileResourcesRequest(requestParams: RequestBuilders.ResourcesRequest): ListenableFuture<ResourceBuilders.Resources> = scope.future {
        ResourceBuilders.Resources.Builder()
            .setVersion(RES_VERSION)
            .addIdToImageMapping(IMG_PLAY, image(R.drawable.ic_play))
            .addIdToImageMapping(IMG_PAUSE, image(R.drawable.ic_pause))
            .addIdToImageMapping(IMG_NEXT, image(R.drawable.ic_skip_forward))
            .addIdToImageMapping(IMG_PREV, image(R.drawable.ic_skip_back))
            .addIdToImageMapping(IMG_GLYPH, image(R.drawable.ic_glyph))
            .build()
    }

    // ------------------------------------------------------------ layout

    private fun player(deviceId: String, device: String, title: String, artist: String, playing: Boolean, status: String?): LayoutElement {
        val open = launch(deviceId)
        val side = if (small) 38f else 44f
        val play = if (small) 48f else 56f
        val gap = if (small) 8f else 10f
        val info = Column.Builder()
            .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
            .setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(open).build())
            .addContent(text(device, 12f, FAINT, LayoutElementBuilders.FONT_WEIGHT_NORMAL))
            .addContent(Spacer.Builder().setHeight(dp(2f)).build())
            .addContent(text(title, 16f, TEXT, LayoutElementBuilders.FONT_WEIGHT_MEDIUM))
            .apply { if (artist.isNotBlank()) addContent(text(artist, 13f, DIM, LayoutElementBuilders.FONT_WEIGHT_NORMAL)) }
            .build()
        val controls = Row.Builder()
            .setVerticalAlignment(LayoutElementBuilders.VERTICAL_ALIGN_CENTER)
            .addContent(button(IMG_PREV, PREV, side, 20f, PANEL, TEXT, if (small) 8f else 10f))
            .addContent(Spacer.Builder().setWidth(dp(gap)).build())
            .addContent(button(if (playing) IMG_PAUSE else IMG_PLAY, TOGGLE, play, 24f, ACCENT, ON_ACCENT, play / 2))
            .addContent(Spacer.Builder().setWidth(dp(gap)).build())
            .addContent(button(IMG_NEXT, NEXT, side, 20f, PANEL, TEXT, if (small) 8f else 10f))
            .build()
        val column = Column.Builder()
            .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
            .addContent(info)
            .addContent(Spacer.Builder().setHeight(dp(12f)).build())
            .addContent(if (status == null) controls else text(status, 13f, DIM, LayoutElementBuilders.FONT_WEIGHT_MEDIUM))
            .build()
        return page(column)
    }

    private fun message(textValue: String, deviceId: String?): LayoutElement {
        val column = Column.Builder()
            .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
            .setModifiers(ModifiersBuilders.Modifiers.Builder().setClickable(launch(deviceId)).build())
            .addContent(
                Image.Builder().setResourceId(IMG_GLYPH).setWidth(dp(30f)).setHeight(dp(30f))
                    .setColorFilter(LayoutElementBuilders.ColorFilter.Builder().setTint(argb(ACCENT)).build())
                    .build()
            )
            .addContent(Spacer.Builder().setHeight(dp(8f)).build())
            .addContent(text(textValue, 14f, DIM, LayoutElementBuilders.FONT_WEIGHT_NORMAL, maxLines = 3))
            .build()
        return page(column)
    }

    private fun page(content: LayoutElement): LayoutElement = Box.Builder()
        .setWidth(expand())
        .setHeight(expand())
        .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
        .setVerticalAlignment(LayoutElementBuilders.VERTICAL_ALIGN_CENTER)
        .setModifiers(
            ModifiersBuilders.Modifiers.Builder()
                .setPadding(ModifiersBuilders.Padding.Builder().setStart(dp(if (small) 14f else 22f)).setEnd(dp(if (small) 14f else 22f)).build())
                .build()
        )
        .addContent(content)
        .build()

    private fun text(value: String, size: Float, color: Int, weight: Int, maxLines: Int = 1): LayoutElement = Text.Builder()
        .setText(value)
        .setMaxLines(maxLines)
        .setOverflow(LayoutElementBuilders.TEXT_OVERFLOW_ELLIPSIZE)
        .setMultilineAlignment(LayoutElementBuilders.TEXT_ALIGN_CENTER)
        .setFontStyle(FontStyle.Builder().setSize(sp(size)).setColor(argb(color)).setWeight(weight).build())
        .build()

    private fun button(img: String, clickId: String, size: Float, icon: Float, bg: Int, fg: Int, radius: Float): LayoutElement = Box.Builder()
        .setWidth(dp(size))
        .setHeight(dp(size))
        .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
        .setVerticalAlignment(LayoutElementBuilders.VERTICAL_ALIGN_CENTER)
        .setModifiers(
            ModifiersBuilders.Modifiers.Builder()
                .setBackground(
                    ModifiersBuilders.Background.Builder()
                        .setColor(argb(bg))
                        .setCorner(ModifiersBuilders.Corner.Builder().setRadius(dp(radius)).build())
                        .build()
                )
                .setClickable(
                    ModifiersBuilders.Clickable.Builder()
                        .setId(clickId)
                        .setOnClick(ActionBuilders.LoadAction.Builder().build())
                        .build()
                )
                .build()
        )
        .addContent(
            Image.Builder().setResourceId(img).setWidth(dp(icon)).setHeight(dp(icon))
                .setColorFilter(LayoutElementBuilders.ColorFilter.Builder().setTint(argb(fg)).build())
                .build()
        )
        .build()

    private fun launch(deviceId: String?): ModifiersBuilders.Clickable {
        val activity = ActionBuilders.AndroidActivity.Builder()
            .setPackageName(packageName)
            .setClassName(MainActivity::class.java.name)
            .apply {
                if (deviceId != null) addKeyToExtraMapping(MainActivity.EXTRA_DEVICE, ActionBuilders.AndroidStringExtra.Builder().setValue(deviceId).build())
            }
            .build()
        return ModifiersBuilders.Clickable.Builder()
            .setId(OPEN)
            .setOnClick(ActionBuilders.LaunchAction.Builder().setAndroidActivity(activity).build())
            .build()
    }

    private fun image(@DrawableRes res: Int) = ResourceBuilders.ImageResource.Builder()
        .setAndroidResourceByResId(ResourceBuilders.AndroidImageResourceByResId.Builder().setResourceId(res).build())
        .build()

    private companion object {
        const val RES_VERSION = "1"
        const val TOGGLE = "toggle"
        const val NEXT = "next"
        const val PREV = "prev"
        const val OPEN = "open"
        const val IMG_PLAY = "play"
        const val IMG_PAUSE = "pause"
        const val IMG_NEXT = "next"
        const val IMG_PREV = "prev"
        const val IMG_GLYPH = "glyph"

        const val TEXT = 0xFFF2F2F2.toInt()
        const val DIM = 0xB8F2F2F2.toInt()
        const val FAINT = 0x8FF2F2F2.toInt()
        const val PANEL = 0xFF202020.toInt()
        const val ACCENT = 0xFFFF5FD2.toInt()
        const val ON_ACCENT = 0xFF0D0D0D.toInt()
    }
}
