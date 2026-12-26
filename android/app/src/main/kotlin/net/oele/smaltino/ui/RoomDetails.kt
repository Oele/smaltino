package net.oele.smaltino.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.combinedClickable
import androidx.compose.material3.DropdownMenuItem
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.t
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.text.format.DateFormat
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.runtime.Stable
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import net.oele.smaltino.Calls
import net.oele.smaltino.Ringing
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.layout.ContentScale
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.RoomFile
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridItemSpanScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.ui.semantics.clearAndSetSemantics
import java.io.IOException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.TimeZone
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.delay
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import net.oele.smaltino.AppLock
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.HearingListener
import net.oele.smaltino.InternalException
import net.oele.smaltino.JoinRequestsListener
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.Stage
import net.oele.smaltino.Subscription
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.Hearing
import net.oele.smaltino.core.History
import net.oele.smaltino.core.IdentityChange
import net.oele.smaltino.core.Notifying
import net.oele.smaltino.RoomDetailsListener
import net.oele.smaltino.core.Member
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.Role
import net.oele.smaltino.core.Joining
import net.oele.smaltino.core.JoinRequest
import net.oele.smaltino.core.RoomDetails
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.RoomPoll
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.Standing
import net.oele.smaltino.onMain
import net.oele.smaltino.Language

/** What someone is in a room besides a member, in a word; nothing for most. Verified left out where a mark says that ([trust]). */
private fun Member.marks(trust: Boolean = true): String? = listOfNotNull(
    t("You").takeIf { isOwn },
    when (role) {
        Role.CREATOR -> t("Creator")
        Role.ADMIN -> t("Admin")
        Role.MODERATOR -> t("Moderator")
        Role.MEMBER -> null
    },
    t("Invited").takeIf { membership == Membership.INVITED },
    t("Verified").takeIf { trust && verified == true },
).joinToString(" · ").ifEmpty { null }

private fun Member.asPerson() = Person(userId, displayName, avatarUrl)

/**
 * A room looked at closely, its info as Element calls it: its name and topic, and what can
 * be done here: change the name and topic, invite, copy a link to it, leave; and behind
 * it, its people, the files sent into it, and how it is run. Only what the core says the user may do is offered.
 *
 * `onOpenRoom` goes to another room, such as the conversation with one of the people;
 * `onVerifying` is called when someone was asked to verify, which the account's screen
 * then follows; `onJump` goes to the message a file came with, in the conversation.
 * It opens on the info, from the room's name in the conversation's bar.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun RoomDetailsScreen(
    client: Client,
    room: RoomSummary,
    onBack: () -> Unit,
    onLeft: () -> Unit,
    onOpenRoom: (String) -> Unit,
    onVerifying: () -> Unit,
    onJump: (String) -> Unit,
    /** Opens a thread of the room in the conversation, by the message it hangs under. */
    onThread: (String) -> Unit = {},
    /** The page it opens on: the info, or one behind it ("people", "settings": from the lock, RoomLock.kt). */
    startAt: String = "info",
    /** Shows what the room keeps pinned, over the conversation, as its pin does (Room.kt). */
    onPinned: (() -> Unit)? = null,
    /**
     * Called once the room was marked as unread from here: the conversation is left for the
     * list, as a mail app leaves a mail marked so, where it would be read again at once.
     */
    onMarkedUnread: () -> Unit = onBack,
) {
    val arriving = remember(client, room.id) { MutableStateFlow<RoomDetails?>(null) }
    val details by arriving.collectAsStateWithLifecycle()
    var problem by remember { mutableStateOf<String?>(null) }
    DisposableEffect(client, room.id) {
        val subscription = try {
            client.subscribeRoomDetails(
                room.id,
                object : RoomDetailsListener {
                    override fun onUpdate(details: RoomDetails) = onMain { arriving.value = details }
                },
            )
        } catch (e: ClientException) {
            problem = e.message
            null
        }
        onDispose { subscription?.cancel() }
    }

    // Who asks to join, where anyone may ask: for those who may let them in, a row with how
    // many, which opens them as the bar over the conversation does (Knocking.kt).
    val asked = remember(client, room.id) { mutableStateOf<List<JoinRequest>>(emptyList()) }
    val requests by asked
    var requestsOpen by rememberSaveable(room.id) { mutableStateOf(false) }
    DisposableEffect(client, room.id) {
        val listening = try {
            client.subscribeJoinRequests(
                room.id,
                object : JoinRequestsListener {
                    override fun onUpdate(requests: List<JoinRequest>) = onMain { asked.value = requests }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { listening?.cancel() }
    }

    // How many messages the room keeps pinned, as the conversation's pin counts them: asked
    // again when something happens in the room.
    val pinned by produceState<Int?>(null, client, room.id, room.latest?.timestamp) {
        value = try {
            client.pins(room.id).messages.size
        } catch (_: ClientException) {
            value
        }
    }

    // A conversation of two is about the other person, as Element X has it: their Matrix ID
    // under the name, where a room has its address, and a row to them.
    val other = room.directWith?.takeIf { room.isDirect }
    val lost = other?.let { lostVerification(client, room.id, it) }
    // How much is heard of it: chosen at the head of the info (Mute, Unmute) and in its rows.
    val heard = rememberHeardOfRoom(client, room)
    // The call this app is in, if any, and the way into this room's, as over the conversation.
    val anyCall by Calls.state.collectAsStateWithLifecycle()
    val call = anyCall?.takeIf { it.account == client.userId() }
    val joinCall = rememberCallJoining(client, room)
    // Whether it is among the favourites: as chosen here, until the list says the same.
    var favouriteNow by remember(room.id, room.isFavourite) { mutableStateOf<Boolean?>(null) }
    var favouriteProblem by remember(room.id) { mutableStateOf<String?>(null) }
    val favourite = favouriteNow ?: room.isFavourite

    var asking by rememberSaveable { mutableStateOf<String?>(null) }
    var looking by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    /** Does what was asked, and says so if it could not be done. */
    fun attempt(then: () -> Unit = {}, call: suspend () -> Unit) {
        problem = null
        scope.launch {
            try {
                call()
                then()
            } catch (e: ClientException) {
                problem = e.message
            }
        }
    }

    val name = room.name.ifEmpty { t("Unnamed room") }
    // A new picture for the room, brought down to a size that suits one.
    val context = LocalContext.current
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) {
            problem = null
            scope.launch {
                try {
                    val (mime, bytes) = readOwnPicture(context, uri)
                    client.setRoomPicture(room.id, mime, bytes)
                } catch (_: IOException) {
                    problem = t("That picture could not be read.")
                } catch (e: ClientException) {
                    problem = e.message
                }
            }
        }
    }
    // What was done here ("Link copied.", "Reported."), said for a moment at the foot of the
    // page, over what is there (Toast.kt).
    val told = remember { mutableStateOf<Told?>(null) }
    // A file of the room is known by its message's event ID alone. What the viewer's menu does
    // is done to the message, so the conversation is opened at it once that menu is asked for,
    // and stays open until what is forwarded from it has gone, or was given up. (Here and not
    // in the list of files: it goes on where one went back from there, and is said here.)
    val forwards = remember(client, room.id) { FileForwards() }
    val around = mutableMapOf<String, OpenTimeline>()
    for (event in (forwards.going + listOfNotNull(forwards.inspecting, forwards.sending?.first)).distinct()) {
        around[event] = key(event) { openTimeline(client, room.id, null, event) }
    }
    forwards.sending?.second?.let { run ->
        SentSummary(client, run, onOpen = { id ->
            forwards.sending = null
            onOpenRoom(id)
        }, onDismiss = { forwards.sending = null })
    }
    // Words copied as they are (the room's address, its ID), and that they were.
    fun copy(words: String, said: String) {
        context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(said, words))
        told.value = Told(said)
    }
    // A link to the room, copied; and that it was.
    fun copyLink() {
        attempt {
            val link = client.roomLink(room.id)
            context.getSystemService(ClipboardManager::class.java)
                ?.setPrimaryClip(ClipData.newPlainText(t("Link"), link))
            told.value = Told(t("Link copied."))
        }
    }
    // A link to the room, handed to whatever the device offers for it (which can copy it too),
    // as Element X's "Share" does.
    fun share() {
        attempt {
            val link = client.roomLink(room.id)
            val send = Intent(Intent.ACTION_SEND)
                .setType("text/plain")
                .putExtra(Intent.EXTRA_TEXT, link)
                .putExtra(Intent.EXTRA_TITLE, name)
            context.startActivity(Intent.createChooser(send, null))
        }
    }
    // (Not while parental control holds.)
    val locked = LocalParentalLock.current
    // The people of the room have a page of their own behind the info, as in Element X:
    // searched by name, and in groups by what each may do here. So have its files and its
    // settings ("info", "people", "files", "settings"), each sliding in from the side.
    var page by rememberSaveable { mutableStateOf(startAt) }
    var sought by rememberSaveable { mutableStateOf("") }
    // The packs of pictures the room holds, for the row that leads to them: where it holds
    // any, or the user may make one. (Asked again whenever the info is back from a page.)
    val packs = rememberRoomPacks(client, room.id, if (page == "info") 1 else 0)
    val back = when (page) {
        "info" -> onBack
        else -> ({
            page = "info"
            sought = ""
        })
    }
    BackHandler(onBack = back)
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { DrawnButton(Drawing.Back, t("Back"), onClick = back) },
                title = {
                    Text(
                        when (page) {
                            "people" -> t("People")
                            "files" -> t("Files")
                            "threads" -> t("Threads")
                            "polls" -> t("Polls")
                            "developer" -> t("Developer tools")
                            "settings" -> t("Security & privacy")
                            "roles" -> t("Roles & permissions")
                            "packs" -> t("Emoji and stickers")
                            else -> t("Room info")
                        },
                    )
                },
                // Changing its name and topic, and copying a link to it, in the bar, as Element X
                // has editing over its room details: the round buttons under the room's name are
                // for what Element X has there. (Suspended: what changes the room for others is
                // not offered.)
                actions = {
                    if (page == "info") {
                        if ((details?.canRename == true || details?.canChangeTopic == true) && !LocalSuspended.current) {
                            DrawnButton(Drawing.Edit, t("Edit"), onClick = { asking = "edit" }, modifier = Modifier.testTag("edit-room"))
                        }
                        DrawnButton(Drawing.Link, t("Copy link"), onClick = ::copyLink, modifier = Modifier.testTag("copy-link"))
                    }
                },
            )
        },
    ) { inner ->
     Box(Modifier.fillMaxSize()) {
      AnimatedContent(
        targetState = page,
        // Deeper in from the right, back out to it again; the info stays a little behind. As
        // one screen gives way to another (Moving.kt), not in Compose's own spring.
        transitionSpec = { screenChange(inward = targetState != "info") },
        label = "room info page",
      ) { shown ->
        if (shown == "files") {
            RoomFiles(client, room, Modifier.padding(inner).consumeWindowInsets(inner), onJump, told, forwards, around, scope)
            return@AnimatedContent
        }
        if (shown == "settings" || shown == "roles") {
            RoomSettingsPage(
                client,
                room.id,
                Modifier.padding(inner).consumeWindowInsets(inner),
                part = if (shown == "roles") SettingsPart.ROLES else SettingsPart.SECURITY,
                onOpenRoom = onOpenRoom,
            )
            return@AnimatedContent
        }
        if (shown == "polls") {
            RoomPolls(client, room, Modifier.padding(inner).consumeWindowInsets(inner), onJump)
            return@AnimatedContent
        }
        if (shown == "threads") {
            RoomThreads(client, room, Modifier.padding(inner).consumeWindowInsets(inner), onThread)
            return@AnimatedContent
        }
        if (shown == "developer") {
            RoomDeveloperTools(client, room.id, Modifier.padding(inner).consumeWindowInsets(inner))
            return@AnimatedContent
        }
        if (shown == "packs") {
            RoomPacks(client, room.id, room.membership == Membership.JOINED, ::share, Modifier.padding(inner).consumeWindowInsets(inner))
            return@AnimatedContent
        }
        // Once the people are there, those who come, go, or move to another group (a
        // search, a new member, a new role) do so in sight.
        val peopleSettled = filled(shown == "people" && details != null)
        PageList(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(inner).consumeWindowInsets(inner)) {
            if (shown == "people") {
                people(client, details, room.memberCount, sought, { sought = it }, t("Find someone in this room"), problem, peopleSettled) { looking = it }
                return@PageList
            }
            item {
                Column(
                    Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.m),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(Space.s),
                ) {
                    OwnPicture(client, room.pictureId, room.avatarUrl, name)
                    if (details?.canSetPicture == true) {
                        TextButton(onClick = { picker.launch("image/*") }) { Text(t("Change picture")) }
                    }
                    Text(name, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
                    // The address the room goes by, under its name, as Element X has it (in a
                    // conversation of two, the other person's Matrix ID): a touch copies it, and
                    // says so. A room without one has no line.
                    (other ?: details?.address)?.let { address ->
                        val copied = if (other != null) t("Matrix ID copied.") else t("Address copied.")
                        Text(
                            address,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                            modifier = Modifier
                                .clip(RoundedCornerShape(Radius.s))
                                .clickable(onClickLabel = t("Copy")) { copy(address, copied) }
                                .padding(horizontal = Space.xs, vertical = Space.xxs)
                                .testTag("info-address"),
                        )
                    }
                    details?.topic?.takeIf(String::isNotBlank)?.let { FoldedTopic(it) }
                    // What kind of room it is, in small marks as Element X's and the web's:
                    // whether what is said here is end-to-end encrypted, and whether anyone may join.
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(Space.xs, Alignment.CenterHorizontally),
                        verticalArrangement = Arrangement.spacedBy(Space.xs),
                    ) {
                        if (room.isEncrypted) {
                            RoomMark(Drawing.Lock, t("End-to-end encrypted"), "mark-encrypted", good = true)
                        } else {
                            RoomMark(Drawing.LockOpen, t("Not encrypted"), "mark-not-encrypted")
                        }
                        if (room.isPublic) RoomMark(Drawing.Public, t("Public room"), "mark-public")
                        // Encrypted, and its members read all that was said in it: whoever
                        // invites someone hands them the keys to it as well (MSC4268), as
                        // Element X says under the name.
                        if (room.isEncrypted && (details?.history == History.EVERYTHING || details?.history == History.ANYONE)) {
                            RoomMark(Drawing.History, t("New members see history"), "mark-history")
                        }
                        // In a conversation of two, whether the other person is verified, as
                        // Element X's profile has it under their name; or that they were, until
                        // an identity changed.
                        if (other != null && details?.members?.find { it.userId == other }?.verified == true) {
                            RoomMark(Drawing.Verified, t("Verified"), "mark-verified", good = true)
                        } else {
                            lost?.let { LostMark(it, "mark-lost") }
                        }
                    }
                    problem?.let { ErrorText(it, urgent = true, textAlign = TextAlign.Center) }
                }
                // What Element X has at once under the room's name, in a row of round buttons
                // with their names under them (the attach panel's), in its order: how much is
                // heard of it, its call, inviting, and sharing it.
                val suspended = LocalSuspended.current
                val callActions = if (joinCall != null && call?.roomId != room.id) {
                    roomCallActions(client, room, joinCall) { told.value = Told(t("Android has not allowed it."), failed = true) }
                } else emptyList()
                HeadActions(
                    buildList {
                        if (heard.now == Notifying.MUTE) {
                            add(HeadAction(Drawing.BellOff, t("Unmute"), "head-unmute", enabled = !heard.unmuting) { heard.unmute() })
                        } else {
                            add(HeadAction(Drawing.Bell, t("Mute"), "head-mute") { heard.choose(Notifying.MUTE) })
                        }
                        for (action in callActions) {
                            add(HeadAction(action.drawing, action.infoLabel, "head-${action.tag}", act = action.start))
                        }
                        if (details?.canInvite == true && !locked && !suspended) {
                            add(HeadAction(Drawing.Invite, t("Invite"), "head-invite") { asking = "invite" })
                        }
                        add(HeadAction(Drawing.Share, t("Share"), "head-share") { share() })
                    },
                )
                // (Said where the call would be, else it would only seem forgotten.)
                if (room.membership == Membership.JOINED && !room.isSpace && !room.mayCall && !suspended) {
                    Text(
                        t("You don’t have permission to start a call in this room."),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = Space.l).padding(bottom = Space.s).testTag("no-call"),
                    )
                }
                HorizontalDivider()
            }
            val members = details?.members.orEmpty()
            val banned = details?.banned.orEmpty()
            item {
                // In a conversation of two, the other person first, as Element X's profile: who
                // they are, whether they are verified, and what can be done about them.
                other?.let { them ->
                    val member = members.find { it.userId == them }
                    PageRow(
                        Drawing.Account,
                        t("About {name}", "name" to (member?.displayName ?: localpart(them))),
                        null,
                        "direct-person",
                        aside = t("Verified").takeIf { member?.verified == true },
                    ) { looking = them }
                    // And, where they are not verified yet (their keys known, and this device
                    // able to vouch for them), the way to verify them, as Element X's profile
                    // has it: asked here, compared on the account's screen, as from their page.
                    if (member?.verified == false && member.membership == Membership.JOINED) {
                        Action(
                            Drawing.Unverified,
                            if (lost != null) t("Verify again") else t("Verify {name}", "name" to (member.displayName ?: localpart(them))),
                            modifier = Modifier.testTag("verify-direct"),
                        ) { attempt(then = onVerifying) { client.requestVerificationOfPerson(them) } }
                    }
                }
                PageRow(
                    Drawing.People,
                    when {
                        details == null -> t("People")
                        details?.membersComplete == false -> t("People (loading…)")
                        else -> t("People ({size})", "size" to members.size)
                    },
                    t("Show the people"),
                    "people-row",
                    aside = if (banned.isNotEmpty()) t("{n} banned", "n" to banned.size) else null,
                ) { page = "people" }
                // Who asks to join, where anyone may ask, for those who may let them in: how
                // many at the row's end, as Element X has it.
                if ((details?.joining == Joining.ASKING || details?.joining == Joining.ASKING_OR_SPACE_MEMBERS) && details?.canInvite == true && !locked && !LocalSuspended.current) {
                    PageRow(
                        Drawing.Invite,
                        t("Requests to join"),
                        t("Show who asks to join"),
                        "join-requests-row",
                        aside = requests.size.takeIf { it > 0 }?.toString(),
                    ) { requestsOpen = true }
                }
                // What the room keeps pinned, how many at the row's end, as in Element X: the
                // list the conversation's pin opens. Only where something is.
                val kept = pinned ?: 0
                if (onPinned != null && kept > 0) {
                    PageRow(Drawing.Pin, t("Pinned messages"), t("Show the pinned messages"), "pinned-row", aside = "$kept", onClick = onPinned)
                }
                // The polls asked here, ongoing and ended, as Element X lists them.
                PageRow(Drawing.Poll, t("Polls"), t("Show the polls"), "polls-row") { page = "polls" }
                PageRow(Drawing.File, t("Files"), t("Show the files"), "files-row") { page = "files" }
                PageRow(Drawing.Chat, t("Threads"), t("Show the threads"), "threads-row") { page = "threads" }
                // The room's own emoji and stickers (MSC2545), how many packs at the row's end:
                // where it holds any, or for who may make one (RoomPacks.kt).
                if (packs != null && (packs.packs.isNotEmpty() || packs.mayChange)) {
                    PageRow(Drawing.Sticker, t("Emoji and stickers"), t("Show the emoji and stickers"), "packs-row", aside = "${packs.packs.size}") {
                        page = "packs"
                    }
                }
                // How the room is run, for a room of more than two.
                if (!room.isDirect && !locked) {
                    PageRow(Drawing.Lock, t("Security & privacy"), t("Show who may join and read"), "room-settings") { page = "settings" }
                    PageRow(Drawing.Shield, t("Roles & permissions"), t("Show who may do what"), "room-roles") { page = "roles" }
                }
                // With developer mode on: what the room is made of, read-only (Sources.kt).
                if (Developer.on) {
                    PageRow(Drawing.Code, t("Developer tools"), t("Show the developer tools"), "developer-row") { page = "developer" }
                }
                HorizontalDivider()
                RoomHearing(heard)
                HorizontalDivider()
                // Kept among the favourites, as in Element X: a switch, as in the room's sheet in
                // the list an entry.
                ListRow(
                    t("Favourite"),
                    Modifier.testTag("favourite-room"),
                    leading = Leading.Icon(Drawing.Favourite),
                    trailing = Trailing.Switch(favourite) { on ->
                        favouriteNow = on
                        favouriteProblem = null
                        scope.launch {
                            try {
                                client.setFavourite(room.id, on)
                            } catch (e: ClientException) {
                                favouriteNow = null
                                favouriteProblem = e.message
                            }
                        }
                    },
                )
                favouriteProblem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true) }
                // Marked as unread, to come back to; or read, where something waits in it. As
                // the room's sheet in the list has it, in the same words.
                val unread = room.markedUnread || room.unreadMessages > 0u || room.unreadNotifications > 0u
                Action(
                    if (unread) Drawing.Read else Drawing.Unread,
                    if (unread) t("Mark as read") else t("Mark as unread"),
                    modifier = Modifier.testTag("mark-unread"),
                ) {
                    attempt(then = { if (!unread) onMarkedUnread() }) { client.markRoomUnread(room.id, !unread) }
                }
                if (!locked) {
                    // What can be done with the room itself: rows as those above, with no
                    // chevron, as none of them leads to a page.
                    Action(Drawing.Download, t("Export conversation"), modifier = Modifier.testTag("export-room")) { asking = "export" }
                    // To those who run the server, as Element X has it; nobody in it is told.
                    // (In the error colour, as on the web.)
                    Action(Drawing.Report, t("Report room"), danger = true, modifier = Modifier.testTag("report-room")) { asking = "report" }
                    Action(Drawing.Leave, t("Leave room"), danger = true, modifier = Modifier.testTag("leave-room")) { asking = "leave" }
                }
                // What the room is to the server, for those who need it (a bug report, a bot):
                // its ID, which a touch copies, as Element's advanced settings have it.
                HorizontalDivider()
                SectionHeader(t("Advanced"), Modifier.testTag("advanced-head"))
                ListRow(
                    t("Room ID"),
                    Modifier.testTag("room-id"),
                    supporting = room.id,
                    leading = Leading.Icon(Drawing.Hash),
                    onClickLabel = t("Copy"),
                    onClick = { copy(room.id, t("Room ID copied.")) },
                )
            }
        }
      }
      // The invitation can still be showing when the People filter opens the keyboard.
      // Count the space already left for the navigation bar towards the keyboard inset.
      val bottom = PaddingValues(bottom = inner.calculateBottomPadding())
      Toast(told, Modifier.align(Alignment.BottomCenter).padding(bottom).consumeWindowInsets(bottom).imePadding())
     }
    }

    if (requestsOpen && details?.canInvite == true) {
        JoinRequestsDialog(client, room.id, requests, keptWhenEmpty = true) { requestsOpen = false }
    }

    val shown = details
    when (asking) {
        "export" -> ExportDialog(client, room.id, name, onDismiss = { asking = null })
        "edit" -> if (shown != null) {
            EditRoom(
                shown,
                onDismiss = { asking = null },
                onSave = { newName, newTopic ->
                    asking = null
                    attempt {
                        if (newName != null) client.setRoomName(room.id, newName)
                        if (newTopic != null) client.setRoomTopic(room.id, newTopic)
                    }
                },
            )
        }
        "invite" -> InviteDialog(client, name, shown?.members.orEmpty().map { it.userId }.toSet(), onDismiss = { asking = null }) { person ->
            asking = null
            attempt {
                client.invite(room.id, person.userId)
                told.value = Told(t("Invited {who}.", "who" to (person.displayName ?: localpart(person.userId))))
            }
        }
        "report" -> if (!locked) ReportRoomDialog(room, onDismiss = { asking = null }) { reason ->
            attempt(then = { told.value = Told(t("Reported.")) }) { client.reportRoom(room.id, reason) }
        }
        "leave" -> AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text(t("Leave {name}?", "name" to name)) },
            // (Not "a new invitation": a public room is joined again without one.)
            text = { Text(t("You will stop receiving its messages.")) },
            confirmButton = {
                DangerTextButton(onClick = {
                    asking = null
                    attempt(then = onLeft) {
                        // (To its end: the room closes as it is left.)
                        carriedThrough {
                            client.leaveRoom(room.id)
                            // What lay ready to be sent there is no longer kept.
                            Drafts.left(context, client.userId(), room.id)
                        }
                    }
                }) { Text(t("Leave")) }
            },
            dismissButton = { TextButton(onClick = { asking = null }) { Text(t("Cancel")) } },
        )
    }

    val looked = shown?.members?.find { it.userId == looking }
        ?: shown?.banned?.find { it.userId == looking }?.let {
            Member(it.userId, it.displayName, it.avatarUrl, Membership.BANNED, Role.MEMBER, false, false, null)
        }
    looked?.let { member ->
        PersonDialog(
            client,
            room.id,
            member,
            inConversationOfTwo = room.isDirect,
            onDismiss = { looking = null },
            onBan = { reason ->
                looking = null
                attempt { client.banMember(room.id, member.userId, reason) }
            },
            onUnban = {
                looking = null
                attempt { client.unbanMember(room.id, member.userId) }
            },
            onMessage = {
                looking = null
                attempt { onOpenRoom(carriedThrough { client.startDirectChat(member.userId) }) }
            },
            onVerify = {
                looking = null
                attempt(then = onVerifying) { client.requestVerificationOfPerson(member.userId) }
            },
            onRemove = {
                looking = null
                attempt { client.removeMember(room.id, member.userId) }
            },
            onReported = { taken ->
                looking = null
                told.value = Told(reportedWords(taken))
            },
        )
    }
}

/** One request per invitation, shared by the two panes even when a row scrolls away. */
internal class InvitationReports(val scope: CoroutineScope) {
    enum class State { Sending, Reported, DeclineFailed }
    val rooms = mutableStateMapOf<String, State>()

    fun busy(id: String) = rooms[id]?.let { it != State.DeclineFailed } == true
}

internal val LocalInvitationReports = staticCompositionLocalOf<InvitationReports> { error("No account") }

@Composable
internal fun rememberInvitationReports(client: Client): InvitationReports {
    val scope = rememberCoroutineScope()
    val reports = remember(client) { InvitationReports(scope) }
    // A report which was taken must not be sent again while this invitation remains.
    // The next invitation to the same room is independent, even beyond the first list page.
    for ((id, state) in reports.rooms) {
        if (state != InvitationReports.State.Sending) key(client, id) {
            val current by rememberRooms(client, RoomListFilter.ALL, listOf(id)).list.collectAsStateWithLifecycle()
            LaunchedEffect(current) {
                val list = current ?: return@LaunchedEffect
                if (list.rooms.none { it.id == id && it.membership == Membership.INVITED }) reports.rooms.remove(id)
            }
        }
    }
    return reports
}

/** Whether an invitation can be declined and its room reported now: not once it was reported. */
@Composable
internal fun mayDeclineAndReport(room: RoomSummary): Boolean =
    mayReportInvitation(room) && LocalInvitationReports.current.rooms[room.id] == null

@Composable
private fun mayReportInvitation(room: RoomSummary): Boolean =
    !LocalParentalLock.current && !LocalSuspended.current && !appLocked() && room.membership == Membership.INVITED

/** Declining an invitation and reporting its room: a button that asks, or, with [asked], the question alone (a row's menu asks it). */
@Composable
internal fun DeclineAndReport(client: Client, room: RoomSummary, enabled: Boolean, asked: MutableState<Boolean>? = null) {
    if (!mayReportInvitation(room)) return
    val reports = LocalInvitationReports.current
    val account = (LocalContext.current.applicationContext as SmaltinoApplication).account
    val name = room.name.ifEmpty { t("Unnamed room") }
    val id = room.id
    val state = reports.rooms[id]
    val own = remember(client, id, name) { mutableStateOf(false) }
    var asking by asked ?: own
    var failure by remember(client, id) { mutableStateOf<String?>(null) }
    fun current() = !AppLock.locked.value && (account.stage.value as? Stage.SignedIn)?.client === client &&
        account.accountState.value == AccountState.Usable && !client.parental().locked
    if (asked == null) {
        DangerTextButton(
            modifier = Modifier.testTag("decline-report"),
            enabled = enabled && state == null,
            onClick = { asking = true },
        ) { Text(t("Decline and report")) }
    }
    if (state == InvitationReports.State.DeclineFailed) {
        ErrorText(t("The room was reported. The invitation may still be open."), urgent = true)
    } else if (state == null) {
        failure?.let { ErrorText(it, Modifier.testTag("decline-report-error"), urgent = true) }
    }
    if (asking && enabled && state == null) key(client, id, name) {
        DisposableEffect(Unit) { onDispose { asking = false } }
        ReportRoomDialog(room, invitation = true, onDismiss = { asking = false }) { reason ->
            if (!asking || !current() || reports.rooms.containsKey(id)) return@ReportRoomDialog
            asking = false
            failure = null
            reports.rooms[id] = InvitationReports.State.Sending
            reports.scope.launch {
                try {
                    if (!current()) {
                        reports.rooms.remove(id)
                        return@launch
                    }
                    val declined = carriedThrough { client.reportAndDecline(id, reason) }
                    backOnMain {
                        reports.rooms[id] = if (declined) InvitationReports.State.Reported else InvitationReports.State.DeclineFailed
                    }
                } catch (e: ClientException) {
                    backOnMain {
                        reports.rooms.remove(id)
                        failure = e.message ?: t("That did not work.")
                    }
                }
            }
        }
    }
}

/** A room named in the question when declining, or separately when already joined. */
@Composable
internal fun ReportRoomDialog(room: RoomSummary, onDismiss: () -> Unit, invitation: Boolean = false, onReport: (String) -> Unit) {
    var why by if (invitation) remember(room.id) { mutableStateOf("") } else rememberSaveable(room.id) { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = if (invitation) null else ({ Text(t("Report this room?")) }),
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.l)) {
                if (invitation) {
                    // A long room name must scroll with the explanation and the reason.
                    Text(
                        t("Decline and report {name}?", "name" to room.name.ifEmpty { t("Unnamed room") }),
                        style = MaterialTheme.typography.headlineSmall,
                        modifier = Modifier.semantics { heading() },
                    )
                } else {
                    Text(room.name.ifEmpty { t("Unnamed room") }, modifier = Modifier.testTag("report-room-target"), style = MaterialTheme.typography.titleMedium)
                }
                Text(t("It is reported to those who run your server. Nobody in it is told."))
                TextInput(why, { why = it }, Modifier.fillMaxWidth().testTag("report-room-reason"), label = t("Reason (optional)"), limit = 300)
            }
        },
        confirmButton = {
            DangerTextButton(
                onClick = {
                    onReport(why.trim())
                    onDismiss()
                },
                modifier = Modifier.testTag("report-room-confirm"),
            ) { Text(if (invitation) t("Decline and report") else t("Report")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/**
 * The people of a room (or of a space: SpaceInfo.kt), found by name ([sought]), in groups by
 * what each may do there; then those invited, and those who may not come back.
 */
internal fun LazyListScope.people(
    client: Client,
    /** Null until they have come. */
    details: RoomDetails?,
    memberCount: ULong,
    sought: String,
    onSought: (String) -> Unit,
    placeholder: String,
    problem: String?,
    /** Whether they are there already, so that who comes or goes does so in sight. */
    settled: Boolean,
    onLook: (String) -> Unit,
) {
    val words = sought.trim().lowercase()
    fun matches(name: String?, id: String) =
        words.isEmpty() || name.orEmpty().lowercase().contains(words) || id.lowercase().contains(words)
    val present = details?.members.orEmpty().filter { matches(it.displayName, it.userId) }
    val joined = present.filter { it.membership == Membership.JOINED }
    val groups = listOf(
        t("Admins") to joined.filter { it.role == Role.CREATOR || it.role == Role.ADMIN },
        t("Moderators") to joined.filter { it.role == Role.MODERATOR },
        t("Members") to joined.filter { it.role == Role.MEMBER },
        t("Invited") to present.filter { it.membership != Membership.JOINED },
    )
    val banned = details?.banned.orEmpty().filter { matches(it.displayName, it.userId) }
    item {
        // On the page's gutter: what is typed begins where the people's names do.
        SearchField(
            sought,
            onSought,
            placeholder,
            "people-search",
            Modifier.padding(horizontal = Space.l, vertical = Space.xs),
        )
        problem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true) }
    }
    // Until the room's details have come, as many rows as the room counts people
    // (at most what a screen holds), in the shape of theirs.
    if (details == null) {
        item(key = "people loading") {
            LoadingRows(RowShape.TwoLine, memberCount.toInt().coerceIn(1, PEOPLE_WAITING), t("Loading people…"))
        }
    }
    for ((group, inIt) in groups) {
        if (inIt.isEmpty()) continue
        item(key = "group $group") { SectionHeader(group, moving(settled), count = inIt.size) }
        items(inIt, key = { it.userId }) { member ->
            PersonRow(client, member.asPerson(), member.marks(), moving(settled).testTag("room-person")) { onLook(member.userId) }
        }
    }
    // Those who may not come back; a touch shows the reason and the way to let them.
    if (banned.isNotEmpty()) {
        item(key = "group Banned") { SectionHeader(t("Banned ({size})", "size" to banned.size), moving(settled)) }
        items(banned, key = { "banned ${it.userId}" }) { person ->
            PersonRow(client, Person(person.userId, person.displayName, person.avatarUrl), person.reason, moving(settled)) {
                onLook(person.userId)
            }
        }
    }
    // The partial list says at its end that the rest is on its way.
    if (details?.membersComplete == false) {
        item(key = "people fetching") { LoadingInline(words = t("Fetching the full list…")) }
    }
    if (words.isNotEmpty() && groups.all { it.second.isEmpty() } && banned.isEmpty()) {
        item { EmptyState(t("Nobody here by that name.")) }
    }
}

/**
 * Someone looked at from the conversation: after a touch on their name in a message, or
 * on who sent one. As a member of the room, if they are one; otherwise as the server
 * knows them.
 */
@Composable
fun PersonOverlay(
    client: Client,
    room: RoomSummary,
    userId: String,
    onDismiss: () -> Unit,
    onOpenRoom: (String) -> Unit,
    onVerifying: () -> Unit,
    onProblem: (String) -> Unit,
    /**
     * Called once they were reported, as the closer look closes, with whether the server took
     * it: said where it was opened ([reportedWords]).
     */
    onReported: (Boolean) -> Unit,
    /** What is asked about them at once, from their menu (PersonMenu.kt): "remove", "ban" or "report". */
    ask: String? = null,
) {
    val arriving = remember(client, room.id) { MutableStateFlow<RoomDetails?>(null) }
    val details by arriving.collectAsStateWithLifecycle()
    DisposableEffect(client, room.id) {
        val subscription = try {
            client.subscribeRoomDetails(
                room.id,
                object : RoomDetailsListener {
                    override fun onUpdate(details: RoomDetails) = onMain { arriving.value = details }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { subscription?.cancel() }
    }
    // Someone named in a message need not be in the room.
    val stranger by produceState<Person?>(null, client, userId) {
        value = try {
            client.findPerson(userId)
        } catch (_: ClientException) {
            null
        }
    }
    val scope = rememberCoroutineScope()
    fun attempt(then: () -> Unit = {}, call: suspend () -> Unit) {
        onDismiss()
        scope.launch {
            try {
                call()
                then()
            } catch (e: ClientException) {
                onProblem(e.message ?: t("That did not work."))
            }
        }
    }
    val member = details?.members?.find { it.userId == userId }
        ?: Member(
            userId,
            stranger?.displayName,
            stranger?.avatarUrl,
            Membership.LEFT,
            Role.MEMBER,
            userId == client.userId(),
            false,
            null,
        )
    PersonDialog(
        client,
        room.id,
        member,
        inConversationOfTwo = room.isDirect && member.membership == Membership.JOINED,
        inSpace = room.isSpace,
        ask = ask,
        onDismiss = onDismiss,
        onBan = { reason -> attempt { client.banMember(room.id, userId, reason) } },
        onUnban = { attempt { client.unbanMember(room.id, userId) } },
        onMessage = { attempt { onOpenRoom(carriedThrough { client.startDirectChat(userId) }) } },
        onVerify = { attempt(then = onVerifying) { client.requestVerificationOfPerson(userId) } },
        onRemove = { attempt { client.removeMember(room.id, userId) } },
        onReported = { taken ->
            onDismiss()
            onReported(taken)
        },
    )
}

/** Asks whom to invite to a room or a space: anyone but those [exclude]d, who are in it. */
@Composable
internal fun InviteDialog(client: Client, name: String, exclude: Set<String>, onDismiss: () -> Unit, onInvite: (Person) -> Unit) {
    Dialog(onDismissRequest = onDismiss) {
        val title = t("Invite to {name}", "name" to name)
        // A dialog's corners and padding, as Material's AlertDialog has them.
        Surface(shape = RoundedCornerShape(Radius.xl), tonalElevation = Elevation.overlay, modifier = Modifier.semantics { paneTitle = title }) {
            // (Scrolled where those found do not all fit over the keyboard.)
            Column(Modifier.verticalScroll(rememberScrollState()).padding(Space.xl), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                // Titled, and said afterwards who was invited, as on the web.
                Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
                PeoplePicker(client, t("Who do you want to invite?"), exclude = exclude, onPick = onInvite)
                TextButton(onClick = onDismiss, modifier = Modifier.align(Alignment.End)) { Text(t("Cancel")) }
            }
        }
    }
}

/** The name and topic of a room or a [space], to change. What has not changed is not sent. */
@Composable
internal fun EditRoom(details: RoomDetails, space: Boolean = false, onDismiss: () -> Unit, onSave: (String?, String?) -> Unit) {
    // What it was when this opened: a field the user leaves alone is not sent, also where
    // someone else changes it meanwhile.
    val nameWas = rememberSaveable { details.name.orEmpty() }
    val topicWas = rememberSaveable { details.topic.orEmpty() }
    var name by rememberSaveable { mutableStateOf(nameWas) }
    var topic by rememberSaveable { mutableStateOf(topicWas) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("Name and topic")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.l)) {
                // (Ready to type in where there is no name yet: in one, the cursor would stand at its start.)
                TextInput(name, { name = it }, Modifier.fillMaxWidth().testTag("room-name").focusedAtOnce(details.canRename && name.isEmpty()), label = if (space) t("Space name") else t("Room name"), enabled = details.canRename)
                TextInput(
                    topic,
                    { topic = it },
                    Modifier.fillMaxWidth().testTag("room-topic"),
                    label = t("Topic"),
                    kind = FieldKind.Lines(4),
                    enabled = details.canChangeTopic,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onSave(
                    name.trim().takeIf { details.canRename && it != nameWas.trim() },
                    topic.trim().takeIf { details.canChangeTopic && it != topicWas.trim() },
                )
            }) { Text(t("Save")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/** Someone in the room, looked at closely, and what can be done about them from here. */
@Composable
private fun PersonDialog(
    client: Client,
    roomId: String,
    member: Member,
    inConversationOfTwo: Boolean,
    /** Whether it is a space they are looked at in, and not a room: it speaks of that, and nobody is slapped there. */
    inSpace: Boolean = false,
    /** What is asked at once, as the dialog opens: "remove", "ban" or "report". */
    ask: String? = null,
    onDismiss: () -> Unit,
    onMessage: () -> Unit,
    onVerify: () -> Unit,
    onRemove: () -> Unit,
    /** Called with the reason given for the ban, if any. */
    onBan: (String?) -> Unit,
    onUnban: () -> Unit,
    /** Called once they were reported: the closer look closes, and it is said where it was opened. */
    onReported: (Boolean) -> Unit,
) {
    // How they stand to the room, in it or not: someone who left can still be banned
    // from it, and a ban lifted. Someone who left may be known to the room only, as
    // they were when last seen there.
    val standing by produceState<Standing?>(null, client, roomId, member.userId, member.membership) {
        value = try {
            client.standing(roomId, member.userId)
        } catch (_: ClientException) {
            null
        }
    }
    // Whether the user may give roles in this room.
    val mayGiveRoles by produceState(false, client, roomId) {
        value = try {
            client.roomSettings(roomId).maySetLevels
        } catch (_: ClientException) {
            false
        }
    }
    val roles = rememberCoroutineScope()
    val name = member.displayName ?: standing?.displayName ?: localpart(member.userId)
    val invited = member.membership == Membership.INVITED
    val absent = member.membership != Membership.INVITED && member.membership != Membership.JOINED
    val banned = standing?.membership == Membership.BANNED
    var confirming by remember { mutableStateOf(ask) }
    var reason by rememberSaveable { mutableStateOf("") }
    // Why reporting them failed, said under the question, which stays.
    var reportProblem by remember { mutableStateOf<String?>(null) }
    val removal = when {
        invited -> t("Take back invitation")
        inSpace -> t("Remove from space")
        else -> t("Remove from room")
    }
    // Whether the user ignores them, as last heard or as just chosen here.
    var ignoredNow by remember(standing) { mutableStateOf(standing?.ignored) }
    val scope = rememberCoroutineScope()
    // Both answers read here, not in the dialog's own composition, made anew as its window
    // comes: one that landed just then was missed there (as in EventSourceDialog, Sources.kt).
    val stood = standing
    val givesRoles = mayGiveRoles
    // Close also wins over a call lookup completing before the next composition.
    var open by remember(client, roomId, member.userId) { mutableStateOf(true) }
    fun dismiss() {
        open = false
        onDismiss()
    }
    Dialog(onDismissRequest = ::dismiss) {
        // A dialog's corners, as Material's AlertDialog has them.
        Surface(
            shape = RoundedCornerShape(Radius.xl),
            tonalElevation = Elevation.overlay,
            modifier = Modifier.semantics { paneTitle = t("About {name}", "name" to name) },
        ) {
            // (Scrolled where all that can be done does not fit, on a small screen.)
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(Space.xl),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                PersonLinkRow(member.userId, { open }) { OwnPicture(client, member.userId, member.avatarUrl ?: stood?.avatarUrl, name) }
                Text(name, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
                // Their Matrix ID, which a long press selects to copy: as the account's own
                // facts are (Account.kt), and as the web and iOS have it. In a container of
                // its own, so that "Select all" takes the ID and nothing else.
                SelectionContainer {
                    Text(
                        member.userId,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = lines(2),
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.testTag("person-id"),
                    )
                }
                statusLine(statusOf(client, member.userId))?.let {
                    Text(it, style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center, modifier = Modifier.testTag("person-status"))
                }
                presenceLine(LocalContext.current, presenceOf(client, member.userId))?.let {
                    Text(it, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.testTag("person-presence"))
                }
                member.marks(trust = false)?.let { Text(it, style = MaterialTheme.typography.labelMedium) }
                // In the mark that the info of a conversation of two has for it.
                val lost = lostVerification(client, roomId, member.userId)
                if (member.verified == true) {
                    RoomMark(Drawing.Verified, t("Verified"), "person-verified", good = true)
                } else {
                    lost?.let { LostMark(it, "person-lost") }
                }
                if (absent) {
                    Text(
                        notHere(inSpace, banned, stood?.reason),
                        textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                // Their role, for those who may give roles: not one's own, and not the creator's.
                if (givesRoles && !member.isOwn && !invited && !absent && member.role != Role.CREATOR) {
                    var role by remember(member.role) { mutableStateOf(member.role) }
                    // Why a role could not be given, as the web says it.
                    var roleRefused by remember(member.role) { mutableStateOf<String?>(null) }
                    // One of three short words that applies at once: segmented, as on iOS and the web.
                    val names = listOf(Role.MEMBER to t("Member"), Role.MODERATOR to t("Moderator"), Role.ADMIN to t("Admin"))
                    Segmented(
                        role,
                        names,
                        { option ->
                            val before = role
                            role = option
                            roleRefused = null
                            roles.launch {
                                try {
                                    client.setRole(roomId, member.userId, option)
                                } catch (e: ClientException) {
                                    role = before
                                    roleRefused = e.message
                                }
                            }
                        },
                        label = t("Role"),
                        tag = { option -> "role-${option.name.lowercase()}" },
                    )
                    roleRefused?.let { ErrorText(it, urgent = true, textAlign = TextAlign.Center) }
                }
                // In a conversation between two, this is that conversation already.
                if (!member.isOwn && !inConversationOfTwo) {
                    Button(onClick = onMessage) { Text(t("Message")) }
                }
                if (!member.isOwn && confirming == null && !LocalParentalLock.current && !LocalSuspended.current) {
                    key(client, roomId, member.userId) {
                        PersonCalls(client, member.userId, name, { open && confirming == null }, ::dismiss)
                    }
                }
                // Someone whose keys are known and who has not been verified yet.
                if (member.verified == false && !member.isOwn && !invited) {
                    OutlinedButton(onClick = onVerify) { Text(if (lost != null) t("Verify again") else t("Verify")) }
                }
                // What else can be done about them, as their menu has it (PersonMenu.kt): rows of
                // one line, one under the other, each with the menu's drawing, reaching out over
                // the dialog's padding so that the drawings stand where it ends; taking them out
                // and banning them in the error colour, here as there.
                Column(Modifier.fillMaxWidth()) {
                    // The trout, as mIRC had it, for someone who is in this room to feel it.
                    if (!inSpace && !member.isOwn && !invited && !absent) {
                        PersonAction(Drawing.Emoji, t("Slap"), Modifier.testTag("slap")) {
                            scope.launch {
                                try {
                                    client.slap(roomId, member.userId)
                                } catch (_: ClientException) {
                                    // Not slapped, then: the room shows what was done.
                                }
                                // Put away only now: putting it away ends this scope, and
                                // with it a slap that was not out yet (seen on a slow
                                // emulator, where the trout never reached the room).
                                dismiss()
                            }
                        }
                    }
                    if (confirming == null) {
                        if (member.removable) {
                            PersonAction(Drawing.Leave, removal, danger = true) { confirming = "remove" }
                        }
                        // Also for someone who has left: banned, they cannot come back.
                        if (stood?.canBan == true) {
                            PersonAction(Drawing.Lock, if (inSpace) t("Ban from space") else t("Ban from room"), danger = true) { confirming = "ban" }
                        }
                        if (stood?.canUnban == true) {
                            PersonAction(Drawing.Lock, t("Unban"), onClick = onUnban)
                        }
                        // Nothing they write is shown any more, in any room; they are not told.
                        val ignored = ignoredNow
                        if (!member.isOwn && ignored != null) {
                            PersonAction(Drawing.Minus, if (ignored) t("Stop ignoring") else t("Ignore")) {
                                scope.launch {
                                    try {
                                        client.setIgnored(member.userId, !ignored)
                                        ignoredNow = !ignored
                                    } catch (_: ClientException) {
                                        // As it was.
                                    }
                                }
                            }
                        }
                        if (!member.isOwn) {
                            PersonAction(Drawing.Report, t("Report"), Modifier.testTag("report-person"), danger = true) { confirming = "report" }
                        }
                    }
                }
                when (confirming) {
                    // To those who run the server, with why, as on the web; they are not told.
                    "report" -> {
                        Text(t("Report {name}?", "name" to name), textAlign = TextAlign.Center)
                        Text(
                            t("They are reported to those who run your server. They are not told."),
                            textAlign = TextAlign.Center,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        TextInput(reason, { reason = it }, Modifier.fillMaxWidth().testTag("report-reason"), label = t("Reason (optional)"), limit = 300)
                        reportProblem?.let { ErrorText(it, urgent = true) }
                        Answers {
                            TextButton(onClick = { confirming = null }) { Text(t("Cancel")) }
                            DangerTextButton(
                                onClick = {
                                    val why = reason.trim()
                                    reportProblem = null
                                    scope.launch {
                                        try {
                                            val taken = client.reportPerson(member.userId, why)
                                            reason = ""
                                            confirming = null
                                            onReported(taken)
                                        } catch (e: ClientException) {
                                            // Not reported: the question stays, to try again, with why.
                                            reportProblem = e.message
                                        }
                                    }
                                },
                                modifier = Modifier.testTag("report-person-confirm"),
                            ) { Text(t("Report")) }
                        }
                    }
                    "remove" -> {
                        Text("$removal: $name?", textAlign = TextAlign.Center)
                        Answers {
                            TextButton(onClick = { confirming = null }) { Text(t("Cancel")) }
                            DangerTextButton(onClick = onRemove, modifier = Modifier.testTag("remove-person-confirm")) {
                                Text(if (invited) t("Take back") else t("Remove"))
                            }
                        }
                    }
                    "ban" -> {
                        Text(if (inSpace) t("Ban from space: {name}?", "name" to name) else t("Ban from room: {name}?", "name" to name), textAlign = TextAlign.Center)
                        TextInput(reason, { reason = it }, Modifier.fillMaxWidth().testTag("ban-reason"), label = t("Reason (optional)"), limit = 200)
                        Answers {
                            TextButton(onClick = { confirming = null }) { Text(t("Cancel")) }
                            DangerTextButton(onClick = { onBan(reason.trim().ifEmpty { null }) }, modifier = Modifier.testTag("ban-person-confirm")) { Text(t("Ban")) }
                        }
                    }
                    else -> Unit
                }
                // At the end, as a dialog's one answer is.
                TextButton(onClick = ::dismiss, modifier = Modifier.align(Alignment.End).testTag("person-close")) { Text(t("Close")) }
            }
        }
    }
}

/** What is said of someone who is not in the room, or the space. */
private fun notHere(space: Boolean, banned: Boolean, reason: String?): String = when {
    !banned -> if (space) t("Not in this space.") else t("Not in this room.")
    reason == null -> if (space) t("Banned from this space.") else t("Banned from this room.")
    space -> t("Banned from this space. Reason: {reason}", "reason" to reason)
    else -> t("Banned from this room. Reason: {reason}", "reason" to reason)
}

/**
 * Someone's picture between the two ways to share who they are: the link to them copied, or
 * handed to what the device offers for it. Their Matrix ID and nothing else, not the room nor
 * the words they were opened from. Not while parental control holds. As on iOS
 * (`PersonSharing`) and the web (personShare.tsx).
 */
@Composable
internal fun PersonLinkRow(userId: String, open: () -> Boolean, picture: @Composable () -> Unit) {
    if (LocalParentalLock.current) return picture()
    val context = LocalContext.current
    val link = remember(userId) { personLink(userId) }
    val told = remember(userId) { mutableStateOf<Told?>(null) }
    fun copy() {
        if (!open()) return
        context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(t("Link"), link))
        told.value = Told(t("Link copied."))
    }
    fun share() {
        if (!open()) return
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link)
        try {
            context.startActivity(Intent.createChooser(send, null))
        } catch (_: ActivityNotFoundException) {
            told.value = Told(t("That did not work."), failed = true)
        }
    }
    // (What was done is said over the picture's foot: nothing moves for it.)
    Box(contentAlignment = Alignment.BottomCenter) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
            DrawnButton(Drawing.Link, t("Copy link"), ::copy, Modifier.testTag("person-copy-link"))
            picture()
            DrawnButton(Drawing.Share, t("Share"), ::share, Modifier.testTag("person-share"))
        }
        Toast(told)
    }
}

/**
 * Calls the one looked at, by voice or by video: in the encrypted conversation with just them,
 * wherever they are looked at. Where there is none, it is said what comes before a call, and only
 * then is one made and are they invited to it.
 */
@Composable
private fun PersonCalls(client: Client, userId: String, name: String, open: () -> Boolean, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val call by Calls.state.collectAsStateWithLifecycle()
    val answer by Ringing.answered.collectAsStateWithLifecycle()
    if (call?.over == false || answer != null || userId == client.userId() || LocalSuspended.current) return

    // Only for as long as they are looked at: closing it ends the search, and Android's answer
    // that comes after begins no call.
    val scope = rememberCoroutineScope()
    var pendingVideo by remember { mutableStateOf<Boolean?>(null) }
    // Asked whether to make the conversation, for a call by video or not.
    var askingVideo by remember { mutableStateOf<Boolean?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun current() = open() && mayCall(context, client) && Calls.canCallPerson()
    suspend fun joined(id: String): RoomSummary? {
        // Asks for this one room, which may have been made just now, or be far down the list.
        val list = Rooms(client, RoomListFilter.ALL, listOf(id))
        return try {
            withTimeoutOrNull(30_000) {
                list.list.mapNotNull { update ->
                    // (It may be there before the word that it is the conversation with them,
                    // without which the core does not join.)
                    update?.rooms?.find { it.id == id && it.callPartner == userId }
                }.first()
            }
        } finally {
            list.close()
        }
    }
    fun begin(video: Boolean, make: Boolean) {
        scope.launch {
            try {
                if (!current()) return@launch
                val id = client.directCallRoom(userId, make)
                ensureActive()
                if (id == null) {
                    askingVideo = video
                    return@launch
                }
                val room = joined(id)
                ensureActive()
                when {
                    !current() -> Unit
                    room == null -> problem = t("The conversation could not be opened. Try again.")
                    !callAllowed(context, video) -> problem = t("Android has not allowed it.")
                    else -> {
                        Calls.joinPerson(context, client, room, userId, name, video)
                        onDismiss()
                    }
                }
            } catch (e: ClientException) {
                problem = e.message ?: t("That did not work.")
            } finally {
                pendingVideo = null
            }
        }
    }

    // Asked for before a conversation is made or anyone invited.
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        val video = pendingVideo ?: return@rememberLauncherForActivityResult
        if (callAllowed(context, video)) {
            begin(video, make = false)
        } else {
            pendingVideo = null
            problem = t("Android has not allowed it.")
        }
    }
    fun start(video: Boolean) {
        if (pendingVideo != null || !current()) return
        problem = null
        pendingVideo = video
        if (callAllowed(context, video)) begin(video, make = false) else request.launch(callPermissions(video))
    }
    val asking = askingVideo
    if (asking == null) {
        HeadActions(
            listOf(
                HeadAction(Drawing.Phone, t("Voice call"), "person-voice-call", enabled = pendingVideo == null) { start(false) },
                HeadAction(Drawing.Call, t("Video call"), "person-video-call", enabled = pendingVideo == null) { start(true) },
            ),
        )
    } else {
        Text(t("Call {name}?", "name" to name), textAlign = TextAlign.Center, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        Text(
            t(
                "You have no encrypted conversation with {name} yet. One is made, and {name} is invited to it. They can answer once they have accepted the invitation.",
                "name" to name,
            ),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.testTag("person-call-new"),
        )
        Answers {
            TextButton(onClick = { askingVideo = null }, enabled = pendingVideo == null) { Text(t("Cancel")) }
            TextButton(
                onClick = {
                    if (pendingVideo == null && current()) {
                        problem = null
                        pendingVideo = asking
                        begin(asking, make = true)
                    }
                },
                enabled = pendingVideo == null,
                modifier = Modifier.testTag("person-call-new-confirm"),
            ) { Text(t("Invite and call")) }
        }
    }
    problem?.let { ErrorText(it, urgent = true, textAlign = TextAlign.Center) }
}

/** One thing that can be done about someone, in the closer look at them: see [PersonDialog]. */
@Composable
private fun PersonAction(drawing: Drawing, label: String, modifier: Modifier = Modifier, danger: Boolean = false, onClick: () -> Unit) {
    ListRow(label, Modifier.outset().then(modifier), leading = Leading.Icon(drawing), danger = danger, onClick = onClick)
}

/**
 * Someone's or a room's picture where it is told about: a touch shows it by itself, whole
 * and as large as the screen allows. Without a picture there is only the letter, and
 * nothing to touch.
 */
@Composable
fun OwnPicture(client: Client, id: String, url: String?, name: String, size: Dp = 72.dp) {
    var large by remember { mutableStateOf(false) }
    if (url == null) {
        Avatar(client, id, null, name, size)
        return
    }
    Box(Modifier.clip(CircleShape).clickable(onClickLabel = t("Show picture")) { large = true }.semantics { contentDescription = t("Picture of {name}", "name" to name) }) {
        Avatar(client, id, url, name, size)
    }
    if (large) OwnPictureViewer(client, url, name, onClose = { large = false })
}

/**
 * A small mark under a room's name of what kind of room it is: on the primary where it is good
 * news (encrypted), on the highest container in the muted words that hold there where it is not,
 * and in an error banner's colours where something is wrong now.
 */
@Composable
private fun RoomMark(drawing: Drawing, words: String, tag: String, good: Boolean = false, wrong: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        color = if (good) scheme.primary else if (wrong) scheme.errorContainer else scheme.surfaceContainerHighest,
        contentColor = if (good) scheme.onPrimary else if (wrong) scheme.onErrorContainer else scheme.onSurfaceVariant,
        shape = RoundedCornerShape(Radius.full),
        // (One thing, read as its words: the drawing says nothing of its own.)
        modifier = Modifier.testTag(tag).semantics(mergeDescendants = true) {},
    ) {
        Row(
            Modifier.padding(horizontal = Space.s, vertical = Space.xxs),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.xs),
        ) {
            Icon(drawing.image, contentDescription = null, modifier = Modifier.size(14.dp))
            Text(words, style = MaterialTheme.typography.labelMedium)
        }
    }
}

/** The mark of a verification that no longer holds: wrong now, unless it is the user who has a new identity. */
@Composable
private fun LostMark(change: IdentityChange, tag: String) =
    RoomMark(Drawing.Unverified, if (change.ownIsNew) t("No longer verified") else t("Identity changed"), tag, wrong = !change.ownIsNew)

/** One of the round buttons at the head of a room's info: see [HeadActions]. */
internal class HeadAction(val drawing: Drawing, val label: String, val tag: String, val enabled: Boolean = true, val act: () -> Unit)

/**
 * The round buttons at the head of a room's info, as Element X has them: side by side in equal
 * shares of the width, as many as there are. At an accessibility size of text (LargeText.kt)
 * as many to a row as fit with their names whole, and at least two, as the attach panel has
 * its own ([RoundButtons]).
 */
@Composable
internal fun HeadActions(all: List<HeadAction>) {
    @Composable
    fun rows(perRow: Int) {
        for (row in all.chunked(perRow)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = Space.s, vertical = Space.xs), horizontalArrangement = Arrangement.Center) {
                for (one in row) {
                    // (By what it is, not by its place, as in the bar: RoomBar.kt.)
                    key(one.tag) {
                        val tagged = Modifier.weight(1f).testTag(one.tag)
                        // (Out of reach for a moment, while what it began is under way: faded, as
                        // Material has what is disabled, and said so.)
                        val reach = if (one.enabled) tagged else tagged.alpha(0.38f).semantics { disabled() }
                        RoundButton(one.drawing, one.label, null, reach) { if (one.enabled) one.act() }
                    }
                }
            }
        }
    }
    // A fifth action or a long translated call label may need two rows even at normal size.
    if (!largeText && all.none { it.tag == "head-voice-call" }) {
        rows(all.size.coerceAtLeast(1))
        return
    }
    val measurer = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelMedium
    val density = LocalDensity.current
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val perRow = with(density) {
            val line = constraints.maxWidth - (Space.s * 2).roundToPx()
            val widest = all.maxOf { measurer.measure(it.label, style, maxLines = 1).size.width } + (Space.xs * 2).roundToPx()
            (line / maxOf(widest, 56.dp.roundToPx())).coerceIn(2, all.size.coerceAtLeast(2))
        }
        Column { rows(perRow) }
    }
}

/**
 * A way to a page behind the room's info: a row of one line with its drawing, what it is,
 * and a chevron where it leads, after what is known of that page ([aside]).
 */
@Composable
internal fun PageRow(drawing: Drawing, label: String, clickLabel: String?, tag: String, aside: String? = null, onClick: () -> Unit) {
    ListRow(
        label,
        Modifier.testTag(tag),
        leading = Leading.Icon(drawing),
        trailing = Trailing.Chevron(aside),
        onClickLabel = clickLabel,
        onClick = onClick,
    )
}

/**
 * How much is heard of the room, in its info: what holds, once the core has said, and the ways
 * to change it. The rows under [RoomHearing] and the Mute or Unmute at the
 * head of the info both show it, and both change it.
 *
 * A choice shows at once and is kept by the server; the room's sheet in the list asks the
 * core as it opens, and so shows the same. What holds is asked as the info opens (again
 * while the core does not know it yet, before sync has brought the account's rules: nothing
 * is marked meanwhile), and again whenever sync brings the account's rules while it is open:
 * a choice made on another device, or one the core learnt of only later. What could not be
 * had is said, with "Try again" where the asking failed; a choice the server refused, at once,
 * and what held before shows again.
 */
@Stable
private class HeardOfRoom {
    var choice by mutableStateOf<RoomNotifications?>(null)
    val now get() = choice?.effective
    var problem by mutableStateOf<String?>(null)
    /** Whether the problem is a question that failed, asked again by "Try again". */
    var retry by mutableStateOf(false)
    var retried by mutableIntStateOf(0)
    /** Whether the room is being heard of again ("Unmute"): its button waits meanwhile. */
    var unmuting by mutableStateOf(false)
    /** Which question was asked last: only its answer is taken, and a choice made since makes
     *  every answer still on its way an old one. */
    var asked = 0
    /** How many choices made here are on their way to the server. Meanwhile what sync brings is
     *  not asked about: a choice can take the rules through a step between the two (mute, say,
     *  is taken away before mentions are put in), which would show for a moment. */
    var choosing = 0
    var choose: (Notifying?) -> Unit = {}
    var unmute: () -> Unit = {}

    /** Says what could not be had; [again] where asking once more may help. */
    fun failed(said: String, again: Boolean) {
        problem = said
        retry = again
    }
}

@Composable
private fun rememberHeardOfRoom(client: Client, room: RoomSummary): HeardOfRoom {
    val roomId = room.id
    val scope = rememberCoroutineScope()
    val heard = remember(client, roomId) { HeardOfRoom() }
    // Asked as it opens, and again while no answer has come and while the core does not know
    // (as the room's sheet does); an answer that knows is taken while nothing is marked. Each
    // answer is put on the screen from the main thread (backOnMain), as the sheet's are.
    LaunchedEffect(client, roomId, heard.retried) {
        while (heard.now == null && heard.problem == null) {
            launch {
                try {
                    val tending = client.tending(roomId)
                    backOnMain { if (heard.now == null && heard.choosing == 0) heard.choice = tending.roomNotifications() }
                } catch (e: ClientException) {
                    backOnMain { if (heard.now == null) heard.failed(e.message.orEmpty(), again = true) }
                } catch (e: InternalException) {
                    // The core gave up on the question itself: said, not waited for.
                    backOnMain { if (heard.now == null) heard.failed(t("Smaltino could not look that up: {message}", "message" to e.message), again = true) }
                }
            }
            delay(1_500)
        }
    }
    // Sync can also change the default while a room override is being saved. Read both
    // together after the last choice, as well as when rules arrive while the info is open.
    fun refresh() {
        if (heard.choosing > 0) return
        val question = ++heard.asked
        scope.launch {
            try {
                val latest = client.tending(roomId).roomNotifications() ?: return@launch
                backOnMain {
                    if (question == heard.asked) {
                        heard.choice = latest
                        if (heard.retry) heard.problem = null
                    }
                }
            } catch (_: ClientException) {
                // What was known stays shown. A failed initial question is reported above.
            } catch (_: InternalException) {
            }
        }
    }
    // The inherited mode can also change when the room grows or becomes encrypted.
    DisposableEffect(client, roomId, room.groupNotifications, room.isEncrypted) {
        var subscription: Subscription? = null
        var gone = false
        scope.launch {
            val following = client.subscribeHearing(
                object : HearingListener {
                    override fun onUpdate(hearing: Hearing) = onMain {
                        if (!gone) refresh()
                    }
                },
            )
            if (gone) following.cancel() else subscription = following
        }
        onDispose {
            gone = true
            subscription?.cancel()
        }
    }
    heard.choose = choose@{ how ->
        val before = heard.choice
        if (before != null && how == before.explicit) return@choose
        val question = ++heard.asked
        heard.choosing++
        (how ?: before?.inherited)?.let { heard.choice = RoomNotifications(it, before?.inherited, how) }
        heard.problem = null
        scope.launch {
            try {
                if (how == null) {
                    val after = client.resetNotifying(roomId)
                    backOnMain { if (question == heard.asked) heard.choice = RoomNotifications(after, after, null) }
                } else {
                    client.setNotifying(roomId, how)
                }
            } catch (e: ClientException) {
                backOnMain {
                    if (question == heard.asked) {
                        heard.choice = before
                        heard.failed(e.message.orEmpty(), again = false)
                    }
                }
            } finally {
                backOnMain {
                    heard.choosing--
                    refresh()
                }
            }
        }
    }
    // Heard of again, as the user's general settings have it: only the server's answer says how
    // much that is, so it shows once it has come.
    heard.unmute = unmute@{
        if (heard.now != Notifying.MUTE || heard.unmuting) return@unmute
        val question = ++heard.asked
        heard.choosing++
        heard.unmuting = true
        heard.problem = null
        scope.launch {
            try {
                val after = client.unmuteRoom(roomId)
                backOnMain {
                    // Unmute restores the default unless it too mutes, when it sets a room rule.
                    if (question == heard.asked) {
                        val inherited = heard.choice?.inherited
                        heard.choice = RoomNotifications(after, inherited, after.takeIf { inherited == Notifying.MUTE })
                    }
                }
            } catch (e: ClientException) {
                backOnMain { if (question == heard.asked) heard.failed(e.message.orEmpty(), again = false) }
            } finally {
                backOnMain {
                    heard.choosing--
                    heard.unmuting = false
                    refresh()
                }
            }
        }
    }
    return heard
}

/** The room's choices and any problem reading or saving them. */
@Composable
private fun RoomHearing(heard: HeardOfRoom) {
    SectionHeader(t("Notifications"), Modifier.testTag("notifications-head"))
    RoomHearingChoices(heard.choice, choose = heard.choose)
    heard.problem?.let {
        ErrorText(
            it,
            Modifier.padding(horizontal = Space.l),
            urgent = !heard.retry,
            onRetry = if (heard.retry) ({
                heard.problem = null
                heard.retried++
            }) else null,
        )
    }
}

/**
 * The room's threads, those with the latest answers first, as Element has them: each by the
 * message it hangs under, with how many answers it holds and the latest of them where that
 * can be read. A touch opens it in the conversation.
 */
@Composable
private fun RoomThreads(client: Client, room: RoomSummary, modifier: Modifier, onThread: (String) -> Unit) {
    var problem by remember { mutableStateOf<String?>(null) }
    // Asked again after a failure ("Try again").
    var asked by remember { mutableStateOf(0) }
    val threads by produceState<List<net.oele.smaltino.core.RoomThread>?>(null, client, room.id, asked) {
        value = null
        problem = null
        value = try {
            client.roomThreads(room.id)
        } catch (e: ClientException) {
            problem = e.message
            emptyList()
        }
    }
    val shown = threads
    val settled = filled(!shown.isNullOrEmpty())
    PageList(modifier.fillMaxSize().background(MaterialTheme.colorScheme.background), top = Space.s, bottom = Space.s) {
        problem?.let { item { ErrorText(it, Modifier.padding(start = Space.l, end = Space.s), onRetry = { asked += 1 }) } }
        when {
            shown == null -> item { LoadingRows(RowShape.ThreeLine, LIST_WAITING, t("Loading threads…")) }
            shown.isEmpty() && problem == null -> item {
                EmptyState(t("No threads in this room yet."), size = EmptySize.Page, icon = Drawing.Chat)
            }
            // Each a row of three lines, as the lists of people and rooms have their rows: the
            // picture and name of who began it, what they said, and how many answered it, the
            // latest of them where that can be read.
            else -> items(shown, key = { it.rootEventId }) { thread ->
                val sender = thread.sender.displayName ?: localpart(thread.sender.userId)
                val latest = thread.latestText?.let { text ->
                    val by = thread.latestSender?.let { it.displayName ?: localpart(it.userId) }
                    if (by != null) "$by: ${oneLine(text)}" else oneLine(text)
                }
                ListRow(
                    sender,
                    moving(settled).testTag("room-thread"),
                    supporting = oneLine(thread.text),
                    thirdLine = listOfNotNull(
                        if (thread.replies == 1u) t("1 reply") else t("{n} replies", "n" to thread.replies),
                        latest,
                    ).joinToString(" · "),
                    leading = Leading.Picture(client, thread.sender.userId, thread.sender.avatarUrl, sender),
                    preview = true,
                    onClickLabel = t("Open the thread"),
                    onClick = { onThread(thread.rootEventId) },
                )
            }
        }
    }
}

/**
 * Every picture, video, sound and file sent into the room, latest first, as the core finds
 * them: a page of history at a time, and further back when asked. By the month they were sent
 * in; all of them in a list, or the pictures and videos alone in a grid. A picture or a video
 * is looked at by itself, anything else kept; each leads to its message as well.
 */
@Composable
private fun RoomFiles(
    client: Client,
    room: RoomSummary,
    modifier: Modifier,
    onJump: (String) -> Unit,
    told: MutableState<Told?>,
    forwards: FileForwards,
    /** The conversation as opened at the messages that [forwards] names. */
    around: Map<String, OpenTimeline>,
    /** Where a forward goes on, as long as the room's info is there. */
    forwarding: CoroutineScope,
) {
    var files by remember(client, room.id) { mutableStateOf<List<RoomFile>?>(null) }
    var more by remember(client, room.id) { mutableStateOf<String?>(null) }
    var busy by remember(client, room.id) { mutableStateOf(false) }
    var problem by remember(client, room.id) { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun load(from: String?) {
        busy = true
        problem = null
        scope.launch {
            try {
                val found = client.roomFiles(room.id, from)
                files = if (from == null) found.files else files.orEmpty() + found.files
                more = found.more
            } catch (e: ClientException) {
                problem = e.message
            }
            busy = false
        }
    }
    LaunchedEffect(client, room.id) { load(null) }
    var viewing by remember(client, room.id) { mutableStateOf<String?>(null) }
    val rules = LocalPictureRules.current
    val me = remember(client) { client.userId() }
    // Others' pictures that wait to be asked for (PictureRules.kt) are listed without their
    // small picture until asked for, here or in the conversation (one list for the account); a
    // touch on one is the asking, and then it shows here and there, as on the web and iOS.
    val asked = LocalMediaAsked.current
    fun waits(file: RoomFile) =
        asked[(file.body as? EventBody.Media)?.source.orEmpty()] != true && mediaHidden(rules, room.isPublic, file.sender.userId == me)
    // The choice of when pictures show, offered by the latest picture or video listed that
    // waits, until it is made (MediaOffer.kt), as in the conversation.
    val offerBy = if (mediaOffered()) files?.firstOrNull { it.lookedAt && waits(it) }?.id else null
    // (Said at the foot: the head of the list, where [problem] stands, can be out of sight.)
    val failed = { words: String -> told.value = Told(words, failed = true) }
    val save = rememberSaver(client) { failed(it) }
    val share = rememberSharer(client) { failed(it) }
    val shown = files
    var mediaOnly by rememberSaveable(room.id) { mutableStateOf(false) }
    // Each month once, over all that was found, also where a message reached the server late;
    // within it, as the server has them.
    val locale = Language.locale
    val zone = TimeZone.getDefault()
    val months = remember(shown, mediaOnly, locale, zone) {
        val month = SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "yMMMM"), locale).apply { timeZone = zone }
        shown.orEmpty().filter { !mediaOnly || it.lookedAt }.groupBy { month.format(Date(it.timestamp.toLong())) }
    }
    // Once the first files are there, those from further back come in sight.
    val settled = filled(months.isNotEmpty())
    fun open(file: RoomFile) {
        val media = file.body as? EventBody.Media ?: return
        if (file.lookedAt) {
            asked[media.source] = true
            viewing = file.id
        } else {
            save(media)
        }
    }
    val across: LazyGridItemSpanScope.() -> GridItemSpan = { GridItemSpan(maxLineSpan) }
    LazyVerticalGrid(
        columns = if (mediaOnly) GridCells.Adaptive(96.dp) else GridCells.Fixed(1),
        modifier = modifier.fillMaxSize().testTag("room-files"),
        contentPadding = PaddingValues(top = Space.xs, bottom = Space.xl),
    ) {
        // (It goes up with the files, so that its words have room at large text.)
        item(key = "which", span = across) {
            Segmented(
                mediaOnly,
                listOf(false to t("All"), true to t("Pictures and videos")),
                { mediaOnly = it },
                Modifier.padding(horizontal = Space.l),
                label = t("Files"),
                tag = { if (it) "files-media" else "files-all" },
                wrapLabels = true,
            )
        }
        problem?.let {
            item(span = across) {
                // (What could not be fetched at first is fetched again; further back, from where it was.)
                ErrorText(
                    it,
                    Modifier.padding(start = Space.l, end = Space.s, top = Space.s, bottom = Space.s),
                    urgent = true,
                    onRetry = { load(if (shown == null) null else more) }.takeIf { !busy && (shown == null || more != null) },
                )
            }
        }
        if (shown == null && problem == null) {
            item(span = across) {
                Column {
                    // (The first month's place, so that the rows do not move as they come.)
                    SectionHeader(" ", Modifier.clearAndSetSemantics {})
                    LoadingRows(RowShape.Thumbnail, LIST_WAITING, t("Looking for files…"))
                }
            }
        }
        if (shown != null && months.isEmpty()) {
            item(span = across) {
                EmptyState(
                    when {
                        shown.isEmpty() && more == null -> t("Nothing has been shared here yet.")
                        mediaOnly -> t("No pictures or videos among the latest messages.")
                        else -> t("No files among the latest messages.")
                    },
                    size = EmptySize.Page,
                    icon = if (mediaOnly) Drawing.Photo else Drawing.File,
                    action = more?.let { from -> (if (busy) t("Looking…") else t("Look further back")) to { if (!busy) load(from) } },
                )
            }
        }
        for ((month, sent) in months) {
            item(key = "month $month", span = across) { SectionHeader(month, moving(settled).testTag("files-month")) }
            for (file in sent) {
                item(key = file.id) {
                    if (mediaOnly) {
                        FileTile(client, file, moving(settled), hidden = waits(file), onJump = { onJump(file.eventId) }) { open(file) }
                    } else {
                        Column(moving(settled)) {
                            FileRow(client, file, Modifier, hidden = waits(file), onOpen = { open(file) }, onJump = { onJump(file.eventId) })
                            // Under what waits, within the list's edges.
                            if (file.id == offerBy) MediaOffer(client, Modifier.padding(horizontal = Space.l, vertical = Space.xs))
                        }
                    }
                }
                // (Among the squares, on a row of its own under the one that waits.)
                if (mediaOnly && file.id == offerBy) {
                    item(key = "offer", span = across) { MediaOffer(client, moving(settled).padding(horizontal = Space.l, vertical = Space.xs)) }
                }
            }
        }
        if (months.isNotEmpty() && more != null) {
            item(span = across) {
                TextButton(onClick = { load(more) }, enabled = !busy, modifier = Modifier.padding(horizontal = Space.m).testTag("files-further")) {
                    Text(if (busy) t("Looking…") else t("Look further back"))
                }
            }
        }
    }
    // Back from one by itself leads to the files, which are the room's.
    val backTo = room.name.ifEmpty { t("Unnamed room") }
    DisposableEffect(forwards) { onDispose { forwards.inspecting = null } }
    viewing?.let { opened ->
        // Files are listed newest first. A left swipe still goes towards newer messages, and through
        // several of one message in the order they were sent in.
        val entries = remember(shown, rules, room.isPublic, me, opened, asked.toMap()) {
            shown.orEmpty().groupBy { it.eventId }.values.reversed().flatten().mapNotNull { file ->
                val media = file.body as? EventBody.Media ?: return@mapNotNull null
                if (!file.lookedAt || file.id != opened && waits(file)) return@mapNotNull null
                viewed(file, media)
            }
        }
        MediaViewer(
            client, room.id, entries, opened, backTo, share, save, forwards.inspecting?.let { around[it] },
            inspect = { forwards.inspecting = it },
            onShow = onJump,
            onForward = { item, file, to ->
                val event = item.eventId
                val timeline = event?.let { around[it]?.timeline }
                if (event != null && timeline != null) {
                    forwards.going.add(event)
                    forwardMessages(
                        client, timeline, listOf(file), to, forwarding, told,
                        onSummary = { forwards.sending = event to it },
                        onFinished = { forwards.going.remove(event) },
                    )
                }
            },
            onProblem = failed,
            told = told,
        ) {
            viewing = null
            forwards.inspecting = null
        }
    }
}

/** What is done to messages from the room's files: the one the viewer's menu is about, those on their way to other rooms, and how one went to several. */
private class FileForwards {
    var inspecting by mutableStateOf<String?>(null)
    val going = mutableStateListOf<String>()
    var sending by mutableStateOf<Pair<String, SendingTo>?>(null)
}

/** [file] as the viewer has it, and its details. */
private fun viewed(file: RoomFile, media: EventBody.Media) =
    Viewed(
        file.id, file.eventId, media, fileTitle(media, file.words), file.sender.displayName ?: localpart(file.sender.userId), file.timestamp.toLong(),
        caption = if (media.text.isNotEmpty()) fileTitle(media, file.words) else file.together?.let(::oneLine),
    )

/** How many lines of a long topic the room's info shows until "Show more" is touched. */
private const val TOPIC_LINES = 3

/**
 * The room's topic under its name: a long one folded to its first lines, with the way to the
 * rest and back under it, as Element X has it. One that fits shows whole, with no way.
 */
@Composable
internal fun FoldedTopic(topic: String) {
    var unfolded by rememberSaveable(topic) { mutableStateOf(false) }
    // Whether it is longer than the lines it is folded to: known once it was laid out folded.
    var long by remember(topic) { mutableStateOf(false) }
    Text(
        // (The addresses in it are links, as in a message.)
        linked(topic),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
        maxLines = if (unfolded) Int.MAX_VALUE else TOPIC_LINES,
        overflow = TextOverflow.Ellipsis,
        onTextLayout = { if (!unfolded) long = it.hasVisualOverflow },
        modifier = Modifier.testTag("info-topic"),
    )
    if (long) {
        TextButton(onClick = { unfolded = !unfolded }, modifier = Modifier.testTag("topic-fold")) {
            Text(if (unfolded) t("Show less") else t("Show more"))
        }
    }
}

/**
 * The polls asked in the room, as Element X lists them: those still open, then those that have
 * ended, each the latest first, with who asked and when; a touch goes to the poll in the
 * conversation. As the files are found: a page of history at a time, and further back when
 * asked, with a way to that at the end while there is more.
 */
@Composable
private fun RoomPolls(client: Client, room: RoomSummary, modifier: Modifier, onJump: (String) -> Unit) {
    var polls by remember(client, room.id) { mutableStateOf<List<RoomPoll>?>(null) }
    var more by remember(client, room.id) { mutableStateOf<String?>(null) }
    var busy by remember(client, room.id) { mutableStateOf(false) }
    var problem by remember(client, room.id) { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun load(from: String?) {
        busy = true
        problem = null
        scope.launch {
            try {
                val found = client.roomPolls(room.id, from)
                polls = if (from == null) found.polls else polls.orEmpty() + found.polls
                more = found.more
            } catch (e: ClientException) {
                problem = e.message
            }
            busy = false
        }
    }
    LaunchedEffect(client, room.id) { load(null) }
    val context = LocalContext.current
    val shown = polls
    // Once the first polls are there, those from further back come in sight.
    val settled = filled(!shown.isNullOrEmpty())
    val (ended, ongoing) = shown.orEmpty().partition { it.ended }
    PageList(modifier.fillMaxSize().background(MaterialTheme.colorScheme.background), top = Space.xs) {
        problem?.let {
            item {
                // (What could not be fetched at first is fetched again; further back, from where it was.)
                ErrorText(
                    it,
                    Modifier.padding(start = Space.l, end = Space.s, top = Space.s, bottom = Space.s),
                    urgent = true,
                    onRetry = { load(if (shown == null) null else more) }.takeIf { !busy && (shown == null || more != null) },
                )
            }
        }
        if (shown == null && problem == null) {
            item { LoadingRows(RowShape.TwoLine, LIST_WAITING, t("Looking for polls…")) }
        }
        if (shown != null && shown.isEmpty()) {
            item {
                EmptyState(
                    if (more != null) t("No polls among the latest messages.") else t("No polls in this room yet."),
                    size = EmptySize.Page,
                    icon = Drawing.Poll,
                    action = more?.let { from -> (if (busy) t("Looking…") else t("Look further back")) to { if (!busy) load(from) } },
                )
            }
        }
        for ((group, inIt) in listOf(t("Ongoing") to ongoing, t("Ended") to ended)) {
            if (inIt.isEmpty()) continue
            item(key = "group $group") { SectionHeader(group, moving(settled), count = inIt.size) }
            items(inIt, key = { it.eventId }) { poll ->
                val sender = poll.sender.displayName ?: localpart(poll.sender.userId)
                ListRow(
                    poll.question,
                    moving(settled).testTag("room-poll"),
                    supporting = "$sender · ${dayLabel(context, poll.timestamp.toLong())}",
                    leading = Leading.Icon(Drawing.Poll),
                    onClickLabel = t("Show in conversation"),
                    onClick = { onJump(poll.eventId) },
                )
            }
        }
        if (!shown.isNullOrEmpty() && more != null) {
            item {
                TextButton(onClick = { load(more) }, enabled = !busy, modifier = Modifier.padding(horizontal = Space.m).testTag("polls-further")) {
                    Text(if (busy) t("Looking…") else t("Look further back"))
                }
            }
        }
    }
}

/** How many placeholder rows stand for a list of a room's (threads, files) while it comes. */
private const val LIST_WAITING = 3

/** How many placeholder rows stand for a room's people at most: what a screen holds. */
private const val PEOPLE_WAITING = 8

/** Whether it is looked at by itself: a picture or a video. */
private val RoomFile.lookedAt: Boolean
    get() = (body as? EventBody.Media)?.media.let { it == MediaKind.IMAGE || it == MediaKind.VIDEO }

/**
 * What a file shows of itself, in its row and as a square: its small picture, or a drawing of
 * what it is; and nothing of what waits to be asked for ([hidden]).
 */
@Composable
private fun FilePreview(client: Client, body: EventBody.Media, hidden: Boolean, square: Boolean = false) {
    val small = if (hidden) null else body.thumbnail ?: body.source.takeIf { body.media == MediaKind.IMAGE }
    // (An SVG drawing without a small version is drawn here: [Svg].)
    val drawing = body.mime.takeIf { small == body.source }
    val picture = small?.let { source ->
        key(client, source) {
            produceState(Pictures.mediaAtHand(source, drawing)) {
                if (value == null) value = Pictures.media(client, source, mime = drawing)
            }.value
        }
    }
    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
        if (picture != null) {
            Image(picture, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.matchParentSize().testTag("file-thumbnail"))
        }
        if (square && body.media == MediaKind.VIDEO && !hidden) {
            Icon(
                Drawing.Play.image,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.inverseOnSurface,
                modifier = Modifier.background(MaterialTheme.colorScheme.inverseSurface, CircleShape).padding(Space.s).size(24.dp),
            )
        } else if (picture == null) {
            val mark = when {
                body.media == MediaKind.AUDIO -> Drawing.Speaker
                square && hidden -> Drawing.EyeOff
                square -> Drawing.Photo
                else -> Drawing.File
            }
            Icon(mark.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
        }
    }
}

/** A picture or video of the room as a square among the others; held, its details and the way to its message ([onJump]), as on iOS. */
@Composable
private fun FileTile(client: Client, file: RoomFile, modifier: Modifier, hidden: Boolean, onJump: () -> Unit, onOpen: () -> Unit) {
    val body = file.body as? EventBody.Media ?: return
    var menu by remember { mutableStateOf(false) }
    var detailing by remember { mutableStateOf(false) }
    val video = body.media == MediaKind.VIDEO
    val name = when {
        hidden && video -> t("Show video: {label}", "label" to body.filename)
        hidden -> t("Show picture: {label}", "label" to body.filename)
        video -> t("Video: {name}", "name" to body.filename)
        else -> t("Picture: {name}", "name" to body.filename)
    }
    val sender = file.sender.displayName ?: localpart(file.sender.userId)
    val day = dayLabel(LocalContext.current, file.timestamp.toLong())
    Box(
        modifier
            .padding(Space.xxs)
            .aspectRatio(1f)
            .clip(RoundedCornerShape(Radius.xs))
            .combinedClickable(
                role = androidx.compose.ui.semantics.Role.Button,
                onClickLabel = if (video) t("Play") else t("Look at it by itself"),
                onLongClickLabel = t("More"),
                onLongClick = { menu = true },
                onClick = onOpen,
            )
            .semantics { contentDescription = "$name · $sender · $day" }
            .testTag("file-tile"),
    ) {
        FilePreview(client, body, hidden, square = true)
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, modifier = Modifier.testTag("file-menu")) {
            DropdownMenuItem(
                text = { Text(t("Details")) },
                leadingIcon = { Icon(Drawing.Info.image, null) },
                onClick = {
                    menu = false
                    detailing = true
                },
            )
            DropdownMenuItem(
                text = { Text(t("Show in conversation")) },
                leadingIcon = { Icon(Drawing.Chat.image, null) },
                onClick = {
                    menu = false
                    onJump()
                },
            )
        }
    }
    if (detailing) FileDetails(viewed(file, body), onDismiss = { detailing = false })
}

/** One file of the room: a small picture of it or a drawing, its name, and what else is known. */
@Composable
private fun FileRow(client: Client, file: RoomFile, modifier: Modifier, hidden: Boolean, onOpen: () -> Unit, onJump: () -> Unit) {
    val body = file.body as? EventBody.Media ?: return
    val context = LocalContext.current
    val sender = file.sender.displayName ?: localpart(file.sender.userId)
    val kind = when (body.media) {
        MediaKind.IMAGE -> t("Picture")
        MediaKind.VIDEO -> t("Video")
        MediaKind.AUDIO -> if (body.voice) t("Voice message") else t("Sound")
        MediaKind.FILE -> t("File")
    }
    val size = body.size?.let { ", ${fileSize(it.toLong())}" }.orEmpty()
    // A row of two lines with a small picture of it, as a list's rows are: what it is called, and
    // what else is known of it; at its end the way to its message.
    ListRow(
        body.filename,
        modifier.testTag("room-file"),
        supporting = "$kind$size · $sender · ${dayLabel(context, file.timestamp.toLong())}",
        leading = Leading.Thumbnail { FilePreview(client, body, hidden) },
        trailing = Trailing.Control { DrawnButton(Drawing.Chat, t("Show in conversation"), onClick = onJump) },
        onClickLabel = if (file.lookedAt) t("Look at it by itself") else t("Save"),
        onClick = onOpen,
    )
}

/**
 * What is said once someone was reported: done, or that the server takes no reports of people
 * (older than Matrix 1.14), with what to do instead. As on the web and iOS.
 */
fun reportedWords(taken: Boolean): String =
    if (taken) t("Reported.") else t("Your server does not take reports of people. Report one of their messages instead.")
