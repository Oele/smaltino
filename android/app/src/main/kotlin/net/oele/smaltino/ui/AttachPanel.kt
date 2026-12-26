package net.oele.smaltino.ui

import android.net.Uri
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Built
import net.oele.smaltino.t

/*
 * What the plus in the composer opens: a panel from below, as Signal, WhatsApp and Slack
 * have it (asked for on 2026-12-04; .lab/attach/spec.md). At its top, for a new message, the
 * device's photos and videos, the camera before them: several may be chosen, and "Add N" lays
 * them ready with the message as the system's picker does. Drawn up, they fill the panel.
 * Under them, round buttons with their names, four to a row: Gallery (the system's picker of
 * photos and videos), Camera, Video, File, Poll, Location, Formatting. What the + menu did,
 * and nothing more.
 *
 * Which photos, and how, is the build's (Distribution.kt): in the website build the device's
 * recent ones, with Android's permission to read them (RecentPhotos.kt); in Google Play's
 * Android's own photo picker, which needs none (PickedPhotos.kt). Nothing leaves the device
 * unless it is picked and sent. The same on the web (no photos there: a browser cannot see
 * them) and iOS.
 */

/** A tile's side in the strip, and the least one in the grid. */
internal val PANEL_TILE = 96.dp

/** A round button's circle. */
private val ROUND = 56.dp

/**
 * The panel offers photos and other attachments for messages and replies. Editing a message
 * offers text formatting only.
 * [formatting] says whether the formatting bar is open. Each `on…` is one button's; the panel
 * is put away ([onDismiss]) before it is called. [onPhotos] gets what was selected, in the
 * order it was selected.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AttachPanel(
    canAttach: Boolean,
    formatting: Boolean,
    onDismiss: () -> Unit,
    onPhotos: (List<Uri>) -> Unit,
    onGallery: () -> Unit,
    onCamera: () -> Unit,
    onVideo: () -> Unit,
    onFile: () -> Unit,
    onPoll: () -> Unit,
    onLocation: () -> Unit,
    onFormatting: () -> Unit,
) {
    val part = Built.photos.rememberPart(canAttach)
    val photos = canAttach && part.fills
    // (On a low window all of it at once, with the strip: there is no room for the grid.)
    val low = lowWindow()
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = low)
    // With photos the panel reaches to the top of the screen: it opens half way, the strip
    // and the buttons in sight, and drawn up the strip is a grid.
    val high = photos && !low
    val grid = high && sheet.targetValue == SheetValue.Expanded
    // Allowed while it was open, it was as high as it needed: back to half way.
    LaunchedEffect(photos) {
        if (photos && sheet.currentValue == SheetValue.Expanded && sheet.hasPartiallyExpandedState) {
            runCatching { sheet.partialExpand() }
        }
    }
    val add = { picked: List<Uri> ->
        onDismiss()
        onPhotos(picked)
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
        modifier = Modifier.semantics { paneTitle = t("Attach") }.testTag("attach-panel"),
    ) {
        Column(
            (if (high) Modifier.fillMaxHeight() else Modifier.verticalScroll(rememberScrollState()))
                .fillMaxWidth()
                .padding(bottom = Space.l),
        ) {
            if (canAttach) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = ROUND).padding(start = Space.l, end = Space.l),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        t("Photos & videos"),
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f).semantics { heading() },
                    )
                    val chosen = part.chosen
                    AnimatedVisibility(chosen.isNotEmpty(), enter = fadeIn() + scaleIn(), exit = fadeOut() + scaleOut()) {
                        // The button's own content rather than Material's text slot, whose words
                        // are not in what TalkBack (and a test) reads of the button.
                        ExtendedFloatingActionButton(
                            onClick = { add(part.chosen) },
                            modifier = Modifier.testTag("recent-add"),
                        ) {
                            Icon(Drawing.Plus.image, contentDescription = null, modifier = Modifier.size(24.dp))
                            Spacer(Modifier.width(Space.m))
                            // (While it goes, the last one let go of was one.)
                            Text(t("Add {count}", "count" to chosen.size.coerceAtLeast(1)))
                        }
                    }
                }
                val camera = @Composable { modifier: Modifier ->
                    PanelTile(Drawing.Photo, t("Take a photo"), modifier.testTag("recent-camera")) {
                        onDismiss()
                        onCamera()
                    }
                }
                with(part) {
                    Show(
                        grid,
                        camera,
                        add,
                        gallery = {
                            onDismiss()
                            onGallery()
                        },
                    )
                }
                Spacer(Modifier.height(Space.l))
            }
            RoundButtons(canAttach, formatting, onDismiss, onGallery, onCamera, onVideo, onFile, onPoll, onLocation, onFormatting)
            if (high && !grid) Spacer(Modifier.weight(1f))
        }
    }
}

/**
 * The round buttons, four to a row, in the order of the spec; only Formatting when editing. In
 * one row where the panel is wide enough (a tablet, a device held sideways). At
 * an accessibility size of text (LargeText.kt) as many to a row as fit with their names whole,
 * and at least two, each then at most half of it: a quarter of the width broke their names
 * ("Formatt", "ing", "Galler", "y" at 2.0). As the web's panel has it.
 */
@Composable
internal fun ColumnScope.RoundButtons(
    canAttach: Boolean,
    formatting: Boolean,
    onDismiss: () -> Unit,
    onGallery: () -> Unit,
    onCamera: () -> Unit,
    onVideo: () -> Unit,
    onFile: () -> Unit,
    onPoll: () -> Unit,
    onLocation: () -> Unit,
    onFormatting: () -> Unit,
) {
    // (`on` is null for a button that switches nothing.)
    data class Round(val drawing: Drawing, val label: String, val tag: String, val on: Boolean?, val act: () -> Unit)
    val all = buildList {
        if (canAttach) {
            add(Round(Drawing.Gallery, t("Gallery"), "attach-gallery", null, onGallery))
            add(Round(Drawing.Photo, t("Camera"), "attach-photo", null, onCamera))
            add(Round(Drawing.Call, t("Video"), "attach-video", null, onVideo))
            add(Round(Drawing.File, t("File"), "attach-files", null, onFile))
            add(Round(Drawing.Poll, t("Poll"), "attach-poll", null, onPoll))
            add(Round(Drawing.Place, t("Location"), "attach-location", null, onLocation))
        }
        add(Round(Drawing.Format, t("Formatting"), "attach-formatting", formatting, onFormatting))
    }
    @Composable
    fun rows(perRow: Int) {
        for (row in all.chunked(perRow)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = Space.s, vertical = Space.xs)) {
                for (one in row) {
                    // (Kept from the edge of the screen while the panel is halfway.)
                    val (kept, cut) = keptFromEdge(Modifier.weight(1f).testTag(one.tag))
                    RoundButton(
                        one.drawing,
                        one.label,
                        one.on,
                        kept,
                        onClick = {
                            onDismiss()
                            one.act()
                        }.takeUnless { cut },
                    )
                }
                // (A short last row keeps the places of a full one.)
                repeat(perRow - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
    if (!largeText) {
        // (All in one row where the panel is as wide as a sheet gets.)
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val oneRow = all.size > PER_ROW && maxWidth >= ROUND_WIDE * all.size
            Column { rows(if (oneRow) all.size else PER_ROW) }
        }
        return
    }
    // At an accessibility size: as many to a row as the widest of their names, with the room
    // around it, fits, and two at least.
    val measurer = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelMedium
    val density = LocalDensity.current
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val perRow = with(density) {
            val line = constraints.maxWidth - (Space.s * 2).roundToPx()
            val widest = all.maxOf { measurer.measure(it.label, style, maxLines = 1).size.width } + (Space.xs * 2).roundToPx()
            (line / maxOf(widest, ROUND.roundToPx())).coerceIn(2, PER_ROW)
        }
        Column { rows(perRow) }
    }
}

private const val PER_ROW = 4

/** What a round button with its name takes at least, where all of them stand in one row. */
private val ROUND_WIDE = 88.dp

/**
 * One round button: its drawing on a tonal circle, its name under it, the two one thing to
 * touch. [on] is for what is switched on (the formatting bar, while it is open): the circle
 * is then filled, and a screen reader hears it as chosen. Without [onClick] it is shown as it
 * stands and cannot be touched (one of the attach panel's, cut off by the edge of the screen
 * while the panel is halfway: [keptFromEdge]).
 */
@Composable
internal fun RoundButton(drawing: Drawing, label: String, switched: Boolean?, modifier: Modifier, onClick: (() -> Unit)?) {
    val scheme = MaterialTheme.colorScheme
    val on = switched == true
    Column(
        modifier
            .clip(RoundedCornerShape(Radius.l))
            .then(
                if (onClick != null) {
                    Modifier.clickable(role = Role.Button, onClick = onClick)
                } else {
                    Modifier.semantics(mergeDescendants = true) { role = Role.Button }
                },
            )
            .then(if (switched != null) Modifier.semantics { selected = on } else Modifier)
            .padding(vertical = Space.s),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        Box(
            Modifier.size(ROUND).background(if (on) scheme.primary else scheme.secondaryContainer, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                drawing.image,
                contentDescription = null,
                tint = if (on) scheme.onPrimary else scheme.onSecondaryContainer,
                modifier = Modifier.size(24.dp),
            )
        }
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            color = scheme.onSurface,
            textAlign = TextAlign.Center,
            maxLines = lines(2),
            modifier = Modifier.padding(horizontal = Space.xs),
        )
    }
}

/**
 * Where there are no photos to show: the [camera]'s tile, and beside it what [label] says of
 * them (none yet while Android asks). The camera's stays square; the other grows with its text.
 */
@Composable
internal fun PhotoPromptRow(camera: @Composable (Modifier) -> Unit, label: String?, tag: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Space.l),
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        camera(Modifier.size(PANEL_TILE))
        if (label != null) {
            PanelTile(
                Drawing.Gallery,
                label,
                Modifier.weight(1f).heightIn(min = PANEL_TILE).testTag(tag),
                words = true,
                maxLines = lines(3),
                onClick = onClick,
            )
        }
    }
}

/**
 * A tile in the strip or the grid that is not a photo: the camera, the way to allow the
 * photos, the way to choose more. Its drawing alone with [label] as its name, or with
 * [words] its drawing over its label, on [maxLines] at most.
 */
@Composable
internal fun PanelTile(
    drawing: Drawing,
    label: String,
    modifier: Modifier,
    words: Boolean = false,
    maxLines: Int = 3,
    onClick: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier
            .clip(RoundedCornerShape(Radius.s))
            .background(scheme.surfaceContainerHighest)
            .clickable(role = Role.Button, onClick = onClick)
            .then(if (words) Modifier else Modifier.semantics { contentDescription = label })
            .padding(Space.s),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.xs, Alignment.CenterVertically),
    ) {
        Icon(drawing.image, contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
        if (words) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = scheme.onSurface, textAlign = TextAlign.Center, maxLines = maxLines)
        }
    }
}
