package net.oele.smaltino.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.t

/** So many changes of the room in a row make one line. */
private const val FOLDED_FROM = 3

/** What a change is remembered by, whichever run it is in. */
private val TimelineItem.Event.change: String get() = eventId ?: id

/** Changes of the room that follow each other, told in one line that opens; [ids] the newest first. */
internal class RoomChanges(val ids: List<String>, val expanded: Boolean, val timestamp: ULong) {
    /** The line's own key in the list: by the oldest of them, so that a new one leaves it as it is. */
    val key = "room-changes:${ids.last()}"

    /** The changes whose run is open, once this one was touched. */
    fun turned(open: Set<String>): Set<String> = if (expanded) open - ids.toSet() else open + ids
}

/** The rows of a conversation, newest first: its items, and null where a line of [changes] stands, by its place. */
internal class ConversationRows(val shown: List<TimelineItem?>, val changes: Map<Int, RoomChanges>)

/**
 * What is shown of a conversation ([visible], newest first), with three or more changes of the
 * room in a row as one line, and themselves under it where that is opened. Everything else ends a
 * run: a message, a call, a day's line, the line above what is new, and a change that is not to be
 * missed (someone removed or banned, the room encrypted), which the core has not fold.
 *
 * [open] holds the changes whose run is open, by themselves, so that it stays open as older history
 * or a new change makes it longer; [sought] is one that is gone to, whose run is open for it.
 */
internal fun foldRoomChanges(visible: List<TimelineItem>, open: Set<String>, sought: String? = null): ConversationRows {
    val shown = ArrayList<TimelineItem?>(visible.size)
    val changes = HashMap<Int, RoomChanges>()
    var at = 0
    while (at < visible.size) {
        val from = at
        while (at < visible.size && (visible[at] as? TimelineItem.Event)?.folds == true) at++
        if (at == from) {
            shown += visible[at++]
            continue
        }
        val run = visible.subList(from, at)
        if (run.size < FOLDED_FROM) {
            shown += run
            continue
        }
        val ids = run.map { (it as TimelineItem.Event).change }
        val line = RoomChanges(ids, ids.any { it == sought || it in open }, (run.last() as TimelineItem.Event).timestamp)
        // (Over its changes, which are newer than it in this list.)
        if (line.expanded) shown += run
        changes[shown.size] = line
        shown += null
    }
    return ConversationRows(shown, changes)
}

/**
 * The line that stands for [changes], as wide as the lines it stands for: its arrow where they have
 * a picture. A touch opens or closes them.
 */
@Composable
internal fun RoomChangesLine(changes: RoomChanges, turn: () -> Unit) {
    val title = t("{count} room changes", "count" to changes.ids.size)
    val colour = MaterialTheme.colorScheme.onSurfaceVariant
    val turned by animateFloatAsState(
        if (changes.expanded) 0f else if (LocalLayoutDirection.current == LayoutDirection.Rtl) 90f else -90f,
        tween(Motion.short, easing = Motion.standard),
        label = "room changes",
    )
    Row(
        Modifier
            .padding(start = gutter() - Space.xs)
            .clip(RoundedCornerShape(Radius.xs))
            .clickable(
                role = Role.Button,
                onClickLabel = if (changes.expanded) t("Hide {title}", "title" to title) else t("Show {title}", "title" to title),
                onClick = turn,
            )
            .semantics {
                if (changes.expanded) collapse { turn(); true } else expand { turn(); true }
            }
            .testTag("room-changes")
            .padding(Space.xs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        Icon(Drawing.Down.image, contentDescription = null, tint = colour, modifier = Modifier.size(14.dp).rotate(turned))
        Text(title, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold, color = colour)
    }
}
