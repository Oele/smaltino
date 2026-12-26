package net.oele.smaltino.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.Pinned
import net.oele.smaltino.core.Pins
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.inSentence
import net.oele.smaltino.t

/** The pins whose words this account sees, each with its number in the list of them all, from 1. */
fun pinsToShow(pins: Pins?): List<IndexedValue<Pinned>> =
    pins?.messages.orEmpty().withIndex().filter { it.value.text != null }

/**
 * What a room keeps pinned, over its conversation, as on the web (PinnedBar.tsx): the message
 * that the next touch leads to, the one pinned last first, and then the one before it, around
 * again after the oldest ([step] counts the touches); and the way to the list of them all. One
 * that cannot be shown (an ignored person's, or one that cannot be fetched) is passed over: the
 * list has it, for those who may unpin it. What is shown of a message is the core's line of
 * it, as in the list: what its writer hid stays hidden. On a low window (a device held
 * sideways) it is one line: there is little room for the messages.
 */
@Composable
fun PinnedBar(pins: Pins, step: Int, onOpen: (String) -> Unit, onViewAll: () -> Unit) {
    val shown = pinsToShow(pins)
    if (shown.isEmpty()) return
    val (at, next) = shown[step % shown.size]
    val count = pins.messages.size
    val colours = bannerColours(Tone.Info)
    BesideOrUnder(
        Modifier.fillMaxWidth().background(colours.ground).padding(horizontal = Space.s, vertical = Space.xs).testTag("pinned-bar"),
        top = false,
        gap = Space.s,
        words = {
            Row(
                Modifier
                    .clip(RoundedCornerShape(Radius.s))
                    .clickable(role = Role.Button, onClickLabel = t("Go to the message")) { onOpen(next.eventId) }
                    .heightIn(min = Space.xxxl)
                    .padding(horizontal = Space.s, vertical = Space.xs)
                    .testTag("pinned-preview"),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.m),
            ) {
                Icon(Drawing.Pin.image, contentDescription = null, tint = colours.action, modifier = Modifier.size(PIN))
                val low = lowWindow() && !largeText
                val about: @Composable () -> Unit = {
                    Text(
                        if (count == 1) t("1 pinned message") else t("Pinned message {n} of {total}", "n" to at + 1, "total" to count),
                        style = MaterialTheme.typography.labelLarge,
                        color = colours.action,
                    )
                    Text(
                        "${inSentence(next.sender ?: t("Someone"))}: ${inSentence(oneLine(next.text.orEmpty()))}",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colours.ink,
                        maxLines = lines(1, PREVIEW_LINES),
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (low) Row(horizontalArrangement = Arrangement.spacedBy(Space.s), verticalAlignment = Alignment.CenterVertically) { about() } else Column { about() }
            }
        },
        control = {
            TextButton(onClick = onViewAll, modifier = Modifier.semantics { contentDescription = "${t("View all")}: ${t("Pinned messages")}" }.testTag("pinned-view-all")) { Text(t("View all"), color = colours.action) }
        },
    )
}

/** How large the pin is at the start of the bar. */
private val PIN = 20.dp

/**
 * Follows what a conversation shows of the pinned messages: one deleted is listed no more from
 * that moment ([Pinning.gone]: deleting an older one is nothing that happens in the room, which
 * the pins are asked again on), and of one corrected the pins are asked again, for the bar and
 * the list to say it as it reads now. As on the web (RoomView.tsx, `pinnedCorrected`).
 */
@Composable
fun FollowPinned(pinning: Pinning, items: State<List<TimelineItem>>) {
    LaunchedEffect(pinning, items) {
        var corrected = emptyList<Pair<String?, String?>>()
        snapshotFlow {
            val kept = pinning.pins?.messages.orEmpty().mapTo(HashSet()) { it.eventId }
            if (kept.isEmpty()) emptyList() else items.value.filterIsInstance<TimelineItem.Event>().filter { it.eventId in kept && (it.edited || it.body is EventBody.Redacted) }
        }.collect { changed ->
            changed.filter { it.body is EventBody.Redacted }.mapNotNullTo(HashSet()) { it.eventId }.let { if (it.isNotEmpty()) pinning.gone(it) }
            val now = changed.filter { it.edited && it.body !is EventBody.Redacted }.map { it.eventId to it.words }
            if (now.isNotEmpty() && now != corrected) pinning.read()
            corrected = now
        }
    }
}
