package net.oele.smaltino.ui

import net.oele.smaltino.t
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import net.oele.smaltino.core.EventBody

/**
 * A question with its answers. A touch on an answer votes for it, or takes the vote back;
 * where several may be chosen, each touch adds or takes one. How many chose what is shown
 * once the poll allows it, as a number and as a bar behind the answer.
 */
@Composable
fun Poll(
    poll: EventBody.Poll,
    me: String,
    mayVote: Boolean,
    onVote: (List<String>) -> Unit,
    /** Ends the poll; absent for those who may not. */
    onEnd: (() -> Unit)?,
) {
    val mine = poll.answers.filter { me in it.voters }.map { it.id }
    val voters = poll.answers.flatMap { it.voters }.toSet().size
    val shape = RoundedCornerShape(Radius.s)
    Column(
        Modifier.widthIn(max = 420.dp).padding(vertical = Space.xs).testTag("poll"),
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        Text(poll.question, fontWeight = FontWeight.SemiBold)
        for (answer in poll.answers) {
            val chosen = answer.id in mine
            val share = if (poll.showsVotes && voters > 0) answer.voters.size.toFloat() / voters else 0f
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(IntrinsicSize.Min)
                    .clip(shape)
                    .border(
                        1.dp,
                        if (chosen) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
                        shape,
                    )
                    .semantics { selected = chosen }
                    .clickable(enabled = mayVote && !poll.ended, role = Role.Button, onClickLabel = t("Vote")) {
                        when {
                            chosen -> onVote(mine - answer.id)
                            poll.maxSelections <= 1u -> onVote(listOf(answer.id))
                            mine.size.toUInt() < poll.maxSelections -> onVote(mine + answer.id)
                        }
                    },
            ) {
                Box(
                    Modifier
                        .fillMaxWidth(share)
                        .fillMaxHeight()
                        .background(MaterialTheme.colorScheme.primary.copy(alpha = 0.14f)),
                )
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = Space.m, vertical = Space.s),
                    horizontalArrangement = Arrangement.spacedBy(Space.s),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        answer.text,
                        fontWeight = if (chosen) FontWeight.SemiBold else FontWeight.Normal,
                        modifier = Modifier.weight(1f),
                    )
                    if (poll.showsVotes) {
                        Text(
                            answer.voters.size.toString(),
                            modifier = Modifier.testTag("poll-count"),
                        )
                    }
                }
            }
        }
        val count = when (voters) {
            0 -> t("No votes yet.")
            1 -> t("1 person voted.")
            else -> t("{n} people voted.", "n" to voters)
        }
        Text(
            listOfNotNull(
                when {
                    poll.ended -> "${t("The poll has ended.")} $count"
                    poll.showsVotes -> count
                    else -> t("Who chose what is shown when the poll ends.")
                },
                t("Choose up to {n}.", "n" to poll.maxSelections).takeIf { !poll.ended && poll.maxSelections > 1u },
            ).joinToString(" "),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (!poll.ended && onEnd != null) {
            TextButton(onClick = onEnd) { Text(t("End the poll")) }
        }
    }
}
