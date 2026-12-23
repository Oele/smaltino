package net.oele.smaltino.ui

import net.oele.smaltino.t
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import net.oele.smaltino.Language
import net.oele.smaltino.Updater
import net.oele.smaltino.WhatsNew

/**
 * A newer version of the app, once one is published: said on whatever screen is open, in
 * a banner that floats under the screen's title as a card, since the user may be anywhere
 * in the app for hours. "Later" puts it away until the app is opened again or a still newer
 * version comes. It opens out as it comes and folds away as it goes, as every band does.
 *
 * "Install" hands a version fetched ahead to Android at once. One that still has to be
 * fetched shows how far it is, and then "Install now": Android asks only after that is
 * pressed, never by itself (Updater.kt). Pressed, it gives way to "Installing…", with
 * nothing to press or put away, until Android answers: installed, the app is replaced;
 * the question put away, "Install now" stands again; failed, it says so shortly.
 *
 * "What's new", where version.json says what changed in the versions after this one up to the
 * one offered (WhatsNew.kt), lists that in a sheet ([WhatsNewSheet]): every version skipped
 * too, newest first, in the app's language, with the way to install it at its foot.
 */
@Composable
fun NewVersion(modifier: Modifier = Modifier) {
    val offer by Updater.offer.collectAsStateWithLifecycle()
    val progress by Updater.progress.collectAsStateWithLifecycle()
    val changes by Updater.changes.collectAsStateWithLifecycle()
    val context = LocalContext.current
    var later by rememberSaveable { mutableStateOf<Int?>(null) }
    // The version whose changes are open in the sheet.
    var reading by rememberSaveable { mutableStateOf<Int?>(null) }
    val state = progress
    // Being fetched ahead, unasked, is not said: the offer stands as it is until it is taken.
    val inSight = (state as? Updater.Progress.Fetching)?.takeIf { it.asked }
    val asking = state is Updater.Progress.Asking
    val underWay = inSight != null || asking
    val newer = when (state) {
        is Updater.Progress.Asking -> state.offer
        else -> inSight?.offer ?: offer?.takeIf { later != it.code }
    }
    val versions = remember(changes, newer?.code) {
        newer?.let { WhatsNew.since(changes, Updater.installed, it.code, Language.current) }.orEmpty()
    }
    // Under the status bar and a screen's own title bar.
    BandOf(newer, modifier.statusBarsPadding().padding(top = UNDER_TITLE, start = Space.m, end = Space.m)) { shown ->
        val (failed, installNow, take) = taking(state, shown)
        val version = "${shown.code} (${shown.name})"
        Banner(
            if (failed != null) Tone.Error else Tone.Info,
            when {
                inSight != null -> t("Fetching the new version of Smaltino…")
                // Handed to Android, which asks and then installs: nothing to press until it
                // has answered, so that one press is one installation.
                asking -> t("Installing…")
                failed != null -> failed.why
                installNow -> t("Smaltino {name} has been downloaded.", "name" to version)
                else -> t("Smaltino {name} is available.", "name" to version)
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
                listOfNotNull(
                    BannerAction(t("What's new"), { reading = shown.code }, tag = "new-version-whats-new").takeIf { versions.isNotEmpty() },
                    BannerAction(take, { Updater.take(context, shown) }, main = true),
                )
            },
            onDismiss = if (underWay) null else ({ later = shown.code }),
            dismissLabel = t("Later"),
            busy = underWay,
            done = inSight?.takeIf { it.size > 0 }?.let { (it.done.toFloat() / it.size).coerceIn(0f, 1f) },
            placement = Placement.Floating,
        )
    }
    // (Not where another version is offered meanwhile, or none: its own banner says so.)
    val reached = newer
    if (reached != null && reading == reached.code && !underWay && versions.isNotEmpty()) {
        WhatsNewSheet(
            versions,
            taking(state, reached).take,
            onTake = {
                reading = null
                Updater.take(context, reached)
            },
            onDismiss = { reading = null },
        )
    }
}

/** How the offer of [shown] stands in [state]: why it failed, whether it is "Install now", and what taking it is called. */
private data class Taking(val failed: Updater.Progress.Failed?, val installNow: Boolean, val take: String)

private fun taking(state: Updater.Progress, shown: Updater.Offer): Taking {
    val failed = (state as? Updater.Progress.Failed)?.takeIf { it.code == shown.code }
    val fetched = (state as? Updater.Progress.Fetched)?.takeIf { it.offer == shown }
    // Asked for before, and fetched since: pressed again, Android asks.
    val installNow = fetched?.asked == true || failed?.kept == true
    val take = when {
        installNow -> t("Install now")
        failed != null -> t("Try again")
        else -> t("Install")
    }
    return Taking(failed, installNow, take)
}

/**
 * What changed in [versions] (newest first): under a header for each, its number and day,
 * heard as a heading, a line for each change, as the app's language says it; at the foot the
 * banner's own way to take the version ([take]), which puts the sheet away as it begins.
 */
@Composable
private fun WhatsNewSheet(versions: List<WhatsNew.Version>, take: String, onTake: () -> Unit, onDismiss: () -> Unit) {
    ListSheet(t("What's new"), onDismiss) {
        LazyColumn(Modifier.fillMaxWidth().testTag("whats-new"), contentPadding = PaddingValues(bottom = Space.l)) {
            versions.forEachIndexed { n, version ->
                item(key = "version ${version.build}") {
                    SectionHeader(
                        t("Version {number}, {date}", "number" to version.build, "date" to WhatsNew.dayInFull(version.day)),
                        atTop = n == 0,
                    )
                }
                items(version.changes) { change ->
                    Row(Modifier.fillMaxWidth().padding(start = Space.l, end = Space.l, top = Space.xs, bottom = Space.xs)) {
                        // (A mark the eye goes by; a screen reader reads the change alone.)
                        Text(
                            "•",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(end = Space.s).clearAndSetSemantics {},
                        )
                        Text(change, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                    }
                }
            }
            item(key = "take") {
                val (kept, cut) = keptFromEdge(Modifier.padding(start = Space.l, end = Space.l, top = Space.l))
                Answers(kept) {
                    Button(onClick = onTake, enabled = !cut, modifier = Modifier.testTag("whats-new-take")) { Text(take) }
                }
            }
        }
    }
}

/** How far under the status bar the card floats: under a screen's own title bar. */
private val UNDER_TITLE = 68.dp
