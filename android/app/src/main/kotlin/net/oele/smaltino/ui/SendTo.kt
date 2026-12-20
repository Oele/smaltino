package net.oele.smaltino.ui

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.IOException
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.RoomListListener
import net.oele.smaltino.Laid
import net.oele.smaltino.SentToListener
import net.oele.smaltino.Shared
import net.oele.smaltino.Sharing
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.NotSent
import net.oele.smaltino.core.Outgoing
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.SendState
import net.oele.smaltino.core.SentTo
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// Sending to several conversations at once (as Element X has shared to several rooms since
// 26.12): words or a file shared from another app, a message forwarded, or several chosen
// together, go to as many conversations as are ticked. As on the web (SendTo.tsx) and iOS
// (SendTo.swift): the conversations the user is in, sought by name, each ticked or not; how
// many on the button that sends ("Send to 3 conversations"), which is the confirmation; then
// how it went in each, as it comes: sent, or not and why, with "Try again". A touch on one
// that has it opens it. The core sends to each as a message written there goes, and one that
// fails holds up none of the others (`several.rs`). What another app shared, to one
// conversation alone, is not sent at once: that conversation opens with it laid ready in its
// box ("Open in conversation"), as before several could be chosen ([Sharing.laid]).

/** The conversations something can be sent to: those the user is in, not spaces, and not [here]. */
fun destinations(rooms: List<RoomSummary>, here: String? = null): List<RoomSummary> =
    rooms.filter { it.membership == Membership.JOINED && !it.isSpace && it.id != here }

/** How what is sent goes to the conversations chosen: forwarded from one, or shared from another app. */
enum class SendingWay { FORWARD, SHARE }

private fun nameOf(room: RoomSummary) = room.name.ifEmpty { t("Unnamed room") }

/** The words of the button that sends to [count] conversations. */
private fun sendWords(way: SendingWay, count: Int): String = when (way) {
    SendingWay.FORWARD -> when (count) {
        0 -> t("Forward")
        1 -> t("Forward to 1 conversation")
        else -> t("Forward to {n} conversations", "n" to count)
    }
    SendingWay.SHARE -> when (count) {
        0 -> t("Send")
        // (To one, what was shared waits in its box: [ShareToRooms].)
        1 -> t("Open in conversation")
        else -> t("Send to {n} conversations", "n" to count)
    }
}

/**
 * The conversations to send to, several at once, in a dialog: sought by name, each ticked by
 * a touch on its row; the button at the foot says how many and sends. [onChosen] is called
 * with those chosen, in the list's order.
 */
@Composable
fun ChooseRooms(
    client: Client,
    rooms: List<RoomSummary>,
    way: SendingWay,
    onChosen: (List<RoomSummary>) -> Unit,
    onDismiss: () -> Unit,
) {
    var sought by remember { mutableStateOf("") }
    var chosen by remember { mutableStateOf(emptySet<String>()) }
    val wanted = sought.trim()
    val shown = if (wanted.isEmpty()) rooms else rooms.filter { nameOf(it).contains(wanted, ignoreCase = true) }
    // (One that went meanwhile is no longer among those chosen.)
    val picked = rooms.filter { it.id in chosen }
    val listed = if (way == SendingWay.FORWARD) t("Rooms to forward to") else t("Conversations to share to")
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag("choose-rooms"),
        title = { Text(if (way == SendingWay.FORWARD) t("Forward to") else t("Share to")) },
        text = {
            Column {
                SearchField(sought, { sought = it }, t("Search conversations"), "rooms-search", Modifier.fillMaxWidth(), size = SearchSize.Compact)
                Spacer(Modifier.height(Space.s))
                if (shown.isEmpty()) EmptyState(t("No conversation has that name."))
                LazyColumn(Modifier.semantics { contentDescription = listed }) {
                    items(shown, key = { it.id }) { room ->
                        val name = nameOf(room)
                        ListRow(
                            name,
                            Modifier.outset().testTag("choose-room"),
                            leading = Leading.Picture(client, room.id, room.avatarUrl, name),
                            trailing = Trailing.Check(room.id in chosen) { on -> chosen = if (on) chosen + room.id else chosen - room.id },
                            density = RowDensity.Compact,
                        )
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { onChosen(picked) }, enabled = picked.isNotEmpty(), modifier = Modifier.testTag("send-to")) {
                Text(sendWords(way, picked.size))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/**
 * Where something is being sent, and how it went in each conversation so far, by room ID;
 * [again] is "Try again" for one, told how it went there before.
 */
class SendingTo(val rooms: List<RoomSummary>, val again: suspend (RoomSummary, SentTo) -> SentTo) {
    val outcomes = mutableStateMapOf<String, SentTo>()

    /** Hears how it went in each, as it comes. */
    val listener = object : SentToListener {
        override fun onSent(sent: SentTo) = onMain { outcomes[sent.roomId] = sent }
    }
}

/**
 * What a conversation it was not sent to says of why, in the same words as on the web and iOS:
 * the kinds the core tells apart ([NotSent], several.rs); what the server said goes to the logs.
 */
fun notSentWords(why: NotSent?): String = when (why) {
    NotSent.NOT_ALLOWED -> t("Not sent: you may not send there, or you left it.")
    NotSent.TOO_LARGE -> t("Not sent: it is too large for the server.")
    NotSent.TOO_MANY -> t("Not sent: too many at once. Try again in a moment.")
    NotSent.NO_CONNECTION -> t("Not sent: no connection to the server.")
    NotSent.ROOM_GONE -> t("Not sent: the conversation is gone or was replaced.")
    NotSent.SUSPENDED -> t("Not sent: your account is suspended.")
    NotSent.UNREADABLE -> t("What was shared could not be read.")
    NotSent.OTHER, null -> t("Could not be sent.")
}

/**
 * What a message not sent says under it of why, in the same words as on the web and iOS: by
 * the kind of failure the core tells apart (`NotSent`, several.rs).
 */
fun unsentWords(why: NotSent): String = when (why) {
    NotSent.NOT_ALLOWED -> t("You may not write in this conversation.")
    NotSent.ROOM_GONE -> t("This conversation is gone or was replaced.")
    NotSent.TOO_LARGE -> t("It is too large for the server.")
    NotSent.TOO_MANY -> t("Too many at once. Try again in a moment.")
    NotSent.NO_CONNECTION -> t("No connection to the server.")
    NotSent.SUSPENDED -> t("Your account is suspended: you can read, but not send.")
    NotSent.UNREADABLE, NotSent.OTHER -> t("Something went wrong while sending.")
}

/**
 * What a message not sent says after [unsentWords], quieter: what the server said where it
 * refused it; where it said nothing and the kind has no words of its own, how the core put it.
 * Never the refusal as the core passes it on ("[403 / M_FORBIDDEN] …").
 */
fun unsentDetail(failure: SendState.Failed): String? =
    failure.serverSaid?.let { t("The server said: {words}", "words" to it) }
        ?: failure.message.takeIf { it.isNotBlank() && (failure.why == NotSent.OTHER || failure.why == NotSent.UNREADABLE) }

/** What the dialog that says how it went is headed with. */
private fun headed(sending: SendingTo): String {
    val total = sending.rooms.size
    val done = sending.rooms.count { it.id in sending.outcomes }
    val failed = sending.rooms.count { sending.outcomes[it.id]?.sent == false }
    return when {
        done < total -> if (total == 1) t("Sending…") else t("Sending to {n} conversations…", "n" to total)
        failed > 0 -> if (total == 1) t("Not sent") else t("Not sent to {n} of {total} conversations", "n" to failed, "total" to total)
        else -> if (total == 1) t("Sent") else t("Sent to {n} conversations", "n" to total)
    }
}

/**
 * How sending to several conversations went, in each, as it comes: "Sending…", "Sent", or
 * "Not sent" and why, with "Try again". A touch on one that has it opens it ([onOpen]).
 */
@Composable
fun SentSummary(client: Client, sending: SendingTo, onOpen: (String) -> Unit, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val title = headed(sending)
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag("sent-to"),
        title = { Text(title, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) },
        text = {
            LazyColumn(Modifier.semantics { contentDescription = title }) {
                items(sending.rooms, key = { it.id }) { room ->
                    val name = nameOf(room)
                    val picture = Leading.Picture(client, room.id, room.avatarUrl, name)
                    val outcome = sending.outcomes[room.id]
                    if (outcome != null && !outcome.sent) {
                        ListRow(
                            name,
                            Modifier.outset().testTag("sent-to-room"),
                            supporting = notSentWords(outcome.why),
                            supportingLines = 2,
                            leading = picture,
                            trailing = Trailing.Control {
                                TextButton(
                                    onClick = {
                                        sending.outcomes.remove(room.id)
                                        scope.launch {
                                            sending.outcomes[room.id] = try {
                                                sending.again(room, outcome)
                                            } catch (e: ClientException) {
                                                outcome.copy(why = NotSent.OTHER, detail = e.message)
                                            }
                                        }
                                    },
                                    modifier = Modifier.testTag("send-again"),
                                ) { Text(t("Try again")) }
                            },
                        )
                    } else {
                        ListRow(
                            name,
                            Modifier.outset().testTag("sent-to-room"),
                            supporting = if (outcome == null) t("Sending…") else t("Sent"),
                            leading = picture,
                            onClick = { onOpen(room.id) },
                        )
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss, modifier = Modifier.testTag("sent-done")) { Text(t("Done")) } },
    )
}

/** The rooms of the list, as they are while this is on screen. */
@Composable
fun listedRooms(client: Client): List<RoomSummary> {
    var rooms by remember(client) { mutableStateOf(emptyList<RoomSummary>()) }
    DisposableEffect(client) {
        val listed = client.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = onMain { rooms = list.rooms }
            },
        )
        onDispose { listed.cancel() }
    }
    return rooms
}

/**
 * Reads a file shared from another app, as one picked to send is read ([readPicked]: a
 * photo made smaller, a video's still): only one the other app lends ([givenByAnotherApp]).
 */
@Throws(IOException::class)
private suspend fun readShared(context: Context, file: Uri) = try {
    if (!givenByAnotherApp(file)) throw IOException("not the sharer's to give: $file")
    readPicked(context, file)
} catch (e: SecurityException) {
    throw IOException(e)
}

/**
 * What was shared from another app ([Sharing]), while it waits: the conversations to send it
 * to, chosen several at once ([ChooseRooms]); then it is sent to each, and how it went in
 * each is said in [SentSummary]. With one, nothing is sent: that conversation opens
 * ([onOpen]) with what was shared laid ready in its box ([Sharing.laid]), to be changed or
 * added to before "Send". Always there while signed in, so that what goes on is heard
 * whatever is on screen meanwhile.
 */
@Composable
fun ShareToRooms(client: Client, onOpen: (String) -> Unit) {
    val shared by Sharing.waiting.collectAsStateWithLifecycle()
    var sending by remember(client) { mutableStateOf<SendingTo?>(null) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    fun send(what: Shared, to: List<RoomSummary>) {
        // Read once, for every conversation and for "Try again".
        var outgoing: Outgoing? = null
        suspend fun prepared(): Outgoing =
            outgoing ?: Outgoing(what.text, what.file?.let { readShared(context, it) }).also { outgoing = it }
        suspend fun sendTo(rooms: List<RoomSummary>, listener: SentToListener): List<SentTo> = try {
            client.sendToRooms(rooms.map { it.id }, prepared(), listener)
        } catch (e: IOException) {
            rooms.map { SentTo(it.id, false, NotSent.UNREADABLE, e.message, emptyList()) }.onEach(listener::onSent)
        }
        val quiet = object : SentToListener {
            override fun onSent(sent: SentTo) {}
        }
        val run = SendingTo(to) { room, was ->
            if (was.waiting.isNotEmpty()) client.sendAgain(room.id, was.waiting) else sendTo(listOf(room), quiet).first()
        }
        sending = run
        scope.launch {
            try {
                sendTo(to, run.listener)
            } catch (e: ClientException) {
                to.filter { it.id !in run.outcomes }.forEach { run.outcomes[it.id] = SentTo(it.id, false, NotSent.OTHER, e.message, emptyList()) }
            }
        }
    }
    shared?.let { what ->
        ChooseRooms(
            client,
            destinations(listedRooms(client)),
            SendingWay.SHARE,
            onChosen = { to ->
                Sharing.waiting.value = null
                val one = to.singleOrNull()
                if (one != null) {
                    // (Laid ready before it opens, for its box to find.)
                    Sharing.laid.value = Laid(one.id, what)
                    onOpen(one.id)
                } else {
                    send(what, to)
                }
            },
            onDismiss = { Sharing.waiting.value = null },
        )
    }
    sending?.let { run ->
        SentSummary(
            client,
            run,
            onOpen = { id ->
                sending = null
                onOpen(id)
            },
            onDismiss = { sending = null },
        )
    }
}
