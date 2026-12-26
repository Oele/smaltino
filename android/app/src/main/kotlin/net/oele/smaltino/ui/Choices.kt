package net.oele.smaltino.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuAnchorType
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.SuggestionChipDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.ceil

/*
 * The choices (design step 8, the same set as the web's Choices.tsx; iOS keeps its system's
 * pickers and segments):
 *
 *   Select     one value of several in a form or a settings page: the field's look
 *              (TextInput: outlined, 56, its label in its edge) with a Down at its end,
 *              which opens a menu of the values (Material's exposed dropdown).
 *   Segmented  one of 2-4 fixed choices whose words are short, all seen at once, that
 *              applies when touched: Material's segmented buttons, 40 high, the chosen one
 *              tonal, no tick (room for "Systeem" on a narrow device).
 *   Chip       one look, 32 high, radius s, touched over 48: a choice of a set that grows or
 *              has long words, a search's filter (a Down at its end), something of one's
 *              own that a touch takes out (a × at its end), or words offered to take.
 *
 * Which is which: a fixed choice of 2-4 short words that applies at once is segmented; a set
 * that grows, or words too long for a device's width, are chips; many values or long ones in
 * a form a select; choices that each need a sentence radio rows (ListRow's Leading.Radio, as
 * the export's period and a room's joining and history).
 */

/** One of a select's values: what it is, what it says, its test tag, and the typeface it is shown in (a typeface's name in itself). */
data class SelectOption<T>(val value: T, val label: String, val tag: String? = null, val family: FontFamily? = null)

/**
 * One value of several, in a form or a settings page: Material's exposed dropdown over a
 * read-only [TextInput] (outlined, 56 high, [label] in its edge) that shows the chosen value
 * in body-large, in its typeface where it has one, with a Down of 24 at its end (tag `opens`),
 * turned while the menu is open. A touch, or Enter or Space with the keyboard, opens the menu of
 * [options]; to a screen reader it is a drop-down list that can be expanded or collapsed.
 * [modifier] goes to the field (its test tag), as a text field's does. Where the value is
 * none of the options (a rule set elsewhere) it says [otherwise]. [supporting] words of help
 * stand under it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> Select(
    label: String,
    value: T,
    options: List<SelectOption<T>>,
    onChoose: (T) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    supporting: String? = null,
    otherwise: String = "",
) {
    var open by remember { mutableStateOf(false) }
    val shown = open && enabled
    val chosen = options.firstOrNull { it.value == value }
    ExposedDropdownMenuBox(expanded = shown, onExpandedChange = { if (enabled) open = it }) {
        TextInput(
            chosen?.label ?: otherwise,
            {},
            modifier
                .menuAnchor(ExposedDropdownMenuAnchorType.PrimaryNotEditable, enabled)
                .then(
                    if (!enabled) Modifier
                    else Modifier.semantics {
                        // Whether its menu is open, to a screen reader (Material's own says
                        // only that it is a drop-down list).
                        if (shown) collapse { open = false; true } else expand { open = true; true }
                    },
                ),
            label = label,
            supporting = supporting,
            readOnly = true,
            enabled = enabled,
            family = chosen?.family,
            trailing = {
                Icon(Drawing.Down.image, contentDescription = null, modifier = Modifier.size(DOWN).rotate(if (shown) 180f else 0f).testTag("opens"))
            },
        )
        // (Folded away while the app is locked, as every window over it is: Windows.kt.)
        ExposedDropdownMenu(expanded = shown && !appLocked(), onDismissRequest = { open = false }) {
            for (option in options) {
                DropdownMenuItem(
                    text = { Text(option.label, fontFamily = option.family) },
                    onClick = {
                        open = false
                        if (option.value != value) onChoose(option.value)
                    },
                    modifier = option.tag?.let { Modifier.testTag(it) } ?: Modifier,
                )
            }
        }
    }
}

/** A select's Down: a field's trailing drawing. */
private val DOWN = 24.dp

/**
 * One of a few fixed choices, 2-4 short words seen at once, that applies when touched:
 * Material's segmented buttons, 40 high (touched over 48), fully round at the ends, outlined,
 * as wide as each other; the chosen one on the secondary container in its on-colour, with no
 * tick; its words in label-large on one line. With [wrapLabels] a label may take a second
 * line, which fills those 40 (larger text makes each as high as two lines of it). To a screen
 * reader a group of radio buttons,
 * named [label] where nothing above names it; the arrows of a keyboard go from one to the next.
 * [tag] gives each its test tag. It fills its width unless [fill] is false (then as wide as its
 * words need).
 *
 * At an accessibility size of text (LargeText.kt) each choice is a chip of its own instead
 * ([Chip], the chosen one ticked), in a [ChipSet] that wraps: a quarter of the width held a
 * letter or two of a segment's words a line ("Syst" over "em"), and a chip that does not fit
 * goes whole to the next line, its words whole. The same choices, tags and name, radio buttons
 * still.
 *
 * The chosen one touched again does nothing, unless [again]: where the one shown chosen is
 * only a default that nothing has kept yet, and touching it keeps it ([onChoose]).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun <T> Segmented(
    value: T,
    options: List<Pair<T, String>>,
    onChoose: (T) -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    tag: ((T) -> String)? = null,
    enabled: Boolean = true,
    fill: Boolean = true,
    again: Boolean = false,
    wrapLabels: Boolean = false,
) {
    val named = if (label != null) Modifier.semantics { contentDescription = label } else Modifier
    if (largeText) {
        ChipSet(modifier.then(named), radio = true) {
            for ((option, words) in options) {
                Chip(
                    words,
                    onClick = { if (option != value || again) onChoose(option) },
                    modifier = tag?.let { Modifier.testTag(it(option)) } ?: Modifier,
                    chosen = option == value,
                    radio = true,
                    ticked = true,
                    enabled = enabled,
                )
            }
        }
        return
    }
    // Two lines, as high as Compose makes them: a line grows with its letters (Android makes
    // larger letters grow less, and would have a height of 20.sp by itself grow less still), and
    // in whole pixels. So that a label on one line stands in as high a segment as one on two.
    val style = MaterialTheme.typography.labelLarge
    val high = if (wrapLabels) with(LocalDensity.current) { ceil(style.fontSize.toPx() * (style.lineHeight.value / style.fontSize.value)).toDp() * 2 } else 0.dp
    SingleChoiceSegmentedButtonRow(
        modifier
            .then(if (fill) Modifier.fillMaxWidth() else Modifier)
            .then(named),
    ) {
        options.forEachIndexed { index, (option, words) ->
            SegmentedButton(
                selected = option == value,
                onClick = { if (option != value || again) onChoose(option) },
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
                modifier = (tag?.let { Modifier.testTag(it(option)) } ?: Modifier).heightIn(min = high),
                enabled = enabled,
                // Without the tick: room for "Systeem" on a narrow device.
                icon = {},
                contentPadding = if (wrapLabels) PaddingValues(horizontal = Space.xs) else SegmentedButtonDefaults.ContentPadding,
                label = {
                    if (wrapLabels) Text(words, style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center)
                    else Text(words, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                },
            )
        }
    }
}

/** What a chip is for (see [Chip]). */
enum class ChipKind {
    /** One of a set that grows or has long words: chosen, or not. */
    Choice,

    /** A search's filter, which opens its choices: a Down at its end; chosen while it narrows the search. */
    Filter,

    /** Something of one's own (a keyword): a × at its end, and a touch takes it out. */
    Input,

    /** Words offered to take (a status): never chosen. */
    Suggestion,
}

/** A chip's corner: radius s, the same for every kind. */
private val ChipShape = RoundedCornerShape(Radius.s)

/** The drawing at a chip's end (a filter's Down, an input's ×): Material's 18. */
private val CHIP_DRAWING = 18.dp

/**
 * Material's chips, one look: 32 high, radius s, outlined in the outline-variant, its words
 * in label-large on one line (wrapping at an accessibility size of text, LargeText.kt, where
 * one chip is wider than the line), 16 at its sides (8 on a drawing's side); touched over 48. Kinds
 * ([ChipKind]):
 *
 * - Choice: [chosen], it is on the secondary container in its on-colour, with no edge and no
 *   tick ([ticked]: with Material's tick before its words, as a segmented choice's chips have
 *   it at an accessibility size of text). One of a group of which one is chosen ([radio]: the
 *   language, what is heard) is a radio button to a screen reader; otherwise it is ticked or
 *   not, as Material's filter chip. [badge] stands at its end (what is unread in a list of
 *   the user's own).
 * - Filter: as a choice, with a Down of 18 at its end (tag `opens`).
 * - Input: outlined, never chosen, its words and a × of 18 at its end; a touch anywhere on it
 *   takes it out. A button named [removeLabel] ("Remove kiln").
 * - Suggestion: outlined, never chosen: a button.
 */
@Composable
fun Chip(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ChipKind = ChipKind.Choice,
    chosen: Boolean = false,
    radio: Boolean = false,
    ticked: Boolean = false,
    enabled: Boolean = true,
    removeLabel: String? = null,
    badge: (@Composable () -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val words: @Composable () -> Unit = { Text(label, maxLines = lines(1), overflow = TextOverflow.Ellipsis) }
    when (kind) {
        ChipKind.Choice, ChipKind.Filter -> FilterChip(
            selected = chosen,
            onClick = onClick,
            label = words,
            modifier = if (radio) modifier.semantics { role = Role.RadioButton } else modifier,
            enabled = enabled,
            leadingIcon = if (ticked && chosen) {
                { Icon(Drawing.Save.image, contentDescription = null, modifier = Modifier.size(CHIP_DRAWING)) }
            } else {
                null
            },
            trailingIcon = if (kind == ChipKind.Filter) {
                { Icon(Drawing.Down.image, contentDescription = null, modifier = Modifier.size(CHIP_DRAWING).testTag("opens")) }
            } else {
                badge
            },
            shape = ChipShape,
            colors = FilterChipDefaults.filterChipColors(
                labelColor = scheme.onSurfaceVariant,
                iconColor = scheme.onSurfaceVariant,
                selectedContainerColor = scheme.secondaryContainer,
                selectedLabelColor = scheme.onSecondaryContainer,
                selectedLeadingIconColor = scheme.onSecondaryContainer,
                selectedTrailingIconColor = scheme.onSecondaryContainer,
            ),
            border = FilterChipDefaults.filterChipBorder(
                enabled = enabled,
                selected = chosen,
                borderColor = scheme.outlineVariant,
                selectedBorderColor = Color.Transparent,
            ),
        )
        // Material's input chip, drawn as one, is a button here: it is never chosen, and a
        // box that can be ticked is not what it is to a screen reader.
        ChipKind.Input -> AssistChip(
            onClick = onClick,
            label = words,
            modifier = modifier,
            enabled = enabled,
            trailingIcon = { Icon(Drawing.Close.image, contentDescription = removeLabel, modifier = Modifier.size(CHIP_DRAWING)) },
            shape = ChipShape,
            colors = AssistChipDefaults.assistChipColors(labelColor = scheme.onSurfaceVariant, trailingIconContentColor = scheme.onSurfaceVariant),
            border = AssistChipDefaults.assistChipBorder(enabled = enabled, borderColor = scheme.outlineVariant),
        )
        ChipKind.Suggestion -> SuggestionChip(
            onClick = onClick,
            label = words,
            modifier = modifier,
            enabled = enabled,
            shape = ChipShape,
            colors = SuggestionChipDefaults.suggestionChipColors(labelColor = scheme.onSurfaceVariant),
            border = SuggestionChipDefaults.suggestionChipBorder(enabled = enabled, borderColor = scheme.outlineVariant),
        )
    }
}

/**
 * Chips side by side, `Space.s` apart: wrapping onto further lines (each line as tall as a
 * chip's touch, 48), or ([scroll]) in one line that scrolls sideways, [inset] in from its ends
 * (the spaces above the list). [radio]: a group of which one is chosen, to a screen reader.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ChipSet(
    modifier: Modifier = Modifier,
    radio: Boolean = false,
    scroll: Boolean = false,
    inset: Dp = 0.dp,
    content: @Composable () -> Unit,
) {
    val group = if (radio) Modifier.selectableGroup() else Modifier
    if (scroll) {
        Row(
            modifier.horizontalScroll(rememberScrollState()).padding(horizontal = inset).then(group),
            horizontalArrangement = Arrangement.spacedBy(Space.s),
            verticalAlignment = Alignment.CenterVertically,
        ) { content() }
    } else {
        FlowRow(modifier.padding(horizontal = inset).then(group), horizontalArrangement = Arrangement.spacedBy(Space.s)) { content() }
    }
}
