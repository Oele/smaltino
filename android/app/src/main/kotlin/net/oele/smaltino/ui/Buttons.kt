package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics

/*
 * The buttons, one kind for each kind of action (design step 6, the same set as the web's and
 * iOS's), all of them Material 3's:
 *
 *   Button              filled: the one thing a view, or a row of a list, is for (Join,
 *                       Accept, Let in, Create room, They match). One per view; never one of
 *                       a dialog's answers.
 *   FilledTonalButton   only "Jump to first unread", which floats over the conversation.
 *   OutlinedButton      what matters beside or under the main thing, or what a page offers
 *                       that is not why one is there (Verify, Send this place, Sign out).
 *   TextButton          the way out (Cancel, Not now, Decline, Back), every answer of a
 *                       dialog, the small actions in rows, cards and bars, and the ways to more.
 *   DangerTextButton    an action that takes away what cannot be had back, takes it from
 *                       someone, or tells on someone: red words, and a red ripple. Never a
 *                       filled or an outlined red. A danger row is a ListRow(danger = true).
 *   DrawnButton         an action that is a drawing (Icons.kt), with its name as a tooltip;
 *                       `filled` for the composer's send, record and save only, `selected`
 *                       for one that is switched on.
 *
 * Answers on one line: the way out first, the main answer last, at the line's end, as in a
 * dialog, with Space.s between them. An AlertDialog's are its dismiss slot (Cancel) and its
 * confirm slot (the action); one answer alone ("Close") goes in the confirm slot.
 */

/**
 * A text button for what cannot be undone, or takes something from someone, or tells on
 * someone (Delete, Leave, Remove, Ban, Report, Sign out, Forget): its words are in the error
 * colour as its content colour, so that its ripple is red too, and grey while it is disabled.
 */
@Composable
fun DangerTextButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    contentPadding: PaddingValues = ButtonDefaults.TextButtonContentPadding,
    content: @Composable RowScope.() -> Unit,
) {
    TextButton(
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
        contentPadding = contentPadding,
        content = content,
    )
}

/**
 * Answers on one line, outside an AlertDialog (a question asked in place, a verification's
 * step): the way out first and the main answer last, at the line's end, as a dialog has them.
 */
@Composable
fun Answers(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    Row(
        modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.End),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

/**
 * The bar at the top of a dialog that fills the screen, as Material has it: a cross at its
 * start that leaves it ([closeLabel] says whether that is "Cancel", which drops what was begun,
 * or "Close", where nothing is lost), its title, and its action as a text button at its end.
 */
@Composable
fun FullScreenDialogHeader(
    title: String,
    closeLabel: String,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier.fillMaxWidth().padding(horizontal = Space.xs, vertical = Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        DrawnButton(Drawing.Close, closeLabel, onClick = onClose)
        Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f).semantics { heading() })
        action?.invoke()
    }
}
