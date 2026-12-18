package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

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
 * as high as it needs where it is less. What can be touched in it is kept from the bottom edge
 * of the screen ([keptFromEdge]). Sent away with a swipe down, a touch beside it or the back
 * key, as every sheet here is: it has no button of its own to close it.
 *
 * What is [told] while it is up (a change asked for in it that was refused) is said over the
 * foot of its list, as over the conversation's ([Toast]): the conversation's is behind it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ListSheet(title: String, onDismiss: () -> Unit, told: MutableState<Told?>? = null, content: @Composable ColumnScope.() -> Unit) {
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
        if (told == null) {
            content()
        } else {
            Box {
                Column(content = content)
                Toast(told, Modifier.align(Alignment.BottomCenter))
            }
        }
    }
}

/**
 * Something in a sheet that can be touched (a row, a button, an emoji), kept from the edge of
 * the screen: the [modifier] to put on it, and whether it is cut off now, which takes the
 * touch from it. A sheet that opens halfway can leave just a sliver of what lies under its
 * last whole row at the bottom edge of the screen (on a 1080 by 2400 screen at 420dpi: 18dp
 * of "Mute" in a room's sheet, 11dp of "Delete" in a message's, 9dp of someone in who read a
 * message, 41dp of an emoji of 48), where a touch meant to draw the sheet up would take it.
 * With less than a touch target (48dp) of it showing, or less than all of something smaller,
 * it cannot be touched, and is not drawn, until the sheet is drawn up over it, so that the
 * space is there to drag the sheet by. Cut off by a list that scrolls in the sheet rather
 * than by the screen (a row under the list's title, or at its end), it is drawn as the rows
 * at the ends of any list are, but cannot be touched either. At large text a row is taller,
 * and stays as it is while 48dp of it show.
 */
@Composable
internal fun keptFromEdge(modifier: Modifier = Modifier): Pair<Modifier, Boolean> {
    val target = with(LocalDensity.current) { 48.dp.toPx() }
    var cut by remember { mutableStateOf(false) }
    var atTheEdge by remember { mutableStateOf(false) }
    val kept = modifier.onGloballyPositioned { place ->
        val screen = place.findRootCoordinates()
        val high = screen.size.height.toFloat()
        fun showing(box: Rect) = box.bottom.coerceIn(0f, high) - box.top.coerceIn(0f, high)
        // What shows of it, cut by all it lies in; and what the screen alone leaves of it.
        val shown = showing(screen.localBoundingBoxOf(place))
        val onScreen = showing(screen.localBoundingBoxOf(place, clipBounds = false))
        cut = shown > 0f && shown < minOf(target, place.size.height.toFloat()) - 0.5f
        atTheEdge = cut && shown >= onScreen - 0.5f
    }
    return (if (atTheEdge) kept.alpha(0f) else kept) to cut
}
