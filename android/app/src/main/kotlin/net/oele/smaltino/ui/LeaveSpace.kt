package net.oele.smaltino.ui

import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DividerDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.core.LeavingRoom
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.SpaceDeparture
import net.oele.smaltino.core.SpaceLeaving
import net.oele.smaltino.core.WayBack
import net.oele.smaltino.t

// Leaving a space, and with it those of its rooms the user ticks; as the web's LeaveSpace.tsx
// and iOS's LeaveSpace.swift. Nothing is ticked beforehand, and nothing is left before the
// last question, which says what cannot be undone: which rooms take an invitation to come back
// to, and which nobody can run any more.

/** What it costs to leave a room, with the other rooms that are left too. */
private class Costs(
    /** Nobody else is in it: there is no way back. */
    val gone: Boolean,
    /** An invitation is the only way back. */
    val invited: Boolean,
    /** Others stay behind with nobody who can run it. */
    val onlyAdmin: Boolean,
) {
    val none get() = !gone && !invited && !onlyAdmin
}

/**
 * What it costs to leave [room] along with the rooms and spaces [chosen]: one that lets in the
 * members of a space inside the space takes an invitation too, once that space is left as well.
 */
private fun costsOf(room: LeavingRoom, chosen: Set<String>): Costs {
    val shut = room.through.isNotEmpty() && room.through.all { it in chosen }
    return Costs(
        gone = room.wayBack == WayBack.GONE,
        invited = room.wayBack == WayBack.INVITED || (room.wayBack == WayBack.OPEN && shut),
        onlyAdmin = room.onlyAdmin,
    )
}

/** What a room is called in this dialog. */
private fun LeavingRoom.called() = name.ifEmpty { if (isSpace) t("Unnamed space") else t("Unnamed room") }

/** Under a room's name, what leaving it costs; else how many are in it. */
private fun costWords(room: LeavingRoom, costs: Costs): String = listOfNotNull(
    t("Nobody else is in it: there is no way back.").takeIf { costs.gone },
    t("You need an invitation to come back.").takeIf { costs.invited },
    t("You are its only admin.").takeIf { costs.onlyAdmin },
).joinToString(" ").ifEmpty { if (room.members == 1uL) t("1 person") else t("{n} people", "n" to room.members) }

/** The steps of the dialog: which rooms, the last question, and what could not be left. */
private enum class Step { CHOOSING, ASKING, STUCK }

/**
 * How long the last question stands there before it can be answered, in milliseconds: its
 * "Leave" comes where "Next" was, and the second touch of a double one is no answer.
 */
private const val SETTLED = 500L

/** Asks whether to leave [space], and which of its rooms with it. */
@Composable
internal fun LeaveSpaceDialog(
    client: Client,
    space: RoomSummary,
    /** Called with what was left, also where that was not all of it. */
    onLeft: (SpaceDeparture) -> Unit,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var leaving by remember { mutableStateOf<SpaceLeaving?>(null) }
    var chosen by remember { mutableStateOf<Set<String>>(emptySet()) }
    // The last question, once the rooms are ticked.
    var asking by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    // Why what can be left could not be told, and asking for it again.
    var failed by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableStateOf(0) }
    var stuck by remember { mutableStateOf<SpaceDeparture?>(null) }
    LaunchedEffect(client, space.id, attempt) {
        try {
            val told = client.spaceLeaving(space.id)
            backOnMain {
                leaving = told
                // (What was ticked stays so, as far as it is still there to be left.)
                chosen = told.rooms.map { it.id }.filter { it in chosen }.toSet()
            }
        } catch (e: ClientException) {
            backOnMain { failed = errorWords(e) }
        }
    }
    fun again() {
        stuck = null
        asking = false
        leaving = null
        failed = null
        attempt++
    }
    val name = space.name.ifEmpty { t("Unnamed space") }
    val told = leaving
    val rooms = told?.rooms.orEmpty()
    val ticked = rooms.filter { it.id in chosen }
    val over = stuck
    fun leave() {
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                // (To its end, and what came of it told too, also where this goes away on the way: the
                // list can have lost the space, and the space's screen closed, before the answer is here.)
                carriedThrough {
                    val departure = client.leaveSpace(space.id, ticked.map { it.id })
                    // What lay ready to be sent in them is no longer kept.
                    for (room in departure.left) Drafts.left(context, client.userId(), room)
                    backOnMain {
                        busy = false
                        if (departure.spaceLeft) {
                            onDismiss()
                        } else {
                            stuck = departure
                            chosen = departure.notLeft.map { it.id }.toSet()
                        }
                        onLeft(departure)
                    }
                }
            } catch (e: ClientException) {
                // Nothing was left. What can be left is asked for again: it may have changed.
                backOnMain {
                    busy = false
                    problem = errorWords(e)
                    again()
                }
            }
        }
    }
    val step = when {
        over != null -> Step.STUCK
        asking && told != null -> Step.ASKING
        else -> Step.CHOOSING
    }
    // Where each step's list stands, and whether there is more of it than is in sight.
    val at = remember(step) { LazyListState() }
    val more by remember(at) { derivedStateOf { at.canScrollForward } }
    var settled by remember(step, more) { mutableStateOf(false) }
    LaunchedEffect(step, more) {
        delay(SETTLED)
        settled = true
    }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        modifier = Modifier.testTag("leave-space-dialog"),
        title = {
            Text(
                when {
                    step == Step.STUCK -> t("You are still in {name}", "name" to name)
                    step == Step.CHOOSING -> t("Leave {name}?", "name" to name)
                    ticked.size == 1 -> t("Leave {name} and 1 room?", "name" to name)
                    else -> t("Leave {name} and {n} rooms?", "name" to name, "n" to ticked.size)
                },
            )
        },
        text = {
            // (A line over the buttons while there is more of the list under them.)
            val line = MaterialTheme.colorScheme.outlineVariant
            LazyColumn(
                Modifier.fillMaxWidth().testTag("leave-space-rooms").drawWithContent {
                    drawContent()
                    if (more) drawLine(line, Offset(0f, size.height), Offset(size.width, size.height), DividerDefaults.Thickness.toPx())
                },
                state = at,
            ) {
                when {
                    over != null -> {
                        val left = over.left.size
                        if (left > 0) item { Text(if (left == 1) t("You left 1 room.") else t("You left {n} rooms.", "n" to left)) }
                        item { Text(t("These could not be left:"), Modifier.padding(top = Space.s)) }
                        items(over.notLeft, key = { it.id }) { room ->
                            Column(Modifier.padding(top = Space.s).testTag("not-left")) {
                                Text(if (room.id == space.id) name else room.name.ifEmpty { t("Unnamed room") }, style = MaterialTheme.typography.titleSmall)
                                ErrorText(room.problem)
                            }
                        }
                    }
                    step == Step.ASKING && told != null -> consequences(listOf(told.space) + ticked, chosen)
                    else -> {
                        problem?.let { item { ErrorText(it, urgent = true) } }
                        val said = failed
                        when {
                            said != null -> item { ErrorText(said, onRetry = ::again) }
                            told == null -> item { LoadingInline(Modifier.outset(), t("Looking up which of its rooms you are in…")) }
                            else -> item {
                                val own = costsOf(told.space, chosen)
                                Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                                    if (own.gone) Text(t("Nobody else is in this space: there is no way back."))
                                    if (own.invited) Text(t("You need an invitation to come back to this space."))
                                    if (own.onlyAdmin) Text(t("You are its only admin: nobody can change it once you have left."))
                                    if (!told.complete) {
                                        Text(t("Your server did not say in time what else is in this space, so rooms may be missing here. You stay in those."))
                                    }
                                    if (rooms.isNotEmpty()) Text(t("You stay in its rooms. Tick those you want to leave as well."))
                                }
                            }
                        }
                        if (rooms.size > 1) item(key = "all") {
                            ListRow(
                                t("All of them ({n})", "n" to rooms.size),
                                Modifier.outset().testTag("leave-all"),
                                leading = Leading.Check(ticked.size == rooms.size) { on -> chosen = if (on) rooms.map { it.id }.toSet() else emptySet() },
                                enabled = !busy,
                            )
                        }
                        items(rooms, key = { it.id }) { room ->
                            ListRow(
                                room.called(),
                                Modifier.outset().testTag("leave-room-too"),
                                supporting = costWords(room, costsOf(room, chosen)),
                                wrap = true,
                                leading = Leading.Check(room.id in chosen) { on -> chosen = if (on) chosen + room.id else chosen - room.id },
                                trailing = if (room.isSpace) Trailing.Meta(t("Space")) else Trailing.None,
                                enabled = !busy,
                            )
                        }
                    }
                }
            }
        },
        confirmButton = {
            when {
                step == Step.STUCK -> TextButton(onClick = ::again, modifier = Modifier.testTag("leave-space-again")) { Text(t("Try again")) }
                // With rooms ticked, a last question first, which names what cannot be undone.
                step == Step.CHOOSING && ticked.isNotEmpty() -> TextButton(
                    onClick = {
                        problem = null
                        asking = true
                    },
                    modifier = Modifier.testTag("leave-space-next"),
                ) { Text(t("Next")) }
                // The last question is answered at the end of what it is about: until then, on to the rest.
                step == Step.ASKING && more -> TextButton(
                    onClick = { scope.launch { at.animateScrollBy(at.layoutInfo.viewportSize.height * 0.8f) } },
                    modifier = Modifier.testTag("leave-space-more"),
                ) { Text(t("Show more")) }
                else -> DangerTextButton(onClick = ::leave, enabled = !busy && told != null && (step != Step.ASKING || settled), modifier = Modifier.testTag("leave-space-confirm")) {
                    Text(if (busy) t("Leaving…") else t("Leave"))
                }
            }
        },
        dismissButton = {
            when (step) {
                Step.STUCK -> TextButton(onClick = onDismiss) { Text(t("Close")) }
                Step.ASKING -> TextButton(enabled = !busy, onClick = { asking = false }) { Text(t("Back")) }
                Step.CHOOSING -> TextButton(enabled = !busy, onClick = onDismiss) { Text(t("Cancel")) }
            }
        },
    )
}

/** What is about to be left, by what that costs: a room can cost more than one thing. */
private fun androidx.compose.foundation.lazy.LazyListScope.consequences(rooms: List<LeavingRoom>, chosen: Set<String>) {
    val all = rooms.map { it to costsOf(it, chosen) }
    val groups = listOf(
        t("No way back, as nobody else is in it") to all.filter { it.second.gone },
        t("Only an invitation brings you back") to all.filter { it.second.invited },
        t("Left without an admin, as you are the only one") to all.filter { it.second.onlyAdmin },
        t("You can come back") to all.filter { it.second.none },
    )
    for ((title, inIt) in groups) {
        if (inIt.isEmpty()) continue
        item(key = title) { SectionHeader(title, Modifier.outset(), count = inIt.size) }
        items(inIt, key = { "$title ${it.first.id}" }) { (room, _) ->
            Text(room.called(), Modifier.fillMaxWidth().padding(vertical = Space.xs).testTag("leave-named"))
        }
    }
}
