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
 */
@Composable
fun NewVersion(modifier: Modifier = Modifier) {
    val offer by Updater.offer.collectAsStateWithLifecycle()
    val progress by Updater.progress.collectAsStateWithLifecycle()
    val context = LocalContext.current
    var later by rememberSaveable { mutableStateOf<Int?>(null) }
    val underWay = progress is Updater.Progress.Fetching || progress is Updater.Progress.Asking
    val newer = when (val state = progress) {
        is Updater.Progress.Fetching -> state.offer
        is Updater.Progress.Asking -> state.offer
        else -> offer?.takeIf { later != it.code }
    }
    // Under the status bar and a screen's own title bar.
    BandOf(newer, modifier.statusBarsPadding().padding(top = UNDER_TITLE, start = Space.m, end = Space.m)) { shown ->
        val failed = (progress as? Updater.Progress.Failed)?.takeIf { it.code == shown.code }
        Banner(
            if (failed != null) Tone.Error else Tone.Info,
            when (progress) {
                is Updater.Progress.Fetching -> t("Fetching the new version of smaltino…")
                // Fetched and handed to Android, which asks in a moment: nothing to press until
                // it has.
                is Updater.Progress.Asking -> t("Installing: Android asks you to confirm.")
                else -> failed?.why ?: t("A new version of smaltino is ready ({name}).", "name" to shown.name)
            },
            Modifier.testTag(if (progress is Updater.Progress.Asking) "new-version-asking" else "new-version"),
            icon = if (failed != null) Drawing.Warning else Drawing.Download,
            actions = if (underWay) {
                emptyList()
            } else {
                listOf(BannerAction(if (failed != null) t("Try again") else t("Install"), { Updater.take(context, shown) }, main = true))
            },
            onDismiss = if (underWay) null else ({ later = shown.code }),
            dismissLabel = t("Later"),
            busy = underWay,
            placement = Placement.Floating,
        )
    }
}

/** How far under the status bar the card floats: under a screen's own title bar. */
private val UNDER_TITLE = 68.dp
