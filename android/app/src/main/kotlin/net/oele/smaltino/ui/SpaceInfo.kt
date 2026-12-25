package net.oele.smaltino.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.JoinRequestsListener
import net.oele.smaltino.RoomDetailsListener
import net.oele.smaltino.backOnMain
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.core.JoinRequest
import net.oele.smaltino.core.Joining
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.PublicRoom
import net.oele.smaltino.core.RoomDetails
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.SpaceDeparture
import net.oele.smaltino.core.SpaceHome
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// A space looked at closely, a screen over the list: what it is, its rooms and the spaces
// inside it, to open, join or go into; and behind that, for a space the user is in, its people,
// and how it is run. As the web's SpaceInfo.tsx and iOS's SpaceInfo.swift. Going into a space
// inside it leaves the space chosen above the list as it is.
//
// The names and topics of rooms on other servers are those servers' choice: the core has cut
// them to a length and taken out what would turn the words around them (spaces.rs), and they
// are shown as text.

/** How many placeholder rows stand for a space's rooms while they come. */
private const val ROOMS_WAITING = 3

/** The pages of a space, each by the name it is kept by. */
private enum class SpacePage(val title: String) {
    HOME(t("Space info")),
    PEOPLE(t("People")),
    SETTINGS(t("Space settings")),
    SECURITY(t("Security & privacy")),
    ROLES(t("Roles & permissions")),
    ROOMS(t("Rooms in this space")),
    PACKS(t("Emoji and stickers")),
    ADD(t("Add a room")),
}

/** One page of the way walked: which space, and what of it. Kept as words ([kept]), over the app's end as well. */
private data class Place(val page: SpacePage, val space: String) {
    val kept get() = "$page $space"
}

private fun placeOf(kept: String) = Place(SpacePage.valueOf(kept.substringBefore(' ')), kept.substringAfter(' '))

/**
 * What a space holds, a part at a time, as its server says it. [next] asks for the first part,
 * the one after what is there, or the one that failed once more; [anew] for all of it again,
 * what is there staying until it comes. Kept while the screen is open: going back to a space
 * shows it at once.
 */
@Stable
private class SpaceReading(private val client: Client, private val id: String, private val scope: CoroutineScope) {
    var home by mutableStateOf<SpaceHome?>(null)
        private set
    var loading by mutableStateOf(false)
        private set
    var problem by mutableStateOf<String?>(null)
        private set

    /** Which asking is the last one: the answers to those before it are dropped. */
    private var asked = 0

    /**
     * Whether the next part failed: failing again, the space is read anew, as what was read of
     * it is not kept for ever (`space_home` in spaces.rs).
     */
    private var failing = false

    fun start() {
        if (home == null && !loading && problem == null) ask(null)
    }

    fun anew() = ask(null)

    fun next() {
        if (loading) return
        if (problem != null && failing) return ask(null)
        failing = problem != null
        ask(home)
    }

    private fun ask(sofar: SpaceHome?) {
        val mine = ++asked
        loading = true
        problem = null
        scope.launch {
            try {
                val part = client.spaceHome(id, sofar?.more)
                backOnMain {
                    if (mine != asked) return@backOnMain
                    failing = false
                    home = sofar?.let { part.copy(space = it.space, rooms = it.rooms + part.rooms, subspaces = it.subspaces + part.subspaces) } ?: part
                    loading = false
                }
            } catch (e: ClientException) {
                backOnMain {
                    if (mine != asked) return@backOnMain
                    problem = errorWords(e)
                    loading = false
                }
            }
        }
    }
}

/** What a room or a space that the server told of is called. */
private fun PublicRoom.called() = name ?: alias ?: id

private fun PublicRoom.peopleCount() = if (members == 1uL) t("1 person") else t("{n} people", "n" to members)

/** Who may join a space, in a few words after how many are in it. */
private fun access(joining: Joining): String? = when (joining) {
    Joining.INVITED -> t("Invite only")
    Joining.ANYONE -> t("Open to anyone")
    Joining.ASKING -> t("Anyone may ask to join")
    else -> null
}

/**
 * A space's info, as the space chosen above the list opens it: [root], and from there the
 * spaces inside it. Not while parental control holds.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SpaceInfoScreen(
    client: Client,
    /** The space it opens on. */
    root: RoomSummary,
    /** The spaces the user is in, as far as the list has them. */
    spaces: List<RoomSummary>,
    onBack: () -> Unit,
    onOpenRoom: (String) -> Unit,
    onVerifying: () -> Unit,
    /** Called when what a space holds was changed here. */
    onChanged: () -> Unit,
    /** Called with what was left, also where that was not all of it. */
    onLeft: (RoomSummary, SpaceDeparture) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var way by rememberSaveable(root.id) { mutableStateOf(arrayListOf(Place(SpacePage.HOME, root.id).kept)) }
    val walked = way.map(::placeOf)
    // Those of the spaces on the way here that the user is in, as they are now. (Not from the
    // list under this screen, which may not have come to all of them.)
    val ids = remember(way) { walked.map { it.space }.distinct() }
    val watched = rememberRooms(client, RoomListFilter.ALL, ids)
    val now by watched.list.collectAsStateWithLifecycle()
    var mine by remember { mutableStateOf(spaces) }
    LaunchedEffect(now) { now?.let { list -> mine = list.rooms.filter { it.isSpace && it.membership == Membership.JOINED } } }
    // The pages behind a space's own are for those in it: left elsewhere meanwhile, its own page stays.
    val path = walked.filter { place -> place.page == SpacePage.HOME || mine.any { it.id == place.space } }
    val here = path.last()
    fun go(page: SpacePage, space: String = here.space) {
        way = ArrayList((path + Place(page, space)).map { it.kept })
    }
    val back = {
        if (path.size > 1) way = ArrayList(path.dropLast(1).map { it.kept }) else onBack()
    }
    BackHandler(onBack = back)
    // What was read of each space, and what the space it is in said of it.
    val readings = remember(client) { mutableMapOf<String, SpaceReading>() }
    fun reading(id: String) = readings.getOrPut(id) { SpaceReading(client, id, scope) }
    val known = remember(client) { mutableMapOf<String, PublicRoom>() }
    // What was done here ("Link copied."), said for a moment at the foot of the screen.
    val told = remember { mutableStateOf<Told?>(null) }
    val holder = rememberSaveableStateHolder()
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { DrawnButton(Drawing.Back, t("Back"), onClick = back) },
                title = { Text(here.page.title) },
            )
        },
    ) { inner ->
        Box(Modifier.fillMaxSize()) {
            AnimatedContent(
                targetState = path.size to here,
                transitionSpec = { screenChange(inward = targetState.first > initialState.first) },
                label = "space page",
            ) { (depth, place) ->
                val joined = mine.find { it.id == place.space } ?: root.takeIf { it.id == place.space && now == null }
                // (Where the list stood on a page is kept while a page behind it is open.)
                holder.SaveableStateProvider("$depth ${place.kept}") {
                    SpacePages(
                        client,
                        place,
                        joined,
                        known[place.space],
                        reading(place.space),
                        // A space can hold one it is in itself: not offered again on the way down.
                        above = path.filter { it.page == SpacePage.HOME }.map { it.space }.toSet(),
                        onGo = ::go,
                        onInto = { child ->
                            known[child.id] = child
                            go(SpacePage.HOME, child.id)
                        },
                        onOpenRoom = onOpenRoom,
                        onVerifying = onVerifying,
                        onChanged = onChanged,
                        onAdded = {
                            back()
                            told.value = Told(t("Room added."))
                        },
                        onLeft = onLeft,
                        onSaid = { told.value = Told(it) },
                        modifier = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(inner).consumeWindowInsets(inner),
                    )
                }
            }
            val bottom = PaddingValues(bottom = inner.calculateBottomPadding())
            Toast(told, Modifier.align(Alignment.BottomCenter).padding(bottom).consumeWindowInsets(bottom).imePadding())
        }
    }
}

/** The page at [place], with what the core tells of its space as long as it shows. */
@Composable
private fun SpacePages(
    client: Client,
    place: Place,
    /** The space among those the user is in. */
    joined: RoomSummary?,
    /** What the space it is in says of it. */
    known: PublicRoom?,
    reading: SpaceReading,
    above: Set<String>,
    onGo: (SpacePage) -> Unit,
    onInto: (PublicRoom) -> Unit,
    onOpenRoom: (String) -> Unit,
    onVerifying: () -> Unit,
    onChanged: () -> Unit,
    onAdded: () -> Unit,
    onLeft: (RoomSummary, SpaceDeparture) -> Unit,
    onSaid: (String) -> Unit,
    modifier: Modifier,
) {
    val id = place.space
    val isIn = joined != null
    val arriving = remember(client, id, isIn) { MutableStateFlow<RoomDetails?>(null) }
    val details by arriving.collectAsStateWithLifecycle()
    var problem by remember { mutableStateOf<String?>(null) }
    DisposableEffect(client, id, isIn) {
        val subscription = try {
            if (isIn) {
                client.subscribeRoomDetails(
                    id,
                    object : RoomDetailsListener {
                        override fun onUpdate(details: RoomDetails) = onMain { arriving.value = details }
                    },
                )
            } else {
                null
            }
        } catch (e: ClientException) {
            problem = errorWords(e)
            null
        }
        onDispose { subscription?.cancel() }
    }
    // Whether the user may list rooms in the space and take them out: asked again as it changes.
    val suspended = LocalSuspended.current
    val mayList by produceState(false, client, id, details) {
        val may = details != null && client.spacesToAddTo().contains(id)
        backOnMain { value = may }
    }
    val mayAdd = isIn && mayList && !suspended
    when (place.page) {
        SpacePage.HOME -> HomePage(
            client, id, joined, known, details, reading, above, mayAdd, problem, onGo, onInto, onOpenRoom, onLeft, onSaid, modifier,
        )
        SpacePage.SECURITY, SpacePage.ROLES -> RoomSettingsPage(
            client, id, modifier, part = if (place.page == SpacePage.ROLES) SettingsPart.ROLES else SettingsPart.SECURITY, isSpace = true,
        )
        // (The rest is for those in it; the way back is taken as they are no longer.)
        else -> if (joined != null) when (place.page) {
            SpacePage.PEOPLE -> PeoplePage(client, joined, details, problem, onOpenRoom, onVerifying, onSaid, modifier)
            SpacePage.SETTINGS -> SettingsPage(client, joined, details, mayAdd, onGo, modifier)
            SpacePage.ROOMS -> RoomsPage(client, joined, reading, mayAdd, onGo, onChanged, onSaid, modifier)
            SpacePage.PACKS -> RoomPacks(client, id, joined = true, onShare = {}, modifier, isSpace = true)
            else -> AddRoomPage(
                client,
                joined,
                onAdded = {
                    reading.anew()
                    onChanged()
                    onAdded()
                },
                modifier,
            )
        } else Box(modifier)
    }
}

/** The page of a space: what it is, the ways to its other pages, and what it holds. */
@Composable
private fun HomePage(
    client: Client,
    id: String,
    joined: RoomSummary?,
    known: PublicRoom?,
    details: RoomDetails?,
    reading: SpaceReading,
    above: Set<String>,
    mayAdd: Boolean,
    problem: String?,
    onGo: (SpacePage) -> Unit,
    onInto: (PublicRoom) -> Unit,
    onOpenRoom: (String) -> Unit,
    onLeft: (RoomSummary, SpaceDeparture) -> Unit,
    onSaid: (String) -> Unit,
    modifier: Modifier,
) {
    LaunchedEffect(reading) { reading.start() }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val suspended = LocalSuspended.current
    val isIn = joined != null
    var failed by remember { mutableStateOf<String?>(null) }
    var inviting by rememberSaveable { mutableStateOf(false) }
    var leaving by rememberSaveable { mutableStateOf(false) }
    // Who asks to join, where anyone may ask, for those who may let them in.
    var requests by remember { mutableStateOf<List<JoinRequest>>(emptyList()) }
    var requestsOpen by rememberSaveable { mutableStateOf(false) }
    DisposableEffect(client, id, isIn) {
        val listening = try {
            if (isIn) {
                client.subscribeJoinRequests(
                    id,
                    object : JoinRequestsListener {
                        override fun onUpdate(asked: List<JoinRequest>) = onMain { requests = asked }
                    },
                )
            } else {
                null
            }
        } catch (_: ClientException) {
            null
        }
        onDispose { listening?.cancel() }
    }
    // Its emoji and stickers, for the row that leads to them: asked again each time this page shows.
    val packs = if (isIn) rememberRoomPacks(client, id) else null
    val home = reading.home
    val seen = home?.space ?: known
    val name = joined?.name?.ifEmpty { null } ?: seen?.name ?: seen?.alias ?: t("Unnamed space")
    val topic = if (details != null) details.topic else joined?.topic ?: seen?.topic
    val address = if (details != null) details.address else seen?.alias
    val picture = if (details != null) details.avatarUrl else joined?.avatarUrl ?: seen?.avatarUrl
    val members = joined?.memberCount ?: seen?.members
    val mayLetIn = (details?.joining == Joining.ASKING || details?.joining == Joining.ASKING_OR_SPACE_MEMBERS) && details.canInvite && !suspended
    // The joins of its rooms from this list, by room, and of the space itself.
    val joins = remember(client) { mutableMapOf<String, RoomJoin>() }
    fun joinOf(room: String) = joins.getOrPut(room) { RoomJoin(scope, inList = true) }

    // A link to the space, handed to whatever the device offers for it, as a room's.
    fun share() {
        failed = null
        scope.launch {
            try {
                val link = client.roomLink(id)
                backOnMain {
                    val send = Intent(Intent.ACTION_SEND)
                        .setType("text/plain")
                        .putExtra(Intent.EXTRA_TEXT, link)
                        .putExtra(Intent.EXTRA_TITLE, name)
                    context.startActivity(Intent.createChooser(send, null))
                }
            } catch (e: ClientException) {
                backOnMain { failed = errorWords(e) }
            }
        }
    }

    // Joined or left meanwhile, here or on another device: a room's row follows.
    val ids = remember(home) { home?.rooms.orEmpty().map { it.id } }
    val standing = if (ids.isEmpty()) null else key(ids) { rememberStanding(client, ids) }

    LazyColumn(modifier.testTag("space-home"), contentPadding = PaddingValues(bottom = Space.xl)) {
        item(key = "head") {
            SpaceHead(client, id, picture, name, topic) {
                address?.let { words ->
                    Text(
                        words,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .clip(RoundedCornerShape(Radius.s))
                            .clickable(onClickLabel = t("Copy")) {
                                val said = t("Address copied.")
                                context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(said, words))
                                onSaid(said)
                            }
                            .padding(horizontal = Space.xs, vertical = Space.xxs)
                            .testTag("info-address"),
                    )
                }
            }
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                if (members != null) {
                    val count = if (members == 1uL) t("1 person") else t("{n} people", "n" to members)
                    Text(
                        listOfNotNull(count, details?.let { access(it.joining) }).joinToString(" · "),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.padding(horizontal = Space.l).testTag("space-members"),
                    )
                }
                if (isIn) {
                    HeadActions(
                        buildList {
                            add(HeadAction(Drawing.Share, t("Share"), "head-share") { share() })
                            if (details?.canInvite == true && !suspended) add(HeadAction(Drawing.Invite, t("Invite"), "head-invite") { inviting = true })
                            if (mayAdd) add(HeadAction(Drawing.Plus, t("Add a room"), "head-add") { onGo(SpacePage.ADD) })
                        },
                    )
                } else {
                    val join = joinOf(id)
                    Button(
                        enabled = !join.joining && !suspended,
                        onClick = {
                            failed = null
                            // (The rooms in it that only its members see come with it.)
                            join.join(name, ask = { client.join(id) }, onFailed = { failed = it }, onJoined = { reading.anew() })
                        },
                        modifier = Modifier.padding(Space.m).testTag("join-space"),
                    ) { Text(if (join.joining) t("Joining…") else t("Join space")) }
                    JoiningLong(join, Modifier.padding(horizontal = Space.l))
                }
                (failed ?: problem)?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true, textAlign = TextAlign.Center) }
            }
        }
        if (isIn) item(key = "ways") {
            HorizontalDivider()
            PageRow(
                Drawing.People,
                if (details?.membersComplete == true) t("People ({size})", "size" to details.members.size) else t("People"),
                t("Show the people"),
                "people-row",
            ) { onGo(SpacePage.PEOPLE) }
            if (mayLetIn) {
                PageRow(Drawing.Invite, t("Requests to join"), t("Show who asks to join"), "join-requests-row", aside = requests.size.takeIf { it > 0 }?.toString()) {
                    requestsOpen = true
                }
            }
            if (packs != null && (packs.packs.isNotEmpty() || packs.mayChange)) {
                PageRow(Drawing.Sticker, t("Emoji and stickers"), t("Show the emoji and stickers"), "space-packs", aside = packs.packs.size.toString()) {
                    onGo(SpacePage.PACKS)
                }
            }
            PageRow(Drawing.Settings, t("Space settings"), null, "space-settings") { onGo(SpacePage.SETTINGS) }
            Action(Drawing.Leave, t("Leave space"), danger = true, modifier = Modifier.testTag("leave-space")) { leaving = true }
            HorizontalDivider()
        }
        if (home != null) {
            val inside = home.subspaces.filter { it.id !in above }
            if (inside.isNotEmpty()) {
                item(key = "section spaces") { SectionHeader(t("Spaces"), count = inside.size.takeIf { home.more == null }) }
                items(inside, key = { "space ${it.id}" }) { child ->
                    ListRow(
                        child.called(),
                        Modifier.testTag("space-inside"),
                        supporting = child.peopleCount(),
                        leading = Leading.Picture(client, child.id, child.avatarUrl, child.called()),
                        trailing = Trailing.Chevron(),
                        onClick = { onInto(child) },
                    )
                }
            }
            if (home.rooms.isNotEmpty()) {
                item(key = "section rooms") { SectionHeader(t("Rooms"), count = home.rooms.size.takeIf { home.more == null }) }
                items(home.rooms, key = { it.id }) { room ->
                    // (Until all of the user's own have come, a room that is not among them may still be.)
                    val inIt = standing?.joined?.contains(room.id) == true || (standing?.complete != true && room.joined)
                    SpaceRoomRow(client, room, inIt, joinOf(room.id), onOpen = { onOpenRoom(room.id) }, onFailed = { failed = it }, onJoined = onOpenRoom)
                }
            } else if (inside.isEmpty() && home.more == null) {
                item(key = "nothing") { EmptyState(t("No rooms in this space.")) }
            }
        }
        spaceEnd(reading)
    }

    if (inviting && details?.canInvite == true) {
        InviteDialog(client, name, details.members.map { it.userId }.toSet(), onDismiss = { inviting = false }) { person ->
            inviting = false
            failed = null
            scope.launch {
                try {
                    carriedThrough { client.invite(id, person.userId) }
                    backOnMain { onSaid(t("Invited {who}.", "who" to (person.displayName ?: localpart(person.userId)))) }
                } catch (e: ClientException) {
                    backOnMain { failed = errorWords(e) }
                }
            }
        }
    }
    if (requestsOpen && mayLetIn) JoinRequestsDialog(client, id, requests, keptWhenEmpty = true) { requestsOpen = false }
    if (leaving && joined != null) {
        LeaveSpaceDialog(client, joined, onLeft = { onLeft(joined, it) }, onDismiss = { leaving = false })
    }
}

/** What a space is, at the head of its pages: its picture, its name and what it is about, with what [between] adds under the name. */
@Composable
private fun SpaceHead(client: Client, id: String, picture: String?, name: String, topic: String?, between: @Composable () -> Unit = {}) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.m),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        OwnPicture(client, id, picture, name)
        Text(name, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() }.testTag("space-title"))
        between()
        topic?.takeIf(String::isNotBlank)?.let { FoldedTopic(it) }
    }
}

/** Which of a space's rooms the user is in, as it is now; [complete] once all of them have come. */
private class Standing(val joined: Set<String>, val complete: Boolean)

@Composable
private fun rememberStanding(client: Client, ids: List<String>): Standing? {
    val rooms = rememberRooms(client, RoomListFilter.ALL, ids)
    val list by rooms.list.collectAsStateWithLifecycle()
    LaunchedEffect(list) { if (list?.hasMore == true) rooms.showMore() }
    return list?.let { now -> Standing(now.rooms.filter { it.membership == Membership.JOINED }.map { it.id }.toSet(), !now.hasMore) }
}

/** One of a space's rooms: what it is, and at its end the way in, or the way to it where the user is in it. */
@Composable
private fun SpaceRoomRow(
    client: Client,
    room: PublicRoom,
    joined: Boolean,
    join: RoomJoin,
    onOpen: () -> Unit,
    onFailed: (String) -> Unit,
    onJoined: (String) -> Unit,
) {
    val name = room.called()
    ListRow(
        name,
        Modifier.testTag("space-room"),
        supporting = if (join.long) {
            t("Joining a large room can take minutes. You don't have to wait: the room comes into your list by itself.")
        } else {
            listOfNotNull(room.peopleCount(), room.alias).joinToString(" · ")
        },
        wrap = join.long,
        thirdLine = room.topic?.lineSequence()?.map(String::trim)?.firstOrNull(String::isNotEmpty)?.takeIf { !join.long },
        leading = Leading.Picture(client, room.id, room.avatarUrl, name),
        trailing = Trailing.Control {
            if (joined && !join.joining) {
                TextButton(onClick = onOpen, modifier = Modifier.semantics { contentDescription = t("Open: {name}", "name" to name) }.testTag("space-open")) {
                    Text(t("Open"))
                }
            } else {
                Button(
                    enabled = !join.joining && !LocalSuspended.current,
                    // (By its ID, for which the core has the ways in: its address is what the room
                    // says of itself, and may lead elsewhere.)
                    onClick = { join.join(name, ask = { client.join(room.id) }, onFailed = onFailed, onJoined = onJoined) },
                    modifier = Modifier.semantics {
                        contentDescription = if (join.joining) t("Joining…") else t("Join: {name}", "name" to name)
                    }.testTag("space-join"),
                ) { Text(if (join.joining) t("Joining…") else t("Join")) }
            }
        },
    )
}

/**
 * The end of what a space holds: that it is being asked for, or that it failed. The part after
 * what is there is asked for as the list comes to its end.
 */
private fun LazyListScope.spaceEnd(reading: SpaceReading) {
    val home = reading.home
    val problem = reading.problem
    when {
        problem != null -> item(key = "problem") { ErrorText(problem, Modifier.padding(horizontal = Space.l), onRetry = reading::next) }
        home == null -> item(key = "waiting") { LoadingRows(RowShape.TwoLine, ROOMS_WAITING, t("Loading rooms…")) }
        home.more != null -> item(key = "more") {
            LaunchedEffect(home.more) { reading.next() }
            LoadingInline(words = t("Loading rooms…"))
        }
    }
}

/** The people of a space, as those of a room. */
@Composable
private fun PeoplePage(
    client: Client,
    space: RoomSummary,
    details: RoomDetails?,
    problem: String?,
    onOpenRoom: (String) -> Unit,
    onVerifying: () -> Unit,
    onSaid: (String) -> Unit,
    modifier: Modifier,
) {
    var sought by rememberSaveable { mutableStateOf("") }
    var looking by rememberSaveable { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    val settled = filled(details != null)
    LazyColumn(modifier.testTag("space-people"), contentPadding = PaddingValues(bottom = Space.xl)) {
        people(client, details, space.memberCount, sought, { sought = it }, t("Find someone"), failed ?: problem, settled) { looking = it }
    }
    looking?.let { userId ->
        PersonOverlay(
            client,
            space,
            userId,
            onDismiss = {
                looking = null
                failed = null
            },
            onOpenRoom = onOpenRoom,
            onVerifying = onVerifying,
            onProblem = { failed = it },
            onReported = { onSaid(reportedWords(it)) },
        )
    }
}

/** How a space is run: its picture, name and topic, and the ways to who may join, who may do what, and its rooms. */
@Composable
private fun SettingsPage(client: Client, space: RoomSummary, details: RoomDetails?, mayAdd: Boolean, onGo: (SpacePage) -> Unit, modifier: Modifier) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val suspended = LocalSuspended.current
    var editing by rememberSaveable { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun attempt(call: suspend () -> Unit) {
        problem = null
        scope.launch {
            try {
                carriedThrough(call)
            } catch (_: IOException) {
                backOnMain { problem = t("That picture could not be read.") }
            } catch (e: ClientException) {
                backOnMain { problem = errorWords(e) }
            }
        }
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) {
            attempt {
                val (mime, bytes) = readOwnPicture(context, uri)
                client.setRoomPicture(space.id, mime, bytes)
            }
        }
    }
    LazyColumn(modifier.testTag("space-settings-page"), contentPadding = PaddingValues(bottom = Space.xl)) {
        item {
            SpaceHead(
                client,
                space.id,
                if (details != null) details.avatarUrl else space.avatarUrl,
                space.name.ifEmpty { t("Unnamed space") },
                if (details != null) details.topic else space.topic,
            ) {
                if (details?.canSetPicture == true && !suspended) {
                    TextButton(onClick = { picker.launch("image/*") }, modifier = Modifier.testTag("space-picture")) { Text(t("Change picture")) }
                }
            }
            problem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true, textAlign = TextAlign.Center) }
            HorizontalDivider()
            if ((details?.canRename == true || details?.canChangeTopic == true) && !suspended) {
                PageRow(Drawing.Edit, t("Name and topic"), null, "space-edit") { editing = true }
            }
            PageRow(Drawing.Lock, t("Security & privacy"), t("Show who may join"), "space-security") { onGo(SpacePage.SECURITY) }
            PageRow(Drawing.Shield, t("Roles & permissions"), t("Show who may do what"), "space-roles") { onGo(SpacePage.ROLES) }
            if (mayAdd) PageRow(Drawing.Room, t("Rooms in this space"), null, "space-rooms-row") { onGo(SpacePage.ROOMS) }
        }
    }
    if (editing && details != null) {
        EditRoom(details, space = true, onDismiss = { editing = false }) { name, topic ->
            editing = false
            attempt {
                if (name != null) client.setRoomName(space.id, name)
                if (topic != null) client.setRoomTopic(space.id, topic)
            }
        }
    }
}

/** What a space holds, to take out of it; and the way to put a room in it. */
@Composable
private fun RoomsPage(
    client: Client,
    space: RoomSummary,
    reading: SpaceReading,
    mayAdd: Boolean,
    onGo: (SpacePage) -> Unit,
    onChanged: () -> Unit,
    onSaid: (String) -> Unit,
    modifier: Modifier,
) {
    LaunchedEffect(reading) { reading.start() }
    val scope = rememberCoroutineScope()
    var taking by remember { mutableStateOf<PublicRoom?>(null) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val home = reading.home
    LazyColumn(modifier.testTag("space-rooms"), contentPadding = PaddingValues(bottom = Space.xl)) {
        if (mayAdd) item(key = "add") { PageRow(Drawing.Plus, t("Add a room"), null, "space-add") { onGo(SpacePage.ADD) } }
        for ((title, held) in listOf(t("Spaces") to home?.subspaces.orEmpty(), t("Rooms") to home?.rooms.orEmpty())) {
            if (held.isEmpty()) continue
            item(key = "section $title") { SectionHeader(title, count = held.size.takeIf { home?.more == null }) }
            items(held, key = { it.id }) { room ->
                val name = room.called()
                ListRow(
                    name,
                    Modifier.testTag("space-held"),
                    supporting = room.alias ?: room.peopleCount(),
                    leading = Leading.Picture(client, room.id, room.avatarUrl, name),
                    trailing = if (!mayAdd) Trailing.None else Trailing.Control {
                        DangerTextButton(
                            onClick = {
                                problem = null
                                taking = room
                            },
                            modifier = Modifier.semantics { contentDescription = t("Take out: {name}", "name" to name) }.testTag("space-take-out"),
                        ) { Text(t("Take out")) }
                    },
                )
            }
        }
        if (home != null && home.more == null && home.rooms.isEmpty() && home.subspaces.isEmpty()) {
            item(key = "nothing") { EmptyState(t("No rooms in this space.")) }
        }
        spaceEnd(reading)
    }
    taking?.takeIf { mayAdd || busy }?.let { room ->
        AlertDialog(
            onDismissRequest = { if (!busy) taking = null },
            title = { Text(t("Take {room} out of {space}?", "room" to room.called(), "space" to space.name.ifEmpty { t("Unnamed space") })) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    Text(t("It stays as it is, and everyone in it stays in it. It is no longer found through this space."))
                    problem?.let { ErrorText(it, urgent = true) }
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
                                carriedThrough { client.removeRoomFromSpace(space.id, room.id) }
                                null
                            } catch (e: ClientException) {
                                errorWords(e)
                            }
                            backOnMain {
                                busy = false
                                problem = refused
                                if (refused == null) {
                                    taking = null
                                    onSaid(t("Taken out of the space."))
                                    reading.anew()
                                    onChanged()
                                }
                            }
                        }
                    },
                    modifier = Modifier.testTag("space-take-out-confirm"),
                ) { Text(if (busy) t("Taking out…") else t("Take out")) }
            },
            dismissButton = { TextButton(enabled = !busy, onClick = { taking = null }) { Text(t("Cancel")) } },
        )
    }
}

/**
 * A room the user is in, chosen by name from all of them, to list in a space. Not those the
 * space holds already, also deeper down.
 */
@Composable
private fun AddRoomPage(client: Client, space: RoomSummary, onAdded: () -> Unit, modifier: Modifier) {
    val scope = rememberCoroutineScope()
    val rooms = rememberRooms(client, RoomListFilter.ROOMS)
    val list by rooms.list.collectAsStateWithLifecycle()
    var held by remember { mutableStateOf<Set<String>?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableStateOf(0) }
    LaunchedEffect(client, space.id, attempt) {
        try {
            val ids = client.spaceRooms(space.id).map { it.id }.toSet()
            backOnMain { held = ids }
        } catch (e: ClientException) {
            backOnMain { failed = errorWords(e) }
        }
    }
    var chosen by remember { mutableStateOf<RoomSummary?>(null) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val there = held
    val now = list
    val choices = if (there == null || now == null) null else now.rooms.filter {
        it.membership == Membership.JOINED && !it.isDirect && !it.isSpace && it.replacedBy == null && it.id !in there
    }
    LazyColumn(modifier.imePadding().testTag("space-add-rooms"), contentPadding = PaddingValues(bottom = Space.xl)) {
        item(key = "search") {
            SearchField(rooms.sought, rooms::find, t("Search rooms"), "space-add-search", Modifier.padding(horizontal = Space.l, vertical = Space.xs))
        }
        val said = failed
        when {
            said != null -> item(key = "failed") {
                ErrorText(
                    said,
                    Modifier.padding(horizontal = Space.l),
                    onRetry = {
                        failed = null
                        attempt++
                    },
                )
            }
            choices == null -> item(key = "waiting") { LoadingRows(RowShape.TwoLine, ROOMS_WAITING, t("Loading rooms…")) }
            else -> {
                items(choices, key = { it.id }) { room ->
                    val name = room.name.ifEmpty { t("Unnamed room") }
                    ListRow(
                        name,
                        Modifier.testTag("space-add-choice"),
                        supporting = if (room.memberCount == 1uL) t("1 person") else t("{n} people", "n" to room.memberCount),
                        leading = Leading.Picture(client, room.id, room.avatarUrl, name),
                        onClick = {
                            problem = null
                            chosen = room
                        },
                    )
                }
                if (now?.hasMore == true) {
                    item(key = "more") {
                        TextButton(onClick = rooms::showMore, modifier = Modifier.padding(horizontal = Space.m)) { Text(t("Show more rooms")) }
                    }
                } else if (choices.isEmpty()) {
                    item(key = "nothing") { EmptyState(if (rooms.sought.isBlank()) t("No rooms to add.") else t("No room with that name.")) }
                }
            }
        }
    }
    chosen?.let { room ->
        AlertDialog(
            onDismissRequest = { if (!busy) chosen = null },
            title = {
                Text(t("Add {room} to {space}?", "room" to room.name.ifEmpty { t("Unnamed room") }, "space" to space.name.ifEmpty { t("Unnamed space") }))
            },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    Text(t("People who can see this space may discover the room. Who can join stays the same."))
                    problem?.let { ErrorText(it, urgent = true) }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        busy = true
                        problem = null
                        scope.launch {
                            val refused = try {
                                carriedThrough { client.addRoomToSpace(space.id, room.id) }
                                null
                            } catch (e: ClientException) {
                                errorWords(e)
                            }
                            backOnMain {
                                busy = false
                                problem = refused
                                if (refused == null) {
                                    chosen = null
                                    onAdded()
                                }
                            }
                        }
                    },
                    modifier = Modifier.testTag("space-add-confirm"),
                ) { Text(if (busy) t("Adding…") else t("Add")) }
            },
            dismissButton = { TextButton(enabled = !busy, onClick = { chosen = null }) { Text(t("Cancel")) } },
        )
    }
}
