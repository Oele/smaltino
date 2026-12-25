package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.OwnListsListener
import net.oele.smaltino.Subscription
import net.oele.smaltino.backOnMain
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.OwnList
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// The lists users make of their own conversations ("Work", "Family"), as on the web
// (OwnLists.tsx) and iOS (OwnLists.swift): a chip for each after the filters above the list,
// which then holds that list's conversations, whatever space is chosen; the filters narrow it
// down as they do everything. Made and changed on a page with its name and the conversations to
// tick; from a conversation's menu ("Lists…") it is put in them or taken out. Nobody else sees
// them, and the account's other devices have the same (`own_lists.rs`).

/** How long a name may be, as the core has it. */
private const val LONGEST_NAME = 60

/** What is asked about the user's own lists, over the page. */
internal sealed interface ListAsked {
    data object New : ListAsked

    /** What can be done with it, after a long press or a touch on its dots. */
    class More(val list: OwnList) : ListAsked

    class Edit(val list: OwnList) : ListAsked

    class Delete(val list: OwnList) : ListAsked
}

/** The user's own lists, and which of them is shown in place of all conversations, if one is. */
@Stable
class OwnLists {
    /** In the user's order; null until they are known. */
    var lists by mutableStateOf<List<OwnList>?>(null)
        private set

    /** What was chosen: its name, and the one before for as long as the core has yet to tell of the new one. */
    private data class Choice(val names: List<String>, val key: Int)

    private var choice by mutableStateOf<Choice?>(null)
    private var choices = 0

    /** Whether the chosen one was there: one that was just made is not yet, and stays chosen. */
    private var seen = false

    /** The one that is shown. */
    val shown: OwnList? get() = choice?.names?.firstNotNullOfOrNull { name -> lists?.find { it.name == name } }

    /** This choice, whatever the list is called and holds meanwhile. */
    val key: Int? get() = choice?.key.takeIf { shown != null }

    internal var asked by mutableStateOf<ListAsked?>(null)

    /** Takes in the lists as they are now. A chosen one that is gone, or that another device renamed, is no longer. */
    fun take(now: List<OwnList>) {
        lists = now
        if (shown != null) seen = true else if (seen) choose(null)
    }

    fun choose(name: String?) {
        choice = name?.let { Choice(listOf(it), ++choices) }
        seen = shown != null
    }

    /** Has a list that was renamed here stay the one that is shown. */
    fun renamed(from: String, to: String) {
        choice?.takeIf { it.names.first() == from }?.let { choice = it.copy(names = listOf(to, from)) }
    }
}

/** Keeps [own] as the account has it, for as long as the caller is on screen. */
@Composable
fun FollowOwnLists(client: Client, own: OwnLists) {
    DisposableEffect(client, own) {
        var subscription: Subscription? = null
        var gone = false
        CoroutineScope(Dispatchers.IO).launch {
            val now = client.subscribeOwnLists(
                object : OwnListsListener {
                    override fun onChange(lists: List<OwnList>) = onMain { if (!gone) own.take(lists) }
                },
            )
            onMain { if (gone) now.cancel() else subscription = now }
        }
        onDispose {
            gone = true
            subscription?.cancel()
        }
    }
}

/**
 * The chips of the lists and of a new one, to stand among the filters. [placed] is what the row
 * has a chip be besides, told whether it is the one shown. While parental control holds the
 * lists can be chosen and stay as they are.
 */
@Composable
internal fun OwnListChips(own: OwnLists, placed: (chosen: Boolean) -> Modifier) {
    val locked = LocalParentalLock.current
    val shown = own.shown
    // (Not in the loop's own line: Compose has begun the loop by then, and a way out of it there
    // stops the app.)
    val lists = own.lists ?: return
    for (list in lists) {
        val chosen = list.name == shown?.name
        val more = t("More about the list {name}", "name" to list.name)
        Chip(
            list.name,
            onClick = { own.choose(if (chosen) null else list.name) },
            modifier = placed(chosen).testTag("own-list ${list.name}").then(
                if (locked) Modifier
                else Modifier
                    .longPressAnywhere { own.asked = ListAsked.More(list) }
                    .semantics { onLongClick(more) { own.asked = ListAsked.More(list); true } },
            ),
            chosen = chosen,
            ticked = true,
            badge = if (list.unread > 0u) {
                { UnreadBadge(list.unread.toLong(), mention = list.mentions > 0u) }
            } else {
                null
            },
        )
    }
    if (!locked) {
        Chip(t("New list"), onClick = { own.asked = ListAsked.New }, modifier = placed(false).testTag("own-list-new"), kind = ChipKind.Suggestion)
    }
}

/** The way that can be seen to what can be done with the list that is shown: a long press is not found by everybody. */
@Composable
internal fun OwnListMore(own: OwnLists) {
    val list = own.shown ?: return
    if (LocalParentalLock.current) return
    DrawnButton(
        Drawing.More,
        t("More about the list {name}", "name" to list.name),
        onClick = { own.asked = ListAsked.More(list) },
        modifier = Modifier.testTag("own-list-more"),
    )
}

/** What was asked about the lists, over the page; [onSaid] says what went wrong once nothing is over it. */
@Composable
internal fun OwnListsAsked(client: Client, own: OwnLists, onSaid: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val locked = LocalParentalLock.current
    LaunchedEffect(locked) { if (locked) own.asked = null }
    if (locked) return
    when (val asked = own.asked) {
        null -> {}
        ListAsked.New -> EditList(client, null, onDismiss = { own.asked = null }) { name ->
            own.asked = null
            own.choose(name)
        }
        is ListAsked.More -> ListMenu(own, asked.list) { order ->
            own.asked = null
            scope.launch {
                try {
                    client.orderOwnLists(order)
                } catch (e: ClientException) {
                    backOnMain { onSaid(errorWords(e)) }
                }
            }
        }
        is ListAsked.Edit -> EditList(client, asked.list, onRenamed = own::renamed, onDismiss = { own.asked = null }) { own.asked = null }
        is ListAsked.Delete -> DeleteList(client, asked.list) { own.asked = null }
    }
}

/** What can be done with a list, in a sheet from below. [onOrder] is called with the order it was moved to. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ListMenu(own: OwnLists, list: OwnList, onOrder: (List<String>) -> Unit) {
    val names = own.lists.orEmpty().map { it.name }
    val at = names.indexOf(list.name)
    fun move(by: Int) = onOrder(names.toMutableList().apply { add(at + by, removeAt(at)) })
    ModalBottomSheet(onDismissRequest = { own.asked = null }) {
        Column(Modifier.semantics { paneTitle = list.name }.padding(bottom = Space.s).verticalScroll(rememberScrollState())) {
            ListRow(
                list.name,
                Modifier.semantics { heading() }.testTag("own-list-menu-head"),
                leading = Leading.Icon(Drawing.Bullets),
                density = RowDensity.OneLine,
                emphasized = true,
            )
            HorizontalDivider(Modifier.padding(vertical = Space.xs))
            SheetAction(Drawing.Edit, t("Edit list")) { own.asked = ListAsked.Edit(list) }
            SheetAction(Drawing.Back, t("Move left"), enabled = at > 0) { move(-1) }
            SheetAction(Drawing.Onward, t("Move right"), enabled = at >= 0 && at < names.lastIndex) { move(1) }
            HorizontalDivider(Modifier.padding(vertical = Space.xs))
            SheetAction(Drawing.Delete, t("Delete list"), danger = true) { own.asked = ListAsked.Delete(list) }
        }
    }
}

/** Asks once more whether to delete a list. */
@Composable
private fun DeleteList(client: Client, list: OwnList, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = { if (!busy) onDone() },
        title = { Text(t("Delete the list {name}?", "name" to list.name)) },
        text = {
            Column {
                Text(t("Its conversations stay as they are."))
                problem?.let { ErrorText(it, Modifier.padding(top = Space.s), urgent = true) }
            }
        },
        confirmButton = {
            DangerTextButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    problem = null
                    scope.launch {
                        val refused = try {
                            carriedThrough { client.deleteOwnList(list.name) }
                            null
                        } catch (e: ClientException) {
                            errorWords(e)
                        }
                        backOnMain {
                            busy = false
                            problem = refused
                            if (refused == null) onDone()
                        }
                    }
                },
            ) { Text(t("Delete")) }
        },
        dismissButton = { TextButton(onClick = onDone, enabled = !busy) { Text(t("Cancel")) } },
    )
}

private fun nameOf(room: RoomSummary) = room.name.ifEmpty { t("Unnamed room") }

/** Whether a conversation can stand in a list. */
private fun listable(room: RoomSummary) = room.membership == Membership.JOINED && !room.isSpace && room.replacedBy == null

/**
 * A list's name and what is in it, on a page of its own: for one that is there, or a new one
 * ([begun]: the conversations it begins with). Those in it come first, then all others; each
 * stays where it is while it is ticked or not. Only what was ticked or not here is changed:
 * what the list holds that has not been shown stays. [onDone] gets its name, as it is kept.
 */
@Composable
internal fun EditList(
    client: Client,
    list: OwnList?,
    begun: List<String> = emptyList(),
    onRenamed: (from: String, to: String) -> Unit = { _, _ -> },
    onDismiss: () -> Unit,
    onDone: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    // What it held as this opened: the order of the rows goes by that.
    val held = remember { list?.roomIds ?: begun }
    var name by remember { mutableStateOf(list?.name.orEmpty()) }
    // What it is called at the server, once it is there: trying again after a part of it failed goes on from that.
    var kept by remember { mutableStateOf(list?.name) }
    // The ticks that differ from what it held.
    var changed by remember { mutableStateOf(emptyMap<String, Boolean>()) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val inside = if (held.isEmpty()) null else rememberRooms(client, RoomListFilter.ALL, held)
    val all = rememberRooms(client, RoomListFilter.ALL)
    val insideNow = inside?.list?.collectAsStateWithLifecycle()?.value
    val allNow by all.list.collectAsStateWithLifecycle()
    LaunchedEffect(insideNow) { if (insideNow?.hasMore == true) inside?.showMore() }
    fun ticked(id: String) = changed[id] ?: (id in held)
    fun tick(id: String, on: Boolean) {
        changed = if (on == (id in held)) changed - id else changed + (id to on)
    }
    fun save() {
        busy = true
        problem = null
        scope.launch {
            try {
                // (To its end, also where this page is gone before.)
                val now = carriedThrough {
                    val was = kept
                    val called = when {
                        was == null -> client.makeOwnList(name)
                        was == name -> was
                        else -> client.renameOwnList(was, name).also { to -> onMain { onRenamed(was, to) } }
                    }
                    kept = called
                    // (A new one holds nothing yet of what it begins with.)
                    val shown = if (list != null) changed.keys.toList() else (held + changed.keys).distinct()
                    val chosen = shown.filter(::ticked)
                    if (if (list != null) shown.isNotEmpty() else chosen.isNotEmpty()) client.chooseInOwnList(called, shown, chosen)
                    called
                }
                backOnMain { onDone(now) }
            } catch (e: ClientException) {
                backOnMain {
                    problem = errorWords(e)
                    busy = false
                }
            }
        }
    }
    val title = if (list != null) t("Edit list") else t("New list")
    Dialog(onDismissRequest = { if (!busy) onDismiss() }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize().semantics { paneTitle = title }.testTag("own-list-edit"), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
                FullScreenDialogHeader(title, t("Cancel"), { if (!busy) onDismiss() }) {
                    TextButton(enabled = !busy && name.isNotBlank(), onClick = ::save, modifier = Modifier.testTag("own-list-save")) {
                        Text(if (list != null) t("Save") else t("Make list"))
                    }
                }
                problem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true) }
                val first = insideNow?.rooms.orEmpty().filter(::listable)
                val others = allNow?.rooms.orEmpty().filter { listable(it) && it.id !in held }
                LazyColumn(Modifier.weight(1f).fillMaxWidth().testTag("own-list-rooms"), contentPadding = PaddingValues(bottom = Space.l)) {
                    item(key = "name") {
                        TextInput(
                            name,
                            { name = it },
                            Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.xs).testTag("own-list-name").focusedAtOnce(list == null),
                            label = t("Name of the list"),
                            supporting = t("Only you see your lists, on all your devices."),
                            limit = LONGEST_NAME,
                        )
                    }
                    item(key = "search") {
                        SearchField(
                            all.sought,
                            { text ->
                                all.find(text)
                                inside?.find(text)
                            },
                            t("Search conversations"),
                            "own-list-search",
                            Modifier.padding(horizontal = Space.l, vertical = Space.xs),
                            size = SearchSize.Compact,
                        )
                    }
                    if (allNow == null || (inside != null && insideNow == null)) {
                        item(key = "waiting") { LoadingRows(RowShape.TwoLine, 3, t("Loading your conversations…")) }
                        return@LazyColumn
                    }
                    if (first.isNotEmpty()) {
                        item(key = "in it") { SectionHeader(t("In this list")) }
                        tickable(client, first, ::ticked, ::tick)
                        if (others.isNotEmpty()) item(key = "others") { SectionHeader(t("Other conversations")) }
                    }
                    tickable(client, others, ::ticked, ::tick)
                    if (allNow?.hasMore == true) {
                        item(key = "more") {
                            TextButton(onClick = all::showMore, modifier = Modifier.padding(horizontal = Space.m)) { Text(t("Show more rooms")) }
                        }
                    } else if (first.isEmpty() && others.isEmpty()) {
                        item(key = "nothing") { EmptyState(if (all.sought.isBlank()) t("No conversations yet.") else t("No conversation has that name.")) }
                    }
                }
            }
        }
    }
}

/** Conversations to tick: each with its picture and its name. */
private fun LazyListScope.tickable(client: Client, rooms: List<RoomSummary>, ticked: (String) -> Boolean, tick: (String, Boolean) -> Unit) {
    items(rooms, key = { it.id }) { room ->
        val name = nameOf(room)
        ListRow(
            name,
            Modifier.testTag("own-list-room"),
            leading = Leading.Picture(client, room.id, room.avatarUrl, name),
            trailing = Trailing.Check(ticked(room.id)) { tick(room.id, it) },
            density = RowDensity.Compact,
        )
    }
}

/**
 * Which of the lists a conversation is in, from its menu, in a sheet from below: a tick for
 * each, done at once; and a new one that begins with it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RoomLists(client: Client, room: RoomSummary, own: OwnLists, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var making by remember { mutableStateOf(false) }
    // What was ticked or not here, by the list's name, until the lists have it.
    var wanted by remember { mutableStateOf(emptyMap<String, Boolean>()) }
    var problem by remember { mutableStateOf<String?>(null) }
    val lists = own.lists
    LaunchedEffect(lists) {
        wanted = wanted.filter { (name, on) -> lists.orEmpty().any { it.name == name && (room.id in it.roomIds) != on } }
    }
    fun put(name: String, on: Boolean) {
        wanted = wanted + (name to on)
        problem = null
        scope.launch {
            try {
                carriedThrough { client.chooseInOwnList(name, listOf(room.id), if (on) listOf(room.id) else emptyList()) }
            } catch (e: ClientException) {
                backOnMain {
                    problem = errorWords(e)
                    wanted = wanted - name
                }
            }
        }
    }
    if (making) {
        EditList(client, null, begun = listOf(room.id), onDismiss = { making = false }) { making = false }
        return
    }
    val title = t("Lists with {name}", "name" to nameOf(room))
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.semantics { paneTitle = title }.padding(bottom = Space.s).verticalScroll(rememberScrollState()).testTag("room-lists")) {
            Text(
                title,
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.padding(horizontal = Space.l, vertical = Space.s).semantics { heading() },
            )
            problem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l, vertical = Space.s), urgent = true) }
            when {
                lists == null -> LoadingInline(words = t("Loading your lists…"))
                lists.isEmpty() -> Text(
                    t("Put conversations together in a list of your own, such as Work or Family. Only you see it, on all your devices."),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = Space.l, vertical = Space.s),
                )
                else -> for (list in lists) {
                    val (row, cut) = keptFromEdge(Modifier.testTag("in-list ${list.name}"))
                    ListRow(
                        list.name,
                        row,
                        supporting = if (list.roomIds.size == 1) t("1 conversation") else t("{n} conversations", "n" to list.roomIds.size),
                        leading = Leading.Check(wanted[list.name] ?: (room.id in list.roomIds)) { if (!cut) put(list.name, it) },
                    )
                }
            }
            HorizontalDivider(Modifier.padding(vertical = Space.xs))
            SheetAction(Drawing.Plus, t("New list")) { making = true }
        }
    }
}
