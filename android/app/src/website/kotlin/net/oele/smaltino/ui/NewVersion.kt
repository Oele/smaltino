package net.oele.smaltino.ui

import net.oele.smaltino.t
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import net.oele.smaltino.Updater

/**
 * A newer version of the app, when the site has one: said on whatever screen is open, in
 * a banner that floats under the screen's title as a card, since the user may be anywhere
 * in the app for hours. "Later" puts it away until the app is opened again or a still newer
 * version comes. It opens out as it comes and folds away as it goes, as every band does.
 *
 * "Install" hands a version fetched ahead to Android at once. One that still has to be
 * fetched shows how far it is, and then "Install now": Android asks only after that is
 * pressed, never by itself (Updater.kt). Pressed, it gives way to "Installing…", with
 * nothing to press or put away, until Android answers: installed, the app is replaced;
 * the question put away, "Install now" stands again; failed, it says so shortly.
 */
@Composable
fun NewVersion(modifier: Modifier = Modifier) {
    val offer by Updater.offer.collectAsStateWithLifecycle()
    val progress by Updater.progress.collectAsStateWithLifecycle()
    val context = LocalContext.current
    var later by rememberSaveable { mutableStateOf<Int?>(null) }
    val state = progress
    // Being fetched ahead, unasked, is not said: the offer stands as it is until it is taken.
    val inSight = (state as? Updater.Progress.Fetching)?.takeIf { it.asked }
    val asking = state is Updater.Progress.Asking
    val underWay = inSight != null || asking
    val newer = when (state) {
        is Updater.Progress.Asking -> state.offer
        else -> inSight?.offer ?: offer?.takeIf { later != it.code }
    }
    // Under the status bar and a screen's own title bar.
    BandOf(newer, modifier.statusBarsPadding().padding(top = UNDER_TITLE, start = Space.m, end = Space.m)) { shown ->
        val failed = (state as? Updater.Progress.Failed)?.takeIf { it.code == shown.code }
        val fetched = (state as? Updater.Progress.Fetched)?.takeIf { it.offer == shown }
        // Asked for before, and fetched since: pressed again, Android asks.
        val installNow = fetched?.asked == true || failed?.kept == true
        val version = "${shown.code} (${shown.name})"
        Banner(
            if (failed != null) Tone.Error else Tone.Info,
            when {
                inSight != null -> t("Fetching the new version of smaltino…")
                // Handed to Android, which asks and then installs: nothing to press until it
                // has answered, so that one press is one installation.
                asking -> t("Installing…")
                failed != null -> failed.why
                installNow -> t("smaltino {name} has been downloaded.", "name" to version)
                else -> t("smaltino {name} is available.", "name" to version)
            },
            Modifier.testTag(
                when {
                    asking -> "new-version-asking"
                    inSight != null -> "new-version-fetching"
                    installNow -> "new-version-fetched"
                    else -> "new-version"
                },
            ),
            icon = if (failed != null) Drawing.Warning else Drawing.Download,
            actions = if (underWay) {
                emptyList()
            } else {
                val label = when {
                    installNow -> t("Install now")
                    failed != null -> t("Try again")
                    else -> t("Install")
                }
                listOf(BannerAction(label, { Updater.take(context, shown) }, main = true))
            },
            onDismiss = if (underWay) null else ({ later = shown.code }),
            dismissLabel = t("Later"),
            busy = underWay,
            done = inSight?.takeIf { it.size > 0 }?.let { (it.done.toFloat() / it.size).coerceIn(0f, 1f) },
            placement = Placement.Floating,
        )
    }
}

/** How far under the status bar the card floats: under a screen's own title bar. */
private val UNDER_TITLE = 68.dp
