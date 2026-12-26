package net.oele.smaltino.ui

import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.ui.layout.onSizeChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.CoroutineScope
import androidx.compose.material3.Icon
import androidx.compose.material3.FloatingActionButton
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.Calls
import net.oele.smaltino.backOnMain
import net.oele.smaltino.t
import net.oele.smaltino.core.PublicRoom
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.foundation.rememberScrollState
import kotlinx.coroutines.delay
import androidx.compose.runtime.LaunchedEffect
import net.oele.smaltino.InternalException
import net.oele.smaltino.core.Tending
import net.oele.smaltino.core.Notifying
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.material3.HorizontalDivider
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.height
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import net.oele.smaltino.AppLock
import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import net.oele.smaltino.core.LeftRoom
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.flow.MutableStateFlow
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.HearingListener
import net.oele.smaltino.Subscription
import net.oele.smaltino.core.Hearing
import net.oele.smaltino.RoomListListener
import net.oele.smaltino.Push
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.Built
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.SyncState
import net.oele.smaltino.core.Verification
import net.oele.smaltino.onMain
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.FloatingActionButtonDefaults
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.ripple
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected

/** The room list as the core keeps it up to date, with what narrows it down and asks for more. */
class Rooms(client: Client, filters: List<RoomListFilter>? = null, roomIds: List<String>? = null) {
    constructor(client: Client, filter: RoomListFilter, roomIds: List<String>? = null) : this(client, listOf(filter), roomIds)

    private val latest = MutableStateFlow<RoomList?>(null)

    /** `null` until the core has reported for the first time. */
    val list = latest
    private val listener = object : RoomListListener {
        override fun onUpdate(list: RoomList) = onMain { latest.value = list }
    }
    // The base list also carries Spaces. An empty set of conversation filters
    // still uses the scoped subscription so the core applies the Space before paging.
    private val subscription = if (filters == null) client.subscribeRooms(listener)
        else client.subscribeFilteredRooms(filters, roomIds, "", listener)

    /** Kept with the account's room list while a conversation or search is open. */
    var selectedFilters by mutableStateOf(emptyList<RoomListFilter>())
        private set

    /** The user's own lists, and which of them is shown (OwnLists.kt): kept as the filters are. */
    val ownLists = OwnLists()

    fun clearFilters() {
        selectedFilters = emptyList()
    }

    fun toggleFilter(choice: RoomListFilter) {
        val active = selectedFilters
        selectedFilters = when {
            choice in active -> active - choice
            choice == RoomListFilter.INVITATIONS -> listOf(choice)
            else -> active.filterNot {
                it == RoomListFilter.INVITATIONS ||
                    (choice == RoomListFilter.DIRECT && it == RoomListFilter.ROOMS) ||
                    (choice == RoomListFilter.ROOMS && it == RoomListFilter.DIRECT)
            } + choice
        }
    }

    /** The text the list is narrowed down to; empty for the whole list. */
    var sought by mutableStateOf("")
        private set

    fun find(text: String) {
        sought = text
        subscription.find(text)
    }

    fun showMore() = subscription.showMore()

    fun close() = subscription.cancel()
}

private const val INVITES = "Invites"
private const val CONVERSATIONS = "Conversations"

/** Invitations at the top, recent conversations, and rooms put aside at the end. */
private val conversationSections: List<Pair<String, (RoomSummary) -> Boolean>> = listOf(
    INVITES to { it.membership == Membership.INVITED },
    CONVERSATIONS to { it.membership != Membership.INVITED && !it.isLowPriority },
    // (Put aside: last, here too.)
    "Low priority" to { it.membership != Membership.INVITED && it.isLowPriority },
)

/**
 * Where the sections that are folded away are kept; but for the invitations, which stand open until
 * the user folds them and again once a new one comes: the core says so (`invites.rs`).
 */
private const val FOLDED = "rooms-folded"

private val conversationFilters = listOf(
    RoomListFilter.UNREAD to "Unread",
    RoomListFilter.DIRECT to "DMs",
    RoomListFilter.ROOMS to "Rooms",
    RoomListFilter.FAVOURITES to "Favourites",
    RoomListFilter.MENTIONS to "Mentions",
    RoomListFilter.INVITATIONS to "Invitations",
)

/** The filters, and after them the user's own lists. */
@Composable
private fun ConversationFilters(rooms: Rooms) {
    val selected = rooms.selectedFilters
    val own = rooms.ownLists
    val list = own.key
    // What was chosen last comes into view: a filter, or a list of the user's own (by its choice's number).
    var last by remember { mutableStateOf<Any?>(null) }
    LaunchedEffect(list) { if (list != null) last = list }
    val latest = last?.takeIf { it == list || it in selected } ?: selected.lastOrNull() ?: list
    // (No invitations are shown while parental control holds, and so none are to be looked for.)
    val locked = LocalParentalLock.current
    LaunchedEffect(locked) {
        if (locked && RoomListFilter.INVITATIONS in rooms.selectedFilters) rooms.clearFilters()
    }
    val reveal = remember { BringIntoViewRequester() }
    var width by remember { mutableIntStateOf(0) }
    var latestWidth by remember(latest) { mutableIntStateOf(0) }
    val density = LocalDensity.current
    // At large text sizes a long label may need to wrap beside Clear.
    val fit = if (width > 0) Modifier.widthIn(max = with(density) { width.toDp() }) else Modifier
    val inView = fit.onSizeChanged { latestWidth = it.width }.bringIntoViewRequester(reveal)
    // Clear shrinks the strip once. The tick can keep widening the chip over
    // several frames. Observe both sizes, so scrolling by hand stays put.
    LaunchedEffect(selected, list, width, latestWidth, density) {
        if (latest != null && width > 0 && latestWidth > 0) {
            withFrameNanos {}
            reveal.bringIntoView()
        }
    }
    Row(
        // A partly scrolled row can still extend into the strip in the accessibility tree.
        // Keep the filters above the list while its rows move under them.
        Modifier.fillMaxWidth().zIndex(1f).testTag("conversation-filter").semantics { contentDescription = t("Conversation filters") },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ChipSet(Modifier.weight(1f).onSizeChanged { width = it.width }, scroll = true, inset = Space.m) {
            for ((choice, label) in conversationFilters) {
                if (choice == RoomListFilter.INVITATIONS && locked) continue
                Chip(
                    t(label),
                    onClick = {
                        rooms.toggleFilter(choice)
                        last = choice
                    },
                    modifier = if (choice == latest) inView else fit,
                    chosen = choice in selected, ticked = true,
                )
            }
            OwnListChips(own) { chosen -> if (chosen && list == latest) inView else fit }
        }
        OwnListMore(own)
        // Keep Clear within reach even if a selected chip has scrolled out of sight.
        if (selected.isNotEmpty() || list != null) {
            Chip(
                t("Clear"),
                onClick = {
                    rooms.clearFilters()
                    own.choose(null)
                },
                kind = ChipKind.Suggestion,
                modifier = Modifier.padding(start = Space.s, end = Space.m).testTag("conversation-filter-clear"),
            )
        }
    }
}

/** Everything the user is in or invited to, and the way to a conversation. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomsScreen(
    client: Client,
    rooms: Rooms,
    sync: SyncState,
    /** Whether the app is catching up with the server, as `Account.catchingUp` says it. */
    catchingUp: Boolean,
    trust: Trust,
    onOpen: (String) -> Unit,
    onAccount: (String?) -> Unit,
    /** Called with what is to be started, as chosen from the "+". */
    onNew: (Starting) -> Unit,
    onSearch: () -> Unit,
    /** The space chosen above the list, if one is (kept by who shows this screen). */
    space: String?,
    onSpace: (String?) -> Unit,
    /** Shows a space closely (SpaceInfo.kt). */
    onSpaceInfo: (String) -> Unit,
    /** How many rooms were made from here: the space's rooms are asked again after each. */
    made: Int,
    /** The room that is open beside the list, on a wide window: lit in the list, as on the web. */
    selected: String? = null,
) {
    val list by rooms.list.collectAsStateWithLifecycle()
    val sought = rooms.sought

    val context = LocalContext.current
    val settings = remember(context) { context.getSharedPreferences("smaltino", Context.MODE_PRIVATE) }
    val filters = rooms.selectedFilters
    val told = remember(client) { mutableStateOf<Told?>(null) }
    // One of the user's own lists, chosen beside the filters: its conversations, whatever space is chosen.
    val own = rooms.ownLists
    val ownList = own.shown
    // The space whose rooms the list holds: none while a list of the user's own is shown.
    val shownSpace = space.takeIf { ownList == null }
    fun showSpace(id: String?) {
        own.choose(null)
        onSpace(id)
    }
    FollowOwnLists(client, own)
    OwnListsAsked(client, own) { told.value = Told(it) }

    // Beside the conversation on a wide window, as chosen over the list (Panes.kt): compact, a
    // rail of the rooms' pictures, as Material's navigation rail; else the list in full.
    val compact = LocalListFolding.current?.drawn == ListFold.COMPACT
    // (Nothing new is started while parental control holds, nor while the account is suspended.)
    val canStart = !LocalParentalLock.current && !LocalSuspended.current
    var choosing by rememberSaveable { mutableStateOf(false) }
    if (choosing && canStart) {
        NewSheet(onDismiss = { choosing = false }, onInvite = { copy ->
            if (choosing && !AppLock.locked.value) {
                choosing = false
                told.value = inviteToSmaltino(context, copy)
            }
        }) {
            choosing = false
            onNew(it)
        }
    }
    Scaffold(
        snackbarHost = { Toast(told) },
        topBar = {
            if (compact) {
                // The rail's head, as Material's: the account, how the list shows, the search
                // and the "+", one under the other.
                Column(
                    Modifier.fillMaxWidth().windowInsetsPadding(TopAppBarDefaults.windowInsets).padding(vertical = Space.xs),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Me(client, { onAccount(null) }, compact = true)
                    ListViewButton()
                    DrawnButton(Drawing.Search, t("Search"), onClick = onSearch, modifier = Modifier.testTag("search-open"))
                    if (canStart) {
                        // (Material's small one: the rail's head stays short beside the rooms.)
                        SmallFloatingActionButton(
                            onClick = { choosing = true },
                            modifier = Modifier.padding(top = Space.xs).testTag("new"),
                            elevation = FloatingActionButtonDefaults.bottomAppBarFabElevation(),
                        ) {
                            Icon(Drawing.Plus.image, contentDescription = t("New chat, room or space"), modifier = Modifier.size(24.dp))
                        }
                    }
                }
            } else {
                TopAppBar(
                    title = { Me(client, { onAccount(null) }) },
                    actions = {
                        // How the list shows beside the conversation, on a wide window (Panes.kt).
                        ListViewButton()
                        // The one search: conversations by name, and messages (Search.kt).
                        DrawnButton(Drawing.Search, t("Search"), onClick = onSearch, modifier = Modifier.testTag("search-open"))
                    },
                )
            }
        },
        // What can be started: a large "+" in the corner, as in Element X, with a sheet of what it starts. (Not while parental control holds.)
        floatingActionButton = {
            // (Nor while the account is suspended: nothing new can be started then.)
            // (In the rail's head where the list is compact.)
            if (canStart && !compact) {
                FloatingActionButton(onClick = { choosing = true }, modifier = Modifier.testTag("new")) {
                    Icon(Drawing.Plus.image, contentDescription = t("New chat, room or space"), modifier = Modifier.size(24.dp))
                }
            }
        },
    ) { inner ->
        Column(Modifier.fillMaxSize().padding(inner).consumeWindowInsets(inner)) {
            // (Not over the rail, which has no room for words: the conversation beside it says
            // what the connection is, and of a call elsewhere, over itself.)
            if (!compact) {
                ConnectionNotice(sync, catchingUp)
                // Suspended by the server's admin: said over the list for as long as it lasts.
                Band(LocalSuspended.current) { SuspendedBanner() }
                // A call that is going on, in whichever conversation: a touch leads there.
                // (Of the account on screen: another's goes on, and shows when that one does.)
                val call by Calls.state.collectAsStateWithLifecycle()
                // (Not while the call has the whole screen, over this one.)
                val callScreen by Calls.screen.collectAsStateWithLifecycle()
                // (Each of these is a band: it opens out as it comes, and folds away as it goes.)
                BandOf(call?.takeIf { it.account == client.userId() && !callScreen }) { inCall ->
                    CallBar(client, inCall, emptyList(), elsewhere = true, onOpen = { onOpen(inCall.roomId) })
                }
            }
            // What the list says about the account: over the conversation instead where the
            // list is compact or hidden beside it (ListNotices), not over both.
            if (!listFoldedAway()) ListNotices(trust, onAccount)
            // The room a long press asked about, while what can be done about it is shown.
            var tended by remember(client) { mutableStateOf<RoomSummary?>(null) }
            var folded by remember {
                mutableStateOf(settings.getStringSet(FOLDED, setOf("Low priority")).orEmpty().toSet())
            }
            // Spaces are groups of rooms, not conversations: they are not in the list
            // themselves. One of them can be chosen above it, and the list then holds its
            // rooms only; those of its rooms the user is not in yet are offered below.
            val spaces = list?.rooms.orEmpty().filter { it.isSpace && it.membership == Membership.JOINED }
            // A space that was left is no longer chosen.
            val gone = space != null && list?.hasMore == false && sought.isBlank() && spaces.none { it.id == space }
            LaunchedEffect(gone) { if (gone) onSpace(null) }
            val joinedCount = list?.rooms.orEmpty().count { it.membership == Membership.JOINED }
            var spaceProblem by remember { mutableStateOf<String?>(null) }
            // The joins of the space's rooms from this list, by room: a row out of sight is let go of.
            val roomJoins = remember(client) { mutableMapOf<String, RoomJoin>() }
            // The rooms of a space as the server last said. While another space's are asked
            // for, the list stays as it was (the whole list, or the space's before), and
            // narrows when they come: not emptied for the moment the server takes. As on the
            // web and iOS.
            var inSpace by remember { mutableStateOf<SpaceRooms?>(null) }
            // Whether that is why the space's rooms could not be had (and not a room of it
            // joined); and whether they are asked for again after that ("Try again", which
            // bumps `spaceAsked`).
            var spaceFailed by remember { mutableStateOf(false) }
            var spaceAsked by remember { mutableStateOf(0) }
            var askingAgain by remember { mutableStateOf(false) }
            // Asked again when a room was joined or left, and when one was made here: the
            // list has a new room before the space it was made in says that it holds it.
            LaunchedEffect(client, space, joinedCount, made, spaceAsked) {
                val chosen = space
                spaceProblem = null
                spaceFailed = false
                if (chosen == null) {
                    inSpace = null
                } else {
                    try {
                        inSpace = SpaceRooms(chosen, client.spaceRooms(chosen))
                    } catch (e: ClientException) {
                        spaceProblem = e.message
                        spaceFailed = true
                        // (Which of the list's rooms are the space's is not known: none, with
                        // what went wrong in their place. Those known of it before stay, where
                        // it was asked again.)
                        if (inSpace?.space != chosen) inSpace = SpaceRooms(chosen, emptyList())
                    }
                }
                askingAgain = false
            }
            // Whether the chosen space's rooms are being asked for, with the list as it was meanwhile.
            val askingSpace = shownSpace != null && (inSpace?.space != shownSpace || askingAgain)
            // (The rail shows the rooms of the space and the filter chosen here, in full.)
            if (spaces.isNotEmpty() && !compact) {
                // (Parental control: a space is not looked at more closely while it holds.)
                val locked = LocalParentalLock.current
                Row(verticalAlignment = Alignment.CenterVertically) {
                    ChipSet(Modifier.weight(1f).semantics { contentDescription = t("Spaces") }, scroll = true, inset = Space.m) {
                        Chip(t("All spaces"), onClick = { showSpace(null) }, chosen = shownSpace == null && ownList == null)
                        for (one in spaces) {
                            // (The one that is chosen: a second touch shows it closely.)
                            val again = shownSpace == one.id && !locked
                            Chip(one.name.ifEmpty { t("Unnamed space") }, onClick = { if (again) onSpaceInfo(one.id) else showSpace(one.id) }, chosen = shownSpace == one.id)
                        }
                    }
                    if (shownSpace != null && !locked && spaces.any { it.id == shownSpace }) {
                        DrawnButton(Drawing.Info, t("Space info"), onClick = { onSpaceInfo(shownSpace) }, modifier = Modifier.testTag("space-info"))
                    }
                }
            }
            if (!compact) key(client) { ConversationFilters(rooms) }
            // Keep the preceding scope visible while the next Space's hierarchy is fetched.
            // Apply the resolved scope in the core so it searches beyond the first page.
            val within = remember(inSpace, shownSpace == null) {
                inSpace?.takeIf { shownSpace != null }?.rooms?.map { it.id }
            }
            val visible = rememberRooms(client, filters, ownList?.roomIds ?: within)
            val latest = key(visible) { visible.list.collectAsStateWithLifecycle().value }
            // Where only what a list of the user's own holds has changed, the rooms shown stay until those it holds now are there.
            val before = remember(client, filters, own.key) { arrayOfNulls<RoomList>(1) }
            if (latest != null) before[0] = latest
            val shown = latest ?: before[0].takeIf { ownList != null }
            val listed = shown?.rooms.orEmpty()
            tended?.let { room ->
                // A filter or a new message can move this room off the page. Check by ID
                // before closing its sheet. The old row cannot authorize a report.
                val onPage = listed.firstOrNull { it.id == room.id }
                val byId = if (onPage == null) key(client, room.id) {
                    rememberRooms(client, RoomListFilter.ALL, listOf(room.id)).list.collectAsStateWithLifecycle().value
                } else null
                val current = onPage ?: byId?.rooms?.firstOrNull { it.id == room.id }
                if (current == null && byId != null) {
                    LaunchedEffect(room.id) { tended = null }
                } else {
                    RoomMenu(
                        client,
                        current ?: room,
                        own,
                        // (Not known for a moment, as it leaves the list that is shown.)
                        joined = current?.let { it.membership == Membership.JOINED },
                        onDismiss = { tended = null },
                        onReported = { told.value = Told(t("Reported.")) },
                    )
                }
            }
            val moreOnBasePage = shownSpace == null && ownList == null && filters.isEmpty() && list?.hasMore == true
            // (Not one that the list has as joined by now: the space is asked again for that,
            // which takes a moment, and it would stand in both.)
            val more = if (filters.isEmpty() && shownSpace != null) {
                val joined = (list?.rooms.orEmpty() + listed).filter { it.membership == Membership.JOINED }.mapTo(HashSet()) { it.id }
                inSpace?.rooms.orEmpty().filter { !it.joined && it.id !in joined }
            } else emptyList()
            // Whether what the chosen space holds is not known: asked for, or not to be had.
            val spaceUnknown = shownSpace != null && (askingSpace || spaceFailed)
            val scope = rememberCoroutineScope()
            // Opens a room from its row. The row of the one that is open beside the list opens it
            // once more: marked as unread meanwhile (from its row's sheet), it is read now, and the
            // mark goes. (The conversation itself leaves a mark be that was set while it was open.)
            val openRow: (RoomSummary) -> Unit = { room ->
                if (room.id == selected && room.markedUnread) {
                    scope.launch { runCatching { client.markRoomUnread(room.id, false) } }
                }
                onOpen(room.id)
            }
            // The rooms the user has left, asked again as the list changes; and whether they
            // are shown.
            var left by remember { mutableStateOf<List<LeftRoom>>(emptyList()) }
            var showingLeft by remember { mutableStateOf(false) }
            LaunchedEffect(client, list) {
                left = runCatching { client.leftRooms() }.getOrDefault(emptyList())
                // The list can change before the room counts as left here: sync can tell of a
                // leave before the leave's own answer is in, or bring the room once more as it
                // was. Asked again after a moment, and after a longer one.
                for (wait in longArrayOf(1500, 3500)) {
                    delay(wait)
                    left = runCatching { client.leftRooms() }.getOrDefault(emptyList())
                }
            }
            val leftButton: @Composable () -> Unit = {
                // The rooms left, apart from the list, as Element keeps them.
                if (left.isNotEmpty() && sought.isBlank() && space == null && ownList == null && filters.isEmpty()) {
                    TextButton(onClick = { showingLeft = true }, modifier = Modifier.padding(horizontal = Space.m).testTag("rooms-left")) {
                        Text(t("Rooms you left ({n})", "n" to left.size))
                    }
                }
            }
            if (showingLeft) {
                LeftRoomsSheet(
                    client,
                    left,
                    onJoined = { roomId ->
                        showingLeft = false
                        onOpen(roomId)
                    },
                    onForgotten = { roomId -> left = left.filter { it.roomId != roomId } },
                    onDismiss = { showingLeft = false },
                )
            }
            Box(Modifier.fillMaxSize()) {
                when {
                    // While the rooms come, rows in their shape, as many as a screen holds.
                    shown == null -> LoadingRows(RowShape.TwoLine, ROOMS_WAITING, t("Loading your conversations…"))
                    // Compact: the rooms' pictures, in the list's order (its sections one after
                    // the other, folded or not), what waits in each on it.
                    compact -> {
                        val settled = filled(true)
                        val sections = if (filters.isEmpty()) conversationSections
                            else listOf(CONVERSATIONS to { _: RoomSummary -> true })
                        val railed = sections.flatMap { (_, holds) -> listed.filter(holds) }
                        LazyColumn(
                            Modifier.fillMaxSize().clipToBounds().testTag("conversation-rail"),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            contentPadding = PaddingValues(bottom = Space.l),
                        ) {
                            items(railed, key = { it.id }) { room ->
                                RailRoom(
                                    client,
                                    room,
                                    moving(settled),
                                    selected = room.id == selected,
                                    onMore = { tended = room }.takeIf { room.membership != Membership.INVITED },
                                ) { openRow(room) }
                            }
                            // The way to more of the list's rooms, as at the full list's foot:
                            // without it the rail had only the first of them.
                            if (shown.hasMore || moreOnBasePage) {
                                item(key = "more") {
                                    DrawnButton(
                                        Drawing.Down,
                                        t("Show more rooms"),
                                        onClick = {
                                            if (shown.hasMore) visible.showMore()
                                            if (moreOnBasePage) rooms.showMore()
                                        },
                                        modifier = moving(settled).padding(vertical = Space.xxs).testTag("rail-more"),
                                    )
                                }
                            }
                        }
                    }
                    // (Nothing is said to be empty before the chosen space's rooms are known: where
                    // they could not be had, what went wrong is said in their place, in the list.)
                    // A filter that leaves nothing: said, with the way back to the whole list (the
                    // space stays chosen), as Element X suggests deselecting.
                    listed.isEmpty() && filters.isNotEmpty() && !spaceUnknown -> EmptyState(
                        t("No conversations match this filter."),
                        size = EmptySize.Page,
                        icon = Drawing.Filter,
                        action = t("Show all") to rooms::clearFilters,
                    )
                    listed.isEmpty() && sought.isNotBlank() && !spaceUnknown -> EmptyState(t("No room with that name."))
                    // A list of the user's own with nothing in it: said, with the way to put something in it.
                    listed.isEmpty() && ownList != null -> EmptyState(
                        t("Nothing in this list yet."),
                        size = EmptySize.Page,
                        icon = Drawing.Bullets,
                        action = if (LocalParentalLock.current) null else t("Choose conversations") to { own.asked = ListAsked.Edit(ownList) },
                    )
                    listed.isEmpty() && more.isEmpty() && shownSpace != null && !spaceUnknown -> Column {
                        EmptyState(t("You are in none of this space's rooms yet."))
                        leftButton()
                    }
                    // A new account's list: a page of its own; the way to begin is the "+" below.
                    listed.isEmpty() && more.isEmpty() && shownSpace == null && !moreOnBasePage -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        EmptyState(t("No conversations yet."), size = EmptySize.Page, icon = Drawing.Chat)
                        leftButton()
                    }
                    // (With room under the last row for the "+".)
                    else -> {
                    // A room that moves up the list, comes or goes, does so in sight, and so do
                    // the headings as sections come, go and fold; not as the list first shows.
                    val settled = filled(true)
                    LazyColumn(Modifier.fillMaxSize().clipToBounds().testTag("conversation-list"), contentPadding = PaddingValues(bottom = UNDER_FAB)) {
                        val sections = if (filters.isEmpty()) conversationSections
                            else listOf(CONVERSATIONS to { _: RoomSummary -> true })
                        for ((title, holds) in sections) {
                            val section = listed.filter(holds)
                            if (section.isEmpty()) continue
                            // A section can be folded away under its heading, as in Element;
                            // not while a room is looked for by name, which is then not seen.
                            val header = title != CONVERSATIONS
                            val closed = header && sought.isBlank() &&
                                if (title == INVITES) shown?.invitationsFolded == true else title in folded
                            val unread = section.sumOf {
                                when {
                                    it.membership == Membership.INVITED -> 1L
                                    it.unreadNotifications > 0u -> it.unreadNotifications.toLong()
                                    it.unreadMessages > 0u -> it.unreadMessages.toLong()
                                    it.markedUnread -> 1L
                                    else -> 0L
                                }
                            }
                            if (header) item(key = "section $title") {
                                // Folded away, it says how many rooms it holds, and how much in
                                // them waits to be read in a badge at its end, as a room's row
                                // has it (as on the web).
                                SectionHeader(
                                    t(title),
                                    moving(settled).testTag("section-$title"),
                                    count = section.size.takeIf { closed || title == INVITES },
                                    expanded = !closed,
                                    onFold = {
                                        if (title == INVITES) {
                                            // (Where it cannot be kept it holds as long as the core runs.)
                                            scope.launch { runCatching { client.foldInvitations(!closed) } }
                                        } else {
                                            folded = if (closed) folded - title else folded + title
                                            settings.edit().putStringSet(FOLDED, folded).apply()
                                        }
                                    },
                                    badge = if (closed && unread > 0 && title != INVITES) {
                                        { UnreadBadge(unread, mention = false) }
                                    } else {
                                        null
                                    },
                                )
                            }
                            if (!closed) {
                                items(section, key = { it.id }) { room ->
                                    if (room.membership == Membership.INVITED) {
                                        // Answered in its row, or opened to see more of it first.
                                        InvitationEntry(
                                            client,
                                            room,
                                            moving(settled),
                                            scope,
                                            selected = room.id == selected,
                                            onOpen = { onOpen(room.id) },
                                            onJoined = {
                                                // A space is no conversation to open: it is chosen
                                                // above the list, once the list has it as joined
                                                // (before that, a space not listed is let go of).
                                                if (room.isSpace) {
                                                    scope.launch {
                                                        withTimeoutOrNull(SPACE_WAIT) {
                                                            rooms.list.first { now ->
                                                                now?.rooms.orEmpty().any { it.id == room.id && it.membership == Membership.JOINED }
                                                            }
                                                        }
                                                        showSpace(room.id)
                                                    }
                                                } else {
                                                    onOpen(room.id)
                                                }
                                            },
                                        )
                                    } else {
                                        RoomRow(
                                            client,
                                            room,
                                            moving(settled),
                                            onMore = { tended = room },
                                            selected = room.id == selected,
                                        ) {
                                            openRow(room)
                                        }
                                    }
                                }
                            }
                        }
                        spaceProblem?.takeIf { shownSpace != null }?.let { said ->
                            item(key = "space problem") {
                                // (The space's rooms that could not be had are asked for again; a
                                // room of it that could not be joined is joined again by its own button.)
                                ErrorText(
                                    said,
                                    moving(settled).padding(horizontal = Space.l),
                                    onRetry = if (spaceFailed) {
                                        {
                                            askingAgain = true
                                            spaceAsked++
                                        }
                                    } else {
                                        null
                                    },
                                )
                            }
                        }
                        if (more.isNotEmpty() && sought.isBlank()) {
                            // (Not folded away: it is there only while a space is chosen, and short.)
                            item(key = "section more in space") {
                                val title = t("More in this space")
                                SectionHeader(title, moving(settled).testTag("section-$title"))
                            }
                            items(more, key = { "join ${it.id}" }) { room ->
                                val name = room.name ?: room.alias ?: room.id
                                val join = roomJoins.getOrPut(room.id) { RoomJoin(scope, inList = true) }
                                ListRow(
                                    name,
                                    moving(settled),
                                    supporting = when {
                                        join.long -> t("Joining a large room can take minutes. You don't have to wait: the room comes into your list by itself.")
                                        room.members == 1uL -> t("1 person")
                                        else -> t("{n} people", "n" to room.members)
                                    },
                                    wrap = join.long,
                                    leading = Leading.Picture(client, room.id, room.avatarUrl, name),
                                    // Joining, the main thing to do here: filled, wherever a room is offered to join.
                                    trailing = Trailing.Control {
                                        // (By its ID, for which the core has the ways in: its address is what
                                        // the room says of itself, and may lead elsewhere.)
                                        Button(
                                            enabled = !join.joining && !LocalSuspended.current,
                                            onClick = {
                                                join.join(name, ask = { client.join(room.id) }, onFailed = { spaceProblem = it }, onJoined = onOpen)
                                            },
                                            modifier = Modifier.semantics {
                                                contentDescription = if (join.joining) t("Joining…") else t("Join: {name}", "name" to name)
                                            },
                                        ) { Text(if (join.joining) t("Joining…") else t("Join")) }
                                    },
                                )
                            }
                        }
                        if (shown.hasMore || moreOnBasePage) {
                            item(key = "more") {
                                TextButton(onClick = {
                                    if (shown.hasMore) visible.showMore()
                                    if (moreOnBasePage) rooms.showMore()
                                }, modifier = moving(settled).padding(horizontal = Space.m)) {
                                    Text(t("Show more rooms"))
                                }
                            }
                        }
                        item(key = "left") { Box(moving(settled)) { leftButton() } }
                    }
                    }
                }
                // While a space's rooms are asked for, the list as it was, under a loading bar
                // along its top (after a moment; at once when asked again).
                if (askingSpace) LoadingBar(t("Loading your conversations…"), Modifier.align(Alignment.TopCenter), atOnce = askingAgain)
            }
        }
    }
}

/** The rooms of a space as the server last said: those of [space]. */
private class SpaceRooms(val space: String, val rooms: List<PublicRoom>)

/**
 * The rooms the user has left (or was banned from): each to join again, where the room lets
 * them, or to forget, after which the server lets go of it for them, history and all. As on
 * the web. A list to look at, in a sheet as the other lists are ([ListSheet]).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LeftRoomsSheet(
    client: Client,
    left: List<LeftRoom>,
    onJoined: (String) -> Unit,
    onForgotten: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun act(what: suspend () -> Unit, then: () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                // To its end even when the sheet is sent away meanwhile.
                carriedThrough { what() }
                then()
            } catch (e: ClientException) {
                problem = e.message
            }
            busy = false
        }
    }
    ListSheet(t("Rooms you left"), onDismiss) {
        LazyColumn(Modifier.fillMaxWidth().testTag("left-rooms"), contentPadding = PaddingValues(bottom = Space.l)) {
            item {
                Column(Modifier.padding(horizontal = Space.l), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    Text(
                        t("Forgetting a room lets your server let go of it for you, and its history with it."),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    problem?.let { ErrorText(it) }
                }
                if (left.isEmpty()) EmptyState(t("No rooms left."))
            }
            items(left, key = { it.roomId }) { room ->
                Column(Modifier.fillMaxWidth().padding(top = Space.s)) {
                    // A room as the other lists have it, in a sheet: compact, its picture in
                    // line with the title.
                    ListRow(
                        room.name,
                        supporting = t("You were banned").takeIf { room.banned },
                        leading = Leading.Picture(client, room.roomId, room.avatarUrl, room.name),
                        density = RowDensity.Compact,
                    )
                    // What can be done about it: under the row, in line with its words, the
                    // main thing last, at the end; one under the other where they do not fit
                    // side by side, as an invitation's answers. Forgetting lets its history go:
                    // red words. Each kept from the edge of the screen while the sheet is
                    // halfway ([keptFromEdge]) by itself: kept as a row, at twice the size of
                    // text in Dutch, the row stood as tall as "Opnieuw deelnemen" in two lines
                    // and 48dp of it showed 36 of "Vergeten" beside it.
                    FlowRow(
                        Modifier.fillMaxWidth().padding(start = Space.l + RowDensity.Compact.words, end = Space.l),
                        horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.End),
                        verticalArrangement = Arrangement.spacedBy(Space.xs),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        val (forget, forgetCut) = keptFromEdge(Modifier.testTag("forget-room"))
                        DangerTextButton(
                            enabled = !busy && !forgetCut,
                            onClick = {
                                act({
                                    client.forgetRoom(room.roomId)
                                    Drafts.left(context, client.userId(), room.roomId)
                                }) { onForgotten(room.roomId) }
                            },
                            modifier = forget.semantics { contentDescription = t("Forget: {name}", "name" to room.name) },
                        ) { Text(t("Forget")) }
                        // Joining: filled, wherever a room is offered to join.
                        if (!room.banned) {
                            val (join, joinCut) = keptFromEdge()
                            Button(
                                enabled = !busy && !joinCut && !LocalSuspended.current,
                                onClick = { act({ client.joinRoom(room.roomId) }) { onJoined(room.roomId) } },
                                modifier = join.semantics { contentDescription = t("Join again: {name}", "name" to room.name) },
                            ) { Text(t("Join again")) }
                        }
                    }
                }
            }
        }
    }
}

/** The signed-in account in the top bar: its picture and its display name, as Element shows it. */
@Composable
private fun Me(client: Client, onClick: () -> Unit, compact: Boolean = false) {
    val me by produceState<Person?>(null, client) {
        value = try {
            client.profile()
        } catch (_: ClientException) {
            null
        }
    }
    val name = me?.displayName ?: localpart(client.userId())
    // One's own picture and name lead to the account: lit as a pill when touched.
    // (In the rail: the picture alone, as large as a room's there.)
    Row(
        Modifier
            .clip(RoundedCornerShape(Radius.full))
            .clickable(onClickLabel = t("Open your account"), role = Role.Button, onClick = onClick)
            .then(if (compact) Modifier.size(RAIL_TOUCH) else Modifier.padding(end = Space.s))
            .testTag("me")
            .semantics { contentDescription = t("Account") },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = if (compact) Arrangement.Center else Arrangement.spacedBy(Space.s),
    ) {
        Avatar(client, client.userId(), me?.avatarUrl, name, if (compact) 40.dp else 32.dp)
        if (!compact) Text(name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/**
 * What the list says over itself about the account, each in a band that opens out as it
 * comes and folds away as it goes: that someone wants to compare emoji, what to do about the
 * account's safety (to verify this device, or to set up recovery), and from Android 13 on the
 * offer to be told of new messages. Over the conversation instead where the list is compact or
 * hidden beside it on a wide window ([listFoldedAway]), as the web has them there; never over
 * both. [onAccount] leads to the account's screen, where each is answered: at a page of it
 * ([DEVICES_PAGE]) where one is given.
 */
@Composable
fun ListNotices(trust: Trust, onAccount: (String?) -> Unit) {
    val security by trust.security.collectAsStateWithLifecycle()
    VerificationNotice(trust, onAccount)
    // The account's identity was replaced on another device: was that the user?
    BandOf(security?.replaced) { replaced ->
        ReplacedBanner(replaced, onYes = { onAccount(null) }, onNo = { onAccount(DEVICES_PAGE) })
    }
    // What the user should do about the account's safety: something to act on.
    BandOf(security?.takeIf { it.replaced == null }?.let(::advice)) { advised ->
        Banner(
            Tone.Warning,
            advised.text,
            icon = advised.drawing,
            actions = listOf(BannerAction(advised.action, { onAccount(null) }, main = true)),
        )
    }
    // From Android 13 on, notifications have to be asked for. Asked once, here.
    val asking = LocalContext.current
    val notifier = (asking.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        // Hearing of messages later takes being woken for them, or else staying
        // connected (where the build can): that only where the device is not woken through push.
        notifier.want(granted)
        if (granted && Push.needsConnection(asking)) Built.staying?.want(asking, true)
    }
    val undecided = remember(decisions) { !notifier.decided() && !notifier.allowed() }
    Band(undecided && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        Banner(
            Tone.Info,
            t("Hear of new messages while Smaltino is in the background?"),
            Modifier.testTag("notify-offer"),
            actions = listOf(BannerAction(t("Turn on"), { ask.launch(Manifest.permission.POST_NOTIFICATIONS) }, main = true)),
            onDismiss = { notifier.want(false) },
        )
    }
}

/**
 * That someone wants to compare emoji: a new sign-in asking a verified device, a verified device
 * offering to a new one, or another person. Over the list with the rest of [ListNotices], and by
 * itself over a conversation in a narrow window, where the list is out of sight: they are waiting.
 */
@Composable
fun VerificationNotice(trust: Trust, onAccount: (String?) -> Unit) {
    val security by trust.security.collectAsStateWithLifecycle()
    val verification by trust.verification.collectAsStateWithLifecycle()
    BandOf(verification as? Verification.Requested) { request ->
        Banner(
            Tone.Info,
            when {
                !request.isSelf -> t("{name} asks to verify with you.", "name" to (request.userName ?: localpart(request.userId)))
                security?.device == DeviceTrust.VERIFIED -> t("Another device asks to be verified.")
                else -> t("Another device offers to verify this one.")
            },
            icon = Drawing.Verified,
            actions = listOf(BannerAction(t("Respond"), { onAccount(VERIFYING_PAGE) }, main = true)),
        )
    }
}

/**
 * What the list says over itself, over what stands in the conversation's place beside it on a
 * wide window (nothing open, or the search) while the list is compact or hidden
 * ([listFoldedAway]): the connection, a call going on elsewhere (a touch leads there, [onOpen])
 * and the account's notices ([ListNotices]), as over a conversation (RoomScreen). Nothing
 * while the list is whole, which says them itself. As the web and iOS.
 */
@Composable
fun FoldedListNotices(
    client: Client,
    sync: SyncState,
    catchingUp: Boolean,
    trust: Trust,
    onOpen: (String) -> Unit,
    onAccount: (String?) -> Unit,
) {
    if (!listFoldedAway()) return
    ConnectionNotice(sync, catchingUp)
    val call by Calls.state.collectAsStateWithLifecycle()
    // (Not while the call has the whole screen, over this one.)
    val callScreen by Calls.screen.collectAsStateWithLifecycle()
    BandOf(call?.takeIf { it.account == client.userId() && !callScreen }) { inCall ->
        CallBar(client, inCall, emptyList(), elsewhere = true, onOpen = { onOpen(inCall.roomId) })
    }
    ListNotices(trust, onAccount)
}

/**
 * Said above the list or a conversation, in one banner that changes in place: that the app
 * is catching up with the server after a while away ([catchingUp], once that has gone on
 * for a second: `Account.catchingUp`), that the server cannot be reached, or that the sync
 * failed.
 */
@Composable
fun ConnectionNotice(sync: SyncState, catchingUp: Boolean) {
    // (A band: it opens out as there is something to say, and folds away as there no longer is.)
    val said = when {
        catchingUp && sync is SyncState.Running -> Connection.CatchingUp
        sync is SyncState.Offline -> Connection.Offline
        sync is SyncState.Error -> Connection.Failed(sync.message)
        else -> null
    }
    BandOf(said) { now ->
        // (One banner, its tone and words changed in place.)
        Banner(
            when (now) {
                Connection.CatchingUp -> Tone.Info
                Connection.Offline -> Tone.Warning
                is Connection.Failed -> Tone.Error
            },
            when (now) {
                Connection.CatchingUp -> t("Catching up…")
                Connection.Offline -> t("Offline. Reconnecting…")
                is Connection.Failed -> t("Sync failed: {message}", "message" to now.message)
            },
            Modifier.testTag(
                when (now) {
                    Connection.CatchingUp -> "catching-up"
                    Connection.Offline -> "offline"
                    is Connection.Failed -> "sync-failed"
                },
            ),
            icon = when (now) {
                Connection.CatchingUp -> null
                Connection.Offline -> Drawing.Offline
                is Connection.Failed -> Drawing.Warning
            },
            busy = now == Connection.CatchingUp,
        )
    }
}

/** What [ConnectionNotice] says. */
private sealed interface Connection {
    data object CatchingUp : Connection

    data object Offline : Connection

    data class Failed(val message: String) : Connection
}

/**
 * How long a space joined from its invitation's row is waited for to be listed as joined,
 * before it is chosen above the list, in milliseconds.
 */
private const val SPACE_WAIT = 10_000L

/** How many placeholder rows stand for the room list while it comes: what a screen holds. */
private const val ROOMS_WAITING = 8

/**
 * A mention keeps its red "@" even when the user has chosen dots. The screen reader
 * gets the full count in either case, even where the number shown stops at 99+.
 */
@Composable
internal fun UnreadBadge(unread: Long, mention: Boolean) {
    val description = if (mention) {
        t("{unread} unread, with a mention of you", "unread" to unread)
    } else {
        t("{unread} unread", "unread" to unread)
    }
    val show = Appearance.showUnreadCounts
    if (!show && !mention) {
        UnreadDot(description, "unread-dot")
        return
    }
    val count = when {
        !show -> ""
        unread > 99 -> "99+"
        else -> unread.toString()
    }
    Text(
        if (mention) "@$count" else count,
        // (Figures of one width: the badge keeps its size as the count changes.)
        style = MaterialTheme.typography.labelSmall.tabular(),
        fontWeight = FontWeight.SemiBold,
        color = if (mention) MaterialTheme.colorScheme.onError else MaterialTheme.colorScheme.onPrimary,
        modifier = Modifier
            .clip(CircleShape)
            .background(if (mention) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary)
            .padding(horizontal = Space.s, vertical = Space.xxs)
            .semantics { contentDescription = description },
    )
}

/** Also used for a room marked as unread with nothing new in it to count. */
@Composable
private fun UnreadDot(description: String, tag: String) {
    Box(
        Modifier
            .size(UNREAD_DOT)
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.primary)
            .semantics { contentDescription = description }
            .testTag(tag),
    )
}

/** The dot's width, as on iOS and the web. */
private val UNREAD_DOT = 10.dp

/**
 * The room the floating "+" leaves under the list's last row: the button's 56 and the 16 of
 * the page's edge over and under it (the web's `--under-fab`).
 */
internal val UNDER_FAB = 56.dp + Space.l * 2

/**
 * A room, in the list and wherever else conversations are listed (the search's): a row of
 * two lines ([ListRow]) with its picture, its name, and what was said in it last or why it is
 * there (an invitation: who sent it, and their Matrix ID as a third line, which a look-alike
 * name cannot borrow, as iOS has it); at its end when that was, and under it whether the user
 * muted it (a bell struck through, as Element X has it), a call going on in it, and how much
 * waits to be read, or a dot where it was marked as unread with nothing new in it. A long
 * press ([onMore]) leads to what can be done about it.
 */
@Composable
internal fun RoomRow(
    client: Client,
    room: RoomSummary,
    modifier: Modifier = Modifier,
    onMore: (() -> Unit)? = null,
    /** The room open beside the list: its row lit. */
    selected: Boolean = false,
    onOpen: () -> Unit,
) {
    val context = LocalContext.current
    val unread = (if (room.unreadNotifications > 0u) room.unreadNotifications else room.unreadMessages).toLong()
    val invited = room.membership == Membership.INVITED
    // Its name in bold, as in Element, only while something in it waits to be read.
    val waiting = unread > 0 || room.markedUnread || invited
    val name = room.name.ifEmpty { t("Unnamed room") }
    val latest = room.latest
    val preview = when {
        room.membership == Membership.KNOCKED -> t("Asked to join")
        invited -> room.inviter?.let { t("Invitation from {name}", "name" to (it.displayName ?: localpart(it.userId))) } ?: t("Invitation")
        latest != null -> {
            val who = when {
                latest.isFailed -> t("Not sent")
                latest.isOwn -> t("You")
                // In a conversation of two the row's name says whose words they are. (Who called
                // is still said: "Call" has no words of theirs.)
                room.directWith != null && room.memberCount <= 2u && latest.text != "Call" -> null
                else -> latest.sender
            }
            listOfNotNull(who, oneLine(latest.text)).joinToString(": ")
        }
        else -> ""
    }
    val calling = room.inCall.isNotEmpty()
    val muted = room.isMuted
    // Marked as unread, with nothing new in it to count: a dot where the count would be.
    val dotted = unread == 0L && room.markedUnread
    // An invitation's picture is someone else's choice: shown as the user wants (PictureRules.kt).
    val picture = if (invited && !LocalPictureRules.current.invitePictures) null else room.avatarUrl
    val marked = muted || calling || unread > 0 || dotted
    ListRow(
        name,
        modifier,
        supporting = preview.ifEmpty { null },
        thirdLine = room.inviter?.userId?.takeIf { invited },
        leading = Leading.Picture(client, room.pictureId, picture, name),
        trailing = if (latest == null && !marked) Trailing.None else Trailing.Meta(
            latest?.let { recency(context, it.timestamp.toLong()) },
            // Muted, a call going on in it, and how much waits to be read (a count, or the
            // dot of a room marked as unread), side by side under the time: the row stays two
            // lines high with all of them.
            badge = if (!marked) null else {
                {
                    Row(horizontalArrangement = Arrangement.spacedBy(Space.xs), verticalAlignment = Alignment.CenterVertically) {
                        if (muted) {
                            Icon(
                                Drawing.Muted.image,
                                contentDescription = t("Muted"),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(16.dp).testTag("muted"),
                            )
                        }
                        if (calling) {
                            Icon(
                                Drawing.Call.image,
                                contentDescription = t("A call is going on"),
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(16.dp).testTag("in-call"),
                            )
                        }
                        if (unread > 0) UnreadBadge(unread, mention = room.unreadMentions > 0u)
                        if (dotted) UnreadDot(t("Marked as unread"), "marked-unread")
                    }
                }
            },
        ),
        // Two lines high whether anything was said in it yet or not: a row keeps its height
        // as its first message comes.
        density = RowDensity.TwoLine,
        // (What was said last: three lines of it at the accessibility sizes, LargeText.kt.
        // Who invited the user, or that they asked to join, wraps whole.)
        preview = latest != null && !invited && room.membership != Membership.KNOCKED,
        emphasized = waiting,
        selected = selected,
        onLongClick = onMore,
        onLongClickLabel = t("More about {name}", "name" to name),
        onClick = onOpen,
    )
}

/**
 * A room in the compact list (the rail, Panes.kt): its picture, as in its row, and on it what
 * its row has at its end: at its top end how much waits to be read ([UnreadBadge], "@" before
 * the number where someone named the user) or the dot of a room marked as unread, and at its
 * bottom end a call's drawing where a call is going on. The open room stands on the tonal
 * ground, as Material's rail lights the destination it is at. To what reads the screen out it
 * is one button, its name and then what its marks say ("Kiln, 2 unread"), as on the web and
 * iOS; a long press leads to what can be done about it, as on its row ([onMore]).
 */
@Composable
private fun RailRoom(
    client: Client,
    room: RoomSummary,
    modifier: Modifier = Modifier,
    selected: Boolean,
    onMore: (() -> Unit)?,
    onOpen: () -> Unit,
) {
    val unread = (if (room.unreadNotifications > 0u) room.unreadNotifications else room.unreadMessages).toLong()
    val invited = room.membership == Membership.INVITED
    val name = room.name.ifEmpty { t("Unnamed room") }
    val calling = room.inCall.isNotEmpty()
    val dotted = unread == 0L && room.markedUnread
    val named = room.unreadMentions > 0u
    val picture = if (invited && !LocalPictureRules.current.invitePictures) null else room.avatarUrl
    val said = listOfNotNull(
        name,
        when {
            unread > 0 && named -> t("{unread} unread, with a mention of you", "unread" to unread)
            unread > 0 -> t("{unread} unread", "unread" to unread)
            dotted -> t("Marked as unread")
            else -> null
        },
        t("Invitation").takeIf { invited },
        t("A call is going on").takeIf { calling },
        t("Muted").takeIf { room.isMuted },
    ).joinToString(", ")
    val more = onMore?.let { t("More about {name}", "name" to name) }
    val pressed = remember { MutableInteractionSource() }
    Box(
        modifier
            .padding(vertical = Space.xxs)
            .size(RAIL_ROOM)
            .combinedClickable(
                interactionSource = pressed,
                indication = null,
                role = Role.Button,
                onLongClick = onMore,
                onLongClickLabel = more,
                onClick = onOpen,
            )
            // (Before what clears the rest: a tag after it would be cleared with it.)
            .testTag("rail-room")
            .clearAndSetSemantics {
                contentDescription = said
                this.selected = selected
                role = Role.Button
                onClick { onOpen(); true }
                if (onMore != null) onLongClick(more) { onMore(); true }
            },
        contentAlignment = Alignment.Center,
    ) {
        // (The ground and the touch's ripple within the rounded square; the marks over its edge.)
        Box(
            Modifier.matchParentSize().clip(RoundedCornerShape(Radius.l))
                .background(if (selected) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent)
                .indication(pressed, ripple()),
        )
        Avatar(client, room.pictureId, picture, name, 40.dp)
        Box(Modifier.align(Alignment.TopEnd)) {
            if (unread > 0) UnreadBadge(unread, mention = named) else if (dotted) UnreadDot(t("Marked as unread"), "marked-unread")
        }
        if (calling) {
            Icon(
                Drawing.Call.image,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.align(Alignment.BottomEnd).clip(CircleShape)
                    .background(MaterialTheme.colorScheme.background).padding(Space.xxs).size(16.dp),
            )
        }
    }
}

/** A room's place in the rail: Material's 56 for a destination, the picture of 40 in it. */
private val RAIL_ROOM = 56.dp

/** The account's picture in the rail's head: as large as a room's, in a touch's 48. */
private val RAIL_TOUCH = 48.dp

/**
 * An invitation in the list: its row ([RoomRow]: the room, who sent it and their Matrix ID),
 * which opens it at a touch to see more of it, and under the row's words, where they begin,
 * the answers, as iOS's list and Element X's have them: "Decline" and "Accept" as buttons
 * together at the end, the main answer last, each saying which room to a screen reader; and at
 * the start of their line three dots, with a menu of what else there is: "Decline and ignore"
 * (where who sent it is known) and "Decline and report", each asked once more. At the
 * accessibility sizes of text "Decline" and "Accept" go one under the other where they do not
 * fit side by side. Accepted, [onJoined]; declined, the row goes with the list. Suspended,
 * accepting is joining, which is refused: said under them, declining still works.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun InvitationEntry(
    client: Client,
    room: RoomSummary,
    modifier: Modifier,
    /**
     * The list's: what was answered goes on after the row is gone (an invitation accepted
     * leaves the invitations as it is joined, often before the answer to joining is in, and
     * the room is still to be opened then).
     */
    scope: CoroutineScope,
    selected: Boolean,
    onOpen: () -> Unit,
    onJoined: () -> Unit,
) {
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var ignoring by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    val name = room.name.ifEmpty { t("Unnamed room") }
    val reporting = remember(client, room.id, name) { mutableStateOf(false) }
    val reportable = mayDeclineAndReport(room)
    val inviter = room.inviter?.let { it.displayName ?: localpart(it.userId) }
    val suspended = LocalSuspended.current
    val reports = LocalInvitationReports.current
    val answering = busy || reports.busy(room.id)
    fun answer(how: suspend () -> Unit, then: () -> Unit = {}) {
        if (busy || reports.busy(room.id)) return
        busy = true
        problem = null
        scope.launch {
            try {
                how()
                backOnMain {
                    busy = false
                    then()
                }
            } catch (e: ClientException) {
                backOnMain {
                    problem = e.message
                    busy = false
                }
            }
        }
    }
    Column(modifier.fillMaxWidth().testTag("invitation ${room.id}")) {
        RoomRow(client, room, selected = selected, onOpen = onOpen)
        Column(
            Modifier.padding(start = Space.l + RowDensity.TwoLine.words, end = Space.l, bottom = Space.s),
            verticalArrangement = Arrangement.spacedBy(Space.xs),
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                if (inviter != null || reportable) {
                    // (Its drawing, not its touch's room, in line with the row's words.)
                    Box(Modifier.offset(x = -Space.m)) {
                        DrawnButton(
                            Drawing.More,
                            t("More about {name}", "name" to name),
                            onClick = { more = true },
                            modifier = Modifier.testTag("row-invitation-more"),
                            enabled = !answering,
                        )
                        DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                            // As Element's "decline and block", and as in the invitation opened:
                            // declined, and who sent it ignored from then on; asked once more.
                            if (inviter != null) {
                                DeclineEntry(t("Decline and ignore"), Drawing.Minus, "row-decline-ignore") {
                                    more = false
                                    ignoring = true
                                }
                            }
                            if (reportable) {
                                DeclineEntry(t("Decline and report"), Drawing.Report, "row-decline-report") {
                                    more = false
                                    reporting.value = true
                                }
                            }
                        }
                    }
                }
                FlowRow(
                    Modifier.weight(1f),
                    horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.End),
                    verticalArrangement = Arrangement.spacedBy(Space.xs, Alignment.CenterVertically),
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) {
                    // (Side by side beside the dots on a narrow screen, in Dutch too: closer at
                    // their sides than Material's 24. Not danger: the room can invite again.)
                    val sides = PaddingValues(horizontal = Space.l)
                    OutlinedButton(
                        enabled = !answering,
                        onClick = { answer({ client.leaveRoom(room.id) }) },
                        contentPadding = sides,
                        modifier = Modifier.testTag("row-decline").semantics { contentDescription = t("Decline: {name}", "name" to name) },
                    ) { Text(t("Decline")) }
                    Button(
                        enabled = !answering && !suspended,
                        onClick = { answer({ client.joinRoom(room.id) }, onJoined) },
                        contentPadding = sides,
                        modifier = Modifier.testTag("row-accept").semantics { contentDescription = t("Accept: {name}", "name" to name) },
                    ) { Text(t("Accept")) }
                }
            }
            DeclineAndReport(client, room, enabled = !answering, asked = reporting)
            if (suspended) {
                ErrorText(suspendedWords(), Modifier.testTag("row-invitation-suspended"))
            } else {
                problem?.let { ErrorText(it, urgent = true) }
            }
        }
    }
    if (ignoring && inviter != null) {
        AlertDialog(
            onDismissRequest = { ignoring = false },
            title = { Text(t("Decline and ignore {name}?", "name" to inviter)) },
            text = { Text(t("Nothing they write is shown to you any more, in any room, and they cannot invite you again. They are not told.")) },
            confirmButton = {
                DangerTextButton(
                    onClick = {
                        ignoring = false
                        answer({ client.declineAndIgnore(room.id) })
                    },
                    modifier = Modifier.testTag("decline-ignore-confirm"),
                ) { Text(t("Decline and ignore")) }
            },
            dismissButton = { TextButton(onClick = { ignoring = false }) { Text(t("Cancel")) } },
        )
    }
}

/** One of the lesser answers in an invitation's menu: in the error colour, as they take from others or tell on them. */
@Composable
private fun DeclineEntry(text: String, drawing: Drawing, tag: String, onClick: () -> Unit) {
    val colour = MaterialTheme.colorScheme.error
    DropdownMenuItem(
        text = { Text(text, color = colour) },
        leadingIcon = { Icon(drawing.image, contentDescription = null, tint = colour, modifier = Modifier.size(24.dp)) },
        onClick = onClick,
        modifier = Modifier.testTag(tag),
    )
}

/** Keeps a [Rooms] for as long as the caller is on screen. */
@Composable
fun rememberRooms(client: Client, filter: RoomListFilter, roomIds: List<String>? = null): Rooms =
    rememberRooms(client, listOf(filter), roomIds)

@Composable
fun rememberRooms(client: Client, filters: List<RoomListFilter>? = null, roomIds: List<String>? = null): Rooms {
    val rooms = remember(client, filters, roomIds) { Rooms(client, filters, roomIds) }
    DisposableEffect(rooms) { onDispose { rooms.close() } }
    return rooms
}

/** An explicit choice can equal the account default. Only an absent choice follows it. */
internal data class RoomNotifications(val effective: Notifying, val inherited: Notifying?, val explicit: Notifying?)

internal fun Tending.roomNotifications(): RoomNotifications? =
    notifying?.let { RoomNotifications(it, defaultNotifying, roomNotifying) }

private fun Notifying.label(): String = when (this) {
    Notifying.ALL -> t("All messages")
    Notifying.MENTIONS -> t("Mentions only")
    Notifying.MUTE -> t("Mute")
}

/**
 * The same choices in the room's sheet (each kept from the edge of the screen: [SheetChoice])
 * and in its info. Until sync brings the rules none is marked.
 */
@Composable
internal fun RoomHearingChoices(now: RoomNotifications?, inSheet: Boolean = false, choose: (Notifying?) -> Unit) {
    val standard = now?.inherited?.let { t("Default ({mode})", "mode" to it.label()) } ?: t("Default")
    val choices = listOf<Pair<Notifying?, String>>(null to standard) + Notifying.entries.map { it to it.label() }
    Column(Modifier.selectableGroup()) {
        for ((how, says) in choices) {
            val tag = Modifier.testTag("hear-${how?.name?.lowercase() ?: "default"}")
            val chosen = now != null && now.explicit == how
            if (inSheet) {
                SheetChoice(says, chosen, tag, wrap = how == null) { choose(how) }
            } else {
                ListRow(says, tag, leading = Leading.Radio(chosen) { choose(how) }, wrap = how == null)
            }
        }
    }
}

/**
 * What the user can do about a room from the list, after a long press on its row: keep it
 * among the favourites, put it in lists of the user's own, mark it as unread or read, choose how much to hear of it, and report
 * or leave it after confirming. How the room is kept now is asked
 * when this opens, and followed while it is open.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RoomMenu(client: Client, room: RoomSummary, own: OwnLists, joined: Boolean?, onDismiss: () -> Unit, onReported: () -> Unit) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var problem by remember { mutableStateOf<String?>(null) }
    // What can be done is offered at once, from what the list knows of the room; how much
    // is heard of it is asked, and marked when the answer is there. Asked again while no
    // answer has come, and while the core does not know how much is heard of the room (before
    // sync has brought the account's rules): nothing is marked meanwhile. Each answer is put
    // on the screen from the main thread (backOnMain): in the tests one was now and then lost
    // on its way to this screen, though the core had given it within milliseconds, when it
    // was written on the core's thread.
    var tending by remember { mutableStateOf<Tending?>(null) }
    LaunchedEffect(client, room.id) {
        while (tending?.notifying == null && problem == null) {
            launch {
                try {
                    val now = client.tending(room.id)
                    // (One that knows, from the rules as they came, goes before it.)
                    backOnMain { if (tending?.notifying == null) tending = now }
                } catch (e: ClientException) {
                    backOnMain { problem = e.message }
                } catch (e: InternalException) {
                    // The core gave up on the question itself: said, not waited for.
                    backOnMain { problem = t("Smaltino could not look that up: {message}", "message" to e.message) }
                }
            }
            delay(1_500)
        }
    }
    // And asked again whenever sync brings the account's rules, for as long as it is open: a
    // choice made on another device, or one made a moment ago that the core learnt of only
    // after it had answered. Only the latest question's answer is taken; the same answer as
    // before changes nothing. (As on the web, where the menu went on showing "All messages"
    // after "Mentions only" had been chosen in the room's info.)
    val asked = remember { intArrayOf(0) }
    DisposableEffect(client, room.id, room.groupNotifications, room.isEncrypted) {
        var subscription: Subscription? = null
        var gone = false
        scope.launch {
            val now = client.subscribeHearing(
                object : HearingListener {
                    override fun onUpdate(hearing: Hearing) = onMain {
                        if (gone) return@onMain
                        val question = ++asked[0]
                        scope.launch {
                            try {
                                val again = client.tending(room.id)
                                backOnMain { if (!gone && question == asked[0]) tending = again }
                            } catch (_: ClientException) {
                                // (What it was stays shown; a question that failed is said as it opens.)
                            } catch (_: InternalException) {
                            }
                        }
                    }
                },
            )
            if (gone) now.cancel() else subscription = now
        }
        onDispose {
            gone = true
            subscription?.cancel()
        }
    }
    /**
     * Does it, and closes; a refusal is said here, and this stays (such as a choice of how much
     * to hear that the server took but that has not come back to this device in time).
     */
    fun act(then: () -> Unit = {}, doing: suspend () -> Unit) {
        scope.launch {
            try {
                doing()
                backOnMain {
                    onDismiss()
                    then()
                }
            } catch (e: ClientException) {
                backOnMain { problem = e.message }
            }
        }
    }
    val name = room.name.ifEmpty { t("Unnamed room") }
    val locked = LocalParentalLock.current
    val mayReport = !locked && joined == true
    var reporting by remember(client, room.id, mayReport) { mutableStateOf(false) }
    // Whether leaving was chosen, and is now asked to be made sure of.
    var leaving by remember { mutableStateOf(false) }
    // A second window over the sheet leaves an 8 dp "Close sheet" target
    // behind the keyboard. Keep the menu's place, but show one window at a time.
    val scroll = rememberScrollState()
    // (It stays as the room is taken out of the very list that is shown: whether the user is in
    // the room is looked up then.)
    var listing by remember(client, room.id) { mutableStateOf(false) }
    if (!locked && joined != false && listing) {
        RoomLists(client, room, own, onDismiss)
        return
    }
    if (mayReport && reporting) {
        ReportRoomDialog(room, onDismiss = { reporting = false }) { reason ->
            act(then = onReported) { client.reportRoom(room.id, reason) }
        }
        return
    }
    // It comes up from below, as what can be done with a message does: a sheet, sent away
    // with a swipe down, a touch beside it or the back key.
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.semantics { paneTitle = name }.padding(bottom = Space.s).verticalScroll(scroll)) {
            // Which room it is about, as in the list: its picture and name, in a row of one
            // line, a heading (its name in weight 600, as the web's head of it has it).
            ListRow(
                name,
                Modifier.semantics { heading() }.testTag("room-menu-head"),
                leading = Leading.Picture(client, room.pictureId, room.avatarUrl, name),
                density = RowDensity.OneLine,
                emphasized = true,
            )
            problem?.let {
                ErrorText(it, Modifier.padding(horizontal = Space.l, vertical = Space.s), urgent = true)
            }
            val now = tending
            val favourite = now?.favourite ?: room.isFavourite
            val unread = (now?.markedUnread ?: room.markedUnread) || room.unreadMessages > 0u || room.unreadNotifications > 0u
            HorizontalDivider(Modifier.padding(vertical = Space.xs))
            SheetAction(Drawing.Favourite, if (favourite) t("Remove from favourites") else t("Add to favourites")) {
                act { client.setFavourite(room.id, !favourite) }
            }
            // Put aside, last in the list; a favourite no more (and the other way round).
            val low = now?.lowPriority ?: room.isLowPriority
            SheetAction(Drawing.LowPriority, if (low) t("Remove from low priority") else t("Mark as low priority")) {
                act { client.setLowPriority(room.id, !low) }
            }
            // The user's own lists it is in (OwnLists.kt). (They stay as they are while parental control holds.)
            if (mayReport) SheetAction(Drawing.Bullets, t("Lists…"), modifier = Modifier.testTag("room-lists-open")) { listing = true }
            SheetAction(if (unread) Drawing.Read else Drawing.Unread, if (unread) t("Mark as read") else t("Mark as unread")) {
                act { client.markRoomUnread(room.id, !unread) }
            }
            HorizontalDivider(Modifier.padding(top = Space.xs))
            SectionHeader(t("Notifications"))
            RoomHearingChoices(now?.roomNotifications(), inSheet = true) { how ->
                act {
                    if (how == null) client.resetNotifying(room.id) else client.setNotifying(room.id, how)
                }
            }
            // (Not while parental control holds.)
            if (!locked) {
                HorizontalDivider(Modifier.padding(vertical = Space.xs))
                if (mayReport) {
                    SheetAction(Drawing.Report, t("Report room"), danger = true, modifier = Modifier.testTag("report-room-list")) { reporting = true }
                }
                SheetAction(Drawing.Leave, t("Leave room"), danger = true) { leaving = true }
            }
        }
    }
    if (leaving) {
        AlertDialog(
            onDismissRequest = { leaving = false },
            title = { Text(t("Leave {name}?", "name" to name)) },
            // (Not "a new invitation": a public room is joined again without one.)
            text = { Text(t("You will stop receiving its messages.")) },
            confirmButton = {
                DangerTextButton(onClick = {
                    leaving = false
                    act {
                        // (To its end: the room leaves the list, and this menu with it.)
                        carriedThrough {
                            client.leaveRoom(room.id)
                            // What lay ready to be sent there is no longer kept.
                            Drafts.left(context, client.userId(), room.id)
                        }
                    }
                }) { Text(t("Leave")) }
            },
            dismissButton = { TextButton(onClick = { leaving = false }) { Text(t("Cancel")) } },
        )
    }
}

/** An invitation to the app itself. Neither the account nor the conversation enters the link. */
private fun inviteToSmaltino(context: Context, copy: Boolean): Told? {
    val link = "https://smaltino.org/"
    val failed = Told(t("That did not work."), failed = true)
    return try {
        if (copy) {
            val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return failed
            clipboard.setPrimaryClip(ClipData.newPlainText(t("Link"), link))
            Told(t("Link copied."))
        } else {
            val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link)
            context.startActivity(Intent.createChooser(send, null))
            null
        }
    } catch (_: ActivityNotFoundException) {
        failed
    } catch (_: SecurityException) {
        failed
    }
}

/** What the "+" starts, in a sheet from below: each with its drawing. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun NewSheet(onDismiss: () -> Unit, onInvite: (Boolean) -> Unit, onChoose: (Starting) -> Unit) {
    val title = t("New chat, room or space")
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.semantics { paneTitle = title }.padding(bottom = Space.s).verticalScroll(rememberScrollState())) {
            for (kind in Starting.entries) {
                SheetAction(kind.drawing, kind.title, modifier = Modifier.testTag("start-${kind.id}")) { onChoose(kind) }
            }
            // (Kept from the screen's edge as the rows above it are; with a button of its own to
            // copy the link, where nothing is to be shared with.)
            val (row, cut) = keptFromEdge(Modifier.testTag("start-invite"))
            ListRow(
                t("Invite people to Smaltino"),
                row,
                leading = Leading.Icon(Drawing.Share),
                trailing = Trailing.Control {
                    DrawnButton(Drawing.Copy, t("Copy link"), onClick = { if (!cut) onInvite(true) }, modifier = Modifier.testTag("start-invite-copy"))
                },
                wrap = true,
                onClick = if (cut) null else ({ onInvite(false) }),
            )
        }
    }
}
