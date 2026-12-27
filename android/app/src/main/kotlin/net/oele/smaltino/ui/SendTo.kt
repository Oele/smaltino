package net.oele.smaltino.ui

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.RoomListListener
import net.oele.smaltino.Laid
import net.oele.smaltino.SentToListener
import net.oele.smaltino.ShareShortcuts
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
// 26.12): words or files shared from another app, a message forwarded, or several chosen
// together, go to as many conversations as are ticked. As on the web (SendTo.tsx) and iOS
// (SendTo.swift): the conversations the user is in, sought by name, each ticked or not; how
// many on the button that sends ("Send to 3 conversations"), which is the confirmation; then
// how it went in each, as it comes: sent, or not and why, with "Try again". A touch on one
// that has it opens it. What is forwarded may have words of the user's own before it, as a
// message of their own, written under the list. The core sends to each as a message written
// there goes, and one that fails holds up none of the others (`several.rs`). What another app
// shared, to one conversation alone, is not sent at once: that conversation opens with it laid
// ready in its box ("Open in conversation"), as before several could be chosen
// ([Sharing.laid]).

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
 * a touch on its row; the button at the foot says how many and sends. Where something is
 * forwarded, a box above it for words of the user's own to go before it, in sight however long
 * the list is. [onChosen] is called with those chosen, in the list's order, and those words as
 * they were written.
 */
@Composable
fun ChooseRooms(
    client: Client,
    rooms: List<RoomSummary>,
    way: SendingWay,
    onChosen: (List<RoomSummary>, String) -> Unit,
    onDismiss: () -> Unit,
    files: Int = 0,
) {
    var sought by remember { mutableStateOf("") }
    var chosen by remember { mutableStateOf(emptySet<String>()) }
    var words by remember { mutableStateOf("") }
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
                if (files > 1) {
                    Text(t("{n} files", "n" to files), Modifier.testTag("share-files"))
                    Spacer(Modifier.height(Space.s))
                }
                SearchField(sought, { sought = it }, t("Search conversations"), "rooms-search", Modifier.fillMaxWidth(), size = SearchSize.Compact)
                Spacer(Modifier.height(Space.s))
                if (shown.isEmpty()) EmptyState(t("No conversation has that name."))
                // (The list gives way to the box under it, not the other way round. Its rows stay where
                // they are as something is said in a conversation; other words begin at its top.)
                LazyColumn(
                    Modifier.weight(1f, fill = false).semantics { contentDescription = listed },
                    state = keepingItsTop(wanted),
                ) {
                    items(shown, key = { it.id }) { room ->
                        val name = nameOf(room)
                        ListRow(
                            name,
                            Modifier.outset().testTag("choose-room"),
                            leading = Leading.Picture(client, room.pictureId, room.avatarUrl, name),
                            trailing = Trailing.Check(room.id in chosen) { on -> chosen = if (on) chosen + room.id else chosen - room.id },
                            density = RowDensity.Compact,
                        )
                    }
                }
                if (way == SendingWay.FORWARD) {
                    Spacer(Modifier.height(Space.s))
                    TextInput(
                        words,
                        { words = it },
                        Modifier.fillMaxWidth().testTag("forward-words"),
                        label = t("Add a message (optional)"),
                        kind = FieldKind.Lines(4),
                        // (As in a conversation's box.)
                        keyboard = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { onChosen(picked, words) }, enabled = picked.isNotEmpty(), modifier = Modifier.testTag("send-to")) {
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
class SendingTo(val rooms: List<RoomSummary>, val files: Int = 0, val again: suspend (RoomSummary, SentTo) -> SentTo) {
    val outcomes = mutableStateMapOf<String, SentTo>()

    /** How many of several files each conversation has by now, by room ID, once it has the first. */
    val sentFiles = mutableStateMapOf<String, Int>()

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
    NotSent.IDENTITY_CHANGED ->
        t("Not sent: someone's identity there has changed since you verified them. Open the conversation to settle that.")
    NotSent.UNREADABLE -> t("What was shared could not be read.")
    NotSent.NOT_FETCHED -> t("Not sent: the file could not be fetched.")
    NotSent.TOO_LARGE_HERE -> t("Not sent: too large to forward from this device.")
    NotSent.OTHER, null -> t("Could not be sent.")
}

/** The same of how it went in one: why a picture is not to be sent is said in the core's words ([PictureNotSent]). */
private fun notSentWords(outcome: SentTo): String =
    outcome.detail?.takeIf { outcome.why == NotSent.UNREADABLE } ?: notSentWords(outcome.why)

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
    NotSent.IDENTITY_CHANGED -> t("Someone's identity has changed since you verified them.")
    NotSent.UNREADABLE, NotSent.NOT_FETCHED, NotSent.TOO_LARGE_HERE, NotSent.OTHER -> t("Something went wrong while sending.")
}

/** Whether [unsentWords] say no more of a failure than that there was one. */
fun unexplained(why: NotSent): Boolean = when (why) {
    NotSent.UNREADABLE, NotSent.NOT_FETCHED, NotSent.TOO_LARGE_HERE, NotSent.OTHER -> true
    else -> false
}

/**
 * What a message not sent says after [unsentWords], quieter: what the server said where it
 * refused it; where it said nothing and the kind has no words of its own, how the core put it.
 * Never the refusal as the core passes it on ("[403 / M_FORBIDDEN] …").
 */
fun unsentDetail(failure: SendState.Failed): String? =
    failure.serverSaid?.let { t("The server said: {words}", "words" to it) }
        ?: failure.message.takeIf { it.isNotBlank() && unexplained(failure.why) }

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
                    val picture = Leading.Picture(client, room.pictureId, room.avatarUrl, name)
                    val outcome = sending.outcomes[room.id]
                    val progress = sending.sentFiles[room.id]?.let { sent ->
                        t("{sent} of {total} files sent", "sent" to sent, "total" to sending.files)
                    }
                    if (outcome != null && !outcome.sent) {
                        ListRow(
                            name,
                            Modifier.outset().testTag("sent-to-room"),
                            supporting = listOfNotNull(progress, notSentWords(outcome)).joinToString("\n"),
                            wrap = true,
                            leading = picture,
                            trailing = Trailing.Control {
                                TextButton(
                                    onClick = {
                                        if (sending.outcomes.remove(room.id) == null) return@TextButton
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
                            supporting = if (outcome == null) progress ?: t("Sending…") else t("Sent"),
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

/** The rooms of the list, as they are while this is on screen; null until they are there. */
@Composable
fun listedRooms(client: Client): List<RoomSummary>? {
    var rooms by remember(client) { mutableStateOf<List<RoomSummary>?>(null) }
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
internal suspend fun readShared(context: Context, file: Uri) = try {
    if (!givenByAnotherApp(file)) throw IOException("not the sharer's to give")
    readPicked(context, file)
} catch (e: CancellationException) {
    throw e
} catch (e: RuntimeException) {
    // (Whatever the other app's side throws: a leave to read that is gone, an address it does not know.)
    throw IOException(e)
}

/**
 * What was shared, on its way to several conversations: to each the files one after another, the
 * words under the first. One that is slow or refuses holds up none of the others, and "Try
 * again" goes on there with the file it stopped at.
 */
private class ShareBatch(
    private val context: Context,
    private val client: Client,
    private val what: Shared,
    rooms: List<RoomSummary>,
) {
    val summary = SendingTo(rooms, what.files.size) { room, was -> send(room.id, was) }

    // One file is read at a time, once for the conversations that are at it, and only the last
    // one read is kept: not every video for as long as how it went is on screen.
    private val reading = Mutex()
    private var ready: Pair<Int, Outgoing>? = null
    private val unreadable = mutableMapOf<Int, IOException>()
    private suspend fun prepared(index: Int, retry: Boolean): Outgoing = reading.withLock {
        ready?.takeIf { it.first == index }?.let { return@withLock it.second }
        // (One that could not be read is tried again by "Try again" alone, not for the next
        // conversation that comes to it: they all say the same.)
        if (!retry) unreadable[index]?.let { throw it }
        val text = if (index == 0) what.text else null
        val file = try {
            what.files.getOrNull(index)?.let { readShared(context, it) }
        } catch (e: IOException) {
            unreadable[index] = e
            throw e
        }
        unreadable.remove(index)
        Outgoing(text, file).also { ready = index to it }
    }

    // (A row is done with the last file, or the first that fails; not with each.)
    private val quiet = object : SentToListener {
        override fun onSent(sent: SentTo) {}
    }

    suspend fun send(id: String, was: SentTo? = null): SentTo {
        var index = summary.sentFiles[id] ?: 0
        var waiting = was?.waiting.orEmpty()
        var retry = was != null
        while (true) {
            val result = try {
                // (What waits in the conversation itself goes from there, not once more.)
                if (waiting.isNotEmpty()) client.sendAgain(id, waiting)
                else client.sendToRooms(listOf(id), prepared(index, retry), quiet).single()
            } catch (e: IOException) {
                return SentTo(id, false, NotSent.UNREADABLE, (e as? PictureNotSent)?.message, emptyList())
            } catch (e: ClientException) {
                return SentTo(id, false, NotSent.OTHER, e.message, waiting)
            }
            if (!result.sent || index >= what.files.lastIndex) return result
            waiting = emptyList()
            retry = false
            index++
            summary.sentFiles[id] = index
        }
    }
}

/** How long the conversation chosen in Android's share sheet is looked for in the list, in milliseconds, before the app asks. */
private const val LISTED_WITHIN = 5_000L

/**
 * What was shared from another app ([Sharing]), while it waits: the conversations to send it
 * to, chosen several at once ([ChooseRooms]); then it is sent to each, and how it went in
 * each is said in [SentSummary]. With one, nothing is sent: that conversation opens
 * ([onOpen]) with what was shared laid ready in its box ([Sharing.laid]), to be changed or
 * added to before "Send". The same for the one chosen in Android's share sheet already
 * ([ShareShortcuts]): nothing is asked then. Always there while signed in, so that what goes on
 * is heard whatever is on screen meanwhile.
 */
@Composable
fun ShareToRooms(client: Client, shared: Shared?, shortcuts: ShareShortcuts, onOpen: (String) -> Unit) {
    var sending by remember(client) { mutableStateOf<SendingTo?>(null) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    fun send(what: Shared, to: List<RoomSummary>) {
        val batch = ShareBatch(context, client, what, to)
        sending = batch.summary
        for (room in to) {
            scope.launch { batch.summary.listener.onSent(batch.send(room.id)) }
        }
    }
    if (shared != null) key(shared) {
        val rooms = listedRooms(client)
        val listed by rememberUpdatedState(rooms)
        var asking by remember { mutableStateOf(shared.shortcut == null) }
        fun open(room: String) {
            if (!Sharing.waiting.compareAndSet(shared, null)) return
            // (Laid ready before it opens, for its box to find.)
            Sharing.laid.value = Laid(client.userId(), room, shared)
            onOpen(room)
        }
        if (!asking) {
            LaunchedEffect(Unit) {
                // (The app may only just have been started for it: its list is waited for.)
                val wanted = shared.shortcut?.let { shortcuts.chosen(client, it) }
                val room = if (wanted == null) null else withTimeoutOrNull(LISTED_WITHIN) {
                    snapshotFlow { listed }.mapNotNull { all -> destinations(all.orEmpty()).firstOrNull { it.id == wanted } }.first()
                }
                if (room != null) open(room.id) else asking = true
            }
        }
        if (asking) ChooseRooms(
            client,
            destinations(rooms.orEmpty()),
            SendingWay.SHARE,
            files = shared.files.size,
            onChosen = { to, _ ->
                val one = to.singleOrNull()
                if (one != null) {
                    open(one.id)
                } else if (Sharing.waiting.compareAndSet(shared, null)) {
                    send(shared, to)
                }
            },
            onDismiss = { Sharing.waiting.compareAndSet(shared, null) },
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
