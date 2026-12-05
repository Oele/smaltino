package net.oele.smaltino.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Client
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.t

/**
 * Messages being chosen to be forwarded together, as on the web: which ones (by item ID;
 * none while none are being chosen), and the way to choose one or let go of it.
 */
class Choosing(val chosen: Set<String>?, val toggle: (String) -> Unit, val begin: (String) -> Unit)

/** The messages being chosen in the conversation on screen. */
val LocalChoosing = compositionLocalOf { Choosing(null, {}, {}) }

/**
 * Whether a message can be forwarded: it has reached the server, says something still, and
 * is a message, not a line about who joined or what was changed.
 */
fun forwardable(item: TimelineItem.Event): Boolean =
    item.actionable && item.body !is EventBody.Redacted && narration(item.body, "") == null

/**
 * A message, while messages are being chosen: a round mark before it, filled when it is
 * chosen, and a touch anywhere on it chooses it or lets it go, and does nothing else.
 */
@Composable
fun Choosable(item: TimelineItem.Event, row: @Composable () -> Unit) {
    val choosing = LocalChoosing.current
    val chosen = choosing.chosen
    if (chosen == null || !forwardable(item)) {
        row()
        return
    }
    val isChosen = item.id in chosen
    Box(Modifier.fillMaxWidth()) {
        // (What it says is read out from the mark over it, which is all a touch reaches.)
        Box(Modifier.padding(start = Space.xxl).clearAndSetSemantics {}) { row() }
        // Over the message: what a touch lands on.
        Box(
            Modifier
                .matchParentSize()
                .clickable(role = Role.Checkbox) { choosing.toggle(item.id) }
                .semantics {
                    contentDescription = t("Choose: {words}", "words" to messageText(item.body).first)
                    stateDescription = if (isChosen) t("Chosen") else t("Not chosen")
                    role = Role.Checkbox
                }
                .testTag("choose"),
            contentAlignment = Alignment.CenterStart,
        ) {
            val colour = MaterialTheme.colorScheme.primary
            Box(
                Modifier
                    .padding(start = Space.xs)
                    .size(22.dp)
                    .clip(CircleShape)
                    .background(if (isChosen) colour else MaterialTheme.colorScheme.surface)
                    .border(2.dp, if (isChosen) colour else MaterialTheme.colorScheme.outline, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                if (isChosen) Icon(Drawing.Save.image, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(16.dp))
            }
        }
    }
}

/**
 * In the box's place while messages are being chosen: how many are chosen, and the way to
 * forward them, to a room picked from those the user is in, or to stop choosing.
 */
@Composable
fun ChoosingBar(client: Client, count: Int, rooms: List<RoomSummary>, onForward: (RoomSummary) -> Unit, onCancel: () -> Unit) {
    var picking by remember { mutableStateOf(false) }
    Banner(
        Tone.Info,
        if (count == 1) t("1 message chosen") else t("{n} messages chosen", "n" to count),
        Modifier.testTag("choosing-bar"),
        actions = listOf(
            BannerAction(t("Cancel"), onCancel),
            BannerAction(t("Forward"), { picking = true }, main = true, enabled = count > 0 && rooms.isNotEmpty(), tag = "forward-chosen"),
        ),
        placement = Placement.Foot,
    )
    if (picking) {
        AlertDialog(
            onDismissRequest = { picking = false },
            confirmButton = {},
            dismissButton = { TextButton(onClick = { picking = false }) { Text(t("Cancel")) } },
            title = { Text(t("Forward to")) },
            text = {
                // As for one message: each room by its picture and name.
                ForwardList(client, rooms) { room ->
                    picking = false
                    onForward(room)
                }
            },
        )
    }
}
