package net.oele.smaltino.ui

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.draw.drawBehind
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.semantics.onClick
import net.oele.smaltino.t
import net.oele.smaltino.core.RoomSummary
import androidx.compose.ui.platform.testTag
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.LazyColumn
import android.content.ClipData
import android.content.ClipboardManager
import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.PostingListener
import net.oele.smaltino.TypingListener
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.Posting
import net.oele.smaltino.core.Reader
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.core.MessageVersion
import net.oele.smaltino.core.EventSource
import net.oele.smaltino.onMain

/** What the composer is writing: a new message, an answer to one, or a new text for one. */
sealed interface Draft {
    data object New : Draft

    data class Reply(val to: TimelineItem.Event) : Draft

    /** `words`: those to begin with, of a correction that could not be sent; else the message's own. */
    data class Edit(val item: TimelineItem.Event, val words: String? = null) : Draft
}

/** Which message its actions are for, at their top: who sent it, when, and its first words. */
@Composable
private fun AboutMessage(client: Client, item: TimelineItem.Event) {
    val sender = senderOf(item)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.s).semantics(mergeDescendants = true) {}.testTag("actions-about"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        Avatar(client, item.sender, item.senderAvatar, sender, 40.dp)
        Column(Modifier.weight(1f)) {
            Text(sender, style = MaterialTheme.typography.labelLarge, maxLines = lines(1), overflow = TextOverflow.Ellipsis)
            Text(preview(item), style = MaterialTheme.typography.bodyMedium, color = muted, maxLines = lines(1, PREVIEW_LINES), overflow = TextOverflow.Ellipsis)
        }
        Text(readAt(LocalContext.current, item.timestamp.toLong()), style = MaterialTheme.typography.bodySmall, color = muted)
    }
}

/**
 * What can be done with one message, offered after a long press on it: react, answer,
 * correct, copy, delete. Only what the core says is possible for this message is there.
 * Above it all, which message it is about, and why it carries a shield, if it does.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MessageActions(
    client: Client,
    item: TimelineItem.Event,
    mayDeleteOthers: Boolean,
    onDismiss: () -> Unit,
    /** The key, plus the shortcode of a pack emoji chosen explicitly in the picker. */
    onReact: (String, String?) -> Unit,
    onReply: () -> Unit,
    onEdit: () -> Unit,
    /** Changes a poll of the user's own, in a form; none where that cannot be done, or not any more. */
    onEditPoll: (suspend (question: String, answers: List<String>, several: Boolean, hidden: Boolean) -> Unit)? = null,
    /** Told as that form closes by itself, the poll not to be changed any more: what was typed is gone. */
    onPollClosed: () -> Unit = {},
    /** Deletes it, with why if the user says: the room can read that. */
    onDelete: (String) -> Unit,
    /** A link to the message, for others; null while the timeline is not open. */
    permalink: (suspend () -> String)?,
    /** The rooms it can be sent on to, and the sending, with what the user wrote to go before it. */
    rooms: List<RoomSummary>,
    onForward: (List<RoomSummary>, String) -> Unit,
    /** Reports it, with the reason given, if any, and whether to ignore who wrote it as well; none where that cannot be done. */
    onReport: ((String?, Boolean) -> Unit)?,
    /** Opens the thread under the message; none where that cannot be done. */
    onThread: (() -> Unit)? = null,
    /** Whether the message is pinned; unknown, or not the user's to change, without it. */
    pinned: Boolean? = null,
    /** Called to pin the message (true) or take it off the pinned ones. */
    onPin: (Boolean) -> Unit = {},
    /** Whether a change of the pins is on its way: then no other is offered (Pinning.kt). */
    pinsChanging: Boolean = false,
    /** The room the message is in, for the room's own emoji among the reactions. */
    roomId: String? = null,
    /** Every version of the message, oldest first, for one that was corrected. */
    versions: (suspend () -> List<MessageVersion>)? = null,
    /** Begins choosing several messages to forward together, with this one. */
    onChoose: (() -> Unit)? = null,
    /** Of a message that hides a part of itself, its links that are in sight ([linksInSight]): only those are offered. */
    inSight: List<String>? = null,
    /** With developer mode on: the message's source, as the server sent it and decrypted. */
    source: (suspend () -> EventSource)? = null,
    /**
     * What the user may add to the room, by its power levels ([posting]): answering and
     * correcting go with writing, and reacting is offered only where the user may.
     */
    posting: Posting = ANYTHING,
) {
    var showingSource by remember { mutableStateOf(false) }
    if (showingSource && source != null) {
        EventSourceDialog(source, onDismiss)
        return
    }
    var confirming by remember { mutableStateOf(false) }
    var forwarding by remember { mutableStateOf(false) }
    var reporting by remember { mutableStateOf(false) }
    var polling by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    // Suspended: what others would see (an answer, a reaction, an edit, a pin, a forward) is
    // not offered; the rest is (Restricted.kt).
    val suspended = LocalSuspended.current
    val (text, standsIn) = messageText(item.body)
    // The reactions one touch away: the emoji picked most often, then the usual ones, as they
    // were when this opened (Emojis.quickReactions, as on the web and iOS).
    val quick = Emojis.quickReactions(rememberPickedMostOften(client))

    // What a corrected message said before, as Element has it: a list to look at, in a sheet
    // as the other lists are ([ListSheet]). Each version as it was written, under when.
    var history by remember { mutableStateOf<List<MessageVersion>?>(null) }
    history?.let { shown ->
        ListSheet(t("Earlier versions"), onDismiss) {
            LazyColumn(Modifier.fillMaxWidth().testTag("versions"), contentPadding = PaddingValues(top = Space.s, bottom = Space.l)) {
                itemsIndexed(shown) { index, version ->
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.s).testTag("version"),
                        verticalArrangement = Arrangement.spacedBy(Space.xxs),
                    ) {
                        val time = fullTime(context, version.timestamp.toLong())
                        Text(
                            if (index == 0) t("Sent {time}", "time" to time) else t("Corrected {time}", "time" to time),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(version.text, style = MaterialTheme.typography.bodyLarge)
                    }
                }
            }
        }
        return
    }

    var picking by remember { mutableStateOf(false) }
    if (picking) {
        val custom = roomId?.let { room ->
            CustomEmoji(client, room) { image ->
                onReact(image.url, image.name)
                onDismiss()
            }
        }
        EmojiPicker(onDismiss = onDismiss, custom = custom, user = client.userId()) {
            onReact(it, null)
            onDismiss()
        }
        return
    }

    if (confirming) {
        // (Not one with the reason of a report, which nobody in the room is told.)
        var why by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(t("Delete this message?")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.l)) {
                    Text(t("It is deleted for everyone in the conversation."))
                    TextInput(
                        why,
                        { why = it },
                        Modifier.fillMaxWidth().testTag("delete-reason"),
                        label = t("Reason (optional)"),
                        supporting = t("Others in the room can see the reason."),
                        limit = 300,
                    )
                }
            },
            confirmButton = {
                DangerTextButton(onClick = {
                    onDelete(why.trim())
                    onDismiss()
                }) { Text(t("Delete")) }
            },
            dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
        )
        return
    }

    if (forwarding) {
        // To one conversation or several, as on the web (SendTo.kt).
        ChooseRooms(client, rooms, SendingWay.FORWARD, onChosen = { to, words ->
            onForward(to, words)
            onDismiss()
        }, onDismiss = onDismiss)
        return
    }

    if (reporting && onReport != null) {
        var reason by remember { mutableStateOf("") }
        // Only where it is chosen, and each time anew: nothing they write is shown any more, in any room.
        var ignore by remember { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(t("Report this message?")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.l)) {
                    Text(t("It is reported to those who run your server. Nobody in the conversation is told."))
                    TextInput(reason, { reason = it }, Modifier.fillMaxWidth().testTag("report-reason"), label = t("Reason (optional)"), limit = 300)
                    ListRow(
                        t("Also ignore this person"),
                        Modifier.outset().testTag("report-ignore"),
                        supporting = item.sender,
                        trailing = Trailing.Check(ignore) { ignore = it },
                        wrap = true,
                    )
                }
            },
            confirmButton = {
                DangerTextButton(modifier = Modifier.testTag("report-confirm"), onClick = {
                    onReport(reason.trim().ifEmpty { null }, ignore)
                    onDismiss()
                }) { Text(t("Report")) }
            },
            dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
        )
        return
    }

    if (polling) {
        val poll = item.body as? EventBody.Poll
        // Its change on its way: the poll can read as that already, or have been voted in, and the
        // core says how it went.
        var saving by remember { mutableStateOf(false) }
        // Voted in, ended or changed elsewhere while the form was open: it closes, and says why.
        if (poll == null || roomId == null || suspended || (onEditPoll == null && !saving)) {
            LaunchedEffect(Unit) {
                onPollClosed()
                onDismiss()
            }
        } else {
            // (Without `onEditPoll` a change is on its way, and the form takes no other.)
            PollDialog(roomId, poll, onDone = onDismiss, onSaving = { saving = it }, submit = onEditPoll ?: { _, _, _, _ -> })
        }
        return
    }

    // What can be done with a message comes up from below, as Material has it: a sheet,
    // sent away with a swipe down, a touch beside it or the back key.
    ModalBottomSheet(onDismissRequest = onDismiss) {
        run {
            Column(Modifier.semantics { paneTitle = t("Message actions") }.padding(bottom = Space.s).verticalScroll(rememberScrollState())) {
                // Which message it is about.
                AboutMessage(client, item)
                HorizontalDivider(Modifier.padding(vertical = Space.xs))
                // Why the message carries a shield, where it does.
                item.shield?.let {
                    ShieldWhy(it)
                    HorizontalDivider(Modifier.padding(vertical = Space.xs))
                }
                // And who shared it with the user, where it was sent before they came.
                item.sharedBy?.let {
                    SharedWhy(it)
                    HorizontalDivider(Modifier.padding(vertical = Space.xs))
                }
                if (item.actionable && !suspended && posting.mayReact) {
                    Row(Modifier.fillMaxWidth().padding(horizontal = Space.s)) {
                        // Each gets the same share of the width, however narrow the screen.
                        for (key in quick) {
                            Box(
                                Modifier
                                    .weight(1f)
                                    .clip(RoundedCornerShape(Radius.m))
                                    .clickable(role = Role.Button) {
                                        // Picked, as one from all of them is: counted once more.
                                        Emojis.picked(context, key, client)
                                        onReact(key, null)
                                        onDismiss()
                                    }
                                    .padding(vertical = Space.m)
                                    .semantics { contentDescription = t("React with {key}", "key" to key) },
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(key, style = MaterialTheme.typography.titleLarge)
                            }
                        }
                        // And any other, from all there are: a cell as the emoji have, with the
                        // drawing of more (three dots) where it had them as a character.
                        Box(
                            Modifier
                                .weight(1f)
                                .clip(RoundedCornerShape(Radius.m))
                                .clickable(role = Role.Button) { picking = true }
                                .padding(vertical = Space.m)
                                .semantics { contentDescription = t("More reactions") }
                                .testTag("more-reactions"),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                Drawing.More.image,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(24.dp).testTag("more-reactions-drawing"),
                            )
                        }
                    }
                    HorizontalDivider(Modifier.padding(vertical = Space.xs))
                }
                if (item.actionable && !suspended && posting.mayPost) {
                    SheetAction(Drawing.Reply, t("Reply")) {
                        onReply()
                        onDismiss()
                    }
                }
                if (item.body is EventBody.Poll) {
                    // (A form of its own; what is in the box stays as it is.)
                    if (onEditPoll != null && !suspended) {
                        SheetAction(Drawing.Edit, t("Edit poll"), modifier = Modifier.testTag("poll-edit")) { polling = true }
                    }
                } else if (item.editable && !suspended && posting.mayPost) {
                    SheetAction(Drawing.Edit, t("Edit")) {
                        onEdit()
                        onDismiss()
                    }
                }
                if (text.isNotEmpty() && !standsIn) {
                    SheetAction(Drawing.Copy, t("Copy text")) {
                        context.getSystemService(ClipboardManager::class.java)
                            // (What it hides with the marks that say so, not in the clear or not at
                            // all: `links` is there then. As on the web and iOS.)
                            ?.setPrimaryClip(ClipData.newPlainText(t("Message"), item.typed?.takeIf { item.links != null } ?: text))
                        onDismiss()
                    }
                }
                // The block of code in it, where it holds exactly one: copied by itself, as the
                // button in the block does (Formatted.kt, `CopyCode`); of several, each has only
                // its button. As on the web and iOS.
                val code = remember(item.body) { codeBlocksOf(item.body).singleOrNull() }
                if (code != null && !standsIn) {
                    SheetAction(Drawing.Copy, t("Copy code")) {
                        context.getSystemService(ClipboardManager::class.java)
                            ?.setPrimaryClip(ClipData.newPlainText(t("Code"), code))
                        onDismiss()
                    }
                }
                // A link in it can be taken by itself: each one, when there are a few.
                val links = remember(text, inSight) { inSight?.take(LINKS_OFFERED) ?: linksIn(text) }
                for (link in links) {
                    SheetAction(Drawing.Link, if (links.size == 1) t("Copy link") else t("Copy link: {link}", "link" to (link.substringAfter("://").take(32)))) {
                        context.getSystemService(ClipboardManager::class.java)
                            ?.setPrimaryClip(ClipData.newPlainText(t("Link"), link))
                        onDismiss()
                    }
                }
                if (item.actionable && permalink != null) {
                    SheetAction(Drawing.Link, t("Copy link to message")) {
                        scope.launch {
                            try {
                                val link = permalink()
                                context.getSystemService(ClipboardManager::class.java)
                                    ?.setPrimaryClip(ClipData.newPlainText(t("Link to message"), link))
                            } catch (_: ClientException) {
                                // Nothing is copied; the list of things to do just closes.
                            }
                            onDismiss()
                        }
                    }
                    if (onChoose != null && !suspended) {
                        SheetAction(Drawing.Save, t("Select")) {
                            onChoose()
                            onDismiss()
                        }
                    }
                    if (item.edited && versions != null) {
                        SheetAction(Drawing.Edit, t("Earlier versions")) {
                            scope.launch {
                                history = try {
                                    versions()
                                } catch (_: ClientException) {
                                    null
                                }
                                if (history == null) onDismiss()
                            }
                        }
                    }
                    if (onThread != null) {
                        SheetAction(Drawing.Chat, t("Reply in thread")) {
                            onDismiss()
                            onThread()
                        }
                    }
                    if (pinned != null && !suspended) {
                        SheetAction(Drawing.Pin, if (pinned) t("Unpin") else t("Pin"), enabled = !pinsChanging, modifier = Modifier.testTag("action-pin")) {
                            onDismiss()
                            onPin(!pinned)
                        }
                    }
                    if (rooms.isNotEmpty() && !suspended) SheetAction(Drawing.Forward, t("Forward")) { forwarding = true }
                    // With developer mode on: the event as the server sent it, and decrypted.
                    if (source != null) SheetAction(Drawing.Code, t("View source"), modifier = Modifier.testTag("view-source")) { showingSource = true }
                    if (!item.isOwn && onReport != null) {
                        SheetAction(Drawing.Report, t("Report"), danger = true, modifier = Modifier.testTag("report-message")) { reporting = true }
                    }
                }
                // One's own, and anyone's for those who keep order in the room.
                if ((item.isOwn || mayDeleteOthers) && item.actionable) {
                    SheetAction(Drawing.Delete, t("Delete"), danger = true) { confirming = true }
                }
            }
        }
    }
}

/** The most links of one message that are offered for copying. */
private const val LINKS_OFFERED = 4

/**
 * The web addresses written in `text` (as [ADDRESS] finds them), each once, without the full
 * stop or bracket after it; one written from `www.` on with `https://` before it.
 */
fun linksIn(text: String): List<String> =
    ADDRESS.findAll(text)
        .map { withScheme(it.value.trimEnd('.', ',', ';', ':', '!', '?', ')', ']', '\'')) }
        .distinct().take(LINKS_OFFERED).toList()

/** One action row, shared with the room details screen. */
@Composable
internal fun Action(drawing: Drawing, label: String, danger: Boolean = false, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: (() -> Unit)?) {
    ListRow(label, modifier, leading = Leading.Icon(drawing), danger = danger, enabled = enabled, onClick = onClick)
}

/** One thing to do in a sheet: an [Action], kept from the edge of the screen ([keptFromEdge]). */
@Composable
internal fun SheetAction(drawing: Drawing, label: String, danger: Boolean = false, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    val (row, cut) = keptFromEdge(modifier)
    Action(drawing, label, danger, row, enabled, if (cut) null else onClick)
}

/**
 * One of a few to choose in a sheet (how much to hear of a room): a row with its mark, kept
 * from the edge of the screen as [SheetAction] is ([keptFromEdge]). Cut off, it still says
 * whether it holds.
 */
@Composable
internal fun SheetChoice(label: String, chosen: Boolean, modifier: Modifier = Modifier, wrap: Boolean = false, onChoose: () -> Unit) {
    val (row, cut) = keptFromEdge(modifier)
    ListRow(label, row, leading = Leading.Radio(chosen, if (cut) null else onChoose), wrap = wrap)
}

/**
 * Whether a message of one's own is on its way or with the server: the mark Element has.
 * With [words], they are written before it and say it (a picture's "Sent", as on the web).
 */
@Composable
fun Receipt(sent: Boolean, modifier: Modifier = Modifier, words: String? = null) {
    val color = MaterialTheme.colorScheme.onSurfaceVariant
    if (words == null) {
        val label = if (sent) t("Sent") else t("Sending…")
        ReceiptMark(sent, color, modifier.testTag("receipt").semantics { contentDescription = label })
        return
    }
    Row(
        modifier.testTag("receipt").semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        Text(words, style = MaterialTheme.typography.labelSmall, color = color, modifier = Modifier.weight(1f, fill = false))
        ReceiptMark(sent, color, Modifier)
    }
}

/** The mark itself: an open circle on the way to the server, a ticked one once it is there. */
@Composable
private fun ReceiptMark(sent: Boolean, color: Color, modifier: Modifier) {
    Canvas(modifier.size(14.dp)) {
        // Drawn on a grid of 16, like the web client's.
        val unit = size.minDimension / 16f
        val stroke = Stroke(width = 1.4f * unit, cap = StrokeCap.Round, join = StrokeJoin.Round)
        drawCircle(color, radius = 6.25f * unit, style = stroke)
        if (sent) {
            val check = Path().apply {
                moveTo(5.3f * unit, 8.3f * unit)
                lineTo(7.2f * unit, 10.2f * unit)
                lineTo(10.8f * unit, 6.2f * unit)
            }
            drawPath(check, color, style = stroke)
        }
    }
}

/** How long a picture may be on its way before the user is told it still is. As on the web. */
private const val SLOW_SEND = 10_000L

/**
 * Where a picture of one's own stands while it is on its way: "Sending…", after a while that
 * it still is, and a way to stop it, asked first ([onStop]). The send queue has the upload;
 * the message is taken out by its item, and where it reached the server meanwhile the server
 * is asked to remove it. As the web's PendingPicture.
 */
@Composable
fun PendingPicture(onStop: () -> Unit, modifier: Modifier = Modifier) {
    val slow by produceState(false) {
        delay(SLOW_SEND)
        value = true
    }
    var asking by remember { mutableStateOf(false) }
    Row(modifier.testTag("pending-picture"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
        Receipt(
            sent = false,
            words = if (slow) t("Still sending. Check your connection.") else t("Sending…"),
            modifier = Modifier.weight(1f, fill = false).semantics { liveRegion = LiveRegionMode.Polite },
        )
        TextButton(onClick = { asking = true }, modifier = Modifier.testTag("stop-sending")) { Text(t("Stop sending")) }
    }
    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(t("Stop sending this attachment?")) },
            text = { Text(t("If it was already sent, Smaltino will ask the server to remove it from the conversation.")) },
            confirmButton = {
                DangerTextButton(
                    onClick = {
                        asking = false
                        onStop()
                    },
                    modifier = Modifier.testTag("stop-sending-confirm"),
                ) { Text(t("Stop sending")) }
            },
            dismissButton = { TextButton(onClick = { asking = false }) { Text(t("Cancel")) } },
        )
    }
}

/** Shows the list of who has read a message: given by the conversation, used by [Readers]. */
val LocalReadersList = compositionLocalOf<(List<Reader>) -> Unit> { {} }

/**
 * Who has read a message, in a sheet from below as who reacted is ([ListSheet]), after Element
 * X's "Seen by": the latest first, each as people are listed
 * everywhere ([PersonRow]: their picture, their name and their address), and at the end when
 * they read it ([readAt]: the time today, else the day too). A touch on someone leads to who
 * it is (not on a sliver of them at the edge of the screen: [keptFromEdge]). As on the web
 * (RoomView.tsx, `Readers`) and iOS (ReadersView.swift).
 */
@Composable
fun ReadersList(client: Client, readers: List<Reader>, onPerson: (String) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    ListSheet(t("Read by"), onDismiss) {
        LazyColumn(Modifier.fillMaxWidth().testTag("readers-list"), contentPadding = PaddingValues(top = Space.s, bottom = Space.l)) {
            items(readers, key = { it.person.userId }) { reader ->
                val (row, cut) = keptFromEdge(Modifier.testTag("reader"))
                PersonRow(
                    client,
                    reader.person,
                    modifier = row,
                    trailing = reader.timestamp?.let { Trailing.Meta(readAt(context, it.toLong())) } ?: Trailing.None,
                    about = true,
                    onClick = {
                        onDismiss()
                        onPerson(reader.person.userId)
                    }.takeUnless { cut },
                )
            }
        }
    }
}

/** How many readers are shown by their picture; the rest are counted. */
private const val READERS_SHOWN = 3

/** The people who have read up to this message and no further, the latest first. */
@Composable
fun Readers(client: Client, readers: List<Reader>, modifier: Modifier = Modifier) {
    if (readers.isEmpty()) return
    val people = readers.map { it.person }
    val names = people.map { it.displayName ?: localpart(it.userId) }
    // The pictures are too small to aim at one of them: a touch on the row lists who
    // they are, all of them (ReadersList, which the conversation shows: this row goes
    // and comes as messages change, and would take a list of its own with it).
    val list = LocalReadersList.current
    Row(
        modifier
            .clip(RoundedCornerShape(Radius.s))
            .clickable(onClickLabel = t("Read by")) { list(readers) }
            .clearAndSetSemantics {
                contentDescription = t("Read by {names}", "names" to (names.joinToString(", ")))
                onClick(label = t("Read by")) {
                    list(readers)
                    true
                }
            },
        // Overlapping a little, each ringed in the ground so that the one under it still
        // shows where it ends, as in Element X.
        horizontalArrangement = Arrangement.spacedBy((-4).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val ground = MaterialTheme.colorScheme.background
        for ((person, name) in people.zip(names).take(READERS_SHOWN)) {
            Avatar(
                client,
                person.userId,
                person.avatarUrl,
                name,
                16.dp,
                Modifier.drawBehind { drawCircle(ground, radius = size.minDimension / 2 + 1.dp.toPx()) },
            )
        }
        if (people.size > READERS_SHOWN) {
            Text(
                "+${people.size - READERS_SHOWN}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = Space.s),
            )
        }
    }
}

/** "Ann is typing…", "Ann and Bob are typing…", "Ann, Bob and 2 others are typing…" */
fun typingLine(people: List<Person>): AnnotatedString {
    val names = people.map { it.displayName ?: localpart(it.userId) }
    val line = when (names.size) {
        0 -> ""
        1 -> t("{name} is typing…", "name" to names[0])
        2 -> t("{one} and {other} are typing…", "one" to names[0], "other" to names[1])
        3 -> t("{one}, {other} and 1 other are typing…", "one" to names[0], "other" to names[1])
        else -> t("{one}, {other} and {n} others are typing…", "one" to names[0], "other" to names[1], "n" to names.size - 2)
    }
    // The names in bold, as Element X has them; the dots after it, as the owner chose (2026-12-23).
    return buildAnnotatedString {
        append(line)
        var from = 0
        for (name in names.take(2)) {
            val at = line.indexOf(name, from).takeIf { it >= 0 } ?: continue
            addStyle(SpanStyle(fontWeight = FontWeight.SemiBold), at, at + name.length)
            from = at + name.length
        }
    }
}

/** The people who are typing in a room right now, the user aside. */
@Composable
fun typists(client: Client, roomId: String): List<Person> {
    val typing = remember(client, roomId) { MutableStateFlow<List<Person>>(emptyList()) }
    DisposableEffect(client, roomId) {
        val subscription = try {
            client.subscribeTyping(
                roomId,
                object : TypingListener {
                    override fun onUpdate(people: List<Person>) = onMain { typing.value = people }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { subscription?.cancel() }
    }
    val people by typing.collectAsStateWithLifecycle()
    return people
}

/** What the user may add to a room before the core has said: anything, as before. */
private val ANYTHING = Posting(mayPost = true, mayReact = true, heldBack = false)

/**
 * What the user may add to a room's conversation (write, react), by its power levels: now,
 * and as they change. Anything until the core says otherwise.
 */
@Composable
fun posting(client: Client, roomId: String): Posting {
    val known = remember(client, roomId) { MutableStateFlow(ANYTHING) }
    DisposableEffect(client, roomId) {
        val subscription = try {
            client.subscribePosting(
                roomId,
                object : PostingListener {
                    override fun onUpdate(posting: Posting) = onMain { known.value = posting }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { subscription?.cancel() }
    }
    val now by known.collectAsStateWithLifecycle()
    return now
}

/** How long a typing notice is taken to hold before the room is told again. */
private const val TYPING_REPEAT = 3000L

/** How long after the last key the user is taken to have stopped. */
private const val TYPING_PAUSE = 5000L

/**
 * Tells the room while the user is typing, as the web client does: [tell] with true at
 * every key that leaves text in the box, with false when the box is empty or its text was
 * sent, and [stop] when the room is left.
 */
class TypingNotice(private val client: Client, private val roomId: String) {
    // Its own, not the screen's: the last word, "stopped", is said as the screen goes.
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var told = 0L
    private var pause: Job? = null

    fun tell(typing: Boolean) {
        pause?.cancel()
        pause = null
        if (typing) {
            val now = SystemClock.elapsedRealtime()
            if (told == 0L || now - told >= TYPING_REPEAT) {
                told = now
                say(true)
            }
            pause = scope.launch {
                delay(TYPING_PAUSE)
                tell(false)
            }
        } else if (told != 0L) {
            told = 0L
            say(false)
        }
    }

    fun stop() = tell(false)

    private fun say(typing: Boolean) {
        scope.launch {
            try {
                client.setTyping(roomId, typing)
            } catch (_: ClientException) {
                // A notice that did not get through is not worth a word.
            }
        }
    }
}
