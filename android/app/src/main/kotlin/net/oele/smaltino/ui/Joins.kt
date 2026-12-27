package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.Access
import net.oele.smaltino.t

// Joining a room, the same from wherever one is joined: "Join a room", a link to one, the rooms
// of a space. To join a large room on another server the user's own server can need minutes.
// So after a few seconds it is said that this can take long and need not be waited for, and
// closing what asked for it leaves the join going: the room then comes into the list by itself,
// and a join that fails after all is said in a toast. As the web's joins.tsx and iOS's
// Joins.swift; what counts as failed is the core's to say (joins.rs).

/** How long a join goes on before it is said that it can take minutes, in milliseconds. */
private const val JOIN_TAKES_LONG = 5_000L

/**
 * How long those words stand in a list's row before the room is no longer gone to by itself, in
 * milliseconds: until they can have been read, the user still waits.
 */
private const val JOIN_WORDS_READ = 3_000L

/** Why a join failed that nothing on the screen waits for any more, for [JoinFailedToast] to say. */
private val failedLater = mutableStateOf<Told?>(null)

/**
 * Joining from one place: a screen or a dialog, whose [scope] ends as it is closed, or
 * ([inList]) a row of a list. That place waits for the room until it is closed; and in a list,
 * where there is nothing to close, until it was said that nobody needs to wait, and there was
 * time to read that.
 */
class RoomJoin(private val scope: CoroutineScope, private val inList: Boolean = false) {
    /** Whether a room is being joined from here. */
    var joining by mutableStateOf(false)
        private set

    /** Whether that has gone on for long enough to say so. */
    var long by mutableStateOf(false)
        private set

    /** Has [ask] join [room] (what it is called there), and tells [onJoined] or [onFailed] while this place waits. */
    fun join(room: String, ask: suspend () -> String, onFailed: (String) -> Unit, onJoined: (String) -> Unit) {
        joining = true
        long = false
        scope.launch {
            var read = false
            val saying = launch {
                delay(JOIN_TAKES_LONG)
                backOnMain { long = true }
                delay(JOIN_WORDS_READ)
                backOnMain { read = true }
            }
            // To its end, also when this place is closed on the way (as `carriedThrough`, and
            // here a failure is told all the same).
            val outcome = withContext(NonCancellable) {
                try {
                    Result.success(ask())
                } catch (e: ClientException) {
                    Result.failure(e)
                }
            }
            val open = isActive
            saying.cancel()
            withContext(NonCancellable + Dispatchers.Main.immediate) {
                val waitedFor = open && !(inList && read)
                joining = false
                long = false
                outcome.fold(
                    onSuccess = { if (waitedFor) onJoined(it) },
                    onFailure = { e ->
                        val problem = errorWords(e as ClientException)
                        if (waitedFor) {
                            onFailed(problem)
                        } else {
                            failedLater.value = Told(t("Could not join {room}: {problem}", "room" to room, "problem" to problem), failed = true)
                        }
                    },
                )
            }
        }
    }
}

/** Joining from the screen or dialog this is called in: see [RoomJoin]. */
@Composable
fun rememberRoomJoin(): RoomJoin {
    val scope = rememberCoroutineScope()
    return remember { RoomJoin(scope) }
}

/** That a join can take minutes and need not be waited for, once it has gone on for a while. */
@Composable
fun JoiningLong(join: RoomJoin, modifier: Modifier = Modifier) {
    if (!join.long) return
    Text(
        t("Joining a large room can take minutes. You can close this: the room comes into your list by itself."),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("joining-long"),
    )
}

/** Says over whatever is on the screen why a join failed that nothing there waits for any more. */
@Composable
fun JoinFailedToast() = ToastOverAll(failedLater)

/** A [Toast] over whatever is on the screen, for what was done on a screen that is gone. */
@Composable
fun ToastOverAll(told: MutableState<Told?>) {
    Box(Modifier.fillMaxSize().navigationBarsPadding()) {
        // (Clear of the list's "+" and of a conversation's box.)
        Toast(told, Modifier.align(Alignment.BottomCenter).padding(bottom = UNDER_FAB))
    }
}

/**
 * The question before a room that a link leads to is joined: what the room is, as far as the
 * server can tell, and the way in. A room that lets in only those who ask is asked, with why
 * if the user says. As the web's and iOS's LinkJoining.
 */
@Composable
fun LinkJoining(client: Client, address: String, suspended: Boolean, onDismiss: () -> Unit, onJoined: (String) -> Unit) {
    val join = rememberRoomJoin()
    var problem by remember { mutableStateOf<String?>(null) }
    // Whether the room lets in only those who ask; and why the user asks.
    var asking by remember { mutableStateOf(false) }
    var reason by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("Join this room?")) },
        text = {
            Column {
                // What the room is, before it is joined, as far as the server can tell.
                RoomPreviewCard(client, address, onSeen = { asking = it?.access == Access.ASKING }) {
                    Text(t("The link leads to {address}, a room you are not in.", "address" to address))
                }
                if (asking && !join.joining) {
                    TextInput(reason, { reason = it }, Modifier.fillMaxWidth(), label = t("Why you ask (optional)"))
                }
                // Suspended: joining is refused, and said so (in place of the refusal itself).
                if (suspended) ErrorText(suspendedWords()) else problem?.let { ErrorText(it) }
                if (join.joining) LoadingView(words = t("Joining…"))
                JoiningLong(join, Modifier.padding(top = Space.m))
            }
        },
        confirmButton = {
            TextButton(
                enabled = !join.joining && !suspended,
                onClick = {
                    problem = null
                    // A room that lets in only those who ask is asked; it opens as asked for.
                    join.join(
                        address,
                        ask = { if (asking) client.knock(address, reason.trim().ifEmpty { null }) else client.join(address) },
                        onFailed = { problem = it },
                        onJoined = onJoined,
                    )
                },
            ) { Text(if (asking) t("Ask to join") else t("Join")) }
        },
        // (Closing does not cancel a join, so it is not called that.)
        dismissButton = { TextButton(onClick = onDismiss) { Text(if (join.joining) t("Close") else t("Cancel")) } },
    )
}
