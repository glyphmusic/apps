package app.glyph.wear

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavHostController
import androidx.wear.compose.material3.AppScaffold
import androidx.wear.compose.material3.MaterialTheme
import androidx.wear.compose.material3.TimeText
import androidx.wear.compose.navigation.SwipeDismissableNavHost
import androidx.wear.compose.navigation.composable
import androidx.wear.compose.navigation.rememberSwipeDismissableNavController
import app.glyph.wear.ui.DevicesScreen
import app.glyph.wear.ui.PairScreen
import app.glyph.wear.ui.PlayerScreen
import app.glyph.wear.ui.SettingsScreen
import app.glyph.wear.ui.SignOutScreen
import app.glyph.wear.ui.VolumeScreen
import app.glyph.wear.ui.WelcomeScreen

class MainActivity : ComponentActivity() {
    /** Device the tile asked to open, handled once. */
    private val openDevice = mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        super.onCreate(savedInstanceState)
        openDevice.value = intent?.getStringExtra(EXTRA_DEVICE)
        setContent {
            MaterialTheme {
                GlyphApp(remote, openDevice.value) { openDevice.value = null }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openDevice.value = intent.getStringExtra(EXTRA_DEVICE)
    }

    companion object {
        const val EXTRA_DEVICE = "device"
    }
}

object Routes {
    const val WELCOME = "welcome"
    const val PAIR = "pair"
    const val DEVICES = "devices"
    const val PLAYER = "player/{id}"
    const val VOLUME = "volume/{id}"
    const val SETTINGS = "settings"
    const val SIGN_OUT = "signout"
    fun player(id: String) = "player/$id"
    fun volume(id: String) = "volume/$id"
}

@Composable
fun GlyphApp(remote: Remote, openDevice: String?, onOpened: () -> Unit) {
    val nav = rememberSwipeDismissableNavController()
    val auth by remote.auth.collectAsStateWithLifecycle()
    val signedIn = auth is Auth.SignedIn
    val start = remember { if (remote.auth.value is Auth.SignedIn) Routes.DEVICES else Routes.WELCOME }

    // Sign-in and sign-out swap the whole stack.
    LaunchedEffect(signedIn) {
        val here = nav.currentDestination?.route ?: return@LaunchedEffect
        if (signedIn && here in listOf(Routes.WELCOME, Routes.PAIR)) nav.resetTo(Routes.DEVICES)
        if (!signedIn && auth !is Auth.Pairing && here !in listOf(Routes.WELCOME, Routes.PAIR)) nav.resetTo(Routes.WELCOME)
    }
    LaunchedEffect(openDevice, signedIn) {
        if (openDevice != null && signedIn) {
            remote.select(openDevice)
            if (nav.currentDestination?.route != Routes.PLAYER) nav.navigate(Routes.player(openDevice))
            onOpened()
        }
    }

    AppScaffold(timeText = { TimeText() }) {
        SwipeDismissableNavHost(navController = nav, startDestination = start) {
            composable(Routes.WELCOME) {
                WelcomeScreen(onSignIn = {
                    remote.startPairing()
                    nav.navigate(Routes.PAIR)
                })
            }
            composable(Routes.PAIR) { PairScreen(remote) }
            composable(Routes.DEVICES) {
                DevicesScreen(
                    remote,
                    onOpen = { id ->
                        remote.select(id)
                        nav.navigate(Routes.player(id))
                    },
                    onSettings = { nav.navigate(Routes.SETTINGS) },
                )
            }
            composable(Routes.PLAYER) { entry ->
                val id = entry.arguments?.getString("id").orEmpty()
                PlayerScreen(remote, id, onVolume = { nav.navigate(Routes.volume(id)) }, onBack = { nav.popBackStack() })
            }
            composable(Routes.VOLUME) { entry ->
                VolumeScreen(remote, entry.arguments?.getString("id").orEmpty())
            }
            composable(Routes.SETTINGS) {
                SettingsScreen(remote, onSignOut = { nav.navigate(Routes.SIGN_OUT) })
            }
            composable(Routes.SIGN_OUT) {
                SignOutScreen(
                    onConfirm = { remote.signOut() },
                    onCancel = { nav.popBackStack() },
                )
            }
        }
    }
}

private fun NavHostController.resetTo(route: String) {
    navigate(route) {
        popUpTo(graph.id) { inclusive = true }
        launchSingleTop = true
    }
}
