package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextAlign
import kotlinx.coroutines.launch
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.JoinRequestsListener
import net.oele.smaltino.RoomDetailsListener
import net.oele.smaltino.core.JoinRequest
import net.oele.smaltino.core.RoomDetails
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// Knocking: asking to join a room whose rule is that anyone may ask and someone in it lets
// them in; and, in such a room, letting in or refusing who asked. As on the web.

/** In place of a room the user asked to join: what happens next, and the way to withdraw. */
@Composable
fun AskedToJoin(client: Client, room: RoomSummary, onWithdrawn: () -> Unit) {
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    Column(
        Modifier.fillMaxSize().padding(Space.xl).testTag("asked-to-join"),
        verticalArrangement = Arrangement.spacedBy(Space.m, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(t("You asked to join {room}.", "room" to room.name.ifEmpty { t("this room") }), textAlign = TextAlign.Center)
        Text(
            t("Someone in it will let you in, or not. You will see it here."),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        problem?.let { ErrorText(it, textAlign = TextAlign.Center) }
        TextButton(
            enabled = !busy,
            onClick = {
                busy = true
                scope.launch {
                    try {
                        // (To its end: the room is no longer asked for, and this page goes.)
                        carriedThrough { client.leaveRoom(room.id) }
                        onWithdrawn()
                    } catch (e: ClientException) {
                        problem = e.message
                        busy = false
                    }
                }
            },
            modifier = Modifier.testTag("withdraw-request"),
        ) { Text(if (busy) t("Withdrawing…") else t("Withdraw request")) }
    }
}

/**
 * Over a conversation, for those who may invite: how many ask to join, leading to the list
 * of them, each with why they ask, to let in or refuse (with why, if wanted).
 */
@Composable
fun JoinRequestsBar(client: Client, roomId: String) {
    var requests by remember(client, roomId) { mutableStateOf<List<JoinRequest>>(emptyList()) }
    var mayInvite by remember(client, roomId) { mutableStateOf(false) }
    var open by remember(client, roomId) { mutableStateOf(false) }
    fun shown(now: List<JoinRequest>) {
        requests = now
        if (now.isEmpty()) open = false
    }
    DisposableEffect(client, roomId) {
        val listening = try {
            client.subscribeJoinRequests(
                roomId,
                object : JoinRequestsListener {
                    override fun onUpdate(requests: List<JoinRequest>) = onMain { shown(requests) }
                },
            )
        } catch (_: ClientException) {
            null
        }
        val details = try {
            client.subscribeRoomDetails(
                roomId,
                object : RoomDetailsListener {
                    override fun onUpdate(details: RoomDetails) = onMain { mayInvite = details.canInvite }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose {
            listening?.cancel()
            details?.cancel()
        }
    }
    // (A band: it opens out as the first asks, and folds away as the last is answered.)
    BandOf(requests.takeIf { mayInvite && it.isNotEmpty() }) { asking ->
        Banner(
            Tone.Info,
            if (asking.size == 1) t("1 person asks to join") else t("{n} people ask to join", "n" to asking.size),
            Modifier.testTag("join-requests"),
            icon = Drawing.People,
            actions = listOf(BannerAction(t("View"), { open = true }, main = true, tag = "join-requests-view")),
        )
    }
    if (open && mayInvite && requests.isNotEmpty()) JoinRequestsDialog(client, roomId, requests) { open = false }
}

/**
 * Who asks to join, each with why, to let in or refuse: from the bar over the conversation,
 * which closes it as the last is answered; and from the room's info, which keeps it open
 * ([keptWhenEmpty]) and says when nobody asks.
 */
@Composable
internal fun JoinRequestsDialog(
    client: Client,
    roomId: String,
    requests: List<JoinRequest>,
    keptWhenEmpty: Boolean = false,
    onDismiss: () -> Unit,
) {
    var busy by remember { mutableStateOf<String?>(null) }
    var refusing by remember { mutableStateOf<String?>(null) }
    var why by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun answer(userId: String, letIn: Boolean, reason: String? = null) {
        busy = userId
        problem = null
        scope.launch {
            try {
                client.answerJoinRequest(roomId, userId, letIn, reason)
                refusing = null
            } catch (e: ClientException) {
                problem = e.message
            }
            busy = null
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        // (One answer alone, in the confirm slot: nothing here is lost by closing it.)
        confirmButton = { TextButton(onClick = onDismiss) { Text(t("Close")) } },
        title = { Text(t("Asking to join")) },
        text = {
            Column {
            if (keptWhenEmpty && requests.isEmpty()) {
                EmptyState(t("Nobody is asking to join right now."), Modifier.testTag("join-requests-none"))
            }
            // One that is let in or refused goes, and the others close up, in sight; another
            // asking comes in among them.
            val settled = filled(requests.isNotEmpty())
            LazyColumn(verticalArrangement = Arrangement.spacedBy(Space.m)) {
                items(requests, key = { it.userId }) { request ->
                    val name = request.displayName ?: localpart(request.userId)
                    Column(moving(settled)) {
                        ListRow(
                            name,
                            Modifier.outset(),
                            supporting = request.userId,
                            leading = Leading.Picture(client, request.userId, request.avatarUrl, name),
                        )
                        // Why they ask, and the answers: under the row, in line with its words.
                        Column(Modifier.padding(start = RowDensity.TwoLine.words), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                            request.reason?.let { Text("“$it”", fontStyle = FontStyle.Italic) }
                            if (refusing == request.userId) {
                                TextInput(why, { why = it }, Modifier.fillMaxWidth().testTag("refuse-why"), label = t("Why (optional)"))
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                    TextButton(onClick = { refusing = null }) { Text(t("Cancel")) }
                                    DangerTextButton(enabled = busy == null, onClick = { answer(request.userId, false, why.trim().ifEmpty { null }) }) {
                                        Text(t("Refuse"))
                                    }
                                }
                            } else {
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.End)) {
                                    DangerTextButton(
                                        enabled = busy == null,
                                        onClick = {
                                            why = ""
                                            refusing = request.userId
                                        },
                                        modifier = Modifier.semantics { contentDescription = t("Refuse {name}", "name" to name) },
                                    ) { Text(t("Refuse")) }
                                    Button(
                                        enabled = busy == null,
                                        onClick = { answer(request.userId, true) },
                                        modifier = Modifier.testTag("let-in").semantics { contentDescription = t("Let {name} in", "name" to name) },
                                    ) { Text(t("Let in")) }
                                }
                            }
                        }
                    }
                }
            }
            problem?.let { ErrorText(it) }
            }
        },
    )
}
