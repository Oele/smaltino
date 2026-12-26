package net.oele.smaltino.ui

import android.graphics.drawable.Drawable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.BringingListener
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.Stopper
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.Bringing
import net.oele.smaltino.core.Brought
import net.oele.smaltino.core.ServerEmoji
import net.oele.smaltino.core.ServerEmojiList
import net.oele.smaltino.core.SignalPack
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// Pictures of other services made a pack here: the emoji of a Mastodon server, and a sticker
// pack of Signal's. Such a service sees who asks it (this device's network address), so each
// dialog first says whom it will ask, and asks nothing before the button is pressed. Asking,
// and all that is distrusted of the answer, is the core's (`outside.rs`). As the web's
// OutsidePacks.tsx and iOS's OutsidePacks.swift.

/** As many as go into packs at once (the core's `TAKEN_AT_MOST`). */
private const val TAKEN_AT_MOST = 1000

/** How long a pack's name may be (the core's `NAME_CHARS`). */
private const val PACK_NAME_LIMIT = 80

/** Where asking and bringing go on: longer than the dialog, for a pack that is being written as it goes. */
private val lasting = CoroutineScope(SupervisorJob() + Dispatchers.Main)

/**
 * Asking and bringing, one thing at a time, how far the bringing is, and what went wrong with
 * the last. Whoever leaves the dialog, whichever way, ends it ([stop]), and nothing was
 * written then; but not once every picture is there, while the pack itself is [writing]. The
 * core knows first when that begins: where it says that leaving comes too late, the dialog
 * stays ([leave]) until the pack is there.
 */
private class Asking {
    var busy by mutableStateOf(false)
        private set
    var problem by mutableStateOf<String?>(null)
        private set
    var progress by mutableStateOf<Bringing?>(null)
        private set
    val writing get() = busy && progress?.let { it.done == it.all } == true

    private var going: Job? = null
    private var stopper: Stopper? = null

    /** Which attempt it is: one that was left says nothing any more. */
    private var turn = 0

    /**
     * [what] gets who is told how far it is, and what stops the core's work. What it gives back
     * is done on the main thread, and only if it was not left meanwhile.
     */
    fun attempt(what: suspend (BringingListener, Stopper) -> () -> Unit) {
        if (busy) return
        over()
        busy = true
        val mine = turn
        val stopper = Stopper()
        this.stopper = stopper
        val told = object : BringingListener {
            override fun onProgress(progress: Bringing) = onMain { if (turn == mine) this@Asking.progress = progress }
        }
        going = lasting.launch {
            val done = try {
                what(told, stopper)
            } catch (e: ClientException) {
                val words = errorWords(e)
                fun() {
                    problem = words
                }
            }
            backOnMain {
                if (turn == mine) {
                    over()
                    done()
                }
            }
        }
    }

    /** Ends what goes on (not a pack that is being written), and forgets what went wrong. */
    fun stop() {
        if (stopper?.stop() != false) going?.cancel()
        over()
    }

    /** Ends what goes on, and then does [then]; not where that comes too late: the pack is being written. */
    fun leave(then: () -> Unit) {
        if (stopper?.stop() == false) return
        stop()
        then()
    }

    private fun over() {
        turn++
        going = null
        stopper = null
        busy = false
        progress = null
        problem = null
    }

    fun forget() {
        problem = null
    }
}

@Composable
private fun rememberAsking(): Asking {
    val asking = remember { Asking() }
    DisposableEffect(asking) { onDispose { asking.stop() } }
    return asking
}

/** A picture that the core fetches from outside; an empty place until it has come, or where it does not. */
@Composable
private fun OutsidePicture(address: String, modifier: Modifier, load: suspend () -> ByteArray) {
    val picture by produceState<Drawable?>(null, address) {
        value = null
        val got = withContext(Dispatchers.Default) {
            try {
                decodePackPicture(load(), 256)
            } catch (_: ClientException) {
                null
            }
        }
        backOnMain { value = got }
    }
    val shown = picture
    if (shown == null) {
        Box(modifier.background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(Radius.s)))
    } else {
        PackDrawing(shown, null, modifier.testTag("outside-picture"))
    }
}

/**
 * Where the pictures go: with the user in every room, or for everyone in this room, a pack of
 * its own there, with a name; the latter only offered to who may make one ([mayMake]).
 */
private class Target(suggested: String) {
    var mayMake by mutableStateOf(false)
    var inRoom by mutableStateOf(false)
    var name by mutableStateOf(suggested)

    val title get() = name.trim()
    val tooLong get() = title.codePointCount(0, title.length) > PACK_NAME_LIMIT
    val ready get() = !inRoom || (title.isNotEmpty() && !tooLong)
}

@Composable
private fun rememberTarget(client: Client, roomId: String, suggested: String): Target {
    val target = remember(suggested) { Target(suggested) }
    LaunchedEffect(client, roomId, target) {
        val allowed = try {
            client.emojiPermissions(roomId).mayImport
        } catch (_: ClientException) {
            false
        }
        backOnMain { target.mayMake = allowed }
    }
    return target
}

@Composable
private fun TargetFields(target: Target, enabled: Boolean) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        if (target.mayMake) {
            SectionHeader(t("For whom"), Modifier.outset(), tone = HeaderTone.Primary)
            for ((room, said, tag) in listOf(
                Triple(false, t("Me, in every room"), "outside-mine"),
                Triple(true, t("Everyone in this room"), "outside-room"),
            )) {
                ListRow(
                    said,
                    Modifier.outset().testTag(tag),
                    leading = Leading.Radio(target.inRoom == room) { target.inRoom = room },
                    density = RowDensity.Compact,
                    enabled = enabled,
                    wrap = true,
                )
            }
            if (target.inRoom) {
                TextInput(
                    target.name,
                    { target.name = it },
                    Modifier.fillMaxWidth().testTag("outside-name"),
                    label = t("Pack name"),
                    error = if (target.tooLong) t("Use up to 80 characters.") else null,
                    enabled = enabled,
                )
            }
        }
        PackPictureNotice()
        Text(
            t("Others made these pictures: add them only if you may use them."),
            Modifier.testTag("outside-owner"),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** What became of it, where not every picture could be had: said before the dialog goes. */
@Composable
private fun Partly(title: String, brought: Brought, onAdded: () -> Unit) {
    AlertDialog(
        onDismissRequest = onAdded,
        title = { Text(title) },
        text = {
            Text(
                t("Added {added}. {left} could not be had or used.", "added" to brought.added, "left" to brought.leftOut),
                Modifier.testTag("outside-partly"),
            )
        },
        confirmButton = { TextButton(onClick = onAdded, modifier = Modifier.testTag("outside-close")) { Text(t("Close")) } },
    )
}

/** What is asked for first: a name or a link, whom that asks and what they see, and the button that asks. */
@Composable
private fun AskOutside(
    title: String,
    label: String,
    typed: String,
    onType: (String) -> Unit,
    placeholder: String,
    note: String,
    action: String,
    tag: String,
    ready: Boolean,
    asking: Asking,
    onAsk: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                TextInput(
                    typed,
                    onType,
                    Modifier.fillMaxWidth().testTag(tag).focusedAtOnce(),
                    label = label,
                    placeholder = placeholder,
                    keyboard = KeyboardOptions(
                        capitalization = KeyboardCapitalization.None,
                        autoCorrectEnabled = false,
                        keyboardType = KeyboardType.Uri,
                    ),
                )
                Text(note, Modifier.testTag("$tag-note"), style = MaterialTheme.typography.bodyMedium)
                if (asking.busy) LoadingInline(words = t("Asking the server…"))
                asking.problem?.let { ErrorText(it, urgent = true) }
            }
        },
        confirmButton = {
            TextButton(onClick = onAsk, enabled = ready && !asking.busy, modifier = Modifier.testTag("$tag-ask")) { Text(action) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/** What came, over what is done with it: a grid that scrolls as a whole, the buttons under it. */
@Composable
private fun ShowOutside(
    title: String,
    cells: GridCells,
    another: String,
    ready: Boolean,
    target: Target,
    asking: Asking,
    adding: (Bringing?) -> String,
    onAnother: () -> Unit,
    onAdd: () -> Unit,
    onDismiss: () -> Unit,
    under: String? = null,
    content: LazyGridScope.() -> Unit,
) {
    AlertDialog(
        onDismissRequest = { if (!asking.writing) asking.leave(onDismiss) },
        title = { Text(title) },
        text = {
            LazyVerticalGrid(
                cells,
                Modifier.fillMaxWidth().testTag("outside-list"),
                horizontalArrangement = Arrangement.spacedBy(Space.xxs),
                verticalArrangement = Arrangement.spacedBy(Space.xxs),
            ) {
                content()
                item(key = "for", span = { GridItemSpan(maxLineSpan) }) {
                    Column(Modifier.padding(top = Space.s), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                        TargetFields(target, enabled = !asking.busy)
                        under?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
                    }
                }
            }
        },
        confirmButton = {
            // (Beside the button, in sight wherever the grid stands.)
            Column(horizontalAlignment = Alignment.End) {
                if (asking.busy) LoadingInline(Modifier.testTag("outside-adding"), words = adding(asking.progress))
                asking.problem?.let { ErrorText(it, urgent = true) }
                FlowRow(horizontalArrangement = Arrangement.End) {
                    TextButton(onClick = { asking.leave(onAnother) }, enabled = !asking.writing, modifier = Modifier.testTag("outside-another")) { Text(another) }
                    TextButton(onClick = { asking.leave(onDismiss) }, enabled = !asking.writing, modifier = Modifier.testTag("outside-cancel")) { Text(t("Cancel")) }
                    TextButton(
                        onClick = onAdd,
                        enabled = ready && target.ready && !asking.busy,
                        modifier = Modifier.testTag("outside-add").semantics { stateDescription = packPictureNotice },
                    ) { Text(t("Add")) }
                }
            }
        },
    )
}

/** The emoji of a Mastodon server: asked by its name, looked through, and some or all of them taken along. */
@Composable
internal fun ServerEmojiDialog(client: Client, roomId: String, onAdded: () -> Unit, onDismiss: () -> Unit) {
    val asking = rememberAsking()
    var typed by rememberSaveable { mutableStateOf("") }
    // The server that is meant, as the core reads it: named before it is asked.
    val server = remember(client, typed) { client.emojiServer(typed) }
    var list by remember { mutableStateOf<ServerEmojiList?>(null) }
    val seen = list
    if (seen == null) {
        AskOutside(
            title = t("Emoji of a Mastodon server"),
            label = t("Name of the server"),
            typed = typed,
            onType = {
                typed = it
                asking.forget()
            },
            placeholder = "example.social",
            note = if (server == null) {
                t("The server you name sees your network address. It is asked once you choose Show emoji.")
            } else {
                t("{server} sees your network address, and so does the server that keeps its pictures. It is asked once you choose Show emoji.", "server" to server)
            },
            action = t("Show emoji"),
            tag = "emoji-server",
            ready = server != null,
            asking = asking,
            onAsk = {
                val asked = typed
                asking.attempt { _, _ ->
                    val told = client.serverEmoji(asked)
                    return@attempt { list = told }
                }
            },
            onDismiss = onDismiss,
        )
        return
    }
    ChooseServerEmoji(
        client,
        roomId,
        seen,
        asking,
        onAnother = { list = null },
        onAdded = onAdded,
        onDismiss = onDismiss,
    )
}

@Composable
private fun ChooseServerEmoji(
    client: Client,
    roomId: String,
    list: ServerEmojiList,
    asking: Asking,
    onAnother: () -> Unit,
    onAdded: () -> Unit,
    onDismiss: () -> Unit,
) {
    val title = t("Emoji of {server}", "server" to list.server)
    // Those chosen, by the address of their picture: the name need not be only one's.
    var chosen by remember(list) { mutableStateOf(emptySet<String>()) }
    var sought by remember(list) { mutableStateOf("") }
    var brought by remember { mutableStateOf<Brought?>(null) }
    val target = rememberTarget(client, roomId, list.server)
    val done = brought
    if (done != null) {
        Partly(title, done, onAdded)
        return
    }
    val shown = remember(list, sought) {
        val words = Emojis.folded(sought).split(' ').filter { it.isNotEmpty() }
        list.groups
            .map { group -> group.name to group.emoji.filter { one -> Emojis.folded(one.name).let { name -> words.all { it in name } } } }
            .filter { it.second.isNotEmpty() }
    }
    val inSight = shown.flatMap { it.second }.map { it.url }
    val wholly = inSight.isNotEmpty() && chosen.containsAll(inSight)
    val tooMany = chosen.size > TAKEN_AT_MOST
    ShowOutside(
        title = title,
        cells = GridCells.Adaptive(44.dp),
        another = t("Another server"),
        ready = chosen.isNotEmpty() && !tooMany,
        target = target,
        asking = asking,
        adding = { now ->
            if (now == null) t("Importing emoji…") else t("Importing emoji, {n} of {total}…", "n" to now.done, "total" to now.all)
        },
        under = if (list.cut) t("The server has more emoji than fit here.") else null,
        onAnother = onAnother,
        onAdd = {
            // (One picture under two names goes along once.)
            val emoji = list.groups.flatMap { it.emoji }.filter { it.url in chosen }.distinctBy { it.url }
            val room = if (target.inRoom) roomId else null
            val name = target.title
            asking.attempt { told, stopper ->
                val done = client.bringServerEmoji(room, name, list.server, emoji, told, stopper)
                return@attempt { if (done.leftOut > 0u) brought = done else onAdded() }
            }
        },
        onDismiss = onDismiss,
    ) {
        if (list.groups.isEmpty()) {
            item(key = "none", span = { GridItemSpan(maxLineSpan) }) { Text(t("This server has no emoji of its own.")) }
            return@ShowOutside
        }
        item(key = "search", span = { GridItemSpan(maxLineSpan) }) {
            Column {
                SearchField(sought, { sought = it }, t("Search emoji"), "outside-search", size = SearchSize.Compact)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        if (chosen.isEmpty()) t("None chosen") else t("{n} chosen", "n" to chosen.size),
                        Modifier.weight(1f).testTag("outside-chosen"),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    TextButton(
                        onClick = { chosen = if (wholly) chosen - inSight.toSet() else chosen + inSight },
                        enabled = inSight.isNotEmpty() && !asking.busy,
                        modifier = Modifier.testTag("outside-all"),
                    ) { Text(if (wholly) t("Choose none") else t("Choose all")) }
                }
                if (tooMany) ErrorText(t("Choose at most {most} emoji at a time.", "most" to TAKEN_AT_MOST))
                if (shown.isEmpty()) Text(t("No emoji by that name."), Modifier.padding(top = Space.s))
            }
        }
        shown.forEachIndexed { at, (group, emoji) ->
            item(key = "group:$at", span = { GridItemSpan(maxLineSpan) }) {
                Text(
                    group ?: t("Other emoji"),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(top = Space.s, bottom = Space.xxs).semantics { heading() },
                )
            }
            items(emoji, key = { "$at:${it.name}:${it.url}" }) { one ->
                ServerEmojiTile(client, one, one.url in chosen, enabled = !asking.busy) { on ->
                    chosen = if (on) chosen + one.url else chosen - one.url
                }
            }
        }
    }
}

/** One of a server's emoji, to choose or not: on the chosen colour, with an edge, where it is. */
@Composable
private fun ServerEmojiTile(client: Client, emoji: ServerEmoji, chosen: Boolean, enabled: Boolean, onChoose: (Boolean) -> Unit) {
    val shape = RoundedCornerShape(Radius.s)
    val scheme = MaterialTheme.colorScheme
    Box(
        Modifier
            .aspectRatio(1f)
            .clip(shape)
            .then(if (chosen) Modifier.background(scheme.secondaryContainer).border(2.dp, scheme.primary, shape) else Modifier)
            .toggleable(chosen, enabled = enabled, role = Role.Checkbox, onValueChange = onChoose)
            .semantics { contentDescription = ":${emoji.name}:" }
            .testTag("server-emoji"),
        contentAlignment = Alignment.Center,
    ) {
        OutsidePicture(emoji.url, Modifier.size(28.dp)) { client.serverEmojiPicture(emoji.url) }
    }
}

/** A sticker pack of Signal's, by the link that shares it: shown first, and made a pack here once that is wanted. */
@Composable
internal fun SignalStickersDialog(client: Client, roomId: String, onAdded: () -> Unit, onDismiss: () -> Unit) {
    val asking = rememberAsking()
    var link by rememberSaveable { mutableStateOf("") }
    // What came, with the link it was asked by: the field may say another by then.
    var pack by remember { mutableStateOf<Pair<SignalPack, String>?>(null) }
    var brought by remember { mutableStateOf<Brought?>(null) }
    val title = t("Stickers from Signal")
    val shown = pack
    if (shown == null) {
        AskOutside(
            title = title,
            label = t("Link to a sticker pack"),
            typed = link,
            onType = {
                link = it
                asking.forget()
            },
            placeholder = "https://signal.art/addstickers/#pack_id=…",
            note = t("Signal's server sees your network address and which sticker pack it is. It is asked once you choose Show stickers."),
            action = t("Show stickers"),
            tag = "signal-link",
            ready = link.isNotBlank(),
            asking = asking,
            onAsk = {
                val asked = link
                asking.attempt { _, _ ->
                    val told = client.signalPack(asked)
                    return@attempt { pack = told to asked }
                }
            },
            onDismiss = onDismiss,
        )
        return
    }
    val (seen, from) = shown
    val name = seen.title ?: t("Stickers")
    val target = rememberTarget(client, roomId, name)
    val done = brought
    if (done != null) {
        Partly(title, done, onAdded)
        return
    }
    ShowOutside(
        title = title,
        cells = GridCells.Adaptive(64.dp),
        another = t("Another link"),
        ready = true,
        target = target,
        asking = asking,
        adding = { now ->
            if (now == null) t("Importing stickers…") else t("Importing stickers, {n} of {total}…", "n" to now.done, "total" to now.all)
        },
        onAnother = { pack = null },
        onAdd = {
            val room = if (target.inRoom) roomId else null
            val called = target.title
            asking.attempt { told, stopper ->
                val done = client.bringSignalPack(room, called, from, told, stopper)
                return@attempt { if (done.leftOut > 0u) brought = done else onAdded() }
            }
        },
        onDismiss = onDismiss,
    ) {
        item(key = "pack", span = { GridItemSpan(maxLineSpan) }) {
            Column(Modifier.padding(bottom = Space.s)) {
                Text(name, Modifier.testTag("signal-title").semantics { heading() }, style = MaterialTheme.typography.titleMedium)
                Text(
                    listOfNotNull(pictureCount(seen.stickers.size), seen.author).joinToString(" · "),
                    Modifier.testTag("signal-author"),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        items(seen.stickers, key = { it.id.toLong() }) { sticker ->
            Box(
                Modifier.aspectRatio(1f).semantics { contentDescription = sticker.emoji ?: t("Sticker") }.testTag("signal-sticker"),
                contentAlignment = Alignment.Center,
            ) {
                OutsidePicture("$from ${sticker.id}", Modifier.fillMaxSize().padding(Space.xxs)) { client.signalSticker(from, sticker.id) }
            }
        }
    }
}
