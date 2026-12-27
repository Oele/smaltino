package net.oele.smaltino.ui

import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/*
 * A banner (design step 7): a band of one tone over a list or a conversation, or in the
 * composer's place, that says something that holds for a while (until it changes or is dealt
 * with), with at most two actions. Not for what was just done (the Toast), not for a field's
 * error (ErrorText, States.kt), not for a call (the call bars). The same thing as the web's
 * Banner.tsx and iOS's Banner.swift.
 *
 * Shown inside a Band or BandOf (Moving.kt), which open it out as it comes and fold it away as
 * it goes; a banner whose tone or words change does so in place: its ground cross-fades, its
 * words too, and its height follows.
 */

/** What a banner says, by how much it asks of the user. */
enum class Tone {
    /** Something to know: catching up, someone in a call here, a choice waiting. */
    Info,

    /** Something the user should act on: offline, this device not verified, no recovery. */
    Warning,

    /** Something wrong now: the sync failed, an identity changed since it was verified. */
    Error,
}

/** Where a banner stands. */
enum class Placement {
    /** Under the top bar, over a list or a conversation: full width, no corners. */
    Top,

    /** In the composer's place: its main action filled, as the conversation's own. */
    Foot,

    /** A card that floats over whatever screen is open (the new version). */
    Floating,
}

/** One of a banner's actions: its words, what it does, and whether it is the main one. */
class BannerAction(
    val label: String,
    val onClick: () -> Unit,
    /** The main one stands last, at the end; filled where the banner is in the composer's place. */
    val main: Boolean = false,
    val enabled: Boolean = true,
    /** A test tag of its own, for the tests to find it by. */
    val tag: String? = null,
)

/** A banner's ground, its words' colour and its drawing's, and its actions'. */
class BannerColours(val ground: Color, val ink: Color, val icon: Color, val action: Color)

/** The colours of a tone in the theme now (light, dark or black: black keeps the dark tones on its own surfaces). */
@Composable
fun bannerColours(tone: Tone): BannerColours {
    val scheme = MaterialTheme.colorScheme
    return when (tone) {
        Tone.Info -> BannerColours(scheme.surfaceContainerHigh, scheme.onSurface, scheme.onSurfaceVariant, scheme.primary)
        Tone.Warning -> BannerColours(scheme.primaryContainer, scheme.onPrimaryContainer, scheme.onPrimaryContainer, scheme.onPrimaryContainer)
        Tone.Error -> BannerColours(scheme.errorContainer, scheme.onErrorContainer, scheme.onErrorContainer, scheme.onErrorContainer)
    }
}

/**
 * A banner: [text] (at most two lines, but in the composer's place; the whole of it said to a screen reader), under an
 * optional [title]; a drawing at its start ([icon], or a small spinner while [busy], when
 * its actions wait: a ring that fills as it goes where [done] says how far it is, from 0 to
 * 1); "Not now" ([onDismiss], with [dismissLabel]) and up to two [actions], the way out
 * first and the main one last, at the end. [problem]: what went wrong with the last action,
 * under the words (ErrorText's block).
 *
 * The words and the actions share a line where the words fit on one line beside them, 56 dp
 * high; else the actions take a line of their own under the words, at the end, and where
 * they do not fit on one line either (three in Dutch at a large size of text), as many to a
 * line as fit whole, the main one last, each line at the end. One node to
 * a screen reader, its actions apart, heard as it comes and as its words change (politely:
 * a lost connection is no reason to interrupt). [modifier] is the banner's own, for its tag.
 */
@Composable
fun Banner(
    tone: Tone,
    text: String,
    modifier: Modifier = Modifier,
    title: String? = null,
    icon: Drawing? = null,
    actions: List<BannerAction> = emptyList(),
    onDismiss: (() -> Unit)? = null,
    dismissLabel: String = t("Not now"),
    busy: Boolean = false,
    done: Float? = null,
    problem: String? = null,
    placement: Placement = Placement.Top,
) {
    val colours = bannerColours(tone)
    val change = tween<Color>(Motion.short, easing = Motion.standard)
    val ground by animateColorAsState(colours.ground, change, label = "banner ground")
    val ink by animateColorAsState(colours.ink, change, label = "banner ink")
    val inkOfIcon by animateColorAsState(colours.icon, change, label = "banner icon")
    val inkOfActions by animateColorAsState(colours.action, change, label = "banner actions")
    val floating = placement == Placement.Floating
    Surface(
        color = ground,
        contentColor = ink,
        shape = if (floating) RoundedCornerShape(Radius.m) else RectangleShape,
        shadowElevation = if (floating) Elevation.overlay else 0.dp,
        modifier = modifier
            .fillMaxWidth()
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
    ) {
        BannerLayout(
            Modifier.animateContentSize(tween(Motion.medium, easing = Motion.standard)),
            leading = when {
                busy -> {
                    {
                        Box(Modifier.size(BANNER_ICON), contentAlignment = Alignment.Center) {
                            if (done != null) {
                                CircularProgressIndicator(
                                    progress = { done },
                                    modifier = Modifier.size(SPINNER_SMALL),
                                    strokeWidth = Space.xxs,
                                    color = inkOfIcon,
                                    trackColor = inkOfIcon.copy(alpha = 0.24f),
                                )
                            } else {
                                CircularProgressIndicator(Modifier.size(SPINNER_SMALL), strokeWidth = Space.xxs, color = inkOfIcon)
                            }
                        }
                    }
                }
                icon != null -> {
                    { Icon(icon.image, contentDescription = null, tint = inkOfIcon, modifier = Modifier.size(BANNER_ICON)) }
                }
                else -> null
            },
            words = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.xxs)) {
                    title?.let { Text(it, style = MaterialTheme.typography.titleSmall, color = ink) }
                    // (The words change in place: the old fade as the new come.)
                    Crossfade(text, animationSpec = tween(Motion.short), label = "banner words") { said ->
                        // (In the box's place they say why nothing can be written: all of them.)
                        val most = if (placement == Placement.Foot) Int.MAX_VALUE else lines(2)
                        Text(said, style = MaterialTheme.typography.bodyMedium, color = ink, maxLines = most, overflow = TextOverflow.Ellipsis)
                    }
                    problem?.let { ErrorText(it, Modifier.padding(top = Space.xs)) }
                }
            },
            actions = if (actions.isEmpty() && onDismiss == null) {
                null
            } else {
                {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.End),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        val text = ButtonDefaults.textButtonColors(contentColor = inkOfActions)
                        onDismiss?.let { TextButton(onClick = it, enabled = !busy, colors = text) { Text(dismissLabel) } }
                        for (action in actions.sortedBy { it.main }) {
                            val tagged = action.tag?.let { Modifier.testTag(it) } ?: Modifier
                            if (action.main && placement == Placement.Foot) {
                                Button(onClick = action.onClick, enabled = action.enabled && !busy, modifier = tagged) { Text(action.label) }
                            } else {
                                TextButton(onClick = action.onClick, enabled = action.enabled && !busy, colors = text, modifier = tagged) { Text(action.label) }
                            }
                        }
                    }
                }
            },
        )
    }
}

/** How large a banner's drawing is. */
private val BANNER_ICON = 24.dp

/** A small spinner, in a banner's drawing's place or beside words (States.kt). */
val SPINNER_SMALL = 20.dp

/**
 * A banner's parts in place: the drawing at the start, 16 from the edge and 16 before the
 * words; the actions at the end, 8 from the edge, on the words' line where the words fit on
 * one line beside them, else on a line of their own under them. 8 above and under what is
 * seen: a text button stands 40 high in its 48 to be touched, which reach into that room.
 */
@Composable
private fun BannerLayout(
    modifier: Modifier,
    leading: (@Composable () -> Unit)?,
    words: @Composable () -> Unit,
    actions: (@Composable () -> Unit)?,
) {
    Layout(
        content = {
            leading?.let { Box(Modifier.layoutId("leading")) { it() } }
            Box(Modifier.layoutId("words")) { words() }
            actions?.let { Box(Modifier.layoutId("actions")) { it() } }
        },
        modifier = modifier,
    ) { measurables, constraints ->
        val start = Space.l.roundToPx()
        val end = Space.l.roundToPx()
        val actionsEnd = Space.s.roundToPx()
        val gap = Space.s.roundToPx()
        val edge = Space.s.roundToPx()
        // (The room a 48-dp touch takes beyond its 40 visible, above and under.)
        val reach = Space.xs.roundToPx()
        val oneLine = 56.dp.roundToPx()
        val width = if (constraints.hasBoundedWidth) constraints.maxWidth else constraints.minWidth
        val leadingOne = measurables.firstOrNull { it.layoutId == "leading" }?.measure(Constraints())
        val wordsAt = start + (leadingOne?.let { it.width + Space.l.roundToPx() } ?: 0)
        val wordsMeasurable = measurables.first { it.layoutId == "words" }
        val actionsOne = measurables.firstOrNull { it.layoutId == "actions" }?.measure(Constraints(maxWidth = (width - start - actionsEnd).coerceAtLeast(0)))
        // Beside the words, where those fit on one line there.
        val besideRoom = width - wordsAt - (actionsOne?.let { gap + it.width + actionsEnd } ?: end)
        val beside = actionsOne == null || wordsMeasurable.maxIntrinsicWidth(Constraints.Infinity) <= besideRoom
        val wordsOne = wordsMeasurable.measure(
            Constraints(maxWidth = (if (beside) besideRoom else width - wordsAt - end).coerceAtLeast(0)),
        )
        val height = if (beside) {
            maxOf(wordsOne.height + 2 * edge, leadingOne?.let { it.height + 2 * edge } ?: 0, actionsOne?.let { maxOf(oneLine, it.height + 2 * reach) } ?: 0)
        } else {
            edge + maxOf(wordsOne.height, leadingOne?.height ?: 0) + (edge - reach) + actionsOne!!.height + reach
        }
        layout(width, height) {
            if (beside) {
                leadingOne?.placeRelative(start, (height - leadingOne.height) / 2)
                wordsOne.placeRelative(wordsAt, (height - wordsOne.height) / 2)
                actionsOne?.placeRelative(width - actionsEnd - actionsOne.width, (height - actionsOne.height) / 2)
            } else {
                val top = edge
                val lineHeight = maxOf(wordsOne.height, leadingOne?.height ?: 0)
                // (A drawing in line with the first line of the words.)
                leadingOne?.placeRelative(start, top)
                wordsOne.placeRelative(wordsAt, top)
                actionsOne!!.placeRelative(width - actionsEnd - actionsOne.width, top + lineHeight + (edge - reach))
            }
        }
    }
}
