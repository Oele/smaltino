package net.oele.smaltino.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutModifier
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Client

/*
 * One row of a list, the same wherever there is a list: Material 3's list item, by the
 * design's measures (Tokens.kt). Something at its start (a picture, a drawing, a box to tick,
 * a thumbnail, a reaction, or nothing), a headline of one line (bodyLarge), up to two lines
 * under it (bodyMedium, on-surface-variant), and something at its end (a time and a badge, a
 * control, a chevron, or nothing); 16 dp at its sides and between its parts. Three heights: two
 * lines (72 dp, a picture of 40), one line (56, 40), and compact (48, 36) for dialogs,
 * sheets and menus. Lit when touched (Material's ripple) or chosen, in its own shape: inset
 * 4 dp from its sides with round corners (as the room list has it), or across its whole width.
 *
 * A row of what can be done (leave, remove, ban, delete) that cannot be undone, or takes the
 * user or someone out, is in the error colour, its words and its drawing: the same on a menu
 * and on a page.
 *
 * A setting is a row too: a switch at its end that the whole row turns, its words wrapping
 * where they are long (what the setting means as it stands), as Android's own settings have
 * them; and so is a choice in a form (a box to tick, one of a few), whose words are not cut
 * short either.
 *
 * At the accessibility sizes of text (LargeText.kt) its words wrap, as many lines as they
 * need, rather than being cut short; the lines under the headline of a row whose words are a
 * preview of what was said ([preview]: a room's last message, a thread) keep three lines each
 * there; a control at its end (a button), or what is known of it there (a time and a badge, a
 * role), that would leave its words too little room stands under them; and a setting's switch
 * stands under them always, its words the whole width. Below those sizes its lines are as said
 * above.
 *
 * Its own Row rather than Material's ListItem: ListItem holds a one-line row to 56 dp and
 * so has no compact row of 48, paints a ground of its own that is the wrong one inside a
 * dialog, takes no part in being touched (its highlight is whatever is put around it), and
 * cannot have a box to tick that the whole row ticks as one node.
 */

/** How tall a row is at least, and how large its picture. */
enum class RowDensity(val height: Dp, val picture: Dp) {
    /** A headline and a line under it: a room and what was said last, someone and their address. */
    TwoLine(72.dp, 40.dp),

    /** A headline alone, on a page. */
    OneLine(56.dp, 40.dp),

    /** A headline alone, in a dialog, a sheet or a menu, where rows stand closer. */
    Compact(48.dp, 36.dp),
    ;

    /** Where a row's words begin, from where its picture does: for what is shown under a row, in line with them. */
    val words: Dp get() = picture + Space.l
}

/** Where a row lights up as it is touched or chosen. */
enum class RowHighlight {
    /** Inside it, 4 dp from its sides, with round corners ([Radius.l]): as the room list has it. */
    Inset,

    /** Across its whole width, square: for rows that touch the edge of what holds them. */
    Bleed,
}

/** What stands at the start of a row. */
sealed interface Leading {
    data object None : Leading

    /** Someone's or a room's picture, as large as the row's density has it ([Avatar]). */
    class Picture(val client: Client, val id: String, val url: String?, val name: String) : Leading

    /** A drawing, 24 dp, in the on-surface-variant. */
    class Icon(val drawing: Drawing) : Leading

    /** A box to tick: a touch anywhere on the row ticks it, and the row is the checkbox to a screen reader. */
    class Check(val checked: Boolean, val onChange: (Boolean) -> Unit) : Leading

    /**
     * One of a few to choose: a touch anywhere on the row chooses it. Without [onSelect] it is
     * shown as it stands and cannot be touched (a row of a sheet that the edge of the screen
     * cuts off: [SheetChoice]).
     */
    class Radio(val selected: Boolean, val onSelect: (() -> Unit)?) : Leading

    /**
     * A reaction (an emoji, or the picture of one of a room's own), as large as a picture is at
     * the row's density and where a picture stands: who gave which, in "All" of who reacted.
     * [content] draws it at the size it is given.
     */
    class Reaction(val content: @Composable (Dp) -> Unit) : Leading

    /** A small picture of what the row is (a file), [size] square, with a thumbnail's corners ([Radius.s]). */
    class Thumbnail(val content: @Composable () -> Unit) : Leading {
        companion object {
            /** How large a thumbnail is: a row's words begin [Space.l] after it. */
            val size: Dp = 56.dp
        }
    }
}

/** What stands at the end of a row. */
sealed interface Trailing {
    data object None : Trailing

    /** What is known of it, small: a time or a mark ("Admin"), and a badge under it. */
    class Meta(val text: String? = null, val badge: (@Composable () -> Unit)? = null) : Trailing

    /** Something to be done with it there and then: a button. A touch on it is its own, not the row's. */
    class Control(val content: @Composable () -> Unit) : Trailing

    /**
     * A setting's switch: a touch anywhere on the row turns it, and the row is the switch to a
     * screen reader, saying what it is, what that means, and whether it is on.
     */
    class Switch(val on: Boolean, val onChange: (Boolean) -> Unit) : Trailing

    /**
     * A box to tick at the end, where the start has a picture (something allowed, among
     * others): a touch anywhere on the row ticks it, as one at the start is.
     */
    class Check(val checked: Boolean, val onChange: (Boolean) -> Unit) : Trailing

    /**
     * That a touch leads further, to a page behind it; with [aside], what is known of that page
     * before it, small ("2 banned").
     */
    class Chevron(val aside: String? = null) : Trailing
}

/**
 * A line of its own under a row's headline, before what is under it: a drawing of 16 and a
 * word, in a colour of their own (whether a device is verified, green or red).
 */
class RowMark(val drawing: Drawing, val text: String, val color: Color)

/**
 * One row of a list (see the top of this file). Touched with [onClick] (and held, with
 * [onLongClick]) where it is given, or ticked or chosen where [leading] is a box or a
 * choice, or turned or ticked where [trailing] is a switch or a box; either way the row is
 * one node to a screen reader, saying all its words, with the role of what it does. A
 * [Trailing.Control] stays a node and a touch of its own.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ListRow(
    headline: String,
    modifier: Modifier = Modifier,
    supporting: String? = null,
    leading: Leading = Leading.None,
    trailing: Trailing = Trailing.None,
    /** A line under the headline, before [supporting]: see [RowMark]. */
    mark: RowMark? = null,
    density: RowDensity = if (supporting == null && mark == null) RowDensity.OneLine else RowDensity.TwoLine,
    highlight: RowHighlight = RowHighlight.Inset,
    /** How many lines [supporting] may take: one or two. */
    supportingLines: Int = 1,
    /**
     * Its words wrap rather than being cut short, the headline and [supporting], as many lines
     * as they take: a setting and what it means, a choice in a form, which say it in full.
     * What stands at its start and end stays in the middle of them, as in Android's settings.
     */
    wrap: Boolean = false,
    /**
     * The lines under the headline are a preview of what was said (a room's last message, a
     * thread and its latest answer): at the accessibility sizes of text they keep a limit, of
     * three lines each, where all else in the row wraps. When it was said ([Trailing.Meta])
     * stands on the headline's line.
     */
    preview: Boolean = false,
    /**
     * A further line under [supporting], cut short on its own (a public room's topic, under
     * how many are in it and its address): the row is then of three lines, as with two of
     * [supporting], and neither of the two can push the other out.
     */
    thirdLine: String? = null,
    /**
     * The headline in weight 600: a room in which something waits to be read, as all three
     * apps have it.
     */
    emphasized: Boolean = false,
    /** Chosen, as one is among several: lit in the secondary container. */
    selected: Boolean = false,
    /**
     * What it does cannot be undone, or takes the user or someone out (leave, remove, ban,
     * delete): its headline and its drawing in the error colour.
     */
    danger: Boolean = false,
    /** Whether it can be touched now: if not, it is drawn faded, as Material has what is disabled. */
    enabled: Boolean = true,
    onClickLabel: String? = null,
    onLongClick: (() -> Unit)? = null,
    onLongClickLabel: String? = null,
    onClick: (() -> Unit)? = null,
) {
    val inset = highlight == RowHighlight.Inset
    val shape = if (inset) RoundedCornerShape(Radius.l) else RectangleShape
    val around = if (inset) Space.xs else 0.dp
    val acting = when {
        leading is Leading.Check -> Modifier.toggleable(leading.checked, enabled = enabled, role = Role.Checkbox, onValueChange = leading.onChange)
        leading is Leading.Radio && leading.onSelect != null ->
            Modifier.selectable(leading.selected, enabled = enabled, role = Role.RadioButton, onClick = leading.onSelect)
        // Not touched now, but still read as the choice it is, and whether it holds.
        leading is Leading.Radio -> Modifier.semantics(mergeDescendants = true) {
            this.selected = leading.selected
            role = Role.RadioButton
        }
        trailing is Trailing.Switch -> Modifier.toggleable(trailing.on, enabled = enabled, role = Role.Switch, onValueChange = trailing.onChange)
        trailing is Trailing.Check -> Modifier.toggleable(trailing.checked, enabled = enabled, role = Role.Checkbox, onValueChange = trailing.onChange)
        onClick != null || onLongClick != null -> Modifier.combinedClickable(
            enabled = enabled,
            onClickLabel = onClickLabel,
            role = Role.Button,
            onLongClick = onLongClick,
            onLongClickLabel = onLongClickLabel,
            onClick = onClick ?: {},
        )
        // Not touched, but still read as one: its words together.
        else -> Modifier.semantics(mergeDescendants = true) {}
    }
    // Three lines, as Material has them: two of [supporting], or a third under it, or a mark
    // over it. (Words that wrap stay in the middle, however many lines they take.)
    val tall = !wrap && supporting != null && (supportingLines > 1 || thirdLine != null || mark != null)
    // Faded where it cannot be touched (Material's 38%).
    fun faded(colour: Color) = if (enabled) colour else colour.copy(alpha = DISABLED)
    // At an accessibility size of text, its words wrap: all the lines they need, or three of a
    // preview under the headline.
    val large = largeText
    val underLarge = if (preview) PREVIEW_LINES else Int.MAX_VALUE
    Row(
        modifier
            .fillMaxWidth()
            .padding(horizontal = around)
            .clip(shape)
            .then(if (selected) Modifier.background(MaterialTheme.colorScheme.secondaryContainer) else Modifier)
            .then(acting)
            .then(if (selected && leading !is Leading.Radio) Modifier.semantics { this.selected = true } else Modifier)
            .heightIn(min = density.height)
            .padding(horizontal = Space.l - around, vertical = if (density == RowDensity.Compact) Space.xs else Space.s),
        // (Material's rows of three lines keep their start and end at the top.)
        verticalAlignment = if (tall) Alignment.Top else Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.l),
    ) {
        Lead(leading, density, danger, enabled)
        val words: @Composable (Modifier) -> Unit = { place ->
            Column(
                place.then(
                    when {
                        tall -> Modifier.padding(top = Space.xs)
                        // (12 above and under words of several lines, with the row's own 8.)
                        wrap -> Modifier.padding(vertical = Space.xs)
                        else -> Modifier
                    },
                ),
            ) {
                Text(
                    headline,
                    style = MaterialTheme.typography.bodyLarge,
                    color = faded(
                        when {
                            danger -> MaterialTheme.colorScheme.error
                            selected -> MaterialTheme.colorScheme.onSecondaryContainer
                            else -> MaterialTheme.colorScheme.onSurface
                        },
                    ),
                    fontWeight = if (emphasized) FontWeight.SemiBold else null,
                    maxLines = if (wrap || large) Int.MAX_VALUE else 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (mark != null) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
                        Icon(mark.drawing.image, contentDescription = null, tint = faded(mark.color), modifier = Modifier.size(MARK))
                        Text(mark.text, style = MaterialTheme.typography.bodyMedium, color = faded(mark.color), maxLines = lines(1), overflow = TextOverflow.Ellipsis)
                    }
                }
                if (supporting != null) {
                    // In a switch's row, a command named in its words keeps its slash where
                    // they wrap ([commandsKeptWhole]); TalkBack still reads them as written.
                    val shown = if (trailing is Trailing.Switch) commandsKeptWhole(supporting) else supporting
                    Text(
                        shown,
                        style = MaterialTheme.typography.bodyMedium,
                        color = faded(MaterialTheme.colorScheme.onSurfaceVariant),
                        modifier = (if (preview) Modifier.then(NoLeastWidth) else Modifier)
                            .then(if (shown != supporting) Modifier.semantics { text = AnnotatedString(supporting) } else Modifier),
                        maxLines = when {
                            wrap -> Int.MAX_VALUE
                            large -> underLarge
                            thirdLine != null -> 1
                            else -> supportingLines.coerceIn(1, 2)
                        },
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (thirdLine != null) {
                        Text(
                            thirdLine,
                            style = MaterialTheme.typography.bodyMedium,
                            color = faded(MaterialTheme.colorScheme.onSurfaceVariant),
                            modifier = if (preview) Modifier.then(NoLeastWidth) else Modifier,
                            maxLines = if (large) underLarge else 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        if (large && (trailing is Trailing.Control || trailing is Trailing.Meta || trailing is Trailing.Switch)) {
            // At an accessibility size of text, a control at its end, or what is known of it
            // there (a time and a badge, a role), that would leave its words too little room
            // stands under them (see [BesideOrUnder]); a setting's switch always does, its words
            // the whole width (the owner's choice, 2026-12-11, as the web and iOS have it): beside
            // it, words that fitted stood in a narrow column, and one row's switch beside its
            // words where the next one's stood under them.
            BesideOrUnder(
                Modifier.weight(1f),
                top = tall || (preview && trailing is Trailing.Meta),
                words = { words(Modifier) },
                control = { Box { End(trailing, enabled) } },
                under = trailing is Trailing.Switch,
            )
        } else if (preview && trailing is Trailing.Meta) {
            // The time on the headline's line, with a badge under it or without; the words stand
            // where they do without it, so that a row's name does not move as a badge comes.
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(Space.l)) {
                words(Modifier.weight(1f).alignByBaseline())
                Box(Modifier.alignByBaseline()) { End(trailing, enabled, hanging = true) }
            }
        } else {
            words(Modifier.weight(1f))
            End(trailing, enabled)
        }
    }
}

/**
 * At an accessibility size of text: a row's [words] and the [control] at its end (a button,
 * or what is known of it: a time and a badge, a role), beside each other as at the usual
 * sizes where that leaves the words room for the longest of them, and otherwise the control
 * under the words, [Space.s] under them, where they begin. A button of words is as wide as
 * its words: beside a row's, it left them a letter or two to a line ("2 device s select ed",
 * beside "Sign out 2 devices"); a room's time grows with the text too. A drawing or a small
 * button stays beside them. [top]: the two at the top of the row, as in a row of three lines,
 * rather than in the middle of each other. [under]: the control under the words always, the
 * words the whole width (a setting's switch). (Also a ring's two answers, beside or under who
 * is calling: Calls.kt; and a sound's "Save", beside or under its name: Sounds.kt.)
 */
@Composable
internal fun BesideOrUnder(
    modifier: Modifier,
    top: Boolean,
    words: @Composable () -> Unit,
    control: @Composable () -> Unit,
    /** Between the words and the control beside them: a row's [Space.l]. */
    gap: Dp = Space.l,
    under: Boolean = false,
) {
    Layout(contents = listOf(words, control), modifier = modifier) { (said, done), constraints ->
        val text = said.single()
        val button = done.single()
        val gap = gap.roundToPx()
        val width = if (constraints.hasBoundedWidth) constraints.maxWidth else text.maxIntrinsicWidth(Constraints.Infinity) + gap + button.maxIntrinsicWidth(Constraints.Infinity)
        val end = button.measure(Constraints(maxWidth = width))
        val room = width - end.width - gap
        if (!under && room >= text.minIntrinsicWidth(Constraints.Infinity)) {
            val beside = text.measure(Constraints(minWidth = room, maxWidth = room))
            val height = maxOf(beside.height, end.height).coerceIn(constraints.minHeight, constraints.maxHeight)
            layout(width, height) {
                beside.placeRelative(0, if (top) 0 else (height - beside.height) / 2)
                end.placeRelative(width - end.width, if (top) 0 else (height - end.height) / 2)
            }
        } else {
            val over = text.measure(Constraints(minWidth = width, maxWidth = width))
            val between = Space.s.roundToPx()
            val height = (over.height + between + end.height).coerceIn(constraints.minHeight, constraints.maxHeight)
            layout(width, height) {
                over.placeRelative(0, 0)
                end.placeRelative(0, over.height + between)
            }
        }
    }
}

@Composable
private fun Lead(leading: Leading, density: RowDensity, danger: Boolean, enabled: Boolean) {
    when (leading) {
        Leading.None -> Unit
        is Leading.Picture -> Avatar(leading.client, leading.id, leading.url, leading.name, density.picture)
        is Leading.Icon -> Icon(
            leading.drawing.image,
            contentDescription = null,
            tint = (if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
                .let { if (enabled) it else it.copy(alpha = DISABLED) },
            modifier = Modifier.size(ICON),
        )
        // (Drawn only: the row is what is ticked or chosen.)
        is Leading.Check -> Checkbox(leading.checked, onCheckedChange = null, enabled = enabled)
        is Leading.Radio -> RadioButton(leading.selected, onClick = null, enabled = enabled)
        is Leading.Reaction -> Box(Modifier.size(density.picture), contentAlignment = Alignment.Center) { leading.content(density.picture) }
        is Leading.Thumbnail -> Box(Modifier.size(Leading.Thumbnail.size).clip(RoundedCornerShape(Radius.s))) { leading.content() }
    }
}

/** [hanging]: a badge under a time takes no height of its own (its width it does). */
@Composable
private fun End(trailing: Trailing, enabled: Boolean, hanging: Boolean = false) {
    when (trailing) {
        Trailing.None -> Unit
        is Trailing.Meta -> Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(Space.xs)) {
            trailing.text?.let {
                Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
            trailing.badge?.let { badge ->
                val under = Modifier.layout { measurable, constraints ->
                    val drawn = measurable.measure(constraints)
                    layout(drawn.width, if (hanging) 0 else drawn.height) { drawn.placeRelative(0, 0) }
                }
                Box(under) { badge() }
            }
        }
        is Trailing.Control -> trailing.content()
        // (Drawn only, as a box at the start is: the row is what is turned or ticked.)
        is Trailing.Switch -> Switch(trailing.on, onCheckedChange = null, enabled = enabled, modifier = Modifier.testTag("row-switch"))
        is Trailing.Check -> Checkbox(trailing.checked, onCheckedChange = null, enabled = enabled)
        is Trailing.Chevron -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
            trailing.aside?.let {
                Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
            Icon(
                Drawing.Onward.image,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                // (Pointing on, which is to the left where words are written from the right.)
                modifier = Modifier.size(ICON).scale(scaleX = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1f else 1f, scaleY = 1f),
            )
        }
    }
}

/**
 * For a row or a section's header in something with padding of its own at its sides (a
 * dialog, a page of fields, a card): it reaches out over that padding by its own ([Space.l])
 * on either side, so that its picture and words line up with what else is there, and its
 * highlight lies around them as a list's does. (It is measured that much wider than it is
 * let be, and Compose centres it over its place; a touch on the part that lies over the
 * padding is the row's.)
 */
fun Modifier.outset(): Modifier = layout { measurable, constraints ->
    if (!constraints.hasBoundedWidth) {
        val placeable = measurable.measure(constraints)
        return@layout layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }
    val width = constraints.maxWidth + (Space.l * 2).roundToPx()
    val placeable = measurable.measure(constraints.copy(minWidth = width, maxWidth = width))
    layout(placeable.width, placeable.height) { placeable.place(0, 0) }
}

/** A command named in words ("/confetti"), after a space. */
private val COMMAND = Regex("""(?<=\s)/(?=\p{L})""")

/**
 * Words as they are drawn under a switch's headline: a command named in them keeps its slash,
 * a line may end before it (a zero-width space) and not between the slash and its name (a
 * word joiner). Android's line breaking otherwise ended a line after the slash, which then
 * stood alone at the line's end in a narrow column or at a large size of text (LargeTextTest).
 * Only for words that are drawn: the row's semantics keep them as they are written. As on iOS.
 */
internal fun commandsKeptWhole(words: String): String = words.replace(COMMAND, "\u200B/\u2060")

/**
 * Words that may break anywhere, as a preview of what was said, which keeps three lines at
 * the accessibility sizes, does where it must (an address, a link): no least width of their
 * own, so that they do not send what stands at the row's end under the row's words
 * ([BesideOrUnder] measures the longest word of them), as the web's preview has none either
 * (`overflow-wrap: anywhere`).
 */
private object NoLeastWidth : LayoutModifier {
    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val placeable = measurable.measure(constraints)
        return layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }

    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurable: IntrinsicMeasurable, height: Int): Int = 0
}

/** A drawing at a row's start or end. */
private val ICON = 24.dp

/** The drawing of a [RowMark]: as tall as its word. */
private val MARK = 16.dp

/** How much of its colour what cannot be touched keeps: Material's disabled content. */
private const val DISABLED = 0.38f
