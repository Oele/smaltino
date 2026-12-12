package net.oele.smaltino.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextFieldColors
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import net.oele.smaltino.t

/*
 * The fields (design step 8, the same set as the web's TextInput.tsx and iOS's Fields.swift):
 *
 *   TextInput    a field that is written in: Material's outlined field, 56 high, its label
 *                floating into its edge, its supporting words, error or count under it.
 *                Kinds: words on one line, a password, a code of digits, several lines,
 *                and a day (nothing typed: a touch opens the date picker).
 *   SearchField  a field that something is sought in: a pill of 48 (40 in a picker) on a
 *                ground of its own, with a magnifier, and a cross that empties it.
 *
 * The test tag stays on the field itself, where every test finds it (a day's: on the button
 * it is); a search's cross is `<tag>-clear`. The composer (Room.kt) is a field of its own.
 */

/** What a field takes, and how. */
sealed interface FieldKind {
    /** Words on one line. */
    data object Words : FieldKind

    /** A password: hidden as it is typed, with no corrections. */
    data object Password : FieldKind

    /**
     * A code of [digits] digits at most, digits only, centred in figures of one width, on a
     * keyboard of numbers; [hidden] as a password is (the lock's, parental control's), or
     * shown (the two of a QR sign-in, a mail's).
     */
    data class Code(val digits: Int, val hidden: Boolean) : FieldKind

    /**
     * Words over several lines: it grows from one line to [lines], then scrolls; Enter is a new
     * line. [hidden] as a password is, until its eye shows it (a recovery key).
     */
    data class Lines(val lines: Int, val monospaced: Boolean = false, val hidden: Boolean = false) : FieldKind

    /** A day, which is not typed: the field is one button that opens Material's date picker. */
    data object Day : FieldKind
}

/** A field that is written in is Material's outlined text field, as it comes. */
private val FieldShape: Shape @Composable get() = OutlinedTextFieldDefaults.shape

@Composable
private fun fieldColors(): TextFieldColors = OutlinedTextFieldDefaults.colors()

/** The share of a field's limit from which its count shows. */
private const val COUNT_FROM = 0.8f

/**
 * A field that is written in. Its [label] is always shown (Material's, floating into the
 * edge once there are words); where there is no room for one, [name] is the field's name to a
 * screen reader and [placeholder] says what goes in. Under it, in Material's supporting line:
 * [supporting] words of help, or in their place [error] (step 7's ErrorText, the field marked
 * in error; heard at once where [urgent], as the user just did what failed), and from 80% of
 * a [limit] the count at the line's end. Where one error stands under two fields, said by the
 * page under both, each is marked with it and [saysError] is false. Typing stops at [limit],
 * and at a code's digits. A [FieldKind.Day] opens what [onClick] opens. A [readOnly] field
 * is not typed in (a select's, which its menu fills); [family] shows its words in a typeface
 * of their own (a typeface's name in itself). [prefix] and [suffix] are Material's: words
 * before and after what is typed, inside the edge (a room address's `#`, and its server,
 * which is not typed). A field that hides what is typed (a password, a hidden code or key) has
 * an eye at its end that shows it, and hides it again, as Material's password field: named
 * "Show password" and "Hide password", or by [reveal] for another secret (its words to show
 * it and to hide it); hidden again each time the field is shown anew.
 */
@Composable
fun TextInput(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    name: String? = null,
    placeholder: String? = null,
    supporting: String? = null,
    error: String? = null,
    urgent: Boolean = false,
    saysError: Boolean = true,
    limit: Int? = null,
    kind: FieldKind = FieldKind.Words,
    keyboard: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
    readOnly: Boolean = false,
    family: FontFamily? = null,
    prefix: String? = null,
    suffix: String? = null,
    reveal: Pair<String, String>? = null,
    onClick: () -> Unit = {},
) {
    val said = error.takeIf { saysError }
    val secret = kind == FieldKind.Password || (kind is FieldKind.Code && kind.hidden) || (kind is FieldKind.Lines && kind.hidden)
    var shown by remember { mutableStateOf(false) }
    val eye = reveal ?: if (kind is FieldKind.Code) t("Show code") to t("Hide code") else t("Show password") to t("Hide password")
    if (kind == FieldKind.Day) {
        DayInput(value, label.orEmpty(), modifier, supporting, said, error, enabled, onClick)
        return
    }
    val count = limit?.takeIf { value.length >= it * COUNT_FROM }?.let { value.length to it }
    val line = supportingLine(supporting, said, urgent, count)
    val style = LocalTextStyle.current
    OutlinedTextField(
        value = value,
        onValueChange = { typed ->
            onValueChange(
                when {
                    kind is FieldKind.Code -> typed.filter(Char::isDigit).take(kind.digits)
                    limit != null -> typed.take(limit)
                    else -> typed
                },
            )
        },
        modifier = if (name != null) modifier.semantics { contentDescription = name } else modifier,
        enabled = enabled,
        readOnly = readOnly,
        textStyle = when {
            kind is FieldKind.Code -> style.copy(textAlign = TextAlign.Center).tabular()
            kind is FieldKind.Lines && kind.monospaced -> style.copy(fontFamily = FontFamily.Monospace)
            family != null -> style.copy(fontFamily = family)
            else -> style
        },
        label = label?.let { { Text(it) } },
        placeholder = placeholder?.let { { Text(it) } },
        leadingIcon = leading,
        trailingIcon = if (secret) {
            {
                Row {
                    trailing?.invoke()
                    DrawnButton(
                        if (shown) Drawing.EyeOff else Drawing.Eye,
                        if (shown) eye.second else eye.first,
                        onClick = { shown = !shown },
                        enabled = enabled,
                    )
                }
            }
        } else {
            trailing
        },
        prefix = prefix?.let { { Text(it) } },
        // (The words after it cut short where the field is narrow: what is typed keeps its room.)
        suffix = suffix?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
        supportingText = line,
        isError = error != null,
        visualTransformation = if (secret && !shown) {
            PasswordVisualTransformation()
        } else {
            VisualTransformation.None
        },
        keyboardOptions = when {
            // (A hidden key is not to be offered words either, nor kept by the keyboard.)
            kind == FieldKind.Password || (kind is FieldKind.Lines && kind.hidden) ->
                keyboard.copy(keyboardType = KeyboardType.Password, autoCorrectEnabled = false)
            kind is FieldKind.Code -> keyboard.copy(keyboardType = if (kind.hidden) KeyboardType.NumberPassword else KeyboardType.Number)
            else -> keyboard
        },
        keyboardActions = keyboardActions,
        singleLine = kind !is FieldKind.Lines,
        maxLines = if (kind is FieldKind.Lines) kind.lines else 1,
        shape = FieldShape,
        colors = fieldColors(),
    )
}

/** What a field's supporting line says: words of help, or what is wrong. */
private data class Said(val words: String, val wrong: Boolean, val urgent: Boolean)

/**
 * A field's supporting line, or none: help or an error at its start, the count at its end.
 * An error takes the help's place in a cross-fade; where there was no line it opens out as it
 * fades in, and folds away again as it fades out when the field is put right (step 8's
 * motion). The count fades in and out at its end.
 */
@Composable
private fun supportingLine(supporting: String?, error: String?, urgent: Boolean, count: Pair<Int, Int>?): (@Composable () -> Unit)? {
    val said = error?.let { Said(it, wrong = true, urgent = urgent) } ?: supporting?.let { Said(it, wrong = false, urgent = false) }
    val wanted = said != null || count != null
    val shown = remember { MutableTransitionState(wanted) }
    shown.targetState = wanted
    // What the line said last, to fade out with it as it folds away.
    var last by remember { mutableStateOf(said) }
    var lastCount by remember { mutableStateOf(count) }
    if (wanted) {
        last = said
        lastCount = count
    }
    if (!shown.currentState && !shown.targetState) return null
    return {
        AnimatedVisibility(
            shown,
            enter = expandVertically(tween(Motion.medium, easing = Motion.standard)) + fadeIn(tween(Motion.short, easing = Motion.standard)),
            exit = shrinkVertically(tween(Motion.medium, easing = Motion.standard)) + fadeOut(tween(Motion.short, easing = Motion.standard)),
        ) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Space.l)) {
                AnimatedContent(
                    targetState = if (wanted) said else last,
                    modifier = Modifier.weight(1f),
                    transitionSpec = { fadeIn(tween(Motion.short, easing = Motion.standard)) togetherWith fadeOut(tween(Motion.short, easing = Motion.standard)) },
                    label = "supporting",
                ) { now ->
                    when {
                        now == null -> Unit
                        now.wrong -> ErrorText(now.words, kind = ErrorKind.Field, urgent = now.urgent)
                        else -> Text(now.words)
                    }
                }
                AnimatedVisibility(
                    count != null,
                    enter = fadeIn(tween(Motion.short, easing = Motion.standard)),
                    exit = fadeOut(tween(Motion.short, easing = Motion.standard)),
                ) {
                    val (typed, limit) = count ?: lastCount ?: (0 to 0)
                    Text(
                        "$typed/$limit",
                        Modifier.testTag("field-count").semantics {
                            contentDescription = t("{n} of {limit} characters", "n" to typed, "limit" to limit)
                        },
                        style = LocalTextStyle.current.tabular(),
                    )
                }
            }
        }
    }
}

/**
 * A day, in a field of Material's that opens its date picker ([onClick]). Nothing is typed
 * in it: the whole field is one button over it, read out as its name and the day, and lit
 * inside its outline when it is touched. [marked] is its error, said under it or by the page.
 */
@Composable
private fun DayInput(
    day: String,
    label: String,
    modifier: Modifier,
    supporting: String?,
    said: String?,
    marked: String?,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val pressed = remember { MutableInteractionSource() }
    // Where the field's outline begins: half a line of the label that stands on its top edge
    // down, as Material lays the field out.
    val labelLine = MaterialTheme.typography.bodySmall.lineHeight
    val outlineTop = with(LocalDensity.current) { (if (labelLine.isSp) labelLine else 16.sp).toDp() } / 2
    val line = supportingLine(supporting, said, urgent = false, count = null)
    Column(Modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth()) {
            OutlinedTextField(
                value = day,
                onValueChange = {},
                readOnly = true,
                enabled = enabled,
                isError = marked != null,
                singleLine = true,
                label = { Text(label) },
                shape = FieldShape,
                colors = fieldColors(),
                modifier = Modifier.fillMaxWidth().focusProperties { canFocus = false }.clearAndSetSemantics {},
            )
            // A touch lights the field inside its outline, in the outline's shape.
            Box(
                Modifier
                    .matchParentSize()
                    .padding(top = outlineTop)
                    .clip(FieldShape)
                    .indication(pressed, ripple()),
            )
            // The button, over the field (which would take a touch first if it were under it),
            // with the test tag that [modifier] brings.
            Box(
                Modifier
                    .matchParentSize()
                    .then(modifier)
                    .clickable(interactionSource = pressed, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
                    .semantics {
                        contentDescription = label
                        stateDescription = day
                        if (marked != null) error(marked)
                    },
            )
        }
        // (Its supporting line as Material sets one: the field is one button, which has no other words.)
        line?.let {
            Box(Modifier.padding(start = Space.l, end = Space.l, top = Space.xs)) {
                CompositionLocalProvider(
                    LocalContentColor provides MaterialTheme.colorScheme.onSurfaceVariant,
                    LocalTextStyle provides MaterialTheme.typography.bodySmall,
                ) { it() }
            }
        }
    }
}

/** How large a search is: on a page or a list (48), or in a picker (40). */
enum class SearchSize(val height: Dp, val inset: Dp) {
    Regular(48.dp, Space.l),
    Compact(40.dp, Space.m),
}

/**
 * A field that something is sought in: a pill on its own ground (surface-container-high,
 * highest while focused), with a magnifier at its start and, while there are words, a cross at
 * its end that empties it ([onClear] is told after) and leaves it focused, the keyboard up.
 * [placeholder] says what is sought, and is its name. [tag] is the field's test tag, and
 * `<tag>-clear` the cross's. What is found is shown under it, by the view it belongs to.
 */
@Composable
fun SearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    tag: String,
    modifier: Modifier = Modifier,
    size: SearchSize = SearchSize.Regular,
    enabled: Boolean = true,
    onClear: () -> Unit = {},
    keyboardActions: KeyboardActions = KeyboardActions.Default,
) {
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val scheme = MaterialTheme.colorScheme
    val ground by animateColorAsState(
        if (focused) scheme.surfaceContainerHighest else scheme.surfaceContainerHigh,
        tween(Motion.short, easing = Motion.standard),
        label = "search ground",
    )
    val words = MaterialTheme.typography.bodyLarge
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.fillMaxWidth().height(size.height).testTag(tag),
        enabled = enabled,
        singleLine = true,
        textStyle = words.copy(color = scheme.onSurface),
        cursorBrush = SolidColor(scheme.primary),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, imeAction = ImeAction.Search),
        keyboardActions = keyboardActions,
        interactionSource = interaction,
        decorationBox = { field ->
            // (Its ground drawn in its shape, not clipped to it: a touch just beside the cross,
            // within 48 dp of it, still reaches it, also out of a pill of 40.)
            Row(
                Modifier.fillMaxWidth().height(size.height).background(ground, SearchShape).padding(start = size.inset),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Drawing.Search.image, contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
                Box(Modifier.weight(1f).padding(start = size.inset), contentAlignment = Alignment.CenterStart) {
                    if (value.isEmpty()) {
                        Text(placeholder, style = words, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    field()
                }
                // The cross, only while there are words: it grows as it comes and goes as a
                // reaction does; the field keeps its size.
                AnimatedVisibility(
                    value.isNotEmpty(),
                    enter = scaleIn(tween(Motion.short, easing = Motion.enter), initialScale = 0.8f) + fadeIn(tween(Motion.short, easing = Motion.enter)),
                    exit = scaleOut(tween(Motion.short, easing = Motion.exit), targetScale = 0.8f) + fadeOut(tween(Motion.short, easing = Motion.exit)),
                ) {
                    DrawnButton(
                        Drawing.Close,
                        t("Clear"),
                        onClick = {
                            onValueChange("")
                            onClear()
                        },
                        modifier = Modifier.testTag("$tag-clear"),
                        enabled = enabled,
                    )
                }
                if (value.isEmpty()) Spacer(Modifier.width(size.inset))
            }
        },
    )
}

/** A search is a pill: fully rounded, on a ground of its own, with no edge. */
private val SearchShape = RoundedCornerShape(Radius.full)
