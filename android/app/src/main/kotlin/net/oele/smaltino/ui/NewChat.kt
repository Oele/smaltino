package net.oele.smaltino.ui

import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.t
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.key
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.PublicRoom
import net.oele.smaltino.core.Access
import net.oele.smaltino.core.RoomPreview
import net.oele.smaltino.core.RoomSummary
import kotlinx.coroutines.delay
import androidx.compose.runtime.produceState
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.roomAddressPart
import net.oele.smaltino.roomAddressProposal

/** What the list's "+" offers to start, in the order of its sheet. */
enum class Starting(val id: String, val drawing: Drawing) {
    PERSON("person", Drawing.Account),
    ROOM("room", Drawing.Room),
    SPACE("space", Drawing.Space),
    JOIN("join", Drawing.Join),
    ;

    /** What it is called: in the sheet of the "+", and over the screen it opens. */
    val title: String
        get() = when (this) {
            PERSON -> t("Chat with someone")
            ROOM -> t("New room")
            SPACE -> t("New space")
            JOIN -> t("Join a room")
        }
}

/**
 * Starting something, as chosen from the list's "+": a conversation with one person, a new room (in a space, if one is chosen), a
 * new space, or joining a room that is there to be joined. `onOpened` is called with the
 * room to show, which the room list may not hold yet.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NewChatScreen(
    client: Client,
    kind: Starting,
    /** The spaces the user is in: those of them they may add to are offered for a new room. */
    spaces: List<RoomSummary>,
    /** The space chosen above the list, if one is: a new room goes into it unless changed. */
    inSpace: String?,
    onBack: () -> Unit,
    onOpened: (String) -> Unit,
    /** Called with a space that was made here, once the list has it. */
    onSpace: (String) -> Unit,
) {
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    // What was wrong with a new room's address, said beside it, where it is changed.
    var addressProblem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun start(make: suspend () -> String) {
        busy = true
        problem = null
        addressProblem = null
        scope.launch {
            try {
                // (To its end: a room made halfway, or joined halfway, is worse than none.)
                onOpened(carriedThrough { make() })
            } catch (_: ClientException.AddressTaken) {
                addressProblem = t("Another room has this address. Choose another.")
                busy = false
            } catch (_: ClientException.AddressInvalid) {
                addressProblem = t("This address cannot be used. Choose another.")
                busy = false
            } catch (e: ClientException) {
                problem = e.message
                busy = false
            }
        }
    }
    // A room is joined to the end also when this is closed on the way (Joins.kt).
    val join = rememberRoomJoin()
    fun joinRoom(address: String, ask: suspend () -> String) {
        problem = null
        join.join(address, ask, onFailed = { problem = it }, onJoined = onOpened)
    }
    // What was filled in for a new room is kept while it is being made, and there again
    // where the server refused it (its address, say), to be changed.
    val forms = rememberSaveableStateHolder()
    // A new space is not opened as a conversation: it is chosen above the list, once the
    // list has it, and its rooms are made from there.
    var made by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(made, spaces) {
        val space = made ?: return@LaunchedEffect
        if (spaces.any { it.id == space }) onSpace(space)
    }

    BackHandler(onBack = onBack)
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { DrawnButton(Drawing.Back, t("Back to rooms"), onClick = onBack) },
                title = { Text(kind.title) },
            )
        },
    ) { inner ->
        Column(
            Modifier.fillMaxSize().padding(inner).consumeWindowInsets(inner).imePadding()
                .verticalScroll(rememberScrollState()).padding(Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.l),
        ) {
            problem?.let { ErrorText(it, urgent = true) }
            if (busy || join.joining) {
                Text(
                    // What is being waited for, as the web says it.
                    when (kind) {
                        Starting.ROOM, Starting.SPACE -> t("Creating…")
                        Starting.JOIN -> t("Joining…")
                        Starting.PERSON -> t("Opening…")
                    },
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                JoiningLong(join)
            } else {
                when (kind) {
                    // The conversation with them, if there is one, or a new one: encrypted.
                    Starting.PERSON -> PeoplePicker(client, t("Who do you want to talk to?"), exclude = setOf(client.userId())) { person ->
                        start { client.startDirectChat(person.userId) }
                    }
                    Starting.ROOM -> forms.SaveableStateProvider(kind.id) {
                        NewRoom(client, spaces, inSpace, addressProblem, { addressProblem = null }) {
                                name, invited, encrypted, space, publicRoom, address ->
                            start { client.createRoom(name, invited, encrypted, space, publicRoom, address) }
                        }
                    }
                    Starting.SPACE -> NewSpace(client) { name, invited ->
                        busy = true
                        problem = null
                        scope.launch {
                            try {
                                made = client.createSpace(name, invited)
                            } catch (e: ClientException) {
                                problem = e.message
                                busy = false
                            }
                        }
                    }
                    Starting.JOIN -> JoinRoom(
                        client,
                        onJoin = { address -> joinRoom(address) { client.join(address) } },
                        onAsk = { address, reason -> joinRoom(address) { client.knock(address, reason) } },
                        onOpen = onOpened,
                    )
                }
            }
        }
    }
}

/** Those who are invited as a room or a space is made: each with a way out, and a field for one more. */
@Composable
private fun Inviting(client: Client, invited: List<Person>, onChange: (List<Person>) -> Unit) {
    // One list, the rows touching (the page spaces what is on it), reaching out over its padding.
    if (invited.isNotEmpty()) {
        Column {
            for (person in invited) {
                PersonRow(
                    client,
                    person,
                    modifier = Modifier.outset(),
                    trailing = Trailing.Control {
                        DrawnButton(
                            Drawing.Close,
                            t("Do not invite {name}", "name" to (person.displayName ?: person.userId)),
                            onClick = { onChange(invited.filter { it.userId != person.userId }) },
                        )
                    },
                )
            }
        }
    }
    // A fresh field after each one that was picked.
    key(invited.size) {
        PeoplePicker(
            client,
            if (invited.isEmpty()) t("Invite someone (optional)") else t("Invite someone else"),
            exclude = invited.map { it.userId }.toSet() + client.userId(),
            // The name comes first; after someone was picked, the next one is written here.
            focus = invited.isNotEmpty(),
        ) { person -> onChange(invited + person) }
    }
}

/** Those invited, kept as what a Bundle holds: each one's ID, name and picture in a row. */
private val PeopleKept = listSaver<List<Person>, String?>(
    save = { people -> people.flatMap { listOf(it.userId, it.displayName, it.avatarUrl) } },
    restore = { kept -> kept.chunked(3) { (id, name, picture) -> Person(id.orEmpty(), name, picture) } },
)

/**
 * A new room: its name, the space it goes into (if any), whether it is public, and then its
 * address, whether it is encrypted, and who is invited as it is made. A public room's address
 * is the part before the colon, made from the name until the user writes one of their own (as
 * Element X proposes one), the server's part said after it; [addressProblem] is what the
 * server said of it, until it is changed ([onAddressTyped]).
 */
@Composable
private fun NewRoom(
    client: Client,
    spaces: List<RoomSummary>,
    inSpace: String?,
    addressProblem: String?,
    onAddressTyped: () -> Unit,
    onCreate: (String?, List<String>, Boolean, String?, Boolean, String?) -> Unit,
) {
    var name by rememberSaveable { mutableStateOf("") }
    var encrypted by rememberSaveable { mutableStateOf(true) }
    var publicRoom by rememberSaveable { mutableStateOf(false) }
    var ownAddress by rememberSaveable { mutableStateOf<String?>(null) }
    val address = ownAddress ?: roomAddressProposal(name)
    val server = client.userId().substringAfter(':')
    // Those who are invited as the room is made; more can be invited later, from its details.
    var invited by rememberSaveable(stateSaver = PeopleKept) { mutableStateOf<List<Person>>(emptyList()) }
    // The spaces it can be put in, asked once; the one chosen above the list, to begin with.
    val addable by produceState(emptyList<String>(), client) { value = client.spacesToAddTo() }
    val offered = spaces.filter { it.id in addable }
    var space by rememberSaveable { mutableStateOf<String?>(null) }
    var begun by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(offered.size) {
        if (!begun && offered.isNotEmpty()) {
            begun = true
            if (offered.any { it.id == inSpace }) space = inSpace
        }
    }
    TextInput(
        name,
        { name = it },
        Modifier.fillMaxWidth().testTag("room-name").focusedAtOnce(),
        label = t("Room name"),
        placeholder = t("For example: Weekend plans"),
    )
    // A select, as on iOS and the web: the spaces one is in are a list that grows.
    if (offered.isNotEmpty()) {
        Select(
            t("In space"),
            space,
            listOf(SelectOption<String?>(null, t("None"), tag = "in-space-none")) +
                offered.map { SelectOption<String?>(it.id, it.name.ifEmpty { t("Unnamed space") }) },
            { space = it },
            Modifier.fillMaxWidth().testTag("in-space"),
            supporting = if (space != null) t("Members of the space can join it without being invited.") else null,
        )
    }
    // Boxes the whole row ticks, reaching out over the page's padding, their box in line with the field.
    ListRow(
        t("Public room"),
        Modifier.outset().testTag("public-room"),
        supporting = t("Anyone can find it in the server's room directory and join without being invited."),
        leading = Leading.Check(publicRoom) { publicRoom = it },
        wrap = true,
    )
    // Its address, under it, while it is public: the server's part said, not typed.
    Band(publicRoom) {
        TextInput(
            address,
            {
                ownAddress = roomAddressPart(it)
                onAddressTyped()
            },
            Modifier.fillMaxWidth().testTag("room-address"),
            label = t("Address"),
            supporting = t("Others can join by this address. It can be left empty."),
            error = addressProblem,
            urgent = true,
            keyboard = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Uri,
            ),
            prefix = "#",
            suffix = ":$server",
        )
    }
    ListRow(
        t("End-to-end encrypted"),
        Modifier.outset(),
        supporting = t("Cannot be turned off later. Only the people in the room can read what is said."),
        leading = Leading.Check(encrypted) { encrypted = it },
        wrap = true,
    )
    Inviting(client, invited) { invited = it }
    Button(
        onClick = {
            onCreate(
                name.trim().ifEmpty { null },
                invited.map { it.userId },
                encrypted,
                space,
                publicRoom,
                address.ifEmpty { null }.takeIf { publicRoom },
            )
        },
        modifier = Modifier.testTag("create-room"),
    ) { Text(t("Create room")) }
}

/** A space: its name, and who is invited to it. */
@Composable
private fun NewSpace(client: Client, onCreate: (String, List<String>) -> Unit) {
    var name by rememberSaveable { mutableStateOf("") }
    var invited by remember { mutableStateOf<List<Person>>(emptyList()) }
    Text(
        t("A space groups rooms. Only those you invite can join it; the rooms you make in it, its members can join."),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    TextInput(
        name,
        { name = it },
        Modifier.fillMaxWidth().testTag("space-name").focusedAtOnce(),
        label = t("Space name"),
        placeholder = t("For example: Pottery club"),
    )
    Inviting(client, invited) { invited = it }
    Button(
        enabled = name.isNotBlank(),
        onClick = { onCreate(name.trim(), invited.map { it.userId }) },
        modifier = Modifier.testTag("create-space"),
    ) { Text(t("Create space")) }
}

/** What a room that is looked at before it is joined says of who may join it. */
private fun accessOf(access: Access): String? = when (access) {
    Access.OPEN -> t("Anyone can join.")
    Access.INVITED -> t("Only those invited can join.")
    Access.ASKING -> t("Only those who ask and are let in can join.")
    Access.SPACE_MEMBERS -> t("Members of its space can join.")
    Access.UNKNOWN -> null
}

/**
 * A room looked at before it is joined, as Element shows one and as on the web: its picture,
 * name, address and topic, how many are in it, and who may join. Asked a moment after
 * `address` stops changing; where nothing can be told, or not soon enough (the core waits 20
 * seconds), that is said in its place, after `otherwise`: the room can be joined all the same.
 */
@Composable
fun RoomPreviewCard(
    client: Client,
    address: String,
    /** Told what the server said of the room (null while it is asked, or where it could not say). */
    onSeen: (RoomPreview?) -> Unit = {},
    otherwise: @Composable () -> Unit = {},
) {
    // Nothing yet while it is asked; an empty name for a room nothing could be told of.
    val seen by produceState<Result<RoomPreview>?>(null, client, address) {
        value = null
        delay(300)
        value = try {
            Result.success(client.roomPreview(address))
        } catch (e: ClientException) {
            Result.failure(e)
        }
    }
    val asked = seen
    LaunchedEffect(asked) { onSeen(asked?.getOrNull()) }
    if (asked == null) {
        Text(t("Looking the room up…"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    val room = asked.getOrNull()
    if (room == null) {
        otherwise()
        Text(
            t("Details of this room aren't available. You can still try to join it."),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.testTag("room-not-told"),
        )
        return
    }
    RoomSeen(client, room, address)
}

/** What the server told of a room that is not joined yet: its picture, name, address and topic, and who is and may be in it. */
@Composable
internal fun RoomSeen(client: Client, room: RoomPreview, address: String = room.id) {
    val name = room.name ?: room.alias ?: address
    Column(
        Modifier.fillMaxWidth().testTag("room-preview"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        Avatar(client, room.id, room.avatarUrl, name, 72.dp)
        Text(name, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        room.alias?.takeIf { it != name }?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        room.topic?.let { Text(it, textAlign = TextAlign.Center, maxLines = 4, overflow = TextOverflow.Ellipsis) }
        Text(
            listOfNotNull(
                t("A space").takeIf { room.isSpace },
                if (room.members == 1uL) t("1 person") else t("{n} people", "n" to room.members),
                accessOf(room.access),
            ).joinToString(" · "),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
    }
}

/** A room's address, such as `#pottery:example.org`, or its ID. */
// An alias has its server after a colon; a room ID may not (room version 12: `!` and a hash).
private val ROOM_ADDRESS = Regex("^(#\\S+:\\S+|![^\\s:]+:\\S+|![^\\s:]{8,})$")

/**
 * Rooms that are there to be joined: those the homeserver lists as public, narrowed down
 * by what is typed, and any room by its address.
 */
@Composable
private fun JoinRoom(
    client: Client,
    onJoin: (String) -> Unit,
    /** For a room that only lets in those who ask: asks, with why if given. */
    onAsk: (String, String?) -> Unit,
    onOpen: (String) -> Unit,
) {
    var sought by rememberSaveable { mutableStateOf("") }
    var server by rememberSaveable { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    val typed = sought.trim()
    val address = typed.takeIf { ROOM_ADDRESS.matches(it) }
    // Asked a moment after the typing stops; an older question is given up for the newer.
    val rooms by produceState<List<PublicRoom>?>(null, client, typed, server.trim()) {
        problem = null
        delay(300)
        value = try {
            client.publicRooms(typed.takeIf { it.isNotEmpty() && address == null }, server.trim().ifEmpty { null })
        } catch (e: ClientException) {
            problem = e.message
            emptyList()
        }
    }
    val plain = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false)
    TextInput(
        sought,
        { sought = it },
        Modifier.fillMaxWidth().testTag("join-sought").focusedAtOnce(),
        label = t("Room name or address"),
        placeholder = t("pottery, or #pottery:example.org"),
        keyboard = plain,
    )
    TextInput(
        server,
        { server = it },
        Modifier.fillMaxWidth(),
        label = t("On another server (optional)"),
        placeholder = "example.org",
        keyboard = plain.copy(keyboardType = KeyboardType.Uri),
    )
    if (address != null) {
        // Whether the room lets in only those who ask; and why the user asks.
        var asking by remember(address) { mutableStateOf(false) }
        var reason by rememberSaveable(address) { mutableStateOf("") }
        RoomPreviewCard(client, address, onSeen = { asking = it?.access == Access.ASKING })
        if (asking) {
            TextInput(reason, { reason = it }, Modifier.fillMaxWidth().testTag("knock-reason"), label = t("Why you ask (optional)"))
            Button(onClick = { onAsk(address, reason.trim().ifEmpty { null }) }, modifier = Modifier.testTag("ask-to-join")) { Text(t("Ask to join")) }
        } else {
            Button(onClick = { onJoin(address) }, modifier = Modifier.testTag("join-address")) { Text(t("Join {address}", "address" to address)) }
        }
        return
    }
    problem?.let { ErrorText(it) }
    val listed = rooms
    when {
        // (Rows reaching out over the page's padding, as the public rooms' own do.)
        listed == null -> LoadingRows(RowShape.ThreeLine, 3, t("Looking for public rooms…"), Modifier.outset())
        listed.isEmpty() && problem == null -> EmptyState(
            if (typed.isEmpty()) t("This server lists no public rooms.") else t("No public room by that name."),
            Modifier.outset(),
        )
        // One list, the rows touching (the page spaces what is on it), reaching out over its
        // padding: their pictures in line with the fields.
        else -> Column {
            for (room in listed) {
                val name = room.name ?: room.alias ?: room.id
                ListRow(
                    name,
                    Modifier.outset(),
                    supporting = (if (room.members == 1uL) t("1 person") else t("{n} people", "n" to room.members)) + (room.alias?.let { " · $it" } ?: ""),
                    // What it is about, under who and where, each line cut short on its own.
                    thirdLine = room.topic?.lineSequence()?.map(String::trim)?.firstOrNull(String::isNotEmpty),
                    leading = Leading.Picture(client, room.id, room.avatarUrl, name),
                    trailing = Trailing.Control {
                        if (room.joined) {
                            TextButton(
                                onClick = { onOpen(room.id) },
                                modifier = Modifier.semantics { contentDescription = t("Open: {name}", "name" to name) },
                            ) { Text(t("Open")) }
                        } else {
                            // Joining: filled, wherever a room is offered to join.
                            Button(
                                onClick = { onJoin(room.alias ?: room.id) },
                                modifier = Modifier.semantics { contentDescription = t("Join: {name}", "name" to name) },
                            ) { Text(t("Join")) }
                        }
                    },
                )
            }
        }
    }
}
