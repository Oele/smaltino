package net.oele.smaltino.ui

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics

/**
 * A list to look at, in a sheet from below: who reacted ([ReactionsList]), who read a message
 * ([ReadersList]), its earlier versions, what is pinned, the commands, the rooms left. As
 * Material 3 has it: a sheet for what goes beside a screen, a dialog for what asks for a
 * decision (which stay dialogs: "Delete this message?", "Leave …?"). As in Element X, which
 * lists who has seen a message in a sheet.
 *
 * Its [title] in title-medium at its top, a heading, 16 in from its side, in line with the
 * pictures of its rows; under it what [content] puts there: a list of [ListRow]s reaching
 * from side to side, 8 under the title and with 16 under its last row.
 * Half up where what it holds is more than half the screen, and drawn up further from there;
 * as high as it needs where it is less. Sent away with a swipe down, a touch beside it or the
 * back key, as every sheet here is: it has no button of its own to close it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ListSheet(title: String, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(),
        modifier = Modifier.semantics { paneTitle = title },
    ) {
        Text(
            title,
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.padding(start = Space.l, end = Space.l, bottom = Space.s).semantics { heading() },
        )
        content()
    }
}
