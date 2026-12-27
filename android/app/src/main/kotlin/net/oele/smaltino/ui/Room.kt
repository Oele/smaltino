package net.oele.smaltino.ui

import android.icu.text.BreakIterator
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.foundation.text.input.OutputTransformation
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.layout
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.ImageBitmap
import android.graphics.BitmapFactory
import net.oele.smaltino.Built
import net.oele.smaltino.FreshPhoto
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.Calls
import net.oele.smaltino.t
import net.oele.smaltino.Laid
import net.oele.smaltino.Shared
import net.oele.smaltino.Sharing
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.RoomListListener
import android.graphics.drawable.Drawable
import android.Manifest
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.PickVisualMediaRequest
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.material3.ripple
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.addOutline
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.delete
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.border
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.BoxWithConstraints
import net.oele.smaltino.core.RoomPreview
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Badge
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Checkbox
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.ScrollState
import kotlin.math.roundToInt
import android.content.ActivityNotFoundException
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.semantics.heading
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.OutlinedButton
import androidx.compose.ui.semantics.onClick
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.DatePicker
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Stable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import java.io.IOException
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.launch
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.foundation.layout.Spacer
import androidx.compose.material3.Surface
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.graphicsLayer
import android.os.SystemClock
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.zIndex
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import androidx.lifecycle.compose.LifecycleEventEffect
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.PinChangesListener
import net.oele.smaltino.PinVisibilityListener
import net.oele.smaltino.RoomDetailsListener
import net.oele.smaltino.Timeline
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.PackImage
import net.oele.smaltino.core.CallStanding
import net.oele.smaltino.core.BundledPreview
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.LinkPreview
import net.oele.smaltino.core.OutgoingPreview
import net.oele.smaltino.firstLink
import net.oele.smaltino.core.ForwardedFrom
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.Member
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.Mention
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.Reaction
import net.oele.smaltino.core.Reader
import net.oele.smaltino.core.ReplyPreview
import net.oele.smaltino.core.CommandHelp
import net.oele.smaltino.core.Commanded
import net.oele.smaltino.core.RoomDetails
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.NotSent
import net.oele.smaltino.core.SendState
import net.oele.smaltino.core.SyncState
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.core.SentTo
import net.oele.smaltino.SentToListener
import net.oele.smaltino.onMain

/** How many older messages are asked for at a time. */
private const val OLDER = 30

/**
 * How long after a load of older messages failed it is tried again by itself; after each
 * failure in a row twice as long, up to the most (as on the web).
 */
private const val OLDER_AGAIN_AFTER = 1000L
private const val OLDER_AGAIN_AT_MOST = 15_000L

/** How long what a page of older messages brought is given to show before the next is asked for. */
private const val OLDER_SHOWS_WITHIN = 300L

/** How long what a run of changes holds is waited for as it opens or closes (milliseconds). */
private const val LAID_OUT_WITHIN = 1_000L

/** Messages by one person this close together are shown as one group. */
private const val GROUP_WITHIN = 5 * 60 * 1000L

/** One room: its header, and below it the conversation, or the invitation to it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomScreen(
    client: Client,
    room: RoomSummary,
    sync: SyncState,
    /** Whether the app is catching up with the server, as `Account.catchingUp` says it. */
    catchingUp: Boolean,
    /** The message a search, a link or a file led here for, by its event ID. */
    sought: String?,
    /** How many times a message was asked for from outside: the same one again is gone to again. */
    seeks: Int = 0,
    onBack: () -> Unit,
    /** Opens the room's info: its name, picture and the line under them lead there. */
    onDetails: () -> Unit,
    /** Opens a page of the room's info ("people", "settings"): the lock's sheet leads there (RoomLock.kt). */
    onDetailsPage: (String) -> Unit = { onDetails() },
    onSearch: () -> Unit,
    /** Called to go to another room, such as the conversation with someone looked at here. */
    onOpenRoom: (String) -> Unit,
    /** Called when someone was asked to verify, which the settings then follow. */
    onVerifying: () -> Unit,
    /** A thread asked for from elsewhere (the room's info), by the message it hangs under. */
    threadAsked: String? = null,
    /** Called once that thread is open. */
    onThreadOpened: () -> Unit = {},
    /** Whether what the room keeps pinned was asked for from elsewhere (the room's info). */
    pinnedAsked: Boolean = false,
    /** Called once that list is shown. */
    onPinnedOpened: () -> Unit = {},
    /**
     * Whether its bar has the way back to the rooms: not beside the list on a wide window,
     * where the list is in sight (as on the web), or the way to show it where it is hidden
     * there. [onBack] is still where the room is left.
     */
    backToRooms: Boolean = true,
    /**
     * What the list says over itself about the account ([ListNotices]): over the conversation,
     * under the connection and a call elsewhere, where the list beside it is compact or hidden
     * ([listFoldedAway]), as on the web; and in a narrow window, of that only who asks to verify.
     */
    listNotices: @Composable () -> Unit = {},
) {
    // The call this app is in, if any, and the way into this room's.
    val anyCall by Calls.state.collectAsStateWithLifecycle()
    val call = anyCall?.takeIf { it.account == client.userId() }
    val joinCall = rememberCallJoining(client, room, answerHere = true)
    // Someone looked at closely, after a touch on their name.
    var person by remember(room.id) { mutableStateOf<String?>(null) }
    // What is asked about them at once, from their menu in the conversation (PersonMenu.kt).
    var personAsk by remember(room.id) { mutableStateOf<String?>(null) }
    val personScope = rememberCoroutineScope()
    // Every command there is, while it is shown after "/help".
    var help by remember(room.id) { mutableStateOf<List<CommandHelp>?>(null) }
    // The thread that is open in place of the conversation, by the event ID of the
    // message it hangs under. Back leads from it to the conversation again.
    var thread by rememberSaveable(room.id) { mutableStateOf<String?>(null) }
    // What was done, said for a moment over the foot of the conversation, which does not move
    // for it (Toast.kt): kept here, as the closer look at someone says things there too.
    val told = remember(client, room.id, thread) { mutableStateOf<Told?>(null) }
    // What went wrong with someone or with a pinned message, said there too (design step 7: a
    // failed action in the conversation is said by the toast, which moves nothing).
    fun failed(words: String?) {
        told.value = Told(words ?: t("That did not work."), failed = true)
    }
    BackHandler(enabled = thread != null) { thread = null }
    LaunchedEffect(threadAsked) {
        if (threadAsked != null) {
            thread = threadAsked
            onThreadOpened()
        }
    }
    // Pins are refreshed when something happens in the room, or when their list opens; and
    // changed one at a time (Pinning.kt).
    val pinScope = rememberCoroutineScope()
    val pinning = remember(client, room.id) { Pinning(client, room.id, pinScope) }
    val pins = pinning.pins
    var showPinned by remember(room.id) { mutableStateOf(false) }
    // Which of them the bar shows, counted in touches on it: kept over a look at a thread and
    // as one of them is corrected; from the one pinned last again where others are pinned.
    val pinIds = pins?.messages.orEmpty().map { it.eventId }
    var pinStep by remember(client, room.id, pinIds) { mutableIntStateOf(0) }
    LaunchedEffect(pinnedAsked) {
        if (pinnedAsked) {
            showPinned = true
            onPinnedOpened()
        }
    }
    // Who has read a message, listed: asked for by a touch on their pictures under it.
    var readers by remember(room.id) { mutableStateOf<List<Reader>?>(null) }
    // And who gave which reaction to one: asked for by a long press on a reaction.
    var reactions by remember(room.id) { mutableStateOf<List<Reaction>?>(null) }
    // A pin or a reply quote can be opened repeatedly. A new search or link supersedes it.
    var selectedEvent by remember(room.id, seeks) { mutableStateOf<String?>(null) }
    var roomSeeks by remember(room.id) { mutableStateOf(0) }
    val goToMessage: (String) -> Unit = { eventId ->
        selectedEvent = eventId
        roomSeeks++
    }
    // Ignoring someone changes the pins too, also those too far back to be in the conversation,
    // and nothing need happen in the room for it. They are first asked once this is followed.
    LaunchedEffect(pinning) {
        val subscription = client.subscribePinVisibility(
            object : PinVisibilityListener {
                override fun onUpdate(revision: UInt) = onMain {
                    if (isActive) pinning.see(revision)
                }
            },
        )
        try {
            awaitCancellation()
        } finally {
            subscription.cancel()
        }
    }
    // So does what happens to a pinned message far above what the conversation holds: deleted or
    // corrected there, nothing new is said in the room. (What was shown stays until the answer.)
    var pinChanges by remember(pinning) { mutableStateOf(0u) }
    LaunchedEffect(pinning, room.membership) {
        if (room.membership != Membership.JOINED) return@LaunchedEffect
        val subscription = try {
            client.subscribePinChanges(
                room.id,
                object : PinChangesListener {
                    override fun onChange(number: UInt) = onMain {
                        if (isActive) pinChanges = number
                    }
                },
            )
        } catch (_: ClientException) {
            return@LaunchedEffect
        }
        try {
            awaitCancellation()
        } finally {
            subscription.cancel()
        }
    }
    LaunchedEffect(pinning, pinning.visibility, pinChanges, room.latest?.timestamp, showPinned, room.membership) {
        if (pinning.visibility != null && room.membership == Membership.JOINED) pinning.read()
    }
    // A refusal to change the pins is said where the user is when it comes: over their list
    // while it is open (the conversation's toast is behind it), and it goes with the list;
    // else over the conversation. As on iOS.
    val toldOnPins = remember(room.id) { mutableStateOf<Told?>(null) }
    LaunchedEffect(showPinned) { if (!showPinned) toldOnPins.value = null }
    SideEffect {
        pinning.refused = { words -> if (showPinned) toldOnPins.value = Told(words, failed = true) else failed(words) }
    }
    val wanted = selectedEvent ?: sought
    // (Each time it is asked for, also the same one again.)
    val asks = seeks + roomSeeks
    var soughtHere by remember(room.id, wanted, asks) { mutableStateOf<String?>(null) }
    var soughtInThread by remember(room.id, wanted, asks) { mutableStateOf<String?>(null) }
    // A message in a thread is marked there, and the conversation goes to its root.
    LaunchedEffect(room.id, wanted, asks) {
        if (wanted == null) return@LaunchedEffect
        val under = try {
            client.threadOf(room.id, wanted)
        } catch (_: ClientException) {
            null
        }
        if (under != null && under != wanted) {
            soughtInThread = wanted
            soughtHere = under
            thread = under
        } else {
            soughtHere = wanted
            if (selectedEvent != null) thread = null
        }
    }
    val name = room.name.ifEmpty { t("Unnamed room") }
    val joined = room.membership == Membership.JOINED
    // At an accessibility size of text (LargeText.kt) the bar is one row, as at the usual sizes
    // (the owner's choice, 2026-12-11; as the web and iOS have it): the way back, the room's
    // picture, its name on one line, cut short where it is long, and "More", a menu of the bar's
    // buttons and the room's info (RoomBar.kt); the line under the name left out. (Its name and
    // the line under it stood in a band of their own under the bar, where they wrapped: bar and
    // band took a third of the screen.)
    val large = largeText
    val title: @Composable () -> Unit = {
        if (thread != null) {
            Column {
                Text(t("Thread"), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (!large) {
                    Text(
                        name,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        } else Row(
            // The name, the picture and the line under them are one button to the
            // room's info, for those in it, as in Element X, WhatsApp and Signal;
            // its people are a row there.
            Modifier
                .clip(RoundedCornerShape(Radius.s))
                .then(
                    if (joined) {
                        Modifier.clickable(onClickLabel = t("Show the room info"), role = Role.Button, onClick = onDetails).testTag("room-title")
                    } else {
                        Modifier
                    },
                ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.m),
        ) {
            // An invitation's picture is someone else's choice (PictureRules.kt).
            val picture = if (room.membership == Membership.INVITED && !LocalPictureRules.current.invitePictures) null else room.avatarUrl
            Avatar(client, room.pictureId, picture, name, 32.dp)
            Column(Modifier.widthIn(min = TITLE_WORDS_LEAST)) {
                // Whether it is encrypted: a lock before the name, as a browser's
                // before an address, that shows what that means (RoomLock.kt). (The
                // gap after it is the name's, so that a touch there is the title's.)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (joined) RoomLock(client, room, onPeople = { onDetailsPage("people") }, onSettings = { onDetailsPage("settings") })
                    Text(
                        name,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false).then(
                            if (joined) Modifier.besideTheLock().padding(start = Space.xs) else Modifier,
                        ),
                    )
                    // The other one of a conversation of two is verified: a check after their name.
                    if (otherVerified(client, room)) {
                        Icon(
                            Drawing.Verified.image,
                            contentDescription = t("Verified"),
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.padding(start = Space.xs).size(16.dp).testTag("name-verified"),
                        )
                    }
                }
                // "Not encrypted" first, where that is worth a word, as "Not secure"
                // in an address bar.
                val warning = t("Not encrypted").takeIf { warnsUnencrypted(room) }
                // In a conversation with one other person: whether they are online. (Not at an
                // accessibility size of text, where the bar is one row.)
                if (joined && room.isDirect && !large) {
                    // Their status first, then whether they are online.
                    val status = statusLine(statusOf(client, room.directWith))
                    val presence = presenceLine(LocalContext.current, presenceOf(client, room.directWith))
                    listOfNotNull(warning, status, presence).joinToString(" · ").ifEmpty { null }?.let {
                        Text(
                            it,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            modifier = Modifier.besideTheLock().semantics { liveRegion = LiveRegionMode.Polite },
                        )
                    }
                }
                if (joined && !room.isDirect && !large) {
                    val people = if (room.memberCount == 1uL) t("Only you") else t("{n} people", "n" to room.memberCount)
                    Text(
                        listOfNotNull(warning, people, room.topic?.takeIf(String::isNotBlank)).joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.besideTheLock(),
                    )
                }
            }
        }
    }
    // The calls the room offers, in the bar over the conversation and from the word of a call in it.
    val calls = if (joined && thread == null && call?.roomId != room.id && joinCall != null) {
        roomCallActions(client, room, joinCall) { failed(t("Android has not allowed it.")) }
    } else emptyList()
    Scaffold(
        topBar = {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val barWidth = maxWidth
                TopAppBar(
                    navigationIcon = {
                        if (thread != null) {
                            DrawnButton(Drawing.Back, t("Back to the conversation"), onClick = { thread = null })
                        } else if (backToRooms) {
                            DrawnButton(Drawing.Back, t("Back to rooms"), onClick = onBack)
                        } else {
                            // Beside a list that was hidden: the way to show it (Panes.kt).
                            ShowTheList()
                        }
                    },
                    title = { title() },
                    actions = {
                        val kept = pins?.messages?.size ?: 0
                        val here = joined && thread == null
                        val parental = LocalParentalLock.current
                        RoomBarActions(
                            listOfNotNull(
                                BarAction(
                                    Drawing.Pin,
                                    if (kept == 1) t("1 pinned message") else t("{n} pinned messages", "n" to kept),
                                    tag = "pins",
                                    onClick = { showPinned = true },
                                ).takeIf { here && kept > 0 },
                                // A call: begun here if there is none (in a conversation of two by
                                // voice or by video), joined if there is. Not offered while in it.
                                *calls.map { action ->
                                    BarAction(
                                        action.drawing, action.label, tag = action.tag,
                                        buttonTag = if (action.tag == "call") "call-start" else action.tag,
                                        onClick = action.start,
                                    )
                                }.toTypedArray(),
                                // (Beside the list, whose own "Search" is then in sight too, it says of what.)
                                BarAction(
                                    Drawing.Search,
                                    if (wideWindow()) t("Search this conversation") else t("Search"),
                                    tag = "search",
                                    onClick = onSearch,
                                ).takeIf { here && !parental },
                            ),
                            large = large,
                            width = barWidth,
                            info = onDetails.takeIf { here },
                        )
                    },
                )
            }
        },
    ) { inner ->
        Column(Modifier.fillMaxSize().padding(inner).consumeWindowInsets(inner)) {
            ConnectionNotice(sync, catchingUp)
            // The call this app is in: here, with what is shown in it; or elsewhere, and
            // then a touch leads to where it is.
            // (Each a band: it opens out as it comes, and folds away as it goes.)
            val inCall = call
            val callScreen by Calls.screen.collectAsStateWithLifecycle()
            val here = inCall?.takeIf { it.roomId == room.id }
            // (Nothing while the call has the whole screen, over this one.)
            BandOf(here?.takeIf { !callScreen }) { going -> CallBar(client, going, room.inCall) }
            if (here != null && !callScreen) CallStage(here, room.inCall)
            BandOf(inCall?.takeIf { !callScreen && it.roomId != room.id }) { going ->
                CallBar(client, going, emptyList(), elsewhere = true, onOpen = { onOpenRoom(going.roomId) })
            }
            // Where the list is compact, hidden or out of sight, what it would say over itself.
            listNotices()
            // Who is in a call here, if anyone is, and the way into it.
            BandOf(inCallLine(room.inCall, client.userId())?.takeIf { here == null }) { line ->
                Banner(
                    Tone.Info,
                    line,
                    Modifier.testTag("call-bar"),
                    icon = Drawing.Call,
                    actions = if (joinCall != null) listOf(BannerAction(t("Join the call"), joinCall, main = true, tag = "call-join")) else emptyList(),
                )
            }
            if (room.membership == Membership.KNOCKED) {
                AskedToJoin(client, room, onWithdrawn = onBack)
            } else if (room.membership == Membership.INVITED) {
                key(client, room.id) { Invitation(client, room, onDeclined = onBack) }
            } else {
                // Those asking to join, for those who may let them in; the way back to the
                // room this one replaced.
                if (thread == null) {
                    JoinRequestsBar(client, room.id)
                    SharingHereBar(client, room.id)
                    BandOf(room.replaces) { older -> ContinuesBar { onOpenRoom(older) } }
                    // (Of this room: another's do not fold away over it.)
                    key(client, room.id) {
                        BandOf(pins?.takeIf { joined && pinsToShow(it).isNotEmpty() }) { kept ->
                            PinnedBar(
                                kept,
                                pinStep,
                                onOpen = { event ->
                                    goToMessage(event)
                                    pinStep++
                                },
                                onViewAll = { showPinned = true },
                            )
                        }
                    }
                }
                val people = roomPeople(client, room.id)
                CompositionLocalProvider(
                    LocalRoomId provides room.id,
                    LocalGoToMessage provides goToMessage,
                    // The way into the room's call from the word of one that goes on, as the
                    // bar over the conversation has it: not while this app is in it.
                    LocalCallJoin provides joinCall.takeIf { thread == null && call?.roomId != room.id },
                    // And to call back from the word of one nobody answered.
                    LocalCallBack provides calls.firstOrNull()?.start.takeIf { room.inCall.isEmpty() },
                    LocalInRoom provides joined,
                    LocalRoomSealed provides room.isEncrypted,
                    LocalRoomPublic provides room.isPublic,
                    LocalAloneWith provides room.aloneWith,
                    LocalReadersList provides { readers = it },
                    LocalReactionsList provides { reactions = it },
                    LocalPeople provides people,
                    LocalRoomName provides name,
                    LocalPersonWays provides PersonWays(
                        show = { who, ask ->
                            personAsk = ask
                            person = who
                        },
                        run = { call ->
                            personScope.launch {
                                try {
                                    call()
                                } catch (e: ClientException) {
                                    failed(e.message)
                                }
                            }
                        },
                        openRoom = onOpenRoom,
                        onVerifying = onVerifying,
                        roomIsDirect = room.isDirect,
                    ),
                ) {
                    val under = thread
                    // A thread: the message it hangs under and the answers given there,
                    // with a box of its own to answer in.
                    if (under != null) {
                        key(under) {
                            Conversation(
                                client,
                                room.id,
                                sought = soughtInThread,
                                asks = asks,
                                told = told,
                                thread = under,
                                onPerson = { person = it },
                                onCommanded = {},
                                pinning = pinning,
                            )
                        }
                    } else Conversation(
                        client,
                        room.id,
                        soughtHere,
                        asks = asks,
                        told = told,
                        onPerson = { person = it },
                        onThread = { thread = it },
                        pinning = pinning,
                        replacedBy = room.replacedBy,
                        onOpenRoom = onOpenRoom,
                        onCommanded = { outcome ->
                            // "/help" lists the commands; "/part" leaves this room;
                            // "/join" and "/msg" lead to another.
                            val next = outcome.room
                            when {
                                outcome.help.isNotEmpty() -> help = outcome.help
                                next != null -> onOpenRoom(next)
                                outcome.left -> onBack()
                            }
                        },
                    )
                }
            }
        }
    }
    readers?.let { ReadersList(client, it, onPerson = { who -> person = who }, onDismiss = { readers = null }) }
    reactions?.let { ReactionsList(client, room.id, it, onPerson = { who -> person = who }, onDismiss = { reactions = null }) }
    if (showPinned) {
        // What the room keeps pinned: a touch leads to the message, wherever it is. A list to
        // look at, in a sheet as the other lists are ([ListSheet]).
        // (A refusal said over it: [toldOnPins].)
        // (Its pictures, small, are shown as those in the conversation are.)
        ListSheet(t("Pinned messages"), onDismiss = { showPinned = false }, told = toldOnPins) {
            CompositionLocalProvider(LocalRoomPublic provides room.isPublic) {
            val kept = pins
            if (kept == null) {
                LoadingInline(Modifier.padding(bottom = Space.l))
            } else if (kept.messages.isEmpty()) {
                EmptyState(t("Nothing is pinned here any more."))
            } else {
                // One unpinned goes, and the others close up, in sight.
                val settled = filled(true)
                LazyColumn(Modifier.fillMaxWidth().testTag("pinned-list"), contentPadding = PaddingValues(top = Space.xs, bottom = Space.l)) {
                    items(kept.messages, key = { it.eventId }) { pinned ->
                        // Its words in line with the title, 16 in; "Unpin" at its end. Each kept
                        // from the edge of the screen while the sheet is halfway ([keptFromEdge]).
                        Row(moving(settled).fillMaxWidth().padding(horizontal = Space.s, vertical = Space.xs), verticalAlignment = Alignment.CenterVertically) {
                            val (message, cut) = keptFromEdge(Modifier.weight(1f))
                            Row(
                                message
                                    .clip(RoundedCornerShape(Radius.s))
                                    .then(
                                        if (cut) {
                                            // (Still read as one, its words and its mark.)
                                            Modifier.semantics(mergeDescendants = true) {}
                                        } else {
                                            Modifier.clickable(onClickLabel = t("Go to the message")) {
                                                goToMessage(pinned.eventId)
                                                showPinned = false
                                            }
                                        },
                                    )
                                    .padding(horizontal = Space.s, vertical = Space.s)
                                    .testTag("pinned-message"),
                                horizontalArrangement = Arrangement.spacedBy(Space.m),
                            ) {
                                pinned.picture?.let { SmallPicture(client, it) }
                                Column {
                                // As it reads now, marked beside its sender when it was corrected,
                                // as in the conversation (where a long one is cut short, the mark stays).
                                Row(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                                    Text(pinned.sender ?: t("Someone"), style = MaterialTheme.typography.labelLarge, modifier = Modifier.alignByBaseline())
                                    if (pinned.edited) {
                                        Text(
                                            t("(edited)"),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            modifier = Modifier.alignByBaseline(),
                                        )
                                    }
                                }
                                Text(
                                    pinned.text?.let(::oneLine) ?: t("A message that cannot be fetched"),
                                    maxLines = 3,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                pinned.timestamp?.let {
                                    Text(
                                        readAt(LocalContext.current, it.toLong()),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                }
                            }
                            if (kept.mayChange) {
                                // Kept from the edge of the screen ([keptFromEdge]), and one
                                // change at a time (Pinning.changing).
                                val (unpin, unpinCut) = keptFromEdge(Modifier.testTag("pinned-unpin"))
                                TextButton(
                                    onClick = { pinning.write(pinned.eventId, false) },
                                    modifier = unpin,
                                    enabled = !unpinCut && !pinning.changing,
                                ) { Text(t("Unpin")) }
                            }
                        }
                    }
                }
            }
            }
        }
    }
    help?.let { commands ->
        // Every command, as "/help" lists them: a list to look at, in a sheet ([ListSheet]).
        ListSheet(t("Commands"), onDismiss = { help = null }) {
            LazyColumn(Modifier.fillMaxWidth().testTag("commands"), contentPadding = PaddingValues(top = Space.xs, bottom = Space.l)) {
                items(commands, key = { it.usage }) { command ->
                    Column(Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.xs)) {
                        Text(command.usage, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodyMedium)
                        Text(
                            command.does,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
    person?.let { who ->
        PersonOverlay(
            client,
            room,
            who,
            ask = personAsk,
            onDismiss = {
                person = null
                personAsk = null
            },
            onOpenRoom = onOpenRoom,
            onVerifying = onVerifying,
            onProblem = { failed(it) },
            onReported = { taken -> told.value = Told(reportedWords(taken)) },
        )
    }
}

/**
 * An invitation opened, as Element X shows one: what the room is (its picture and name, how
 * many are in it and what it is about, as its summary tells the one invited) and who invited
 * (their picture, name and Matrix ID, which a look-alike name cannot borrow), then the answers:
 * "Decline" or "Accept", the main one last, and ignoring or reporting under them. As on the web
 * and iOS.
 */
@Composable
private fun Invitation(client: Client, room: RoomSummary, onDeclined: () -> Unit) {
    var busy by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val inviter = room.inviter
    val who = inviter?.let { it.displayName ?: localpart(it.userId) }
    // Who invited, and the room's picture, are someone else's choice: shown as the user wants
    // (PictureRules.kt).
    val pictures = LocalPictureRules.current.invitePictures
    // What the room's summary tells the one invited: its topic, and how many are in it, of
    // which the SDK holds nothing for a room the user is only invited to. Asked once; where it
    // cannot be had (an older server), what the list knows of the room.
    var asked by remember(client, room.id) { mutableStateOf(false) }
    val seen by produceState<RoomPreview?>(null, client, room.id) {
        value = try {
            client.roomPreview(room.id)
        } catch (_: ClientException) {
            null
        }
        asked = true
    }
    val topic = (seen?.topic ?: room.topic)?.takeIf { it.isNotBlank() }
    val members = seen?.members?.takeIf { it > 0uL } ?: room.memberCount.takeIf { it > 0uL }
    val name = room.name.ifEmpty { t("Unnamed room") }

    val reports = LocalInvitationReports.current
    val answering = busy != null || reports.busy(room.id)
    fun answer(how: String, call: suspend () -> Unit, then: () -> Unit = {}) {
        if (busy != null || reports.busy(room.id)) return
        busy = how
        problem = null
        scope.launch {
            try {
                // Carried through when this leaves the screen, as accepting itself brings about.
                carriedThrough { call() }
                then()
            } catch (e: ClientException) {
                problem = e.message
                busy = null
            }
        }
    }

    // In the middle of the screen where it fits, and scrolled where it does not (large text).
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val high = maxHeight
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = high).padding(Space.xl).testTag("invitation"),
            verticalArrangement = Arrangement.spacedBy(Space.l, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            // What the room is.
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                Avatar(client, room.pictureId, if (pictures) room.avatarUrl else null, name, 72.dp)
                Text(
                    name,
                    style = MaterialTheme.typography.titleLarge,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(top = Space.s).semantics { heading() },
                )
                // (Of a conversation of two, no count: it is the two of them. The line is kept
                // while the summary is asked, so that the answers under it do not move from
                // under a finger as it comes.)
                if (!room.isDirect && (members != null || !asked)) {
                    Text(
                        when (members) {
                            null -> ""
                            1uL -> t("1 person")
                            else -> t("{n} people", "n" to members)
                        },
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = if (members == null) Modifier.clearAndSetSemantics {} else Modifier.testTag("invitation-members"),
                    )
                }
                topic?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodyMedium,
                        textAlign = TextAlign.Center,
                        maxLines = 4,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = Space.xs).testTag("invitation-topic"),
                    )
                }
            }
            // Who invited: their picture, name and Matrix ID, in a row of the list's kind.
            if (inviter != null && who != null) {
                Column(Modifier.widthIn(max = INVITER_WIDTH).fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        t("Invited by"),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    ListRow(
                        who,
                        Modifier.testTag("invited-by"),
                        supporting = inviter.userId,
                        leading = Leading.Picture(client, inviter.userId, if (pictures) inviter.avatarUrl else null, who),
                        density = RowDensity.TwoLine,
                    )
                }
            } else {
                Text(
                    if (room.isDirect) t("You are invited to talk.") else t("You are invited to {room}.", "room" to room.name.ifEmpty { t("this room") }),
                    textAlign = TextAlign.Center,
                )
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.m)) {
                // Suspended: accepting is joining, which is refused; declining still works. (Said in
                // place of the refusal itself, which says the same.)
                val suspended = LocalSuspended.current
                if (suspended) {
                    ErrorText(suspendedWords(), Modifier.testTag("invitation-suspended"), textAlign = TextAlign.Center)
                } else {
                    problem?.let { ErrorText(it, textAlign = TextAlign.Center) }
                }
                // An invitation is a question, answered "Accept" or "Decline" (as on the web and iOS):
                // the way out first and the main answer last, as a dialog's answers are.
                Row(horizontalArrangement = Arrangement.spacedBy(Space.s), verticalAlignment = Alignment.CenterVertically) {
                    TextButton(
                        enabled = !answering,
                        onClick = { answer("decline", { client.leaveRoom(room.id) }, onDeclined) },
                        modifier = Modifier.testTag("decline"),
                    ) {
                        Text(if (busy == "decline") t("Declining…") else t("Decline"))
                    }
                    // Joined, the room list says so, and this screen shows the conversation instead.
                    Button(enabled = !answering && !suspended, onClick = { answer("join", { client.joinRoom(room.id) }) }, modifier = Modifier.testTag("accept")) {
                        Text(if (busy == "join") t("Joining…") else t("Accept"))
                    }
                }
                // As Element's "decline and block", and as on the web: declined, and who sent it
                // ignored from then on; asked once more.
                if (who != null) {
                    var ignoring by remember { mutableStateOf(false) }
                    DangerTextButton(enabled = !answering, onClick = { ignoring = true }, modifier = Modifier.testTag("decline-ignore")) {
                        Text(t("Decline and ignore"))
                    }
                    if (ignoring) {
                        AlertDialog(
                            onDismissRequest = { ignoring = false },
                            title = { Text(t("Decline and ignore {name}?", "name" to who)) },
                            text = { Text(t("Nothing they write is shown to you any more, in any room, and they cannot invite you again. They are not told.")) },
                            confirmButton = {
                                DangerTextButton(
                                    onClick = {
                                        ignoring = false
                                        answer("ignore", { client.declineAndIgnore(room.id) }, onDeclined)
                                    },
                                    modifier = Modifier.testTag("decline-ignore-confirm"),
                                ) { Text(t("Decline and ignore")) }
                            },
                            dismissButton = { TextButton(onClick = { ignoring = false }) { Text(t("Cancel")) } },
                        )
                    }
                }
                DeclineAndReport(client, room, enabled = !answering)
            }
        }
    }
}

/** How wide the row of who invited is at most, in an invitation opened. */
private val INVITER_WIDTH = 360.dp

private val TimelineItem.id: String
    get() = when (this) {
        is TimelineItem.Event -> id
        is TimelineItem.DateDivider -> id
        is TimelineItem.ReadMarker -> id
        is TimelineItem.TimelineStart -> id
    }

/** How many times older messages are loaded at most to reach a message that a search found. */
private const val SEEK_LOADS = 40

/** How many loads of older messages are tried before a room is opened at the message instead. */
private const val SEEK_LOADS_AT_HAND = 2

/** How new a message must be to play its effect as it arrives: not one of a backlog. */
private const val EFFECT_FRESH = 60_000L

/** Whether the user is in the room being shown, its threads included; not one they left and still look at. */
private val LocalInRoom = compositionLocalOf { false }

/**
 * A conversation: a room as it goes on, or one thread of it. A message that is asked for
 * and is not among those at hand has the room opened at it instead, with what was said
 * around it, until the reader is back at the latest.
 */
@Composable
private fun Conversation(
    client: Client,
    roomId: String,
    sought: String?,
    /** How many times a message was asked for: the same one again is gone to again. */
    asks: Int = 0,
    /** What was done, said for a moment over the foot of the conversation. */
    told: MutableState<Told?>,
    onPerson: (String) -> Unit,
    /** Called when a command written here, such as "/help" or "/part", is done. */
    onCommanded: (Commanded) -> Unit,
    /** For a thread: the event ID of the message it hangs under. Without it, the room. */
    thread: String? = null,
    /** Called with the event ID of a message to open the thread under it. None in a thread. */
    onThread: ((String) -> Unit)? = null,
    /** What the room keeps pinned, and the changing of it (Pinning.kt). */
    pinning: Pinning? = null,
    /** The room that replaced this one, if one did: then no box, but the way there. */
    replacedBy: String? = null,
    /** Opens another room: the one that replaced this, for one. */
    onOpenRoom: (String) -> Unit = {},
) {
    // The message the room is opened at, by its event ID; and the one that was gone to
    // that way, which is not gone to once more when the reader is back at the latest.
    // The going to where the reader left the room, which the button above the messages
    // asks for: it goes before what was asked for from outside, until that changes. That,
    // as a day gone to, is a place, which is not marked as a message asked for is.
    var jump by remember(client, roomId, thread, sought, asks) { mutableStateOf<String?>(null) }
    // (How often: the same day again is gone to again, and the changes of the room there are open.)
    var jumps by remember(client, roomId, thread) { mutableIntStateOf(0) }
    val visit = asks + jumps
    val wanted = jump ?: sought
    var at by remember(client, roomId, thread, wanted, visit) { mutableStateOf<String?>(null) }
    var gone by remember(client, roomId, thread, visit) { mutableStateOf<String?>(null) }
    // The room as it goes on (or the thread), open for as long as the conversation is: also
    // while a part of it around an older message is looked at, so that the way back to the
    // latest is there at once, with what was loaded and what came meanwhile. (It was closed for
    // that part, and opened anew on the way back: seconds, every time.) Going to an older part
    // is not leaving the room: the line above what is new stands where it stood, back at the
    // latest (as on iOS and the web).
    val live = openTimeline(client, roomId, thread, null)
    key(at) {
        ConversationAt(
            client,
            roomId,
            wanted.takeIf { it != gone },
            jump == null,
            visit,
            told,
            onPerson,
            onCommanded,
            thread,
            onThread,
            pinning,
            at = at,
            live = live.takeIf { at == null },
            onAt = { event ->
                if (event == null) gone = wanted
                at = event
            },
            onJumpTo = {
                jump = it
                jumps++
            },
            replacedBy = replacedBy,
            onOpenRoom = onOpenRoom,
        )
    }
}

/** What stands in the box's place while nothing is written from there. */
private enum class Foot { Older, Replaced, Choosing, Suspended, HeldBack, MayNotPost }

/** A timeline of a room that is open (`openTimeline`), and what the conversation keeps of it. */
@Stable
internal class OpenTimeline {
    /** What the core says changed in the room, made to the items here (Changes.kt). */
    val changes = Changes()
    var timeline by mutableStateOf<Timeline?>(null)
    /** Why it could not be opened, and how many times it was asked to open since ("Try again"). */
    var problem by mutableStateOf<String?>(null)
    var attempts by mutableStateOf(0)
    /**
     * The last message that came in while it was on screen, by its event ID: where the reading
     * stops when the conversation is left.
     */
    val lastSeen = mutableStateOf<String?>(null)
}

/**
 * Why a conversation could not be opened, in the app's words (as on the web and iOS): the
 * core's explanation can carry technical details and identifiers, such as the ID of the
 * message it was opened at. [around]: opened at a message or in a thread, rather than where
 * the room goes on.
 */
fun openingFailure(reason: String?, around: Boolean): String = when (reason) {
    // (The core's words, in the language the app speaks: see crates/smaltino-core/src/words.rs.)
    t("your account is locked") -> t("Your account is locked")
    t("your account is suspended: you can read, but not send") -> suspendedWords()
    t("parental control does not allow that") -> t("Parental control on")
    t("not signed in") -> t("This account is not signed in here.")
    t("you are not in this room") -> t("Not in this room.")
    else -> if (around) t("That message cannot be shown.") else t("Something went wrong")
}

/**
 * Opens the room as it goes on, a part of it around the message [at], or the [thread], for as
 * long as this is composed; and closes it after, noting where the reading stopped in the room
 * as it goes on (a thread has no such place of its own, and a look at an older part of the
 * room moves nothing).
 */
@Composable
internal fun openTimeline(client: Client, roomId: String, thread: String?, at: String?): OpenTimeline {
    val open = remember(client, roomId, thread, at) { OpenTimeline() }
    LaunchedEffect(open, open.attempts) {
        val opened = try {
            val listener = open.changes.listener()
            when {
                thread != null -> client.openThreadChanges(roomId, thread, listener)
                at != null -> client.openTimelineAtChanges(roomId, at, listener)
                else -> client.openTimelineChanges(roomId, listener)
            }
        } catch (e: ClientException) {
            open.problem = openingFailure(e.message, around = thread != null || at != null)
            return@LaunchedEffect
        }
        open.changes.opened(opened)
        open.timeline = opened
        try {
            awaitCancellation()
        } finally {
            open.timeline = null
            open.changes.closing(opened)
            if (thread == null && at == null) {
                withContext(NonCancellable) {
                    try {
                        open.lastSeen.value?.let { opened.markLeftAt(it) }
                    } catch (_: ClientException) {
                        // Then the server has the place they left before.
                    }
                }
            }
            opened.close()
        }
    }
    return open
}

/**
 * Forwards the messages [ids] of the conversation [open] to the rooms [to], after [words] of
 * the user's own where those say something: from the conversation itself, and from a picture
 * opened in the room's info. To one, a toast says where it went ([told]), unless it did not,
 * and before that, where it takes a while, that it is on its way (a file is fetched first, and
 * goes up again); to several, or where it did not go, how it went in each is handed over to be
 * shown ([onSummary], SendTo.kt).
 */
internal fun forwardMessages(
    client: Client,
    open: Timeline,
    ids: List<String>,
    to: List<RoomSummary>,
    words: String,
    scope: CoroutineScope,
    told: MutableState<Told?>,
    onSummary: (SendingTo) -> Unit,
    onFinished: () -> Unit = {},
) {
    if (ids.isEmpty() || to.isEmpty()) return onFinished()
    val quiet = object : SentToListener {
        override fun onSent(sent: SentTo) {}
    }
    val run = SendingTo(to) { room, was ->
        if (was.waiting.isNotEmpty()) client.sendAgain(room.id, was.waiting) else open.forwardToRooms(ids, listOf(room.id), words, quiet).first()
    }
    val one = to.singleOrNull()
    if (one == null) onSummary(run)
    // In its place among what is sent in each of the rooms (SendOrder.kt).
    val name = one?.name.orEmpty().ifEmpty { t("Unnamed room") }
    val long = if (one == null) null else scope.launch {
        delay(1_000)
        told.value = Told(t("Forwarding to {room}…", "room" to name))
    }
    SendOrder.launchAfter(scope, to.map { it.id }) {
        try {
            val all = open.forwardToRooms(ids, to.map { it.id }, words, run.listener)
            long?.cancel()
            val first = all.firstOrNull()
            if (one != null && first != null) {
                if (first.sent) {
                    told.value = Told(if (ids.size == 1) t("Forwarded to {room}.", "room" to name) else t("{n} forwarded to {room}.", "n" to ids.size, "room" to name))
                } else {
                    run.outcomes[first.roomId] = first
                    onSummary(run)
                }
            }
        } catch (e: ClientException) {
            long?.cancel()
            // (To several: said in each that was not heard of yet.)
            if (one != null) {
                told.value = Told(e.message ?: t("That did not work."), failed = true)
            } else {
                to.filter { it.id !in run.outcomes }.forEach { run.outcomes[it.id] = SentTo(it.id, false, NotSent.OTHER, e.message, emptyList()) }
            }
        } finally {
            long?.cancel()
            onFinished()
        }
    }
}

@Composable
private fun ConversationAt(
    client: Client,
    roomId: String,
    sought: String?,
    /** Whether that is a message asked for, which is marked once it is gone to; else a place (a day). */
    marking: Boolean,
    /** How many times a message was asked for: the same one again is gone to again. */
    asks: Int,
    told: MutableState<Told?>,
    onPerson: (String) -> Unit,
    onCommanded: (Commanded) -> Unit,
    thread: String?,
    onThread: ((String) -> Unit)?,
    pinning: Pinning?,
    /** The message the room is opened at, by its event ID; none for the room as it goes on. */
    at: String?,
    /** Called with a message to open the room at, or with none to go back to the latest. */
    onAt: (String?) -> Unit,
    /** Called to go to a message that is not among those loaded. */
    onJumpTo: (String) -> Unit,
    /** The room as it goes on, kept open by the conversation around this: shown where [at] is none. */
    live: OpenTimeline? = null,
    replacedBy: String? = null,
    onOpenRoom: (String) -> Unit = {},
) {
    // The room as it goes on, or the part of it around [at], which is open while this is.
    val here = live ?: openTimeline(client, roomId, thread, at)
    val items by here.changes.items
    if (pinning != null) FollowPinned(pinning, here.changes.items)
    val timeline = here.timeline
    // Messages chosen to be forwarded together, while some are being chosen.
    var chosen by remember(client, roomId, thread) { mutableStateOf<Set<String>?>(null) }
    BackHandler(enabled = chosen != null) { chosen = null }
    val choosing = Choosing(
        chosen,
        toggle = { id -> chosen = chosen?.let { if (id in it) it - id else it + id } },
        begin = { id -> chosen = setOf(id) },
    )
    // Those who keep order in a room may delete what others wrote there.
    // Asked a few times over: the room's rules come with sync, in their own time, and
    // until they have nobody is taken for someone who keeps order.
    val mayDeleteOthers by produceState(false, client, roomId) {
        for (wait in listOf(0L, 1_000L, 3_000L, 10_000L)) {
            delay(wait)
            value = try {
                client.mayDeleteOthers(roomId)
            } catch (_: ClientException) {
                value
            }
            if (value) break
        }
    }
    val problem = here.problem
    val attempts = here.attempts
    val leaving = rememberCoroutineScope()
    // The last message that came in while this was on screen, by its event ID: where the
    // reading stops when the conversation is left.
    val lastSeen = here.lastSeen
    (items.lastOrNull { it is TimelineItem.Event && it.eventId != null } as? TimelineItem.Event)?.eventId?.let { lastSeen.value = it }

    // Tell the server what has been read: when something new is there while the app is in
    // front, and when it comes back to the front.
    val newest = items.lastOrNull { it is TimelineItem.Event && it.eventId != null }?.id
    val lifecycle = LocalLifecycleOwner.current
    // Putting the app away is leaving the conversation too, as far as reading goes.
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) {
        val open = timeline ?: return@LifecycleEventEffect
        if (thread == null && at == null) {
            leaving.launch {
                try {
                    lastSeen.value?.let { open.markLeftAt(it) }
                } catch (_: ClientException) {
                    // Then the server has the place they left before.
                }
            }
        }
    }
    LaunchedEffect(timeline, newest) {
        val open = timeline ?: return@LaunchedEffect
        if (newest == null || at != null) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            try {
                open.markAsRead()
            } catch (_: ClientException) {
                // The next message, or the next look, tries again.
            }
        }
    }

    problem?.let {
        ErrorView(t("Could not open the conversation"), it, onRetry = {
            here.problem = null
            here.attempts += 1
        })
        return
    }
    // While it opens (a part of it around a message, a thread): a spinner where it will be, at
    // once when it was asked again.
    if (timeline == null && items.isEmpty()) {
        LoadingView(words = t("Opening…"), after = if (attempts > 0) 0 else Motion.medium)
        return
    }
    // The message whose actions are on offer, what the composer is writing, and what went
    // wrong with the last thing asked of a message.
    var acting by remember(client, roomId, thread) { mutableStateOf<TimelineItem.Event?>(null) }
    // Its links that were in sight as they were asked for (linksInSight).
    var actingLinks by remember { mutableStateOf<List<String>?>(null) }
    var draft by remember(client, roomId, thread) { mutableStateOf<Draft>(Draft.New) }
    // Whether the box holds something not sent yet (words, files or stickers laid ready, a
    // recording), as the box tells it: in an older part of the room it stays for that, rather
    // than hide it.
    val context = LocalContext.current
    var filled by remember(client, roomId, thread) {
        val drafts = Drafts(context, client.userId())
        val kept = thread?.let { "$roomId $it" } ?: roomId
        val laid = drafts.laidReady(kept)
        mutableStateOf(drafts[kept].isNotBlank() || laid.files.isNotEmpty() || laid.stickers.isNotEmpty())
    }
    // Something was sent from an older part of the room: the room is opened at its latest once
    // it has reached the core, and the box stays until then.
    var toTheLatest by remember(client, roomId, thread) { mutableStateOf(false) }
    // How many times the box has asked for the latest message, by sending one: the messages
    // go there for each.
    var latestAsked by remember(client, roomId, thread) { mutableStateOf(0) }
    // The message gone to, marked until the reader moves away from it: kept here, as writing
    // in the box takes the mark off too.
    val marked = remember(client, roomId, thread) { mutableStateOf<String?>(null) }
    // What could not be done with a message, said in the toast (design step 7).
    fun refuse(words: String?) {
        told.value = Told(words ?: t("That did not work."), failed = true)
    }
    val scope = rememberCoroutineScope()
    fun ask(done: String? = null, call: suspend (Timeline) -> Unit) {
        val open = timeline ?: return
        scope.launch {
            try {
                call(open)
                if (done != null) told.value = Told(done)
            } catch (e: ClientException) {
                refuse(e.message)
            }
        }
    }
    // Reported to those who run the server; and, where that was chosen too, ignored from then
    // on: two requests, the second only once the server took the first, and both to their end
    // when the conversation is left meanwhile. A refusal of the second says that the first was done.
    fun report(item: TimelineItem.Event, why: String?, ignore: Boolean) {
        val open = timeline ?: return
        scope.launch {
            try {
                val whole = carriedThrough {
                    open.report(item.id, why)
                    try {
                        if (ignore) client.setIgnored(item.sender, true)
                        true
                    } catch (_: ClientException) {
                        false
                    }
                }
                if (whole) told.value = Told(t("Reported.")) else refuse(t("Reported, but this person could not be ignored."))
            } catch (e: ClientException) {
                refuse(e.message)
            }
        }
    }
    // Messages forwarded to several conversations at once: where, and how it went in each so
    // far, while that is shown (SendTo.kt). To one, a toast says where it went, unless it did not.
    var sending by remember(client, roomId, thread) { mutableStateOf<SendingTo?>(null) }
    fun forwardTo(ids: List<String>, to: List<RoomSummary>, words: String) {
        val open = timeline ?: return
        forwardMessages(client, open, ids, to, words, scope, told, onSummary = { sending = it })
    }
    // A reaction given, from under the message or from its actions, is felt; one taken back
    // is not (Tokens.kt, Haptics).
    val feel = LocalHapticFeedback.current
    val suspendedNow = LocalSuspended.current
    // What the user may add here, by the room's power levels, said again as they change:
    // where they may not write, a line stands in the box's place, and answering and
    // correcting are not offered; where they may not react, reacting is not.
    val mayAdd = posting(client, roomId)
    fun react(item: TimelineItem.Event, key: String, shortcode: String? = null) {
        val own = item.reactions.any { it.key == key && it.own }
        // (Suspended, or where only some members react: who gave which can still be looked
        // at; giving is said not to work. One's own is taken back also where somebody's changed
        // identity holds back what is sent: that is a deletion.)
        if (suspendedNow) return refuse(suspendedWords())
        if (mayAdd.heldBack && !own) return refuse(t("Until you verify them again or withdraw the verification, nothing is sent here."))
        if (!mayAdd.mayReact && !mayAdd.heldBack) return refuse(t("Only some members can react in this conversation."))
        if (!own) feel.performHapticFeedback(Haptics.done)
        ask {
            if (shortcode == null) it.toggleReaction(item.id, key)
            else it.toggleCustomReaction(item.id, key, shortcode)
        }
    }
    // The words of a correction that is being written, as they are now: where somebody's changed
    // identity takes the box away, they are in it again after that, as those of a new message are.
    val correcting = remember(client, roomId, thread) { MutableStateFlow<String?>(null) }
    LaunchedEffect(mayAdd.heldBack) {
        val words = correcting.value ?: return@LaunchedEffect
        if (mayAdd.heldBack) (draft as? Draft.Edit)?.let { draft = it.copy(words = words) }
    }
    val typing = typists(client, roomId)
    // The picture or video that is looked at by itself, and keeping a message's file.
    var viewing by remember(client, roomId, thread) { mutableStateOf<String?>(null) }
    // Others' pictures asked for one by one, here or among the room's files (PictureRules.kt):
    // shown, and in the viewer too.
    val asked = LocalMediaAsked.current
    val save = rememberSaver(client) { refuse(it) }
    val share = rememberSharer(client) { refuse(it) }
    // A sound that is playing stops when the conversation is left.
    DisposableEffect(client, roomId) { onDispose { Sounds.stop() } }

    // The other rooms the user is in, for sending a message on: listed while one is acted on, or several are
    // chosen to be.
    val known = remember(client) { MutableStateFlow<List<RoomSummary>>(emptyList()) }
    val elsewhere by known.collectAsStateWithLifecycle()
    DisposableEffect(client, acting != null || chosen != null) {
        val listed = if (acting == null && chosen == null) {
            null
        } else {
            client.subscribeRooms(
                object : RoomListListener {
                    override fun onUpdate(list: RoomList) = onMain {
                        known.value = destinations(list.rooms, roomId)
                    }
                },
            )
        }
        onDispose { listed?.cancel() }
    }
    // The conversation and the box it is written in, black on white (InChatColours).
    InChatColours {
        // What the picker under the box measures its height against (PickerSize.kt).
        val pickerRoom = remember { PickerRoom() }
        Column(
            Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface)
                .layout { measurable, constraints ->
                    // (Before what is in it is measured: the list looks at it, [keepingWhatIsRead].)
                    pickerRoom.given = constraints.maxHeight
                    val placeable = measurable.measure(constraints)
                    layout(placeable.width, placeable.height) { placeable.place(0, 0) }
                }
                .navigationBarsPadding().imePadding()
                .onGloballyPositioned {
                    val bounds = it.boundsInRoot()
                    pickerRoom.top = bounds.top
                    pickerRoom.foot = bounds.bottom
                },
        ) {
            // In an older part of the room the banner stands in the box's place, with the way back
            // to the latest; unless something is written there: an answer or a correction chosen
            // in it, or what was in the box already. Then the box is there, as in Element X,
            // without the view moving; the way back is the button over the messages, and what is
            // sent leads there.
            val writable = !(replacedBy != null && thread == null)
            val older = at != null && !(writable && (draft !is Draft.New || filled || toTheLatest))
            // Where there is a box under the messages, someone is named in it from their menu
            // among the messages (PersonMenu.kt), through the box's own hold on its words.
            val boxed = !older && writable && chosen == null && mayAdd.mayPost
            val toName = remember(client, roomId, thread) { MutableStateFlow<Mention?>(null) }
            val mention: ((String, String) -> Unit)? = if (boxed) {
                { userId, name -> toName.value = Mention(userId, "@$name") }
            } else {
                null
            }
            // Who is typing is said at the foot of the conversation (not in a thread, as on the
            // web: who is typing may be writing in the room), in a place the list keeps under
            // its latest message: one line high, the line's own.
            val typingPlace = if (thread == null) typingLineHigh() else 0.dp
            // (What a button in a message says it did, on the toast: a block of code copied.)
            CompositionLocalProvider(LocalChoosing provides choosing, LocalMention provides mention, LocalSaid provides { told.value = Told(it) }) {
            Box(Modifier.weight(1f).onGloballyPositioned { pickerRoom.listFoot = it.boundsInRoot().bottom }) {
            Messages(
                client,
                items,
                timeline,
                Modifier.fillMaxSize(),
                foot = typingPlace,
                sought = sought,
                asks = asks,
                marking = marking,
                mark = marked,
                around = at != null,
                onLatest = { onAt(null) },
                downInstead = at != null && !older,
                answering = (draft as? Draft.Reply)?.to?.id ?: (draft as? Draft.Edit)?.item?.id,
                // Where the reader left the room the last time; it need not be loaded.
                leftAt = if (thread == null) timeline?.leftAt() else null,
                onJumpTo = onJumpTo,
                inThread = thread != null,
                onMissing = {
                    // Not among what is at hand: the room is opened at it. Not there either:
                    // it cannot be shown.
                    if (sought != null && at == null && thread == null) onAt(sought)
                    else refuse(t("That message cannot be shown."))
                },
                onFile = { file ->
                    if (file.body.media == MediaKind.IMAGE || file.body.media == MediaKind.VIDEO) {
                        viewing = file.id
                    } else {
                        save(file.body)
                    }
                },
                onProblem = { refuse(it) },
                onPerson = onPerson,
                onActions = { item, inSight ->
                    actingLinks = inSight
                    acting = item
                },
                onThread = onThread,
                // A message that was not sent: tried again now, or given up.
                onUnsent = { item, again -> ask { if (again) it.retry(item.id) else it.deleteMessage(item.id) } },
                onReact = { item, key -> react(item, key) },
                // With answers a vote, without any the end of the poll.
                onPoll = { item, answers -> ask { if (answers == null) it.endPoll(item.id) else it.vote(item.id, answers) } },
                pinned = remember(pinning?.pins) { pinning?.pins?.messages.orEmpty().mapTo(HashSet()) { it.eventId } },
                latestAsked = latestAsked,
                pickerRoom = pickerRoom,
            )
            if (thread == null) TypingLine(typing, Modifier.align(Alignment.BottomStart))
            // (Over the typing line's place, so that the two can be read at once.)
            Toast(told, Modifier.align(Alignment.BottomCenter).padding(bottom = typingPlace))
            }
            }
            IdentityNotice(client, roomId)
            // In the box's place, a banner while nothing is written from here: an older part of
            // the room is shown (the way back is here), the room was replaced, or messages are
            // being chosen. A band: it opens out as it comes and folds away as it goes.
            val suspended = LocalSuspended.current
            val foot = when {
                older -> Foot.Older
                replacedBy != null && thread == null -> Foot.Replaced
                chosen != null -> Foot.Choosing
                // Suspended by the server's admin: the composer's place says so (Restricted.kt).
                suspended -> Foot.Suspended
                // While somebody's changed identity holds back what is sent: what happened, and
                // the ways to settle it, stand here ([IdentityNotice]).
                mayAdd.heldBack -> Foot.HeldBack
                // Where only some members write (an announcement room, or one where the user
                // was muted): a line, until the room's power levels let them.
                !mayAdd.mayPost -> Foot.MayNotPost
                else -> null
            }
            BandOf(foot) { now ->
                when (now) {
                    Foot.Older -> Banner(
                        Tone.Info,
                        t("You are looking at older messages."),
                        actions = listOf(BannerAction(t("Back to the latest"), { onAt(null) }, main = true, tag = "to-latest")),
                        placement = Placement.Foot,
                    )
                    Foot.Replaced -> Replaced(client, roomId, onOpenRoom)
                    Foot.Suspended -> SuspendedBanner(Placement.Foot)
                    Foot.HeldBack -> Unit
                    Foot.MayNotPost -> Banner(
                        Tone.Info,
                        t("Only some members can write in this conversation."),
                        Modifier.testTag("may-not-post"),
                        icon = Drawing.Lock,
                        placement = Placement.Foot,
                    )
                    Foot.Choosing -> ChoosingBar(
                        client,
                        count = chosen?.size ?: 0,
                        rooms = elsewhere,
                        onForward = { to, words ->
                            // In the order they were said, whatever the order they were chosen in.
                            val all = chosen.orEmpty()
                            val ids = items.filterIsInstance<TimelineItem.Event>().filter { it.id in all }.sortedBy { it.timestamp }.map { it.id }
                            chosen = null
                            forwardTo(ids, to, words)
                        },
                        onCancel = { chosen = null },
                    )
                }
            }
            if (foot == null) {
                Composer(
                    client,
                    roomId,
                    thread,
                    timeline,
                    draft,
                    onDone = { draft = Draft.New },
                    onAgain = { draft = it },
                    correcting = correcting,
                    onCommanded = onCommanded,
                    toLatest = {
                        if (at == null) {
                            latestAsked++
                        } else {
                            // The room is opened at its latest, where what was sent comes in, once
                            // that has reached the core (SendOrder.kt): it goes out through this
                            // part of the room, which closes as the latest opens.
                            toTheLatest = true
                            SendOrder.launch(scope, roomId) { onAt(null) }
                        }
                    },
                    toName = toName,
                    onWrite = { marked.value = null },
                    onFilled = { filled = it },
                    pickerRoom = pickerRoom,
                )
            }
        }
    }
    // Back from a picture or video by itself leads to this conversation, and says so.
    val backTo = LocalRoomName.current
    viewing?.let { opened ->
        val rules = LocalPictureRules.current
        val publicRoom = LocalRoomPublic.current
        val entries = remember(items, rules, publicRoom, opened, asked.toMap()) {
            items.filterIsInstance<TimelineItem.Event>().flatMap { item ->
                filesOf(item).mapNotNull { file ->
                    val media = file.body
                    if (media.media != MediaKind.IMAGE && media.media != MediaKind.VIDEO) return@mapNotNull null
                    // A request to reveal one picture does not reveal the rest of the room.
                    if (file.id != opened && asked[media.source] != true && mediaHidden(rules, publicRoom, item.isOwn)) return@mapNotNull null
                    Viewed(
                        file.id, item.eventId, media, file.title, item.senderName ?: localpart(item.sender), item.timestamp.toLong(),
                        caption = file.caption,
                    )
                }
            }
        }
        MediaViewer(
            client, roomId, entries, opened, backTo, share, save, here,
            onShow = LocalGoToMessage.current,
            onForward = { _, file, to, words -> forwardTo(listOf(file), to, words) },
            onProblem = ::refuse,
            told = told,
        ) { viewing = null }
    }
    // What is pinned, asked again as a message's menu opens; the menu follows a change while
    // it is open.
    LaunchedEffect(acting?.id) { if (acting != null) pinning?.read() }
    val pinsNow = pinning?.pins
    // How forwarding to several conversations went, in each (SendTo.kt).
    sending?.let { run ->
        SentSummary(client, run, onOpen = { id ->
            sending = null
            onOpenRoom(id)
        }, onDismiss = { sending = null })
    }
    val inRoom = LocalInRoom.current
    acting?.let { item ->
        // The poll as it was pressed, while it still is that: nobody voted, which `editable`
        // counts also where a poll keeps who chose what until its end, nor has it ended or been
        // changed elsewhere. The core asks the same again as it is changed.
        fun changeable(): Timeline? {
            val open = timeline?.takeIf { inRoom && replacedBy == null && mayAdd.mayPost } ?: return null
            if ((item.body as? EventBody.Poll)?.ended != false || item.eventId == null || !item.isOwn) return null
            val now = items.firstOrNull { it is TimelineItem.Event && it.eventId == item.eventId } as? TimelineItem.Event
            return open.takeIf { now != null && now.editable && now.actionable && now.body == item.body }
        }
        MessageActions(
            client,
            item,
            mayDeleteOthers,
            onDismiss = { acting = null },
            onReact = { key, shortcode -> react(item, key, shortcode) },
            onReply = { draft = Draft.Reply(item) },
            onEdit = { draft = Draft.Edit(item) },
            onEditPoll = changeable()?.let { open ->
                { question, answers, several, hidden -> open.editPoll(item.id, question, answers, several, hidden) }
            },
            onPollClosed = { refuse(t("This poll can no longer be changed. Nothing was saved.")) },
            onDelete = { reason -> ask { it.deleteMessageWithReason(item.id, reason) } },
            permalink = timeline?.let { open -> suspend { open.permalink(item.id) } },
            versions = timeline?.let { open -> suspend { open.editHistory(item.id) } },
            source = timeline?.takeIf { Developer.on }?.let { open -> suspend { open.eventSource(item.id) } },
            onChoose = if (forwardable(item) && elsewhere.isNotEmpty()) ({ chosen = setOf(item.id) }) else null,
            rooms = elsewhere,
            onForward = { to, words -> forwardTo(listOf(item.id), to, words) },
            // (The server takes a report only of a message it has, from someone in the room.)
            onReport = if (inRoom && item.eventId != null) ({ why, ignore -> report(item, why, ignore) }) else null,
            onThread = item.eventId?.let { under -> onThread?.let { open -> { open(under) } } },
            // Whether it is pinned, for those who may change that; and the changing.
            pinned = pinsNow?.takeIf { it.mayChange }?.let { kept -> item.eventId?.let { event -> kept.messages.any { it.eventId == event } } },
            // (One change at a time: Pinning.changing.)
            pinsChanging = pinning?.changing == true,
            onPin = { now -> item.eventId?.let { event -> pinning?.write(event, now) } },
            roomId = roomId,
            posting = mayAdd,
            inSight = actingLinks,
        )
    }
}

/** How high the line of who is typing is: one line of its words, as the text size has it. */
@Composable
private fun typingLineHigh(): Dp = with(LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() }

/**
 * Who is typing, at the foot of the conversation, over the place the list keeps for it under
 * its latest message ([typingLineHigh], `foot` of [Messages]): the conversation does not
 * move as the line comes and goes, and no band of its own stands between the messages and
 * the box while nobody types. Scrolled up, the messages run on under it, down to the box; its words stand on the
 * conversation's ground. It fades in and out, and from one set of names to the next.
 */
@Composable
private fun TypingLine(typing: List<Person>, modifier: Modifier = Modifier) {
    val style = MaterialTheme.typography.bodySmall
    // (Clear of the button down to the latest, at the other side.)
    Box(modifier.fillMaxWidth().padding(start = TYPING_ACROSS - Space.xs, end = TYPING_CLEAR)) {
        Crossfade(
            typing.takeIf { it.isNotEmpty() }?.let(::typingLine),
            animationSpec = tween(Motion.medium, easing = Motion.standard),
            label = "typing",
        ) { line ->
            if (line != null) {
                Text(
                    line,
                    style = style,
                    // Quieter than what is said, as in Element X: it is word of something, not
                    // something said. In the quiet role itself, as on the web and iOS.
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    // (The ground reaches a little past the words at either side.)
                    modifier = Modifier
                        .background(MaterialTheme.colorScheme.surface)
                        .padding(horizontal = Space.xs)
                        .semantics { liveRegion = LiveRegionMode.Polite }
                        .testTag("typing"),
                )
            }
        }
    }
}

/**
 * Dragging the conversation down takes the keyboard down with it, as iOS's does
 * (`.scrollDismissesKeyboard(.interactively)`): a drag of the user's own with the finger going
 * down, towards what was said before, puts the keyboard away and takes the focus from the box,
 * whose words stay in it. Not the list following what comes, nor going to a message, nor a
 * fling's run after a drag; and nothing while no keyboard is on the screen (one of keys types
 * on). The list moves with the drag as it would without this: nothing of it is taken.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun rememberKeyboardDownOnDrag(): NestedScrollConnection {
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    val typing by rememberUpdatedState(WindowInsets.isImeVisible)
    return remember(keyboard, focus) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (typing && source == NestedScrollSource.UserInput && available.y > 0f) {
                    keyboard?.hide()
                    focus.clearFocus()
                }
                return Offset.Zero
            }
        }
    }
}

/**
 * Keeps the top of what is in sight where it is as the list (one laid out from its foot, as the
 * messages are) grows shorter or taller: what is in it is moved down by as much as the list grew
 * shorter, or up by as much as it grew taller, in the list's own measuring, before it is laid out
 * and drawn, so that no frame shows it moved. Not at the end ([atEnd], or there already), where
 * the foot is kept, which the list does by itself; not while it is being moved, by the reader or
 * to a message; and not as the window turns, which lays everything in it out anew. Nor for what
 * comes or goes over the list (what is pinned, a call that goes on, the connection lost): the foot
 * the list keeps does not move for that. [given] tells how high the conversation may be, all of it,
 * the box and the keyboard under the list too, so that what of a change is not that came from above.
 * [measured] keeps the width and height it was last measured at, and what was given then.
 */
private fun Modifier.keepingWhatIsRead(
    state: LazyListState,
    measured: IntArray,
    given: () -> Int,
    atEnd: () -> Boolean,
    rows: () -> ConversationRows,
): Modifier = layout { measurable, constraints ->
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val now = given()
    // (Without what of it was taken, or given back, over the list.)
    val shorter = measured[1] - height - (measured[2] - now)
    if (measured[1] >= 0 && measured[0] == width && shorter != 0) {
        // (Read as it stands, not as something this measuring is to follow.)
        Snapshot.withoutReadObservation {
            val first = state.firstVisibleItemIndex
            val offset = state.firstVisibleItemScrollOffset
            if (!atEnd() && !state.isScrollInProgress && (first > 0 || offset > 0)) {
                // By the message at the foot of what is in sight, as the list itself goes by its
                // key: what came in at the same moment stands it in another place in the list.
                val key = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == first }?.key
                val place = rows().run { shown.indices.firstOrNull { (shown[it]?.id ?: changes[it]?.key) == key } ?: -1 }
                // (Asked of this measuring, which comes next: no scroll at once, which Compose
                // refuses while the list is being measured.)
                state.requestScrollToItem(if (place >= 0) place else first, offset + shorter)
            }
        }
    }
    measured[0] = width
    measured[1] = height
    measured[2] = now
    val placeable = measurable.measure(constraints)
    layout(placeable.width, placeable.height) { placeable.place(0, 0) }
}

@Composable
private fun Messages(
    client: Client,
    items: List<TimelineItem>,
    timeline: Timeline?,
    modifier: Modifier,
    sought: String?,
    /** How many times a message was asked for: the same one again is gone to again. */
    asks: Int,
    /** Whether that is a message asked for, marked once it is gone to; else a place (a day), only brought into view. */
    marking: Boolean,
    /** The message gone to, by its event ID, marked on the tertiary container until the reader moves away from it. */
    mark: MutableState<String?>,
    /** Whether this is a part of the room around an older message, not its latest. */
    around: Boolean,
    /** Called when the reader has moved down to the latest from such a part. */
    onLatest: () -> Unit,
    /** Whether the box stands under such a part, in the place of the banner that leads back: then the button in the corner does. */
    downInstead: Boolean = false,
    /** The message being answered or changed in the box, by its item ID: it stays in sight as the box and the keyboard come up. */
    answering: String? = null,
    /** Where the reader left the room the last time, by event ID; it need not be loaded. */
    leftAt: String?,
    /** Called to go to a message that is not among those loaded. */
    onJumpTo: (String) -> Unit,
    onMissing: () -> Unit,
    onFile: (OneFile) -> Unit,
    onProblem: (String) -> Unit,
    onPerson: (String) -> Unit,
    /** Called with the message whose actions are asked for, and its links that are in sight ([linksInSight]). */
    onActions: (TimelineItem.Event, List<String>?) -> Unit,
    onThread: ((String) -> Unit)?,
    onUnsent: (TimelineItem.Event, Boolean) -> Unit,
    onReact: (TimelineItem.Event, String) -> Unit,
    onPoll: (TimelineItem.Event, List<String>?) -> Unit,
    /** What the room keeps pinned, by event ID. */
    pinned: Set<String>,
    inThread: Boolean,
    /** How many times the box has asked for the latest message, by sending one: each time, the reader is brought to it. */
    latestAsked: Int = 0,
    /**
     * The place kept under the latest message for what is said over the list's foot (who is
     * typing); without it, the list's own room under its latest message.
     */
    foot: Dp = 0.dp,
    /**
     * What the picker under the box measures its height against (PickerSize.kt): told here of
     * the way up to what is new, which floats over the messages' top, and of the place they
     * keep under the latest.
     */
    pickerRoom: PickerRoom? = null,
) {
    SideEffect { pickerRoom?.padding = maxOf(Space.s, foot) }
    // Going to another day, from a day's line: which choice is being made, if one is.
    var dates by remember { mutableStateOf(false) }
    var choosingDay by remember { mutableStateOf(false) }
    val roomId = LocalRoomId.current
    val goingScope = rememberCoroutineScope()
    fun goTo(from: Long) {
        goingScope.launch {
            try {
                val found = client.eventAt(roomId, from.toULong())
                if (found != null) onJumpTo(found) else onProblem(t("Nothing was said from then on."))
            } catch (e: ClientException) {
                onProblem(e.message.orEmpty())
            }
        }
    }
    if (dates) {
        GoToDateDialog(
            onDismiss = { dates = false },
            onFrom = { from ->
                dates = false
                goTo(from)
            },
            onChoose = {
                dates = false
                choosingDay = true
            },
        )
    }
    if (choosingDay) {
        ChooseDayDialog(
            onDismiss = { choosingDay = false },
            onDay = { from ->
                choosingDay = false
                goTo(from)
            },
        )
    }
    // Newest first: the list is laid out from the bottom, so it opens at the latest message
    // and stays there as new ones arrive, unless the user has scrolled away.
    // (And without the line of a day of which nothing is shown.)
    val visible = remember(items) { withoutEmptyDays(items.filter { it !is TimelineItem.Event || isVisible(it.body) }).asReversed() }
    // The rows it is drawn in: changes of the room that follow each other fold into one line
    // (RoomChanges.kt), open for the one that is gone to. What is counted, and what came last, goes
    // by `visible`; places in the list by `shown`.
    var looking by remember(sought, asks) { mutableStateOf(sought != null) }
    // (Kept as the timeline itself comes to hand, a moment after what it shows: what was opened in
    // that moment closed again.)
    var openChanges by remember(client, roomId) { mutableStateOf(emptySet<String>()) }
    val gone = sought.takeIf { looking }
    val rows = remember(visible, openChanges, gone) { foldRoomChanges(visible, openChanges, gone) }
    val shown = rows.shown
    // What comes in at the newest end while the conversation is open (a message received or
    // sent, the line of a new day) fades in and rises into its place; not what it opened
    // with, nor what going back brings in above, nor a part of the room around an older
    // message. (Told before the list lays out what came, which happens after this.)
    val arrivals = remember(timeline) { Arrivals() }
    SideEffect { if (!around) arrivals.saw(visible) }
    val atStart = items.any { it is TimelineItem.TimelineStart }
    // The latest message that the server has: if it is the user's own, it carries the mark
    // that says so, as in Element.
    val latestWithServer = visible.firstOrNull {
        it is TimelineItem.Event && it.eventId != null && it.sendState !is SendState.Sending && it.sendState !is SendState.Failed
    }?.id
    val state = rememberLazyListState()

    // Older messages are fetched for as long as the oldest ones loaded are near. A load that
    // failed is said at the top, and tried again by itself a while later, later after every
    // failure in a row, or at once from that line. It was asked again only when the list moved;
    // a conversation that a gap in the sync had cut back to its newest message, whose load of
    // older ones failed, stood still so, a conversation of one message with nothing above it.
    // And a page that brought nothing to
    // show is followed by the next, as on the web: the list did not move, and nothing asked.
    var olderFailed by remember(timeline) { mutableStateOf(false) }
    val askedAgain = remember { MutableStateFlow(0) }
    LaunchedEffect(state, timeline, atStart) {
        val open = timeline ?: return@LaunchedEffect
        if (atStart) return@LaunchedEffect
        var againAfter = 0L
        while (true) {
            snapshotFlow {
                val last = state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: -1
                last >= state.layoutInfo.totalItemsCount - 5
            }.first { it }
            olderFailed = try {
                open.paginateBackwards(OLDER.toUShort())
                false
            } catch (_: ClientException) {
                true
            }
            if (olderFailed) {
                againAfter = (againAfter * 2).coerceIn(OLDER_AGAIN_AFTER, OLDER_AGAIN_AT_MOST)
                val asked = askedAgain.value
                withTimeoutOrNull(againAfter) { askedAgain.first { it != asked } }
            } else {
                againAfter = 0L
                delay(OLDER_SHOWS_WITHIN)
            }
        }
    }

    // The conversation stays at its end as messages come, unless the user has moved away
    // from it. The list does not see to that by itself: it keeps the message that was
    // last in its place, and a newer one comes in below the edge.
    var following by remember { mutableStateOf(!around) }
    LaunchedEffect(state) {
        snapshotFlow { state.isScrollInProgress }.collect { moving ->
            if (!moving) following = state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0
        }
    }
    val newest = visible.firstOrNull()?.id
    LaunchedEffect(newest) {
        // Asked of the list's next measuring, not scrolled at once: this can run while the
        // room's screen is measuring, as its Scaffold composes what it holds then (as the
        // window changes size, in WideTest, with a message just come), and Compose's tests run
        // an effect at once. Scrolled at once, the list was measured while it was being
        // measured, which Compose refuses ("performMeasureAndLayout called during measure
        // layout"). Not while the reader moves it, which a scroll gave way to as well: they
        // are not pulled down from under their finger. (A list not laid out yet is at its end
        // already.)
        if (following && newest != null && state.layoutInfo.totalItemsCount > 0 && !state.isScrollInProgress) {
            state.requestScrollToItem(0)
        }
    }
    // Brings the reader to the latest message, where what comes next is followed again:
    // for the button in the corner, and for the box when it sends a message.
    suspend fun toLatest() {
        // In a part of the room around an older message the latest is not here: the room is
        // opened at it.
        if (around) return onLatest()
        following = true
        state.scrollToItem(0)
    }
    LaunchedEffect(latestAsked) {
        // (After the frame this is composed in: it, too, may be composed while the screen is
        // measuring, see above, and a scroll then is refused.)
        if (latestAsked > 0) {
            withFrameNanos {}
            toLatest()
        }
    }

    // In a part of the room around an older message, newer ones are fetched as the reader
    // moves down, once the message that was asked for is on screen; at the latest, the
    // room as it goes on takes over.
    var settled by remember { mutableStateOf(sought == null) }
    LaunchedEffect(state, timeline, around, settled) {
        val open = timeline ?: return@LaunchedEffect
        if (!around || !settled) return@LaunchedEffect
        snapshotFlow { (state.firstVisibleItemIndex <= 3) to state.layoutInfo.totalItemsCount }.collect { (near, _) ->
            if (near) {
                try {
                    if (open.paginateForwards(OLDER.toUShort())) onLatest()
                } catch (_: ClientException) {
                    // Moving there again asks again.
                }
            }
        }
    }

    // Going to a message that a search found or a link names: older messages are loaded
    // until it is among them, then it is brought into view and marked. Until then that is
    // said at the top: in a long conversation it takes a few seconds, which should not look
    // like nothing happening.
    val latest by rememberUpdatedState(rows)
    // The message being answered or changed stays in sight as the box (with its card) and the
    // keyboard come up under the messages, which grow shorter from below: once they stop
    // changing, it is brought a third of the way up from the box where it is not wholly in sight.
    // Not again as only the box grows or shrinks, a line at a time as the answer is written: what
    // is read stays where it is then (see `keepingWhatIsRead`). It went on to move the view each
    // time the box had pushed the message past the top, the list then still keeping its foot
    // (the owner's report, December 2026). The keyboard coming or going looks again, and so does
    // the window turning or changing its size.
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    val window = LocalWindowInfo.current
    LaunchedEffect(state, answering) {
        val id = answering ?: return@LaunchedEffect
        // (Whether the keyboard was up, and how large the window was, when it was last looked
        // at: not looked at yet at first.)
        var looked: Pair<Boolean, IntSize>? = null
        snapshotFlow { state.layoutInfo.viewportSize.height }.collectLatest {
            delay(Motion.medium.toLong())
            val now = (ime.getBottom(density) > 0) to window.containerSize
            if (now == looked) return@collectLatest
            looked = now
            val layout = state.layoutInfo
            val index = latest.shown.indexOfFirst { it?.id == id }
            val seen = layout.visibleItemsInfo.firstOrNull { it.index == index }
            val whole = seen != null && seen.offset >= layout.viewportStartOffset && seen.offset + seen.size <= layout.viewportEndOffset
            if (index >= 0 && !whole) {
                following = false
                state.animateScrollToItem(index, -layout.viewportSize.height / 3)
            }
        }
    }
    var marked by mark
    LaunchedEffect(sought, asks, timeline) {
        val wanted = sought ?: return@LaunchedEffect
        val open = timeline ?: return@LaunchedEffect
        fun where() = latest.shown.indexOfFirst { it is TimelineItem.Event && it.eventId == wanted }
        var loads = 0
        var atStart = false
        // A room can reopen at the target. A thread has to page back to it in this timeline.
        val maxLoads = if (around) SEEK_LOADS else SEEK_LOADS_AT_HAND
        while (where() < 0 && !atStart && (inThread || loads < maxLoads)) {
            atStart = try {
                open.paginateBackwards(OLDER.toUShort())
            } catch (_: ClientException) {
                true
            }
            loads += 1
            // What was loaded shows a moment later.
            delay(100)
        }
        // The start of a room can be told a moment before the messages up to it are there;
        // what the last load brought is there sooner. (It was waited for as long as for
        // the start, which made every result from further back a second and a half slower.)
        var waited = 0
        while (where() < 0 && waited < (if (atStart) 15 else 3)) {
            delay(100)
            waited += 1
        }
        val index = where()
        if (index < 0) {
            looking = false
            onMissing()
            return@LaunchedEffect
        }
        // (A change of the room: its run stays open once it is found.)
        if ((latest.shown[index] as TimelineItem.Event).folds) openChanges += wanted
        looking = false
        // A third of the way up from the box, with what follows it below.
        following = false
        state.scrollToItem(index, -state.layoutInfo.viewportSize.height / 3)
        marked = wanted.takeIf { marking }
        settled = true
    }
    // The mark stays until the reader moves away from the message: scrolls until no part of
    // it is in sight (once it has been), or writes in the box (ConversationAt). The same for
    // every way to a message, on the web and iOS too: a link, a search, what is pinned.
    val markedNow = marked
    LaunchedEffect(state, markedNow) {
        val event = markedNow ?: return@LaunchedEffect
        fun inSight(): Boolean {
            val key = latest.shown.firstOrNull { it is TimelineItem.Event && it.eventId == event }?.id ?: return false
            return state.layoutInfo.visibleItemsInfo.any { it.key == key }
        }
        snapshotFlow { inSight() }.first { it }
        snapshotFlow { inSight() }.first { !it }
        // (Only its own mark: going on to another message at hand scrolls this one out of
        // sight a moment after that one is marked.)
        if (marked == event) marked = null
    }

    // Whether the line above what is new lies further up than what is on screen: then a
    // button leads to it.
    val newLine = shown.indexOfFirst { it is TimelineItem.ReadMarker }
    // With much that is new, the place the reader left at is further back than what is
    // loaded: no line yet, and all the more reason for the button.
    // Looked for among all the items, also those that are not drawn.
    val notLoaded = leftAt != null && !around && items.isNotEmpty() &&
        items.none { it is TimelineItem.Event && it.eventId == leftAt }
    // Once the line has been on screen, what is under it has been seen: the button is not
    // offered again as the conversation moves on and the line goes up out of sight. Until
    // the reader leaves the conversation without closing it (the app put away with it
    // open): the core moves the line to where they left then, and that one is new. That they
    // left there is told (`leftAt`) once the server has it, which on a slow connection is long
    // after they are back: by then they may have seen the line where it is now, and it may have
    // gone up out of sight. So which line was seen goes by the message under it, and by `leftAt`
    // only where there is no line: by what that was while the line that was seen stood there.
    val underLine = if (newLine < 0) null else {
        val under = shown.subList(0, newLine).lastOrNull { it is TimelineItem.Event } as? TimelineItem.Event
        under?.let { it.eventId ?: it.id } ?: shown[newLine]?.id
    }
    var seenUnder by remember { mutableStateOf<String?>(null) }
    var seenLeftAt by remember { mutableStateOf<String?>(null) }
    val seenLine = seenUnder != null && (if (underLine != null) seenUnder == underLine else seenLeftAt == leftAt)
    LaunchedEffect(seenUnder, underLine, leftAt) {
        if (underLine != null && seenUnder == underLine) seenLeftAt = leftAt
    }
    // Not while the list is on its way to the end it follows. Where much came at once (the
    // app back after a night, its sync having gone on for a while out of sight), the list
    // holds on to the row it stood at for one frame, the line half drawn at its foot, before
    // it follows the end: the line counted as seen then, and no button led up to it
    // (UnreadAwayTest, 4 December 2026). Told by what is drawn, not by the first item's
    // index, which the scroll to the end sets before that frame is drawn anew.
    LaunchedEffect(state, newLine, underLine) {
        if (underLine == null) return@LaunchedEffect
        snapshotFlow {
            val drawn = state.layoutInfo.visibleItemsInfo
            (!following || drawn.firstOrNull()?.index == 0) && (drawn.lastOrNull()?.index ?: -1) >= newLine
        }.collect { onScreen ->
            if (onScreen) seenUnder = underLine
        }
    }
    // Also where the place is no longer loaded once the line has been seen: at a sync answer
    // that says "limited" the SDK lets go of all but the latest messages (full_rooms.rs in the
    // core; in the open room only where more came than it fills back in a few pages), and the
    // button then led up to what had been read (2 December 2026).
    val unreadAbove by remember(newLine, notLoaded, seenLine) {
        derivedStateOf {
            !seenLine &&
                (notLoaded || (newLine > 0 && (state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: Int.MAX_VALUE) < newLine))
        }
    }
    // Moved up from the end by more than a little: a button in the corner says so, and
    // leads back down. (A part of the room around an older message has its own way back;
    // where the box stands there instead, the button is there all along, and leads to the latest.)
    val away by remember { derivedStateOf { state.firstVisibleItemIndex >= AWAY_FROM_END } }
    // While the list follows its end and the app is in front, they see what comes in: the core is
    // told so, and draws no line above it as new. A line that was there when they came stays. (Not
    // a little way up already: the list keeps its place then, and what comes in lands out of sight.)
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(timeline, around, following) {
        val open = timeline ?: return@LaunchedEffect
        if (around || !following) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            open.watching(true)
            try {
                awaitCancellation()
            } finally {
                open.watching(false)
            }
        }
    }
    // The day of what is at the top of the view, over the conversation while the reader
    // moves through it, as WhatsApp does: it goes again a moment after they stop, and is not
    // there when that day's own line is at the top. Today's too, as "Today": with nothing over
    // what was said today, that looked the same as its not working.
    var topDay by remember { mutableStateOf<Long?>(null) }
    var dayShown by remember { mutableStateOf(false) }
    LaunchedEffect(state) {
        fun dayAtTop(): Long? {
            val items = latest.shown
            if (state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0) return null
            // The newest is at the bottom: what is at the top is the furthest one in.
            val top = state.layoutInfo.visibleItemsInfo.maxOfOrNull { it.index } ?: return null
            if (items.getOrNull(top) is TimelineItem.DateDivider) return null
            // (A line that is not a message belongs to the day of what comes under it.)
            return (top.coerceAtMost(items.lastIndex) downTo 0).firstNotNullOfOrNull { index ->
                when (val item = items[index]) {
                    is TimelineItem.Event -> item.timestamp.toLong()
                    is TimelineItem.DateDivider -> item.timestamp.toLong()
                    null -> latest.changes[index]?.timestamp?.toLong()
                    else -> null
                }
            }
        }
        // Where the view stands, by the message at the bottom of it: a message that comes in
        // below while the reader is further up moves nothing on the screen, nor does history
        // that comes in above.
        snapshotFlow { state.layoutInfo.visibleItemsInfo.firstOrNull()?.key to state.firstVisibleItemScrollOffset }
            .drop(1)
            .collectLatest {
                val day = dayAtTop()
                if (day != null) topDay = day
                dayShown = day != null
                if (day != null) {
                    delay(1500)
                    dayShown = false
                }
            }
    }
    // A message that arrives while the conversation is open, or is sent from here, and asks
    // for an effect plays it over the messages: once, and only if it is new, not one that
    // was there when the conversation was opened or that is loaded from further back.
    val context = LocalContext.current
    var playing by remember { mutableStateOf<Playing?>(null) }
    var newestSeen by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(items) {
        // (Among the items as they are, without a list of their messages made each time.)
        val before = newestSeen
        newestSeen = items.lastOrNull { it is TimelineItem.Event }?.id
        if (before == null || around) return@LaunchedEffect
        val at = items.indexOfFirst { it is TimelineItem.Event && it.id == before }
        if (at < 0) return@LaunchedEffect
        val now = System.currentTimeMillis()
        val asked = (items.lastIndex downTo at + 1).firstNotNullOfOrNull { index ->
            (items[index] as? TimelineItem.Event)?.takeIf { it.effect != null && now - it.timestamp.toLong() < EFFECT_FRESH }
        }?.effect
        if (asked != null && Effects.wanted(context)) playing = Playing(asked)
    }
    val scope = rememberCoroutineScope()
    Box(modifier.fillMaxWidth()) {
    // The last message that was there while the reader was at the end: what others have
    // said after it has come in below the edge, and is counted on that button.
    var lastAtEnd by remember { mutableStateOf<String?>(null) }
    val newestEvent = visible.firstOrNull { it is TimelineItem.Event }?.id
    if (following || state.firstVisibleItemIndex == 0) lastAtEnd = newestEvent
    val newBelow = if (!away || visible.none { it.id == lastAtEnd }) 0 else visible.takeWhile { it.id != lastAtEnd }.count { it is TimelineItem.Event && !it.isOwn }
    if ((away && !around) || downInstead) {
        // (Around the button a touch is the button's, not the conversation's under it.)
        Box(Modifier.align(Alignment.BottomEnd).padding(end = Space.m, bottom = Space.m).zIndex(1f).keepsTouches()) {
            SmallFloatingActionButton(
                onClick = { scope.launch { toLatest() } },
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                modifier = Modifier.padding(top = Space.s, end = Space.xs).testTag("jump-latest"),
            ) { Icon(Drawing.Down.image, contentDescription = t("Jump to the latest message"), modifier = Modifier.size(22.dp)) }
            if (newBelow > 0) {
                Badge(
                    containerColor = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.align(Alignment.TopEnd),
                ) { Text(if (newBelow > 99) "99+" else newBelow.toString(), style = LocalTextStyle.current.tabular(), modifier = Modifier.testTag("jump-latest-count")) }
            }
        }
    }
    // How high what floats over the top of the messages is, for the day under it: the word that
    // a message is looked for, or the way up to what is new (the place a touch on it takes, and
    // its words), in pixels.
    var lookingHigh by remember { mutableIntStateOf(0) }
    var wayUpPlace by remember { mutableIntStateOf(0) }
    var wayUpWords by remember { mutableIntStateOf(0) }
    if (looking) {
        Surface(
            shape = CircleShape,
            color = MaterialTheme.colorScheme.secondaryContainer,
            shadowElevation = Elevation.raised,
            modifier = Modifier.align(Alignment.TopCenter).padding(top = Space.s).zIndex(1f).onSizeChanged { lookingHigh = it.height }
                .testTag("looking").semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.s),
                modifier = Modifier.padding(horizontal = Space.l, vertical = Space.s),
            ) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onSecondaryContainer)
                Text(t("Looking for the message…"), style = MaterialTheme.typography.labelLarge)
            }
        }
    } else if (unreadAbove) {
        // Gone, it no longer stands over the messages the picker measures from.
        DisposableEffect(pickerRoom) { onDispose { pickerRoom?.wayUpFoot = 0f } }
        FilledTonalButton(
            onClick = {
                following = false
                if (newLine > 0) {
                    scope.launch { state.animateScrollToItem(newLine, -state.layoutInfo.viewportSize.height * 2 / 3) }
                } else if (leftAt != null) {
                    onJumpTo(leftAt)
                }
            },
            // (Around the button a touch is the button's, not the conversation's under it.)
            // The picker under the box keeps a strip of the messages under it (PickerSize.kt).
            modifier = Modifier.align(Alignment.TopCenter).padding(top = Space.s).zIndex(1f).keepsTouches()
                .onGloballyPositioned { pickerRoom?.wayUpFoot = it.boundsInRoot().bottom }.onSizeChanged { wayUpPlace = it.height }
                .testTag("jump-unread"),
            contentPadding = WAY_UP_PADDING,
        ) {
            // Up, as a drawing before the words (an arrow among them before).
            Icon(Drawing.Upgrade.image, contentDescription = null, modifier = Modifier.size(ButtonDefaults.IconSize).testTag("jump-unread-drawing"))
            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
            Text(t("Jump to first unread"), Modifier.onSizeChanged { wayUpWords = it.height })
        }
    }
    // The day stands 8 under what floats over the top of the messages, however tall that is (as
    // on the web): under the way up to what is new, which a large size of text makes taller
    // than its 40 (the day stood at a fixed 56 from the top, and lay over it then), and under the
    // word that a message is looked for; 8 from the top where neither is there.
    val dayTop = with(LocalDensity.current) {
        when {
            looking -> Space.s + lookingHigh.toDp() + Space.s
            unreadAbove -> {
                // The button as Material draws it: as high as its words and the padding over and
                // under them, 40 at the least, in the middle of the place a touch on it takes
                // (48 at the least).
                val drawn = maxOf(
                    ButtonDefaults.MinHeight,
                    wayUpWords.toDp() + WAY_UP_PADDING.calculateTopPadding() + WAY_UP_PADDING.calculateBottomPadding(),
                )
                Space.s + (maxOf(wayUpPlace.toDp(), drawn) + drawn) / 2 + Space.s
            }
            else -> Space.s
        }
    }
    AnimatedVisibility(
        dayShown,
        enter = fadeIn(),
        exit = fadeOut(),
        modifier = Modifier.align(Alignment.TopCenter).padding(top = dayTop).zIndex(1f),
    ) {
        topDay?.let { day ->
            Surface(
                shape = CircleShape,
                color = MaterialTheme.colorScheme.surfaceContainerHighest,
                shadowElevation = Elevation.raised,
            ) {
                Text(
                    dayLabel(LocalContext.current, day),
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.padding(horizontal = Space.l).heightIn(min = DAY_CHIP).wrapContentHeight().testTag("day-chip"),
                )
            }
        }
    }
    val keyboardDown = rememberKeyboardDownOnDrag()
    // The choice of when pictures show, offered by the latest message of which something waits
    // to be asked for, until it is made (MediaOffer.kt).
    val asked = LocalMediaAsked.current
    val offerBy = if (mediaOffered() && mediaHidden(LocalPictureRules.current, LocalRoomPublic.current, own = false)) {
        visible.firstOrNull { item -> item is TimelineItem.Event && waitsInMessage(item, asked) }?.id
    } else {
        null
    }
    // What is read stays where it is as the messages grow shorter or taller from below: as the
    // box grows by a line or shrinks again, as an answer's card comes or goes, as the keyboard
    // or the picker comes up or goes away. The list starts at its foot, and keeps that where it
    // was: everything moved up with the box, a line at a time, as a long answer was written (the
    // owner's report, December 2026). As on the web and iOS, away from the end it is moved down
    // again by as much before it is drawn. At the end the latest stays over the box instead.
    val measured = remember(state) { IntArray(3) { -1 } }
    // Opens a run of changes, or closes it. Its line stays where it stands: the list would keep
    // what is under it, and take the line up by as much as opened, out from under the finger. At the
    // end of the conversation the end stays in sight, as for whatever comes there, up to where the
    // line is at the top.
    fun turn(changes: RoomChanges) {
        val line = state.layoutInfo.visibleItemsInfo.firstOrNull { it.key == changes.key }
        val opens = !changes.expanded
        openChanges = changes.turned(openChanges)
        if (changes.ids.any { it == marked }) marked = null
        if (line == null) return
        val atEnd = following
        val index = line.index + if (opens) changes.ids.size else -changes.ids.size
        if (atEnd) state.requestScrollToItem(0) else state.requestScrollToItem(index, -line.offset)
        // (Looked at again once they are laid out. The list can be measured once more as it was
        // before, which uses up what was asked of it; it then keeps the line by its key, and has
        // what opened out of sight under the foot.)
        val total = state.layoutInfo.totalItemsCount + if (opens) changes.ids.size else -changes.ids.size
        scope.launch {
            withTimeoutOrNull(LAID_OUT_WITHIN) {
                snapshotFlow { state.layoutInfo.totalItemsCount }.first { if (opens) it >= total else it <= total }
            } ?: return@launch
            if (state.isScrollInProgress) return@launch
            fun now() = state.layoutInfo.visibleItemsInfo.firstOrNull { it.key == changes.key }
            val place = latest.changes.entries.firstOrNull { it.value.key == changes.key }?.key ?: return@launch
            if (!atEnd) {
                if (now()?.offset != line.offset) state.scrollToItem(place, -line.offset)
                return@launch
            }
            if (state.firstVisibleItemIndex > 0 || state.firstVisibleItemScrollOffset > 0) state.scrollToItem(0)
            val top = state.layoutInfo.run { viewportEndOffset - afterContentPadding } - line.size
            if (!opens || now().let { it != null && it.offset <= top }) return@launch
            following = false
            state.scrollToItem(place, -top)
        }
    }
    LazyColumn(
        Modifier.fillMaxSize()
            .keepingWhatIsRead(state, measured, given = { pickerRoom?.given ?: 0 }, atEnd = { following }, rows = { latest })
            .nestedScroll(keyboardDown).testTag("messages"),
        state = state,
        reverseLayout = true,
        contentPadding = PaddingValues(start = Space.m, end = Space.l, top = Space.m, bottom = maxOf(Space.s, foot)),
    ) {
        itemsIndexed(shown, key = { index, item -> item?.id ?: rows.changes.getValue(index).key }) { index, item ->
            if (item == null) {
                val changes = rows.changes.getValue(index)
                InChatType { RoomChangesLine(changes) { turn(changes) } }
                return@itemsIndexed
            }
            // (Decided as the row is first drawn, and kept for as long as it is.)
            val coming = remember { arrivals.justCame(item.id) }
            // What is said, in the typeface chosen for conversations.
            Arriving(coming) {
            Column {
            InChatType {
                when (item) {
                    is TimelineItem.Event -> Choosable(item) {
                        EventRow(
                            client,
                            item,
                            older = shown.getOrNull(index + 1),
                            latest = item.id == latestWithServer,
                            found = item.eventId != null && item.eventId == marked,
                            pinned = item.eventId in pinned && item.body !is EventBody.Redacted,
                            onFile = onFile,
                            onProblem = onProblem,
                            onPerson = onPerson,
                            onActions = { inSight -> onActions(item, inSight) },
                            onThread = onThread,
                            onUnsent = { again -> onUnsent(item, again) },
                            onReact = { key -> onReact(item, key) },
                            onPoll = { answers -> onPoll(item, answers) },
                        )
                    }
                    is TimelineItem.DateDivider -> if (!inThread) {
                        DayLine(dayLabel(LocalContext.current, item.timestamp.toLong())) { dates = true }
                    } else {
                        Divider(dayLabel(LocalContext.current, item.timestamp.toLong()))
                    }
                    // (Not when nothing comes after it, as on the web: the newest come first here.)
                    is TimelineItem.ReadMarker -> if (index > 0) Divider(t("New"))
                    // The conversation's very first message has been reached.
                    is TimelineItem.TimelineStart -> Text(
                        t("This is the beginning of the conversation."),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(vertical = Space.m),
                    )
                }
            }
            // Under what waits, where a message's ground starts.
            if (item.id == offerBy) MediaOffer(client, Modifier.padding(start = gutter() - HALO_ACROSS, top = Space.xs, bottom = Space.xs))
            }
            }
        }
        // Where older messages would be (the top: the list is laid out from the bottom): that
        // they did not come, and the way to ask again at once rather than in a while.
        if (olderFailed && !atStart) {
            item(key = "older-failed") {
                Box(Modifier.fillMaxWidth().padding(vertical = Space.xs).testTag("older-failed"), contentAlignment = Alignment.Center) {
                    ErrorText(t("Older messages could not be loaded."), Modifier.padding(start = Space.l, end = Space.s), onRetry = { askedAgain.value += 1 })
                }
            }
        }
    }
    // (Over the messages, as the last thing in the box.)
    EffectLayer(playing, onDone = { playing = null }, Modifier.matchParentSize())
    }
}

/**
 * Which rows of a conversation have just come in at its newest end, for them to be seen
 * coming in ([Arriving]). The first rows it is told of are what the conversation opened
 * with. After that, rows new to it that stand before all it knew (newer than all of it)
 * have come in; not rows that come in above (older ones loaded), nor in between (a message
 * that can now be read). A list with nothing in common with the one before (the timeline
 * began again after a gap), or with more new at its end than a few, came all at once, and
 * is simply shown.
 */
private class Arrivals {
    private var last: List<TimelineItem>? = null
    private val came = HashMap<String, Long>()

    /** Told of every list shown, newest first. */
    fun saw(shown: List<TimelineItem>) {
        if (shown === last) return
        val before = last
        last = shown
        if (before.isNullOrEmpty()) return
        // The first of the newest rows that it knew; past the first few, all came at once. (Looked
        // for among those it knew from their newest on, where it mostly is: not every row of the
        // conversation put in a set each time something changes in it.)
        val firstKnown = (0..minOf(ARRIVALS_AT_ONCE, shown.lastIndex)).firstOrNull { at ->
            val id = shown[at].id
            before.any { it.id == id }
        } ?: return
        if (firstKnown == 0) return
        val now = SystemClock.uptimeMillis()
        came.entries.removeAll { now - it.value > ARRIVAL_FRESH }
        for (row in shown.subList(0, firstKnown)) came[row.id] = now
    }

    /** Whether the row came in a moment ago, so that it is drawn coming in. */
    fun justCame(id: String): Boolean = came[id]?.let { SystemClock.uptimeMillis() - it < ARRIVAL_FRESH } == true
}

/** At most how many rows come in at the newest end at once and are still seen coming in. */
private const val ARRIVALS_AT_ONCE = 5

/**
 * How soon after it came in a row has to be drawn to be seen coming in: at once, where the
 * reader is at the end; one that came while they were further up is simply there when they
 * come down to it.
 */
private const val ARRIVAL_FRESH = 1000L

/** How far a row that comes in rises into its place, from the side of the box. */
private val ARRIVAL_RISE = 8.dp

/**
 * A row of the conversation, which fades in and rises into its place at `medium` if it is
 * [coming] in just now, and is simply there if not. Its place is where it ends up all along:
 * nothing else moves for it, and the list's end is where it was.
 */
@Composable
private fun Arriving(coming: Boolean, content: @Composable () -> Unit) {
    if (!coming) {
        content()
        return
    }
    val there = remember { Animatable(0f) }
    LaunchedEffect(Unit) { there.animateTo(1f, tween(Motion.medium, easing = Motion.enter)) }
    Box(
        Modifier.graphicsLayer {
            alpha = there.value
            translationY = (1f - there.value) * ARRIVAL_RISE.toPx()
        },
    ) { content() }
}

/** The line of a day among the messages, which leads to other days (as on the web, and in Element). */
@Composable
private fun DayLine(label: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = Space.xs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        HorizontalDivider(Modifier.weight(1f))
        TextButton(onClick = onClick, modifier = Modifier.testTag("day-line").semantics { onClick(t("Go to a date")) { onClick(); true } }) {
            Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        HorizontalDivider(Modifier.weight(1f))
    }
}

/** The start of the day `daysBack` days before today, or `monthsBack` months, here. */
private fun dayStart(daysBack: Int, monthsBack: Int = 0): Long = java.util.Calendar.getInstance().run {
    set(java.util.Calendar.HOUR_OF_DAY, 0)
    set(java.util.Calendar.MINUTE, 0)
    set(java.util.Calendar.SECOND, 0)
    set(java.util.Calendar.MILLISECOND, 0)
    add(java.util.Calendar.DAY_OF_MONTH, -daysBack)
    add(java.util.Calendar.MONTH, -monthsBack)
    timeInMillis
}

/** Where to go from a day's line: yesterday, a week or a month back, the beginning, or a day chosen. */
@Composable
private fun GoToDateDialog(onDismiss: () -> Unit, onFrom: (Long) -> Unit, onChoose: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("Go to a date")) },
        text = {
            Column(Modifier.fillMaxWidth()) {
                for ((label, tag, from) in listOf(
                    Triple(t("Yesterday"), "date-yesterday", { dayStart(1) }),
                    Triple(t("A week ago"), "date-week", { dayStart(7) }),
                    Triple(t("A month ago"), "date-month", { dayStart(0, 1) }),
                    Triple(t("The beginning"), "date-beginning", { 0L }),
                )) {
                    TextButton(onClick = { onFrom(from()) }, modifier = Modifier.fillMaxWidth().testTag(tag)) {
                        Text(label, modifier = Modifier.fillMaxWidth())
                    }
                }
                TextButton(onClick = onChoose, modifier = Modifier.fillMaxWidth().testTag("date-choose")) {
                    Text(t("Choose a date…"), modifier = Modifier.fillMaxWidth())
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/** Choosing a day to go to, up to today; given as the start of that day, here. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChooseDayDialog(onDismiss: () -> Unit, onDay: (Long) -> Unit) {
    val now = System.currentTimeMillis()
    val picking = rememberDatePickerState(
        // (Material's date picker counts in days of UTC.)
        initialSelectedDateMillis = now + java.util.TimeZone.getDefault().getOffset(now),
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis <= now + java.util.TimeZone.getDefault().getOffset(now)
        },
    )
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                enabled = picking.selectedDateMillis != null,
                onClick = {
                    val chosen = picking.selectedDateMillis ?: return@TextButton
                    val utc = java.util.Calendar.getInstance(java.util.TimeZone.getTimeZone("UTC")).apply { timeInMillis = chosen }
                    val here = java.util.Calendar.getInstance().apply {
                        clear()
                        set(utc.get(java.util.Calendar.YEAR), utc.get(java.util.Calendar.MONTH), utc.get(java.util.Calendar.DAY_OF_MONTH))
                    }
                    onDay(here.timeInMillis)
                },
                modifier = Modifier.testTag("date-go"),
            ) { Text(t("Go")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    ) { DatePicker(state = picking) }
}

@Composable
private fun Divider(label: String) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        HorizontalDivider(Modifier.weight(1f))
        Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        HorizontalDivider(Modifier.weight(1f))
    }
}

/** The sender's picture beside the first message of a group. */
private val PICTURE = 32.dp

/**
 * Where the text of every message starts: a little inside the right edge of the sender's
 * picture, as in Element X. Under the name the text starts below the
 * picture ([NAME_GAP]), so the two never meet; the name beside it keeps clear of it
 * ([NAME_CLEAR]). The measures are Element X's, taken from it on the same emulator: its
 * text starts 2 dp inside the picture's edge and 3 dp below it, its name 6 dp past it, the
 * top of its letters 5 dp below the picture's top.
 */
private val GUTTER = 29.dp

/**
 * The other one of a conversation of two, encrypted or not, with nobody else in it or invited (the
 * core says so): their messages stand without their name and picture, as the user's own do (chosen
 * on 26 December 2026; as on the web and iOS). Null in any other room.
 */
internal val LocalAloneWith = compositionLocalOf<String?> { null }

/**
 * [GUTTER], or in a conversation of two no more than the ground's own reach: no picture stands there,
 * nor is room kept for one, and it starts as far from its edge as the user's own from theirs (the
 * list keeps 12 at its start and 16 at its end). Beside what a third one wrote there, who has left
 * since, one does ([sender]).
 */
@Composable
internal fun gutter(sender: String? = null): Dp {
    val alone = LocalAloneWith.current
    return if (alone == null || (sender != null && sender != alone)) GUTTER else HALO_ACROSS + Space.xs
}

/** How much further in the name beside the picture starts than the text under it. */
private val NAME_CLEAR = 7.5.dp

/** The room under the name, which brings the text below the picture. */
private val NAME_GAP = 8.dp

/**
 * How much lower the name beside the picture stands than the top of its place: where it stood
 * on the message's ground, as measured (the web's `--name-drop`, iOS's `nameDrop`).
 */
private val NAME_DROP = 1.dp

/**
 * How far a message's ground (or its highlight) reaches past it, so that its edge keeps off
 * the text: as far as Element X's bubbles reach past theirs (measured on the same emulator).
 */
private val HALO_ACROSS = 12.dp
private val HALO_DOWN = 5.dp

/** The room over and under a message's words inside its ground, besides [HALO_DOWN] (iOS's `MessageMeasure.wordsDown`, added to its `down`). */
private val WORDS_DOWN = 1.dp

/** On the right, where the time is, a little less: Element X's time is as near its edge. */
private val HALO_END = 8.dp

/** How much lower the time sits than the bottom of what it is beside: Element X's. */
private val STAMP_DROP = 1.dp

/** The corners of a message's ground. */
private val GROUND_CORNER = 12.dp

/** The most of the screen's width a message's ground takes: Element X's bubbles take 78%. */
private const val GROUND_SHARE = 0.78f

/** The space between two messages of a group: between their grounds. */
private val BETWEEN = 2.dp

/**
 * The space over a run of messages (another sender, or the same after a while): the web's
 * `--run-gap`, iOS's `runGap`.
 */
private val RUN_GAP = 14.dp

/**
 * How far the reactions under a message reach up over the bottom of its ground: its padding
 * there, and a dp more, which keeps them off the words.
 */
private val REACTIONS_OVER = 6.dp

/** How large a reaction is, of its own size, as it starts to come in. */
private const val CHIP_FROM = 0.8f

/** The least room between the end of a message's last line and its time beside it. */
private val STAMP_GAP = 10.dp

/**
 * The tallest a picture or a video in a message is shown: a tall one is narrower, not
 * taller than this.
 */
private val PICTURE_TALLEST = 360.dp

/** How far the time on a picture, or a video's length, stands from its corner (the web's `--pill-inset`). */
private val PILL_INSET = 8.dp

/**
 * Where the line of who is typing stands at the foot of the conversation: its words 20 in
 * from the side (as on the web and iOS), on a ground 4 wider at either side.
 */
private val TYPING_ACROSS = 20.dp

/**
 * How far the line of who is typing keeps from the conversation's other side: clear of the
 * button down to the latest (40 across, 16 in, 8 more).
 */
private val TYPING_CLEAR = 64.dp

/** The day's chip over the conversation: as high as Material's chips, its words in the middle. */
private val DAY_CHIP = 32.dp

/** Around the words and the drawing of the way up to what is new: Material's for a button with an icon. */
private val WAY_UP_PADDING = ButtonDefaults.ButtonWithIconContentPadding

/**
 * The ground of every message that is not highlighted: a little off the conversation's own,
 * so that each message stands apart from it; a step stronger than
 * Element X's bubbles (#F0F2F5 on white). A link's card on it has the
 * conversation's ground (LinkCard).
 */
@Composable
private fun messageGround(): Color = MaterialTheme.colorScheme.surfaceContainerHigh

/**
 * The ground of the user's own messages: a step beyond everyone else's, as much as Element
 * X's (#E1E6EC against #F0F2F5), in smaltino's own in grey; the theme's
 * (Colors.kt's InChatRoles).
 */
@Composable
private fun ownGround(): Color = themeColours().inChat.own

/**
 * A message that names the user: the theme's container colour; in smaltino's own dark 60% of
 * it over the conversation's black, where at full strength it glared.
 * The theme's (Colors.kt's InChatRoles), as on the web and iOS.
 */
@Composable
private fun mentionColour(): Color = themeColours().inChat.mention

/**
 * A picture or video that waits to be asked for: Material's outlined button, its words in the
 * accent, as the web's and iOS's (a button beside the main thing, docs/STYLE.md), where
 * Material's own are in on-surface-variant. Every theme holds the accent's words to 4.5:1 on
 * each ground of a message (pairs.json), one that names the user and one a search led to too.
 */
@Composable
private fun waitingColours() = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.primary)

private val LocalGoToMessage = compositionLocalOf<(String) -> Unit> { error("No room open") }

/** The way into the room's call, from the word of a call that goes on; none while not offered. */
private val LocalCallJoin = compositionLocalOf<(() -> Unit)?> { null }

/** The first of the calls the room offers (in a conversation of two by voice), from the word of one nobody answered; none while one goes on. */
private val LocalCallBack = compositionLocalOf<(() -> Unit)?> { null }

/**
 * Who sent a message, as the name over it says: their name, or the first part of their
 * Matrix ID where they have none. A name that someone else in the conversation has too
 * comes with the Matrix ID beside it (the core says when): one could write as the other.
 */
internal fun senderOf(item: TimelineItem.Event): String {
    val name = item.senderName ?: return localpart(item.sender)
    return if (item.senderNameAmbiguous) "$name (${item.sender})" else name
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalLayoutApi::class)
@Composable
private fun EventRow(
    client: Client,
    item: TimelineItem.Event,
    older: TimelineItem?,
    /** Whether this is the latest message that the server has. */
    latest: Boolean,
    /** Whether a link, a search or what is pinned has led to this message, and the reader is still there. */
    found: Boolean,
    /** Whether the room keeps it pinned. */
    pinned: Boolean,
    /** Called with a picture to look at by itself, or another file to keep. */
    onFile: (OneFile) -> Unit,
    onProblem: (String) -> Unit,
    /** Called with the Matrix ID of someone whose name was touched. */
    onPerson: (String) -> Unit,
    /** Called with its links that are in sight ([linksInSight]). */
    onActions: (List<String>?) -> Unit,
    /** Called with the event ID of a message to open the thread under it. None in a thread. */
    onThread: ((String) -> Unit)?,
    /** For a message that was not sent: called with true to try again, false to give it up. */
    onUnsent: (Boolean) -> Unit,
    onReact: (String) -> Unit,
    /** Called with the answers to vote for in a poll, or with none of them to end it. */
    onPoll: (List<String>?) -> Unit,
) {
    val sender = senderOf(item)
    narration(item.body, sender, item.isOwn)?.let { line ->
        // Whom the line is about: who joined or left, which need not be who did it.
        val about = when (val body = item.body) {
            is EventBody.Membership -> body.userId
            is EventBody.ProfileChange -> body.userId
            else -> item.sender
        }
        val standing = (item.body as? EventBody.Call)?.standing
        // The word of a call has its time beside it, as a message has, and then the way into the
        // call while it goes on, or to call back where nobody answered; on the next line where
        // they do not fit.
        FlowRow(Modifier.padding(start = gutter() - Space.xs), itemVerticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier
                    .clip(RoundedCornerShape(Radius.xs))
                    // (Gone to, it is marked as a message is.)
                    .then(if (found) Modifier.background(foundColor()).semantics { foundMessage() } else Modifier)
                    .clickable(onClickLabel = t("About this person")) { onPerson(about) }
                    // Its words are its own, not only its text's: where a toast lies over the line
                    // (Toast.kt), a screen reader is no longer given the text under it, while the
                    // margin a touch has around the line, which reaches past the toast, is still
                    // there to be touched and has to say what it is.
                    .semantics { contentDescription = line }
                    .padding(Space.xs),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                Avatar(client, item.sender, item.senderAvatar, sender, 14.dp)
                Text(line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (standing != null) {
                Text(
                    clockTime(LocalContext.current, item.timestamp.toLong()),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = Space.xs).testTag("call-item-time"),
                )
            }
            val (way, label, tag) = when (standing) {
                is CallStanding.Ongoing -> Triple(LocalCallJoin.current, t("Join"), "call-item-join")
                is CallStanding.Missed -> Triple(LocalCallBack.current, t("Call back"), "call-item-back")
                is CallStanding.Unanswered -> Triple(LocalCallBack.current, t("Call again"), "call-item-back")
                else -> Triple(null, "", "")
            }
            if (way != null) TextButton(onClick = way, modifier = Modifier.testTag(tag)) { Text(label) }
        }
        return
    }
    // Whether the message has been drawn before: a reaction that comes to it after that is
    // seen coming. (Not state: it changes nothing drawn by itself.)
    val drawn = remember { BooleanArray(1) }
    SideEffect { drawn[0] = true }

    val continues = older is TimelineItem.Event &&
        older.sender == item.sender &&
        narration(older.body, "") == null &&
        item.timestamp.toLong() - older.timestamp.toLong() < GROUP_WITHIN
    val (text, quiet) = messageText(item.body)
    val highlight = when {
        found -> foundColor()
        item.highlighted -> mentionColour()
        item.isOwn -> ownGround()
        else -> messageGround()
    }
    // The user's own messages stand on the right, without their picture and name; everyone
    // else's on the left, as in Element X. In a conversation of two the other one's stand without
    // them too, where only a screen reader needs to be told.
    val mine = item.isOwn
    val plain = LocalAloneWith.current == item.sender
    val introduced = !continues && !mine && !plain
    val ground = MaterialTheme.colorScheme.background
    // What its writer hid and the reader opened, and the links that leaves in sight.
    val opened = rememberOpened(item.body)
    val inSight = remember(item.links, opened.value) { linksInSight(item.links, opened.value) }
    val act = { onActions(inSight) }
    // What a long press does, as it is now: the listener for it is set up once.
    val actNow by rememberUpdatedState(act)
    val feel = LocalHapticFeedback.current
    // Whether the sender's menu is open, after a long press on their name or picture
    // (PersonMenu.kt): what can be done about them, where a touch shows who they are.
    var personMenu by remember(item.id) { mutableStateOf(false) }
    // The picture overlaps the corner of the message beside it (see GUTTER), so the two lie
    // over each other rather than side by side.
    Box(
        Modifier
            .fillMaxWidth()
            .padding(top = if (continues) 0.dp else RUN_GAP)
            // Room for the message's ground to reach past it above and below, rather than over
            // the messages around it, and a little space between it and theirs.
            .padding(vertical = HALO_DOWN + BETWEEN / 2),
    ) {
        // (Where the name would stand, taking no room.)
        if (plain && !continues) Box(Modifier.size(1.dp).semantics { contentDescription = sender }.testTag("said-by"))
        // The picture does what the name beside it does: it shows who this is. It lies over the
        // corner of the message's ground, with a ring of the conversation's keeping the two apart.
        if (introduced) {
            Avatar(
                client,
                item.sender,
                item.senderAvatar,
                sender,
                PICTURE,
                Modifier
                    .zIndex(1f)
                    .padding(top = Space.xxs)
                    .drawBehind { drawCircle(ground, radius = size.minDimension / 2 + 2.dp.toPx()) }
                    .clip(CircleShape)
                    .combinedClickable(
                        onClickLabel = t("About {sender}", "sender" to sender),
                        onLongClickLabel = t("Actions for {name}", "name" to sender),
                        onLongClick = { personMenu = true },
                    ) { onPerson(item.sender) }
                    .semantics { contentDescription = t("Picture of {sender}", "sender" to sender) },
            )
        }
        // What ends the message has the message's time in its bottom right corner (Stamped).
        val failed = item.sendState is SendState.Failed
        val under = item.thread
        val root = item.eventId
        val threaded = under != null && root != null && onThread != null
        val ending = when {
            threaded -> Ending.THREAD
            failed -> Ending.FAILED
            text.isNotEmpty() -> Ending.WORDS
            else -> Ending.OTHER
        }
        // A picture or a video by itself stands without a ground, as wide as a ground may
        // be and where one would be, with its time on it, as in Element X. With words, an answered or forwarded message, or a highlight, it is on
        // the ground.
        val media = item.body as? EventBody.Media
        val files = remember(item) { filesOf(item) }
        val seekArea = if (media?.media == MediaKind.AUDIO && !media.voice) remember { SeekArea() } else null
        val bare = media != null && (media.media == MediaKind.IMAGE || media.media == MediaKind.VIDEO) &&
            ending == Ending.OTHER && item.replyTo == null && item.forwardedFrom == null && !found && !item.highlighted
        val edited = item.edited
        val time = clockTime(LocalContext.current, item.timestamp.toLong())
        val stampIn: @Composable (Color) -> Unit = { colour ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
                val small = MaterialTheme.typography.labelSmall
                item.shield?.let { ShieldMark(it, colour) }
                // Shared with the user as they were invited, sent before they came (MSC4268).
                item.sharedBy?.let { SharedMark(it, colour) }
                if (pinned) PinMark(colour)
                if (edited) Text(t("(edited)"), style = small, color = colour)
                Text(time, style = small, color = colour)
            }
        }
        val stamp: @Composable () -> Unit = { stampIn(MaterialTheme.colorScheme.onSurfaceVariant) }
        // (The end padding keeps the ground as far from the screen's right edge as Element X
        // keeps its bubbles.)
        val widest = (LocalConfiguration.current.screenWidthDp * GROUND_SHARE).dp - HALO_ACROSS - HALO_END
        Column(
            Modifier.padding(start = gutter(item.sender), end = HALO_END).fillMaxWidth(),
            horizontalAlignment = if (mine) Alignment.End else Alignment.Start,
        ) {
            // The name stands over the message, beside the picture, off its ground: only the
            // message is on that, and its time is in the ground's corner.
            if (introduced) {
                // (The sender's menu opens from the name, for the picture beside it as well.)
                Box {
                    Text(
                        sender,
                        color = hueOf(item.sender).ink,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = lines(1),
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .padding(start = NAME_CLEAR, top = NAME_DROP, bottom = NAME_GAP)
                            .clip(RoundedCornerShape(Radius.xs))
                            .combinedClickable(
                                onClickLabel = t("About {sender}", "sender" to sender),
                                onLongClickLabel = t("Actions for {name}", "name" to sender),
                                onLongClick = { personMenu = true },
                            ) { onPerson(item.sender) },
                    )
                    // (Only while asked for: nothing of it is asked of the core for every row.)
                    if (personMenu) PersonMenu(client, LocalRoomId.current, item.sender, sender, expanded = true) { personMenu = false }
                }
            }
            // The message and its reactions, which start where it starts.
            Column(horizontalAlignment = if (mine) Alignment.End else Alignment.Start) {
                // A touch on the message lights the whole of its ground, in the ground's shape
                // (Material's ripple, drawn over the ground's place); the touch itself is taken
                // where the message is, as before. What in it has a touch of its own (a picture,
                // a link card, the thread under it) lights itself instead.
                val pressed = remember { MutableInteractionSource() }
                Column(
                    Modifier
                        // As wide as what it holds, up to most of the screen's width, as Element
                        // X's bubbles are; what fills its width (a time, a poll) fills that.
                        .widthIn(max = widest)
                        .then(
                            if (bare) {
                                // (Its touches too: a long press anywhere on the picture.)
                                Modifier.overGround()
                            } else {
                                Modifier
                                    .width(IntrinsicSize.Max)
                                    // The message's ground, or its highlight, reaching past it
                                    // all round, as Element X's bubbles do; the text stays where it is.
                                    .drawBehind {
                                        val across = HALO_ACROSS.toPx()
                                        val down = HALO_DOWN.toPx()
                                        drawRoundRect(
                                            highlight,
                                            topLeft = Offset(-across, -down),
                                            size = Size(size.width + across + HALO_END.toPx(), size.height + 2 * down),
                                            cornerRadius = CornerRadius(GROUND_CORNER.toPx()),
                                        )
                                    }
                                    // The ripple's place: the ground's, and its shape.
                                    .overGround()
                                    .clip(RoundedCornerShape(GROUND_CORNER))
                                    .indication(pressed, ripple())
                                    .padding(start = HALO_ACROSS, top = HALO_DOWN, end = HALO_END, bottom = HALO_DOWN)
                                    // What it holds is drawn inside its place, in what is drawn
                                    // only: a touch beside its edge still reaches what is there
                                    // (the thread under it, a sound's button). Square: what in
                                    // it is rounded rounds itself (a picture, a card, a map),
                                    // and a table that reaches its corners is drawn whole, as
                                    // on the web and iOS (Radius.s here cut a table's corner
                                    // lines, until 2026-12-03).
                                    .clipDrawn(RectangleShape)
                            },
                        )
                        // The message gone to says so, and is said as it is marked.
                        .then(if (found) Modifier.semantics { foundMessage() } else Modifier)
                        // A long press offers what can be done with the message, also a long press
                        // on a link or a picture in it, which would otherwise keep the touch to
                        // itself. It is felt, once, wherever it was.
                        .then(seekArea?.message ?: Modifier)
                        .longPressAnywhere(except = seekArea) {
                            feel.performHapticFeedback(Haptics.opens)
                            actNow()
                        }
                        // (A picture by itself is the message: it offers them itself, below.)
                        .then(
                            if (bare) {
                                Modifier
                            } else {
                                Modifier.combinedClickable(
                                    interactionSource = pressed,
                                    indication = null,
                                    onLongClickLabel = t("Message actions"),
                                    onLongClick = act,
                                    // (Felt from the long press above, which sees every one.)
                                    hapticFeedbackEnabled = false,
                                    onClick = {},
                                )
                            },
                        )
                        .padding(vertical = if (bare) 0.dp else WORDS_DOWN),
                ) {
                    item.forwardedFrom?.let { Forwarded(it) }
                    item.replyTo?.let { Quote(client, it) }
                    // Others' pictures and videos as the user wants them shown (PictureRules.kt):
                    // this one when asked; one asked for stays shown.
                    for (file in files) key(file.id) {
                        val body = file.body
                        val (asked, ask) = askedFor(body.source)
                        val waits = (body.media == MediaKind.IMAGE || body.media == MediaKind.VIDEO) && !asked &&
                            mediaHidden(LocalPictureRules.current, LocalRoomPublic.current, item.isOwn)
                        if (waits) {
                            OutlinedButton(onClick = ask, colors = waitingColours(), modifier = Modifier.padding(Space.xs).testTag("media-hidden")) {
                                Column {
                                    Text(if (body.media == MediaKind.IMAGE) t("Show the picture") else t("Show the video"))
                                    Text(file.title, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        } else Attached(
                            client,
                            body,
                            title = file.title,
                            onProblem = onProblem,
                            wide = if (bare) widest + HALO_ACROSS + HALO_END else widest,
                            on = if (bare) stampIn else null,
                            slider = seekArea?.slider ?: Modifier,
                            // (To those who hear the screen read: a touch held is caught above.)
                            also = if (bare) {
                                Modifier.semantics { onLongClick(t("Message actions")) { actNow(); true } }
                            } else {
                                Modifier
                            },
                        ) { onFile(file) }
                    }
                    (item.body as? EventBody.Location)?.takeIf { it.place != null }?.let { PlaceCard(it) }
                    (item.body as? EventBody.LiveLocation)?.let { LiveLocationCard(it, client, own = item.isOwn) }
                    (item.body as? EventBody.Poll)?.let { poll ->
                        Poll(
                            poll,
                            me = client.userId(),
                            mayVote = item.actionable,
                            onVote = { onPoll(it) },
                            onEnd = if (item.isOwn) ({ onPoll(null) }) else null,
                        )
                    }
                    if (text.isNotEmpty()) {
                        val words = formatted(item.body, opened, namesRoom = item.namesRoom, onPerson)
                        val laid = remember { arrayOfNulls<TextLayoutResult>(1) }
                        Stamped(ending == Ending.WORDS, stamp, lastLine = { laid[0] }, across = remember(words) { endsInBlock(words) }) {
                            Column {
                                Words(
                                    // Something one does (`/me waves`) reads with one's name before it.
                                    if (item.body is EventBody.Emote) remember(words, sender) { AnnotatedString("$sender ") + words } else words,
                                    onPerson,
                                    color = if (quiet) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onBackground,
                                    fontStyle = if (quiet || item.body is EventBody.Emote) FontStyle.Italic else FontStyle.Normal,
                                    large = item.emojiOnly,
                                    onTextLayout = { laid[0] = it },
                                )
                                // Also on one's own still on its way, or not sent: what went along
                                // is theirs to see at once (the core reads it from what is sent).
                                if (item.body !is EventBody.Media && item.body !is EventBody.Gallery) {
                                    LinkCard(client, text, formattedOf(item.body), item.linkPreview, own = item.isOwn, inSight = inSight)
                                }
                            }
                        }
                    }
                    // It is tried again by itself, after a while; the user need not wait for that,
                    // and need not keep what they no longer want sent.
                    if (failed) {
                        Stamped(ending == Ending.FAILED, stamp) {
                            Column {
                                Text(t("Not sent"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.error)
                                // Why, in the app's words for the kind of failure; then, quieter,
                                // what the server said (as on the web and iOS).
                                (item.sendState as? SendState.Failed)?.let { failure ->
                                    Text(
                                        unsentWords(failure.why),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.error,
                                        modifier = Modifier.testTag("not-sent-why"),
                                    )
                                    unsentDetail(failure)?.let {
                                        Text(
                                            it,
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            modifier = Modifier.testTag("not-sent-detail"),
                                        )
                                    }
                                }
                                Row(horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
                                    TextButton(onClick = { onUnsent(true) }, modifier = Modifier.testTag("send-again")) { Text(t("Try again")) }
                                    DangerTextButton(onClick = { onUnsent(false) }, modifier = Modifier.testTag("unsent-delete")) { Text(t("Delete")) }
                                }
                            }
                        }
                    }
                    // The thread under it: how many answers, and the latest; a touch opens it.
                    if (under != null && root != null && onThread != null) {
                        Stamped(ending == Ending.THREAD, stamp) {
                            Row(
                                Modifier
                                    .padding(top = Space.xs)
                                    .clip(RoundedCornerShape(Radius.s))
                                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(Radius.s))
                                    .clickable(onClickLabel = t("Open the thread")) { onThread(root) }
                                    .padding(horizontal = Space.s, vertical = Space.xs)
                                    .testTag("thread-under"),
                                horizontalArrangement = Arrangement.spacedBy(Space.s),
                            ) {
                                Text(
                                    if (under.replies == 1u) t("1 reply") else t("{n} replies", "n" to under.replies),
                                    style = MaterialTheme.typography.bodySmall,
                                    fontWeight = FontWeight.SemiBold,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                                under.latestText?.let { latest ->
                                    Text(
                                        "${under.latestSender}: ${oneLine(latest)}",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = lines(1, PREVIEW_LINES),
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                    if (ending == Ending.OTHER && !bare) Box(Modifier.align(Alignment.End).offset(y = STAMP_DROP)) { stamp() }
                }
                // The reactions under the message, lying a little over the bottom of its ground,
                // as in WhatsApp; from its start, on either side. Their
                // row opens out as the first comes, and folds away as the last goes, as a band
                // does (Moving.kt).
                BandOf(
                    item.reactions.takeIf { it.isNotEmpty() },
                    Modifier
                        .align(Alignment.Start)
                        .layout { measurable, constraints ->
                            val chips = measurable.measure(constraints)
                            // (The ground reaches HALO_DOWN past the message.)
                            val lift = (REACTIONS_OVER - HALO_DOWN).roundToPx()
                            layout(chips.width, (chips.height - lift).coerceAtLeast(0)) { chips.place(0, -lift) }
                        },
                ) { reactions ->
                    val listReactions = LocalReactionsList.current
                    val chip = RoundedCornerShape(Radius.full)
                    Row(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                        for (reaction in reactions) key(reaction.key) {
                            // One that comes once the message is there grows in from a little
                            // smaller as it fades in, at `short`; those the message came with
                            // are simply there.
                            val coming = remember { if (drawn[0]) Animatable(0f) else null }
                            if (coming != null) LaunchedEffect(Unit) { coming.animateTo(1f, tween(Motion.short, easing = Motion.enter)) }
                            ReactionLabel(
                                client,
                                reaction.key,
                                " ${reaction.count}",
                                // (Figures of one width: a count that changes moves nothing,
                                // and changes in place.)
                                style = MaterialTheme.typography.labelLarge.tabular(),
                                color = if (reaction.own) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurface,
                                counted = reaction.count.toLong(),
                                modifier = Modifier
                                    .then(
                                        if (coming == null) {
                                            Modifier
                                        } else {
                                            Modifier.graphicsLayer {
                                                val there = coming.value
                                                alpha = there
                                                scaleX = CHIP_FROM + (1f - CHIP_FROM) * there
                                                scaleY = scaleX
                                            }
                                        },
                                    )
                                    // A chip: the user's own filled, the others on the
                                    // conversation's ground; both edged, as they lie over
                                    // the message's ground and the conversation's at once.
                                    .clip(chip)
                                    // A touch adds the user's own to it, or takes it back; a
                                    // long one lists who gave which.
                                    .combinedClickable(
                                        onClickLabel = t("React"),
                                        onLongClickLabel = t("Reactions"),
                                        onLongClick = { listReactions(item.reactions) },
                                        onClick = { if (item.actionable) onReact(reaction.key) },
                                    )
                                    .testTag("reaction")
                                    .background(if (reaction.own) MaterialTheme.colorScheme.secondaryContainer else ground)
                                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, chip)
                                    .padding(horizontal = Space.m, vertical = Space.xs),
                            )
                        }
                    }
                }
            }
            // Where the message stands, under it on the right, off its ground, as in Element X:
            // who has read up to it, else whether it is on its way or with
            // the server. A picture of one's own says so in words, and on its way it can be
            // stopped (as on the web).
            val ownPicture = item.isOwn && media?.media == MediaKind.IMAGE
            val standing: (@Composable () -> Unit)? = when {
                item.readBy.isNotEmpty() -> ({ Readers(client, item.readBy) })
                item.sendState is SendState.Sending && ownPicture -> ({ PendingPicture(onStop = { onUnsent(false) }, Modifier.widthIn(max = widest)) })
                item.sendState is SendState.Sending -> ({ Receipt(sent = false) })
                item.isOwn && latest -> ({ Receipt(sent = true, words = if (ownPicture) t("Sent") else null) })
                else -> null
            }
            // Its place grows and shrinks as it comes and goes, rather than at once: as who has
            // read up to where moves on from one message to the next, what is above moves with
            // it smoothly.
            Box(Modifier.align(Alignment.End).animateContentSize(tween(Motion.medium, easing = Motion.standard))) {
                if (standing != null) Box(Modifier.padding(top = HALO_DOWN + Space.xs)) { standing() }
            }
        }
    }
}

/** The message that another one answers, as far as it is known. */
/** What a message ends with, which gets the message's time in its corner. */
private enum class Ending { WORDS, FAILED, THREAD, OTHER }

/**
 * What ends a message, with the message's time ([stamp]) in the bottom right corner of the
 * message's ground, as in Element X: beside its last line when there is
 * room there, else under it. Where something else ends the message, [stamped] is false and
 * this is [content] alone.
 */
@Composable
private fun Stamped(
    stamped: Boolean,
    stamp: @Composable () -> Unit,
    /** If [content] is words (and what follows them, if anything): how they were laid out. */
    lastLine: () -> TextLayoutResult? = { null },
    /**
     * Whether what is last in [content] reaches across it (a block of code's ground, at the
     * end of words): the time is then under it, as on the web, and takes no room beside it.
     */
    across: Boolean = false,
    content: @Composable () -> Unit,
) {
    if (!stamped) {
        content()
        return
    }
    Layout(content = {
        Box { content() }
        Box { stamp() }
    }) { (body, time), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val written = body.measure(loose)
        val clock = time.measure(loose)
        // Where the last line ends: of the words, unless something follows them (a link's
        // card); of the whole, otherwise.
        val words = lastLine()?.takeIf { written.height <= it.size.height + 1 }
        val ends = words?.getLineRight(words.lineCount - 1) ?: written.width.toFloat()
        // (The gap in whole pixels both times: a bubble made just wide enough for the time
        // beside must find it fits there.)
        val gap = STAMP_GAP.roundToPx()
        val width = when {
            constraints.hasBoundedWidth -> constraints.maxWidth
            across -> maxOf(written.width, clock.width)
            else -> written.width + gap + clock.width
        }
        val beside = !across && ends + gap + clock.width <= width + 0.5f
        val height = if (beside) maxOf(written.height, clock.height) else written.height + clock.height
        layout(width, height) {
            written.place(0, 0)
            // (A little lower, into the ground's padding below it.)
            clock.place(width - clock.width, height - clock.height + STAMP_DROP.roundToPx())
        }
    }
}

@Composable
private fun Quote(client: Client, reply: ReplyPreview) {
    val goToMessage = LocalGoToMessage.current
    Row(
        Modifier
            .height(IntrinsicSize.Min)
            .clickable(role = Role.Button, onClickLabel = t("Go to the message")) { goToMessage(reply.eventId) }
            .padding(vertical = Space.xxs),
    ) {
        Box(Modifier.width(2.dp).fillMaxHeight().background(MaterialTheme.colorScheme.onSurfaceVariant))
        reply.picture?.let { SmallPicture(client, it, Modifier.padding(start = Space.s)) }
        Column(Modifier.padding(start = Space.s)) {
            reply.sender?.let { Text(it, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold) }
            Text(
                reply.text?.let(::oneLine) ?: t("An earlier message"),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = lines(2, PREVIEW_LINES),
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * Where a forwarded message was first written, over what it says (MSC2723): from whom and
 * when, as the forwarder's app says; the message stays the forwarder's. Where the reader is
 * in that room, a touch leads to the original as a link to a message does (`follow` in
 * MainActivity.kt); else it only says so. As on the web (`Forwarded` in RoomView.tsx) and on
 * iOS (Forwarded.swift); heard as one: "Forwarded from X, date".
 */
@Composable
private fun Forwarded(from: ForwardedFrom) {
    val follow = LocalMatrixLinks.current
    val name = from.senderName ?: from.sender
    val date = dayAndTime(LocalContext.current, from.timestamp.toLong())
    val said = t("Forwarded from {name}, {date}", "name" to name, "date" to date)
    val link = from.link
    val line = t("Forwarded from {name}", "name" to name)
    val ink = LocalContentColor.current
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier
            .padding(vertical = Space.xxs)
            .then(
                if (link != null && follow != null) {
                    Modifier.clip(RoundedCornerShape(Radius.xs)).clickable(role = Role.Button) { follow(link) }
                } else {
                    Modifier
                },
            )
            // (Its tag before what clears what is said of all within it, itself included.)
            .testTag("forwarded")
            .clearAndSetSemantics { contentDescription = said },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        Icon(Drawing.Forward.image, contentDescription = null, modifier = Modifier.size(16.dp), tint = muted)
        Text(
            buildAnnotatedString {
                append(line)
                val at = line.indexOf(name)
                if (at >= 0) addStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = ink), at, at + name.length)
                append(" · ")
                append(date)
            },
            style = MaterialTheme.typography.labelMedium,
            color = muted,
        )
    }
}

/**
 * What a message carries besides words. A picture is shown, and a touch shows it by
 * itself; a sound can be played; a video shows its still picture, and a touch plays it;
 * anything else is named, and a touch keeps it as a file. A picture or a video is as wide
 * as [wide] (see [Pictured]); with [on], it stands by itself and has the message's time on it.
 * [also] goes with the touch on a picture or a video.
 */
@Composable
private fun Attached(
    client: Client,
    body: EventBody.Media,
    title: String,
    onProblem: (String) -> Unit,
    wide: Dp,
    on: (@Composable (Color) -> Unit)?,
    also: Modifier,
    slider: Modifier = Modifier,
    onOpen: () -> Unit,
) {
    if (body.media == MediaKind.AUDIO) {
        Sound(client, body, onKeep = onOpen, onProblem = onProblem, slider = slider)
        return
    }
    if (body.media == MediaKind.VIDEO) {
        VideoTile(client, body, wide, on, also, onOpen)
        return
    }
    if (body.media != MediaKind.IMAGE) {
        FileRow(body, onOpen)
        return
    }
    val source = body.thumbnail ?: body.source
    // Slow or not to be had, it can be tried again by itself; its original looked at, where
    // only its small version failed (as on the web). (An SVG drawing without a small version
    // is drawn here: [Svg].)
    val picture = rememberPicture(client, source, body.mime.takeIf { source == body.source })
    val shown = (picture.load as? PictureLoad.Ready)?.picture
    // A GIF plays where it stands, once the whole of it is there; its still version until then.
    // (Tried again, it is fetched anew as well.)
    val moving by produceState<Drawable?>(null, client, body.source, picture.tries) {
        value = Pictures.moving(client, body.source, body.mime, fresh = picture.tries > 0)
    }
    val playing = moving
    val problem = playing == null && (picture.load is PictureLoad.Slow || picture.load is PictureLoad.Failed)
    // Its shape as its sender gave it, else as it came, if it was here already when it came on
    // screen. Where neither was known then, its place has a usual photo's height from the
    // start and keeps it when the picture comes: only the width follows the picture's shape,
    // so that nothing above or below it moves. (The next time, it has its own shape at once.)
    val given = shapeOf(body.width, body.height)
    val came = shown?.let { shapeOf(it.width.toUInt(), it.height.toUInt()) }
    val known = remember(source, given) { given ?: came }
    val ratio = known ?: came ?: PHOTO
    val high = if (known == null) minOf(wide, PICTURE_TALLEST * PHOTO) / PHOTO else null
    // A wide, shallow one (a screenshot of a line of text) has its time under it rather than
    // on it, where it would cover the words along its edge; so has a small one, which it would
    // cover for the most part (as on the web).
    val panoramic = (given ?: came)?.let { it >= PANORAMIC } == true
    val small = given != null && (drawnAt(body.width!!) < SMALL_ACROSS || drawnAt(body.height!!) < SMALL_HIGH)
    val under = on != null && (panoramic || small)
    val named = t("Picture: {name}", "name" to title)
    // Drawn no larger than it is, in a place that can be touched.
    val (broad, tall) = if (given == null) wide to Dp.Infinity else drawnAt(body.width!!) to drawnAt(body.height!!)
    val fitting = Modifier.sizeIn(maxWidth = broad, maxHeight = tall).fillMaxSize()
    Column(horizontalAlignment = Alignment.End) {
        Pictured(
            ratio,
            wide,
            if (under) null else on,
            // (A problem has its own buttons: the place is no button then.)
            if (problem) Modifier.testTag("picture-problem").then(also) else Modifier.clickable(onClickLabel = t("Look at it by itself"), onClick = onOpen).then(also),
            high = high,
            bare = on != null,
            grow = problem,
            most = maxOf(broad, PICTURE_LOWEST),
        ) {
            if (playing != null) {
                Moving(playing, named, Modifier.align(Alignment.Center).then(fitting))
            } else if (shown != null) {
                Image(shown, contentDescription = named, contentScale = ContentScale.Fit, modifier = Modifier.align(Alignment.Center).then(fitting))
            } else if (problem) {
                Box(Modifier.matchParentSize().background(MaterialTheme.colorScheme.surfaceVariant))
                PictureRetry(
                    slow = picture.load is PictureLoad.Slow,
                    onRetry = picture.retry,
                    onOpenOriginal = if (source != body.source) onOpen else null,
                    // (Clear of the time on it, where it has one.)
                    modifier = Modifier.align(Alignment.Center).padding(top = Space.s, bottom = if (on != null && !under) Space.xxl else Space.s),
                )
            } else {
                Box(Modifier.matchParentSize().background(MaterialTheme.colorScheme.surfaceVariant))
                LoadingPicture(Modifier.align(Alignment.Center))
            }
        }
        if (under) {
            Box(
                Modifier
                    .padding(top = Space.xxs)
                    .background(MaterialTheme.colorScheme.background, RoundedCornerShape(Radius.full))
                    .padding(horizontal = Space.xs)
                    .testTag("time-under-picture"),
            ) { on?.invoke(MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}

/**
 * A file: a row with its drawing, its name, and under that its kind and size ("TXT · 20 B"), as
 * on the web and iOS; a touch keeps it.
 */
@Composable
private fun FileRow(body: EventBody.Media, onOpen: () -> Unit) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier
            .clip(RoundedCornerShape(Radius.s))
            .clickable(onClickLabel = t("Save"), onClick = onOpen)
            .padding(vertical = Space.xs)
            .testTag("file-row"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        Box(
            Modifier.size(40.dp).clip(RoundedCornerShape(Radius.s)).background(MaterialTheme.colorScheme.surfaceContainerLowest),
            contentAlignment = Alignment.Center,
        ) { Icon(Drawing.File.image, contentDescription = t("File"), tint = muted, modifier = Modifier.size(20.dp)) }
        Column {
            Text(body.filename)
            val about = listOfNotNull(fileKind(body.filename), body.size?.let { fileSize(it.toLong()) })
            if (about.isNotEmpty()) Text(about.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = muted)
        }
    }
}

/**
 * Said in a picture's place while it is on its way: after a moment, so that one that comes
 * at once does not flash it (as on the web), and there for a screen reader from the start.
 */
@Composable
private fun LoadingPicture(modifier: Modifier) {
    val after by produceState(false) {
        delay(Motion.medium.toLong())
        value = true
    }
    val seen by animateFloatAsState(if (after) 1f else 0f, tween(Motion.short), label = "loading picture")
    Row(
        modifier.padding(Space.s).graphicsLayer { alpha = seen }.semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(t("Loading picture…"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Width over height from which a picture is a panorama, whose time goes under it: as on the web. */
private const val PANORAMIC = 3f

/** A picture narrower or lower than this has its time under it: as on the web. */
private val SMALL_ACROSS = 160.dp
private val SMALL_HIGH = 80.dp

/** The least height of a picture's place, however wide and shallow the picture: one that can be touched. */
private val PICTURE_LOWEST = 48.dp

/** The least width of a picture's place that says it could not be had, with its buttons: as on the web. */
private val PROBLEM_NARROWEST = 192.dp

/** A usual photo's shape, width over height: a picture's until its own is known. */
private const val PHOTO = 4f / 3f

/**
 * How large so many dots of a picture are drawn at most, a dot as one dp. Not without end: a
 * sender may say any number, and Compose refuses to lay out what is larger than it can write
 * down, which took the app down with each look at the conversation.
 */
private fun drawnAt(dots: UInt): Dp = minOf(dots, 2_000u).toInt().dp

/** Width over height, where both are known and not nothing. */
private fun shapeOf(width: UInt?, height: UInt?): Float? =
    if (width != null && height != null && width > 0u && height > 0u) width.toFloat() / height.toFloat() else null

/**
 * The place of a picture or a video in a message: of its [ratio] (width over height), as
 * wide as [wide] unless that would make it taller than [PICTURE_TALLEST], and no wider than
 * [most], where it is a picture that small; its corners rounded; never lower than
 * [PICTURE_LOWEST] (a panorama is fitted inside). [bare], it stands by itself, as Element X
 * shows one: rounded as a message's ground is, and with [on],
 * with the message's time in a dark pill in its bottom right corner, drawn by [on] in the
 * colour it is given. With [high], it is that high whatever its shape, and as wide as the
 * shape makes it up to [wide] (what it holds is then fitted inside). With [grow], it is at
 * least that large, and larger where what it holds needs more room (a problem and its
 * buttons, at least [PROBLEM_NARROWEST] wide).
 */
@Composable
private fun Pictured(
    ratio: Float,
    wide: Dp,
    on: (@Composable (Color) -> Unit)?,
    modifier: Modifier,
    high: Dp? = null,
    bare: Boolean = on != null,
    grow: Boolean = false,
    most: Dp = wide,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(
        Modifier
            .padding(vertical = if (bare) 0.dp else Space.xs)
            // (A width it asks for, not only one it may take: a message's ground is as wide
            // as what it holds says it would like to be.)
            .then(
                if (high != null) {
                    val across = minOf(wide, high * ratio)
                    if (grow) {
                        Modifier.width(maxOf(across, minOf(wide, PROBLEM_NARROWEST))).heightIn(min = high)
                    } else {
                        Modifier.width(across).height(high)
                    }
                } else {
                    val across = minOf(wide, most, PICTURE_TALLEST * ratio)
                    when {
                        grow -> maxOf(across, minOf(wide, PROBLEM_NARROWEST)).let { w ->
                            Modifier.width(w).heightIn(min = maxOf(PICTURE_LOWEST, minOf(PICTURE_TALLEST, w / ratio)))
                        }
                        across / ratio < PICTURE_LOWEST -> Modifier.width(across).height(PICTURE_LOWEST)
                        // (A very narrow one: to be seen and touched, and no taller than the others.)
                        across < PICTURE_LOWEST -> Modifier.width(PICTURE_LOWEST).height(minOf(PICTURE_TALLEST, PICTURE_LOWEST / ratio))
                        else -> Modifier.width(across).aspectRatio(ratio)
                    }
                },
            )
            .clip(RoundedCornerShape(if (bare) GROUND_CORNER else Radius.s))
            .then(modifier),
    ) {
        content()
        if (on != null) {
            Box(
                Modifier
                    .align(Alignment.BottomEnd)
                    .padding(PILL_INSET)
                    .background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(Radius.full))
                    .padding(horizontal = Space.s, vertical = Space.xxs)
                    .testTag("time-on-picture"),
            ) { on(Color.White) }
        }
    }
}

/**
 * Lays out what comes after it in the chain over the room a message's ground takes: past its
 * place as far as a ground reaches past what is on it, without taking more room than its
 * place. A message that stands without a ground (a picture by itself) is so as wide as a
 * ground and stands where one would, a touch on it included; on a message with a ground, the
 * ripple is so as large as the ground (a padding of the ground's reach after it brings what
 * the message holds back to its place). A size it must have, it has with the reach added.
 */
private fun Modifier.overGround(): Modifier = layout { measurable, constraints ->
    val across = HALO_ACROSS.roundToPx()
    val end = HALO_END.roundToPx()
    val down = HALO_DOWN.roundToPx()
    val laid = measurable.measure(
        constraints.copy(
            minWidth = if (constraints.minWidth > 0) constraints.minWidth + across + end else 0,
            maxWidth = if (constraints.hasBoundedWidth) constraints.maxWidth + across + end else Constraints.Infinity,
            minHeight = if (constraints.minHeight > 0) constraints.minHeight + 2 * down else 0,
            maxHeight = if (constraints.hasBoundedHeight) constraints.maxHeight + 2 * down else Constraints.Infinity,
        ),
    )
    layout(
        constraints.constrainWidth(laid.width - across - end),
        constraints.constrainHeight(laid.height - 2 * down),
    ) { laid.place(-across, -down) }
}

/**
 * Clips what is drawn after it in the chain to [shape], as `clip` does, but leaves where it
 * can be touched alone: `clip` keeps a touch near something small inside from reaching it
 * where that touch lies outside the shape (Compose takes a touch within 48 dp of a small
 * target as one on it).
 */
private fun Modifier.clipDrawn(shape: Shape): Modifier = drawWithCache {
    val outline = Path().apply { addOutline(shape.createOutline(size, layoutDirection, this@drawWithCache)) }
    onDrawWithContent { clipPath(outline) { this@onDrawWithContent.drawContent() } }
}

/**
 * A video in a message, as messaging apps show one: its still picture where the sender sent
 * one (dark where not), in the video's shape, with a round play button over the middle and
 * its length in a corner. A touch plays it. Nothing of the video itself is fetched before.
 */
@Composable
private fun VideoTile(
    client: Client,
    body: EventBody.Media,
    wide: Dp,
    on: (@Composable (Color) -> Unit)?,
    also: Modifier,
    onOpen: () -> Unit,
) {
    val still by produceState(body.thumbnail?.let(Pictures::mediaAtHand), client, body.thumbnail) {
        val source = body.thumbnail ?: return@produceState
        value = Pictures.mediaAtHand(source) ?: Pictures.media(client, source)
    }
    val shape = shapeOf(body.width, body.height) ?: (16f / 9f)
    val length = body.duration?.toInt()?.takeIf { it > 0 }?.let(::played)
    val named = t("Play video: {name}", "name" to body.filename) + (length?.let { ", $it" } ?: "")
    Pictured(
        shape,
        wide,
        on,
        Modifier
            .background(Color(0xFF202020))
            .clickable(onClickLabel = t("Play"), onClick = onOpen)
            .then(also)
            .semantics(mergeDescendants = true) { contentDescription = named }
            .testTag("video"),
    ) {
        still?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.matchParentSize()) }
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.align(Alignment.Center).size(56.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.55f)),
        ) {
            Icon(Drawing.Play.image, contentDescription = null, tint = Color.White, modifier = Modifier.size(26.dp))
        }
        if (length != null) {
            Text(
                length,
                color = Color.White,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier
                    // (Where the message's time is not on it.)
                    .align(if (on != null) Alignment.BottomStart else Alignment.BottomEnd)
                    .padding(PILL_INSET)
                    .background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(Radius.xs))
                    .padding(horizontal = Space.s, vertical = Space.xxs),
            )
        }
    }
}

/** "@" and the start of a name at the end of what is written: the second group is that start. */
private val NAMING = Regex("(^|\\s)@([^\\s@]*)$")

/**
 * Where the people named in `text` are written: every place of each one's words, the longer
 * words first, as the core makes them into links when the message goes (so "@Ann Lee" is not
 * taken for "@Ann"). In the order they stand in. As in the browser (`namedIn`).
 */
internal fun namedIn(text: String, mentions: List<Mention>): List<IntRange> {
    val taken = mutableListOf<IntRange>()
    for (words in mentions.map { it.text }.filter { it.isNotEmpty() }.sortedByDescending { it.length }) {
        var at = text.indexOf(words)
        while (at != -1) {
            val one = at until at + words.length
            if (taken.none { it.first <= one.last && one.first <= it.last }) taken += one
            at = text.indexOf(words, at + words.length)
        }
    }
    return taken.sortedBy { it.first }
}

/** What may stand right before a name typed out, and after it (before a space or the end). */
private const val OPENING_A_NAME = "([{\"'“‘«¿<*_~"
private const val CLOSING_A_NAME = ",.;:!?)]}\"'’”»…>*_~"

/** Code in what is written: blocks between ``` and words between `. */
private val CODE_IN_WRITING = Regex("```[\\s\\S]*?(?:```|$)|`[^`\\n]*`")

/** A name typed out in `text` that stands for someone in the room, and where it stands. */
internal data class TypedName(val mention: Mention, val range: IntRange)

/**
 * The names typed out with an "@" in `text` that stand for someone in the room, where they
 * stand, as the core makes them mentions when the message goes (`named_html` in the core's
 * timeline.rs): the name someone goes by ("@Tess Ray"), the first part of their ID ("@tess"),
 * both in any case where that still says who, or their whole ID. Only where it stands for
 * exactly one of the joined members and not for the user; as a word of its own; not in code.
 * Not one that ends at `typing` (where the cursor is): that is still being written, and
 * becomes a pill with the space or the stop after it. The longer ones first, as the core
 * has it ("@Ann Lee" is not "@Ann"). As in the browser and on iOS (`typedNames`).
 */
internal fun typedNames(text: String, members: List<Member>, typing: Int? = null): List<TypedName> {
    if ('@' !in text || members.isEmpty()) return emptyList()
    val exact = mutableMapOf<String, MutableSet<String>>()
    val anyCase = mutableMapOf<String, MutableSet<String>>()
    val own = mutableSetOf<String>()
    for (member in members) {
        if (member.membership != Membership.JOINED) continue
        if (member.isOwn) own += member.userId
        val name = member.displayName?.trim()?.ifEmpty { null }
        val ways = listOfNotNull("@" + localpart(member.userId), name?.let { "@$it" })
        for (way in ways) anyCase.getOrPut(way.lowercase()) { mutableSetOf() } += member.userId
        for (way in ways + member.userId) exact.getOrPut(way) { mutableSetOf() } += member.userId
    }
    // (Only those written somewhere in it: a room can have thousands of people.)
    val lower = text.lowercase()
    data class Way(val words: String, val anyCase: Boolean, val userId: String)
    val ways = mutableListOf<Way>()
    for ((whose, folded) in listOf(exact to false, anyCase to true)) {
        for ((words, meant) in whose) {
            val userId = meant.singleOrNull() ?: continue
            if (userId in own || words == "@room") continue
            if ((if (folded) lower else text).contains(words)) ways += Way(words, folded, userId)
        }
    }
    ways.sortWith(compareByDescending<Way> { it.words.length }.thenBy { it.anyCase })
    // Code is left as written, as the core leaves it.
    val code = CODE_IN_WRITING.findAll(text).map { it.range }.toList()
    val found = mutableListOf<TypedName>()
    for (way in ways) {
        var at = text.indexOf('@')
        while (at != -1) {
            val end = at + way.words.length
            if (end <= text.length) {
                val written = text.substring(at, end)
                val one = at until end
                if ((if (way.anyCase) written.lowercase() else written) == way.words &&
                    end != typing &&
                    standsAlone(text, at, end) &&
                    code.none { it.first <= at && end - 1 <= it.last } &&
                    found.none { it.range.first <= one.last && one.first <= it.range.last }
                ) {
                    found += TypedName(Mention(way.userId, written), one)
                }
            }
            at = text.indexOf('@', at + 1)
        }
    }
    return found.sortedBy { it.range.first }
}

/** Whether what stands from `at` to `end` in `text` is a word of its own (`stands_alone` in the core). */
private fun standsAlone(text: String, at: Int, end: Int): Boolean {
    val before = text.getOrNull(at - 1)
    if (before != null && !before.isWhitespace() && before !in OPENING_A_NAME) return false
    var after = end
    while (after < text.length && text[after] in CLOSING_A_NAME) after++
    return after == text.length || text[after].isWhitespace()
}

/**
 * Where the people named in what is written stand, for their pills: those chosen ([namedIn]),
 * and the names typed out in full ([typedNames]) where no chosen one is.
 */
internal fun pillsIn(text: String, mentions: List<Mention>, members: List<Member>, typing: Int?): List<IntRange> {
    val chosen = namedIn(text, mentions)
    val typed = typedNames(text, members, typing).map { it.range }
        .filter { one -> chosen.none { it.first <= one.last && one.first <= it.last } }
    return (chosen + typed).sortedBy { it.first }
}

/**
 * Draws a pill's ground behind each of `named` in a field laid out as `layout`, scrolled down
 * by `scrolled`: one for each line a name stands on, reaching a little past its words.
 */
private fun DrawScope.pillGrounds(layout: TextLayoutResult, named: List<IntRange>, scrolled: Int, ground: Color) {
    val past = 2.dp.toPx()
    val apart = 1.dp.toPx()
    clipRect(left = -past, top = 0f, right = size.width + past, bottom = size.height) {
        for (one in named) {
            if (one.last >= layout.layoutInput.text.length) continue
            for (line in layout.getLineForOffset(one.first)..layout.getLineForOffset(one.last)) {
                val from = maxOf(one.first, layout.getLineStart(line))
                val to = minOf(one.last, layout.getLineEnd(line, visibleEnd = true) - 1)
                if (to < from) continue
                val left = layout.getBoundingBox(from).left - past
                val right = layout.getBoundingBox(to).right + past
                val top = layout.getLineTop(line) + apart - scrolled
                val bottom = layout.getLineBottom(line) - apart - scrolled
                drawRoundRect(ground, Offset(left, top), Size(right - left, bottom - top), CornerRadius((bottom - top) / 2))
            }
        }
    }
}

/** How many people are offered at most for a name that is being written. */
private const val MOST_NAMES = 5

/**
 * The room's people for the mentions in its messages. The members are asked for only once a
 * message names someone, as the composer asks for them only to complete a name.
 */
@Composable
private fun roomPeople(client: Client, roomId: String): People {
    var wanted by remember(roomId) { mutableStateOf(false) }
    val known = if (wanted) members(client, roomId) else emptyList()
    return remember(client, known) {
        val byId = known.associateBy { it.userId }
        People(
            client,
            client.userId(),
            lookup = { userId ->
                byId[userId]?.let { Named(it.displayName?.trim()?.ifEmpty { null } ?: it.userId, it.avatarUrl) }
            },
            want = { wanted = true },
        )
    }
}

/** The people of a room, for as long as the caller is on screen; empty until they are known. */
@Composable
private fun members(client: Client, roomId: String): List<Member> {
    val known = remember(client, roomId) { MutableStateFlow<List<Member>>(emptyList()) }
    DisposableEffect(client, roomId) {
        val subscription = try {
            client.subscribeRoomDetails(
                roomId,
                object : RoomDetailsListener {
                    override fun onUpdate(details: RoomDetails) = onMain { known.value = details.members }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { subscription?.cancel() }
    }
    val members by known.collectAsStateWithLifecycle()
    return members
}

/** What is being answered or corrected, as it is read out. */
private fun draftLine(draft: Draft): String? = when (draft) {
    Draft.New -> null
    is Draft.Reply -> {
        val who = draft.to.senderName ?: localpart(draft.to.sender)
        t("Replying to {who}: {text}", "who" to who, "text" to preview(draft.to).ifEmpty { t("a message") })
    }
    is Draft.Edit -> t("Editing your message")
}

/** What is being answered or corrected, as the card in the box shows it: a heading, and the words. */
private fun draftCard(draft: Draft): Pair<String, String?>? = when (draft) {
    Draft.New -> null
    is Draft.Reply -> (draft.to.senderName ?: localpart(draft.to.sender)) to
        preview(draft.to).ifEmpty { t("a message") }
    is Draft.Edit -> t("Editing your message") to null
}

/**
 * A message in a few words, for the card of what is answered and for the mark that chooses it:
 * a file by its words or its name, a poll by its question (as on the web).
 */
internal fun preview(item: TimelineItem.Event): String = when (val body = item.body) {
    is EventBody.Media -> fileTitle(body, item.words)
    is EventBody.Gallery -> item.words?.let(::oneLine) ?: body.text.ifEmpty { filesOf(item).joinToString { it.body.filename } }
    is EventBody.Poll -> t("Poll: {question}", "question" to body.question)
    is EventBody.Location -> if (body.place != null) "📍 ${placeTitle(body)}" else messageText(body).first
    is EventBody.LiveLocation -> "📍 " + (body.description ?: t("Live location"))
    else -> item.words?.let(::oneLine) ?: messageText(body).first
}

/**
 * The card at the top of the box for what is being answered or corrected: on the
 * conversation's own ground, set into the box's filled one (ComposerRow.kt), [heading] (who
 * sent it) over up to two lines of [words] (three at an accessibility size of text, where the
 * heading wraps), and a cross that gives the answer or the correction up. Read out as [spoken].
 */
@Composable
internal fun DraftCard(heading: String, words: String?, spoken: String, onCancel: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = Space.s, end = Space.s, top = Space.s)
            // (The box's corner, less the room between its edge and the card.)
            .clip(RoundedCornerShape(Radius.xl - Space.s))
            .background(MaterialTheme.colorScheme.surface)
            .padding(start = Space.l, top = Space.s, bottom = Space.s),
        verticalAlignment = Alignment.Top,
    ) {
        Column(
            Modifier
                .weight(1f)
                .padding(top = Space.xxs)
                .testTag("draft-card")
                .clearAndSetSemantics { contentDescription = spoken },
        ) {
            // (At an accessibility size of text, LargeText.kt, who sent it wraps, and three
            // lines of the message are kept, as the quote in a message keeps them.)
            Text(
                heading,
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = lines(1),
                overflow = TextOverflow.Ellipsis,
            )
            if (words != null) {
                Text(
                    words,
                    style = MaterialTheme.typography.bodyMedium.inChat(),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = lines(2, PREVIEW_LINES),
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        DrawnButton(Drawing.Close, t("Cancel"), onClick = onCancel)
    }
}

/** What the filled button at the end of the box does: record, send, or save a correction. */
private enum class MainButton { RECORD, SEND, SAVE }

/**
 * The box's row where room is short: no higher than leaves the people offered for a name
 * over it their [least] (in pixels; 0 where none are offered), and no lower than [own], one
 * line of the box with the row's room over and under it. The offers, laid out after it, get
 * what is left, and scroll.
 */
private fun Modifier.leavingOffers(least: Int, own: Dp): Modifier = layout { measurable, constraints ->
    val most = if (least == 0 || !constraints.hasBoundedHeight) {
        constraints.maxHeight
    } else {
        (constraints.maxHeight - least).coerceAtLeast(own.roundToPx()).coerceAtMost(constraints.maxHeight)
    }
    val placeable = measurable.measure(constraints.copy(minHeight = minOf(constraints.minHeight, most), maxHeight = most))
    layout(placeable.width, placeable.height) { placeable.place(0, 0) }
}

/** Without the pick at [index], if it is still [item]: the same sticker picked twice is one instance, there twice. */
internal fun <T> List<T>.withoutPick(index: Int, item: T): List<T> = filterIndexed { at, pick -> at != index || pick !== item }

/** What lies above the box to be sent: its name as shown there, and what its cross is called. */
internal data class AttachmentLabel(val name: String, val remove: String)

/**
 * The names of what is laid ready, in the order shown above the box: the [files], then the
 * [stickers]. The cross of one alone is "Remove"; of several, "Remove" and which. Where two
 * read alike (the same sticker picked twice, "photo.jpg" from two folders) all are numbered,
 * so that one that is itself called "wave (1)" stays apart too. As the web and iOS have it.
 */
internal fun attachmentLabels(files: List<Attachment>, stickers: List<PackImage>): List<AttachmentLabel> {
    // An app that hands over a file can give a path for its name, or signs that turn the line
    // around: neither shown nor read.
    fun unsafe(c: Char) = c == '/' || c == '\\' || c.isISOControl() || c == '\u061C' ||
        c == '\u200E' || c == '\u200F' || c in '\u2028'..'\u202E' || c in '\u2066'..'\u2069'
    // (Soft hyphens and breaks of no width do not tell two names apart. Joiners stay: they are part of emoji.)
    fun unseen(c: Char) = c == '\u00AD' || c == '\u200B' || c == '\uFEFF'
    fun name(text: String) = text.takeUnless { it.any(::unsafe) }?.filterNot(::unseen)?.trim()?.takeIf { it.isNotEmpty() }
    val names = files.map { name(it.filename) ?: t("file") } +
        stickers.map { name(it.body) ?: name(it.name) ?: t("picture") }
    if (names.size < 2) return names.map { AttachmentLabel(it, t("Remove")) }
    val spaces = Regex("\\p{Z}+")
    val read = names.map { java.text.Normalizer.normalize(it, java.text.Normalizer.Form.NFC).lowercase().replace(spaces, " ") }
    val numbered = read.toSet().size != names.size
    return names.mapIndexed { index, text ->
        AttachmentLabel(text, t("Remove {name}", "name" to if (numbered) "$text (${index + 1})" else text))
    }
}

/**
 * [room] over and under the words of the box. Where the box is not given that much and a
 * [line] of words as well (a device on its side, with a high keyboard), the room gives way, so
 * that the line being written is in sight.
 */
private fun Modifier.roomAroundWords(room: Dp, line: Dp): Modifier = layout { measurable, constraints ->
    val wanted = room.roundToPx()
    val over = if (constraints.hasBoundedHeight) ((constraints.maxHeight - line.roundToPx()) / 2).coerceIn(0, wanted) else wanted
    val placeable = measurable.measure(constraints.offset(vertical = -2 * over))
    layout(placeable.width, constraints.constrainHeight(placeable.height + 2 * over)) { placeable.place(0, over) }
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalLayoutApi::class)
@Composable
private fun Composer(
    client: Client,
    roomId: String,
    /** For a thread: the event ID of the message it hangs under. */
    thread: String?,
    timeline: Timeline?,
    draft: Draft,
    onDone: () -> Unit,
    /** Called with a correction that could not be sent, to go on with it: the box is free. */
    onAgain: (Draft.Edit) -> Unit,
    /** Where the box leaves the words of a message that is being corrected, as they are now. */
    correcting: MutableStateFlow<String?>,
    /** Called when what was written was a command such as "/part" or "/join", and is done. */
    onCommanded: (Commanded) -> Unit,
    /** Brings the conversation to its latest message: asked for when a message is sent, as Element does it. */
    toLatest: () -> Unit,
    /** Someone to name where the cursor stands, from their menu among the messages; taken back once named. */
    toName: MutableStateFlow<Mention?>? = null,
    /** Called whenever what is in the box changes, as the user writes. */
    onWrite: () -> Unit = {},
    /** Told whether the box holds something not sent: words, files or stickers laid ready, a recording. */
    onFilled: (Boolean) -> Unit = {},
    /** The conversation the picker under the box measures its height against. */
    pickerRoom: PickerRoom? = null,
) {
    // The box: its words, and where the cursor is in them. It is the kind of box that can
    // also be handed a picture (see `receiver` below), which the older kind cannot.
    // What was written here earlier and not sent is in it again: each conversation keeps
    // its own, also over a new start of the app (see [Drafts]).
    val context = LocalContext.current
    val drafts = remember(client) { Drafts(context, client.userId()) }
    // A thread keeps what was written in it apart from what was written in its room.
    val kept = thread?.let { "$roomId $it" } ?: roomId
    val box = remember(client, kept) { TextFieldState(drafts[kept]) }
    val text = box.text.toString()
    var problem by remember { mutableStateOf<String?>(null) }
    var stickers by remember { mutableStateOf(false) }
    // While an emoji is being added from the picker, whose name is typed in a dialog of
    // its own: the keyboard is that dialog's, and the picker stays under it.
    var addingEmoji by remember { mutableStateOf(false) }
    // While one of the picker's own searches (emoji, GIFs) has the keyboard: the picker
    // stays, with the keyboard under it, as WhatsApp's does.
    var searchingPicker by remember { mutableStateOf(false) }
    LaunchedEffect(stickers) { if (!stickers) searchingPicker = false }
    // The keyboard coming up for the box (a touch on it) puts the picker away: one or the
    // other. So does going from a search in the picker to the box, the keyboard staying.
    val keyboard = LocalSoftwareKeyboardController.current
    val typing = WindowInsets.isImeVisible
    LaunchedEffect(typing, searchingPicker) { if (typing && !addingEmoji && !searchingPicker) stickers = false }
    // How high the keyboard stands, for the picker to open as tall.
    KeepKeyboardHeight()
    val scope = rememberCoroutineScope()
    val notice = remember(client, roomId) { TypingNotice(client, roomId) }
    DisposableEffect(notice) { onDispose { notice.stop() } }
    // The others are told while something is being written, and when the box is empty again.
    // What is written is kept as it is written. Not the words of a message that is being
    // corrected: those are that message's, and the draft waits behind them.
    val drafting by rememberUpdatedState(draft)
    val writing by rememberUpdatedState(onWrite)
    LaunchedEffect(box, notice) {
        snapshotFlow { box.text.toString() }.drop(1).collect {
            writing()
            notice.tell(it.isNotBlank())
            if (drafting !is Draft.Edit) drafts[kept] = it
            correcting.value = it.takeIf { drafting is Draft.Edit }
        }
    }
    // A message to correct comes into the box as it reads now, the cursor at its end. Answering
    // or correcting one, the user wants to type next: the box takes the keyboard, as on the web
    // and iOS (and in Element X).
    val boxFocus = remember { FocusRequester() }
    // The preview of the link in what is written, which goes along with the message (MSC4095,
    // the core's bundled.rs; LinkCard.kt): fetched once, from the user's own homeserver, so that
    // no reader's need fetch the page. By the link it is of (the core's `firstLink`): a card
    // that was fetched, a card taken away, a preview asked for (in an encrypted room, where
    // it is offered and fetched only when asked for), and the link of a message being
    // corrected whose sender sent none along, which is not fetched by itself (the proposal:
    // not for what the user did not write just now), and a link whose preview could not be
    // had, which is not asked for again by itself. As on the web and iOS.
    var previewShown by remember(client, kept) { mutableStateOf<LinkPreview?>(null) }
    var previewRemoved by remember(client, kept) { mutableStateOf<String?>(null) }
    var previewAsked by remember(client, kept) { mutableStateOf<String?>(null) }
    var previewQuiet by remember(client, kept) { mutableStateOf<String?>(null) }
    var previewFailed by remember(client, kept) { mutableStateOf<String?>(null) }
    // The link whose preview is tried again: asked of the server anew, not as kept.
    var previewAgain by remember(client, kept) { mutableStateOf<String?>(null) }
    // Counted up whenever the box starts its preview anew, so that it is looked for again
    // even where the words stay the same (after a correction is sent, what was written before
    // it is back, and may be the very same words), and when it is tried again.
    var previewRound by remember(client, kept) { mutableIntStateOf(0) }
    // Whether the homeserver makes previews of links, as it says (`m.preview_url`, which the
    // core reads once), once known: where it makes none, none is fetched or offered. A preview
    // a message being corrected came with still shows.
    val previewsMade by produceState<Boolean?>(null, client) { value = client.previewsAvailable() }
    fun forgetPreview() {
        previewShown = null
        previewRemoved = null
        previewAsked = null
        previewQuiet = null
        previewFailed = null
        previewAgain = null
        previewRound++
    }
    LaunchedEffect(draft) {
        // (Answering keeps what the box had of it: the words stay too.)
        if (draft !is Draft.Reply) forgetPreview()
        if (draft is Draft.Edit) {
            // A message being corrected comes with its own: as it was sent along, taken away,
            // or none.
            val own = firstLink(messageText(draft.item.body).first)
            when (val had = draft.item.linkPreview) {
                is BundledPreview.Given -> previewShown = had.preview
                is BundledPreview.Refused -> previewRemoved = own
                else -> previewQuiet = own
            }
        }
        if (draft is Draft.Edit) box.setTextAndPlaceCursorAtEnd(draft.words ?: draft.item.typed ?: messageText(draft.item.body).first)
        if (draft !is Draft.New) {
            try {
                boxFocus.requestFocus()
                keyboard?.show()
            } catch (_: IllegalStateException) {
                // No box to take it: a recording stands in its place.
            }
        }
    }
    // A correction that could not be sent is in the box again, as soon as nothing else is
    // answered or corrected in it; what was being written waits behind it, as behind any.
    val unsent = drafts.correction(kept)
    LaunchedEffect(unsent, draft) {
        if (unsent == null || draft !is Draft.New) return@LaunchedEffect
        drafts[kept] = box.text.toString()
        drafts.taken(kept, unsent)
        onAgain(unsent)
    }
    // Files that were picked, to go out with the next "Send", one after the other; what is
    // written then goes under the first.
    // Like the words, they wait with their conversation: there again when one comes back
    // to it, also after a new start of the app (see [Drafts.laidReady]).
    var picked by remember(client, kept) { mutableStateOf(drafts.laidReady(kept).files) }
    // And stickers that were chosen, which go out with it too: as stickers when nothing is
    // written, and with words the first of them as the picture it is, to carry them.
    var pickedStickers by remember(client, kept) { mutableStateOf(drafts.laidReady(kept).stickers) }
    // After a new start of the app, what was kept comes back from the device's storage in its
    // own time, before anything laid ready since. What the box holds is kept from then on
    // only: until then it does not know all that lies ready here.
    var takenUp by remember(client, kept) { mutableStateOf(false) }
    LaunchedEffect(drafts, kept) {
        val back = drafts.restored(kept)
        picked = back.files.filter { one -> picked.none { it === one } } + picked
        pickedStickers = back.stickers.filter { one -> pickedStickers.none { it === one } } + pickedStickers
        takenUp = true
    }
    LaunchedEffect(picked, pickedStickers, takenUp) { if (takenUp) drafts.keep(kept, LaidReady(picked, pickedStickers)) }
    // Files being read to send: a large video takes a while to be made smaller.
    var preparing by remember { mutableStateOf(0) }
    var sendingReply by remember(client, kept) { mutableStateOf(false) }
    suspend fun read(uri: Uri, shared: Boolean = false): Attachment {
        preparing++
        try {
            return if (shared) readShared(context, uri) else readPicked(context, uri)
        } finally {
            preparing--
        }
    }
    // Files picked, in the system's picker of files or of photos and videos, or among the recent
    // ones of the attach panel: laid ready, one after the other.
    fun lay(uris: List<Uri>) {
        if (uris.isEmpty()) return
        scope.launch {
            problem = null
            for (uri in uris) {
                try {
                    picked = picked + read(uri)
                } catch (e: IOException) {
                    problem = notRead(e, t("A file could not be read."))
                } catch (_: SecurityException) {
                    // (One of the recent ones, no longer allowed since it was shown.)
                    problem = t("A file could not be read.")
                }
            }
        }
    }
    // The photo just taken with the device's camera, offered above the box as the conversation
    // opens and whenever it comes back to the front (JustTakenChip.kt): in the website build,
    // with all the photos allowed; never in Google Play's (Distribution.kt). Touched, it is laid
    // ready as a picked one is; waved away, it is not offered again either.
    val justTaken = Built.justTaken
    var fresh by remember(client, kept) { mutableStateOf<FreshPhoto?>(null) }
    var freshPicture by remember(client, kept) { mutableStateOf<ImageBitmap?>(null) }
    var looked by remember(client, kept) { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { looked++ }
    LaunchedEffect(justTaken, kept, looked) {
        if (justTaken == null || looked == 0) return@LaunchedEffect
        val found = justTaken.find(context)
        if (found != fresh) {
            freshPicture = found?.let { justTaken.picture(context, it) }
            fresh = found
        }
    }
    fun freshDone(laid: Boolean) {
        val photo = fresh ?: return
        justTaken?.offered(context, photo)
        fresh = null
        if (laid) lay(listOf(photo.uri))
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { lay(it) }
    // The attach panel's Gallery: Android's own picker of photos and videos (where there is
    // none, its picker of documents, shown only those).
    val gallery = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { lay(it) }
    // A photo or a video taken here, from the attach panel: the camera app writes it where
    // the app says (cameraFile), and it is laid ready as a picked file is. The place is kept
    // over a new start of the screen, which the camera app may cause.
    var shot by rememberSaveable { mutableStateOf<String?>(null) }
    val taken = { done: Boolean ->
        val at = shot
        shot = null
        if (done && at != null) {
            scope.launch {
                problem = null
                try {
                    picked = picked + read(Uri.parse(at))
                } catch (e: IOException) {
                    problem = notRead(e, t("What the camera took could not be read."))
                }
            }
        }
    }
    val takePhoto = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken(it) }
    val takeVideo = rememberLauncherForActivityResult(ActivityResultContracts.CaptureVideo()) { taken(it) }
    fun camera(video: Boolean) {
        val at = cameraFile(context, video)
        shot = at.toString()
        try {
            if (video) takeVideo.launch(at) else takePhoto.launch(at)
        } catch (_: ActivityNotFoundException) {
            shot = null
            problem = t("There is no camera app on this device.")
        }
    }
    // The app may use the camera (for calls): then Android asks that it be allowed before
    // another app takes a picture for it.
    var forVideo by rememberSaveable { mutableStateOf<Boolean?>(null) }
    val cameraAllowed = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val video = forVideo
        forVideo = null
        if (granted && video != null) camera(video) else if (!granted) problem = t("The camera is not allowed for Smaltino.")
    }
    fun take(video: Boolean) {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            camera(video)
        } else {
            forVideo = video
            cameraAllowed.launch(Manifest.permission.CAMERA)
        }
    }
    var attaching by remember { mutableStateOf(false) }
    // The formatting bar over the box, while it is wanted.
    var formatting by remember { mutableStateOf(false) }
    var polling by remember { mutableStateOf(false) }
    // Whether a place is being chosen to be sent.
    var locating by remember { mutableStateOf(false) }
    // What was shared from another app, with this conversation alone chosen for it, comes
    // into its box, as written or as picked files: nothing is sent before "Send". Not in a
    // thread, which is not a conversation chosen for it.
    LaunchedEffect(box) {
        val laid = Sharing.laid.value?.takeIf { thread == null && it.roomId == roomId && it.account == client.userId() } ?: return@LaunchedEffect
        Sharing.laid.value = null
        val shared = laid.shared
        shared.text?.let { words -> box.edit { append(words) } }
        for ((at, file) in shared.files.withIndex()) {
            try {
                val ready = read(file, shared = true)
                picked = picked + ready
            } catch (e: IOException) {
                // (The others are laid ready all the same.)
                problem = notRead(e, t("What was shared could not be read."))
            } catch (e: CancellationException) {
                // Left while they were being read: the rest is for when it is opened again.
                Sharing.laid.compareAndSet(null, Laid(laid.account, roomId, Shared(null, shared.files.drop(at))))
                throw e
            }
        }
    }
    // A voice message being recorded, and for how long; a few times a second its loudness
    // is noted. Stopped, it lies ready like a picked file, to be listened to and then sent or
    // deleted ([RecordedPreview]).
    var recording by remember(client, kept) { mutableStateOf<Recording?>(null) }
    var recordedFor by remember(client, kept) { mutableStateOf(0L) }
    val recorded = if (draft is Draft.Edit) null else picked.firstOrNull { it.voice != null }
    var sendingRecorded by remember(client, kept) { mutableStateOf(false) }
    LaunchedEffect(recording) {
        val going = recording ?: return@LaunchedEffect
        while (true) {
            delay(100)
            if (recording !== going) break
            going.sample()
            recordedFor = going.length
        }
    }
    // Ends the recording that goes on, if any: what was said lies ready, to be listened to.
    fun endRecording() {
        val going = recording ?: return
        recording = null
        try {
            picked = picked + going.finish()
        } catch (_: IOException) {
            problem = t("Nothing was recorded.")
        }
    }
    // So does a call, and the app going out of sight, where Android gives it no sound.
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { endRecording() }
    LaunchedEffect(client, kept) { Calls.state.collect { if (it != null) endRecording() } }
    val window = LocalView.current
    DisposableEffect(recording != null) {
        // (The screen stays on while someone speaks.)
        if (recording != null) window.keepScreenOn = true
        onDispose { window.keepScreenOn = false }
    }
    DisposableEffect(client, kept) {
        onDispose {
            // The conversation left while recording (another one, the app lock): the microphone
            // is let go of, and what was said lies ready here for when one comes back; not
            // where the account was signed out.
            val going = recording ?: return@onDispose
            recording = null
            val signedIn = (context.applicationContext as SmaltinoApplication).account.everyone().any { it === client }
            if (!signedIn) return@onDispose going.cancel()
            try {
                drafts.keep(kept, LaidReady(picked + going.finish(), pickedStickers))
            } catch (_: IOException) {
                // Nothing was recorded.
            }
        }
    }
    val filledNow = text.isNotBlank() || picked.isNotEmpty() || pickedStickers.isNotEmpty() || recording != null
    LaunchedEffect(filledNow) { onFilled(filledNow) }
    // What the keyboard hands over that is not writing: a GIF, a sticker, a picture from
    // its clipboard; also what is pasted or dragged in from another app. It is taken like
    // a file that was picked, and goes out with the next "Send". Because the box says it
    // takes such things, a keyboard offers them at all: Gboard greys out its GIFs and
    // stickers for a box that does not.
    // The keyboard lends the right to read its file for as long as what it handed over is
    // held on to, so that is kept until the file has been read.
    val lent = remember { arrayOfNulls<Any>(1) }
    val receiver = ReceiveContentListener { handed ->
        var file: Uri? = null
        // The first file of what came is taken; writing among it goes into the box as ever.
        val rest = handed.consume { item ->
            val uri = item.uri
            (uri != null && file == null).also { if (it) file = uri }
        }
        val uri = file ?: return@ReceiveContentListener handed
        if (draft is Draft.Edit) {
            problem = t("A picture can't be added while editing a message.")
            return@ReceiveContentListener rest
        }
        lent[0] = handed
        scope.launch {
            problem = null
            try {
                if (!givenByAnotherApp(uri)) throw SecurityException("not the giver's to give: $uri")
                picked = picked + read(uri)
            } catch (e: IOException) {
                problem = notRead(e, t("That picture could not be read."))
            } catch (_: SecurityException) {
                problem = t("That picture could not be read.")
            } finally {
                lent[0] = null
            }
        }
        rest
    }
    // A recording started is felt, and one stopped, sent or thrown away (Tokens.kt, Haptics).
    val feel = LocalHapticFeedback.current
    fun record() {
        if (recording != null || recorded != null) return
        problem = null
        try {
            // (What plays is not to be recorded with it.)
            Sounds.stop()
            recording = Recording.start(context)
            recordedFor = 0
            feel.performHapticFeedback(Haptics.done)
        } catch (_: IOException) {
            problem = t("The microphone could not be used.")
        }
    }
    // (Allowed after the conversation was left, it does not begin to record in another.)
    val microphone = key(client, kept) {
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (allowed) {
                record()
            } else {
                problem = t("Without the microphone there is nothing to record. Android's settings for this app can allow it.")
            }
        }
    }
    // A recording listened to goes by itself, in its place among what is sent in the room
    // (SendOrder.kt), as an answer where one is being given. It lies ready here until the core
    // has it, and is sent to its end also when the conversation is left meanwhile.
    fun sendRecorded(message: Attachment) {
        val open = timeline ?: return
        if (sendingRecorded) return
        sendingRecorded = true
        problem = null
        feel.performHapticFeedback(Haptics.done)
        val answering = draft as? Draft.Reply
        SendOrder.launch(scope, roomId) {
            try {
                carriedThrough {
                    open.sendFile(message, answering?.to?.id)
                    picked = picked.filterNot { it === message }
                    val lying = drafts.laidReady(kept)
                    drafts.keep(kept, LaidReady(lying.files.filterNot { it === message }, lying.stickers))
                }
                if (answering != null && drafting === answering) onDone()
                // Sent, it brings the reader to the latest, as what is written does.
                toLatest()
            } catch (e: ClientException) {
                problem = e.message
            } finally {
                sendingRecorded = false
            }
        }
    }

    // Naming someone: "@" and the start of a name, at the end of what is written, offers
    // the people of the room that fit. The one chosen is named in full, and the message
    // will point at them.
    // Those chosen are kept with the draft (Drafts.mentions), as its words are: when the box
    // comes back, after the conversation was left, a thread opened, or the app started
    // anew, a name in it is still a pill and still a mention when it goes. Not those chosen
    // in a correction: those are that message's.
    var mentions by remember(client, kept) {
        mutableStateOf(drafts.mentions(kept).filter { box.text.contains(it.text) })
    }
    LaunchedEffect(drafts, kept, mentions) { if (drafting !is Draft.Edit) drafts.keepMentions(kept, mentions) }
    // Someone named from their menu among the messages (PersonMenu.kt): where the cursor
    // stands, with a space before and after where there is none, as if chosen after an "@".
    LaunchedEffect(box, toName) {
        val asked = toName ?: return@LaunchedEffect
        asked.collect { named ->
            if (named == null) return@collect
            asked.value = null
            val all = box.text.toString()
            val at = box.selection.end.coerceAtMost(all.length)
            val before = all.take(at)
            val after = all.drop(at)
            val lead = if (before.isEmpty() || before.last().isWhitespace()) "" else " "
            val then = if (after.startsWith(" ")) "" else " "
            val ahead = before + lead + named.text + then
            box.edit {
                replace(0, length, ahead + after)
                selection = TextRange(ahead.length)
            }
            mentions = mentions + named
        }
    }
    // A name is being written where the cursor is, which need not be the end: what counts
    // is what stands before the cursor.
    val caret = box.selection.end.coerceAtMost(text.length)
    val naming = NAMING.find(text.take(caret))?.groupValues?.get(2)
    // The people in the room are asked for at the first "@" in the box, wherever it stands,
    // and at once for words with one that come back with the conversation, and kept: a name
    // typed out in full is a pill when it is done (typedNames), which needs them. Not when the conversation opens: in a room
    // of thousands that is a long list, fetched for nothing where no one is named.
    var askedForPeople by remember(client, roomId) { mutableStateOf(false) }
    val wantPeople = askedForPeople || naming != null || '@' in text
    SideEffect { if (wantPeople) askedForPeople = true }
    val people = if (wantPeople) members(client, roomId) else emptyList()
    val fitting = if (naming == null) {
        emptyList()
    } else {
        people.filter { member ->
            !member.isOwn && member.membership == Membership.JOINED &&
                listOfNotNull(member.displayName, localpart(member.userId)).any { it.contains(naming, ignoreCase = true) }
        }.take(MOST_NAMES)
    }
    // What the box keeps for itself where room is short, and what it leaves the people offered.
    // One line of it: its line of words with 12 over and under it, no less than the 48 of the
    // buttons beside it; the card of an answer gives way before that (ComposerRow). And one and
    // a half rows of the offers (all of them where there are fewer), from the height of a row
    // as they were laid out last (two lines, 72 at the usual size of text, to begin with).
    val density = LocalDensity.current
    val wordsStyle = MaterialTheme.typography.bodyLarge.inChat()
    val oneLine = with(density) {
        val line = if (wordsStyle.lineHeight.isSp) wordsStyle.lineHeight else wordsStyle.fontSize * 1.5f
        maxOf(48.dp, line.toDp() + Space.m * 2)
    }
    var offerRow by remember { mutableIntStateOf(0) }
    val offerRowNow = offerRow.takeIf { it > 0 } ?: with(density) { RowDensity.TwoLine.height.roundToPx() }
    val offersLeast = (minOf(fitting.size.toFloat(), 1.5f) * offerRowNow).roundToInt()
    // (A recording goes by itself, from its own row: [RecordedPreview].)
    val filesToSend = if (draft is Draft.Edit) emptyList() else picked.filter { it.voice == null }
    val stickersToSend = if (draft is Draft.New) pickedStickers else emptyList()
    val labels = remember(filesToSend, stickersToSend) { attachmentLabels(filesToSend, stickersToSend) }
    // The link a preview would be of, and whether its preview comes by itself: in a room the
    // homeserver can read anyway, or where the user let it see links from encrypted rooms.
    val linkNow = remember(text) { firstLink(text) }
    val previewsByThemselves = !LocalRoomSealed.current || Previews.sealedToo(context)
    LaunchedEffect(client, roomId, linkNow, previewsByThemselves, previewAsked, previewRound, previewsMade) {
        val wanted = linkNow ?: return@LaunchedEffect
        if (previewsMade != true) return@LaunchedEffect
        if (previewShown?.url == wanted || previewRemoved == wanted || previewFailed == wanted) return@LaunchedEffect
        val asked = previewAsked == wanted
        if (!asked && (!previewsByThemselves || previewQuiet == wanted)) return@LaunchedEffect
        // Not for every letter of an address being typed: once it has stood a moment.
        if (!asked) delay(PREVIEW_SETTLES)
        val sealedToo = asked || Previews.sealedToo(context)
        val found = try {
            if (previewAgain == wanted) {
                previewAgain = null
                client.linkPreviewAgain(roomId, wanted, null, sealedToo)
            } else {
                client.linkPreview(roomId, wanted, null, sealedToo)
            }
        } catch (_: ClientException) {
            null
        }
        // None to be had is said as a failure is: the user may try again.
        when {
            found == null -> previewFailed = wanted
            found.url == wanted -> previewShown = found
        }
    }
    Column(Modifier.fillMaxWidth()) {
        if (preparing > 0) {
            Text(
                t("Getting the file ready…"),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = Space.l).semantics { liveRegion = LiveRegionMode.Polite }.testTag("preparing"),
            )
        }
        problem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true) }
        if (fitting.isNotEmpty()) {
            // Over the box, as many as there is room for, the rest scrolled to. They are laid
            // out after the box (the weight), which keeps the words being written in sight:
            // with the keyboard up, an answer's card in the box and a few lines written, five
            // of them took all the room there was, and the box had none left for its words.
            // The box leaves them one and a half rows ([leavingOffers]).
            val offered = remember(naming) { ScrollState(0) }
            Column(
                Modifier
                    .weight(1f, fill = false)
                    .semantics { paneTitle = t("People to name") }
                    .verticalScroll(offered)
                    // (How high a row of them is, under the scroll: all of them as high as they are.)
                    .onSizeChanged { offerRow = it.height / fitting.size },
            ) {
                for (member in fitting) {
                    PersonRow(client, Person(member.userId, member.displayName, member.avatarUrl)) {
                        val word = "@" + (member.displayName ?: localpart(member.userId))
                        // In place of what was typed of it, with the cursor behind it, and
                        // whatever stood after the cursor still after it.
                        val before = text.take(caret).dropLast((naming?.length ?: 0) + 1) + word + " "
                        val after = text.drop(caret)
                        box.edit {
                            replace(0, length, before + after.trimStart(' '))
                            selection = TextRange(before.length)
                        }
                        mentions = mentions + Mention(member.userId, word)
                    }
                }
            }
        }
        for ((index, file) in filesToSend.withIndex()) {
            val label = labels[index]
            Row(
                Modifier.fillMaxWidth().padding(start = Space.l, end = Space.xs),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                // A picture is shown, small, so that it can be seen to be the right one.
                if (file.mime.startsWith("image/")) {
                    // (An SVG drawing by the PNG of it that goes with it: [Svg].)
                    val small = remember(file) { smallPicture(file.thumbnail?.bytes?.takeIf { Svg.isSvg(file.mime) } ?: file.bytes) }
                    if (small != null) {
                        Image(
                            small,
                            contentDescription = null,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.size(40.dp).clip(RoundedCornerShape(Radius.xs)).testTag("picked-picture"),
                        )
                    }
                }
                Text(
                    "${label.name} (${fileSize(file.bytes.size.toLong())})",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                DrawnButton(Drawing.Close, label.remove, onClick = { picked = picked.filter { it !== file } })
            }
        }
        for ((index, sticker) in stickersToSend.withIndex()) {
            val label = labels[filesToSend.size + index]
            Row(
                Modifier.fillMaxWidth().padding(start = Space.l, end = Space.xs).testTag("picked-sticker"),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                PackPicture(client, sticker, Modifier.size(40.dp))
                Text(
                    label.name,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                DrawnButton(Drawing.Close, label.remove, onClick = { pickedStickers = pickedStickers.withoutPick(index, sticker) })
            }
        }
        recording?.let { going ->
            Row(
                Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.s),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                Text(
                    t("Recording {time}", "time" to played(recordedFor.toInt())),
                    // (Figures of one width: the time runs without the line shifting.)
                    style = LocalTextStyle.current.tabular(),
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                )
                DrawnButton(Drawing.Close, t("Cancel"), onClick = {
                    if (recording !== going) return@DrawnButton
                    recording = null
                    going.cancel()
                    feel.performHapticFeedback(Haptics.done)
                })
                DrawnButton(
                    Drawing.Stop,
                    t("Stop recording"),
                    filled = true,
                    onClick = {
                        if (recording !== going) return@DrawnButton
                        feel.performHapticFeedback(Haptics.done)
                        endRecording()
                    },
                )
            }
            return@Column
        }
        if (recorded != null) {
            // (What it will be an answer to, if one is being given.)
            draftCard(draft)?.let { (heading, words) ->
                Box(Modifier.padding(start = Space.s, end = Space.s, top = Space.s)) {
                    DraftCard(heading, words, spoken = draftLine(draft).orEmpty(), onCancel = onDone)
                }
            }
            RecordedPreview(
                recorded,
                canSend = timeline != null && !sendingRecorded,
                onDelete = {
                    if (sendingRecorded) return@RecordedPreview
                    picked = picked.filterNot { it === recorded }
                    problem = null
                    feel.performHapticFeedback(Haptics.done)
                },
                onSend = { sendRecorded(recorded) },
                onProblem = { problem = it },
            )
            return@Column
        }
        // The preview of the link in what is written, above the box: a card that can be taken
        // away, or in an encrypted room the offer of one. Not for files or stickers, whose
        // words are a caption. Where the server makes no previews, only the card a message
        // being corrected came with.
        val outgoingCard = previewShown?.takeIf { linkNow != null && it.url == linkNow && previewRemoved != linkNow }
        if (filesToSend.isEmpty() && stickersToSend.isEmpty() && linkNow != null) {
            if (outgoingCard != null) {
                OutgoingPreviewCard(
                    client,
                    outgoingCard,
                    onRemove = { previewRemoved = linkNow },
                    modifier = Modifier.padding(start = Space.l, end = Space.xs, top = Space.xs),
                )
            } else if (previewsMade == true && previewFailed == linkNow && previewRemoved != linkNow) {
                PreviewFailed(
                    onRetry = {
                        previewFailed = null
                        previewAsked = linkNow
                        previewAgain = linkNow
                        previewRound++
                    },
                    modifier = Modifier.fillMaxWidth().padding(start = Space.l, end = Space.s),
                )
            } else if (previewsMade == true && !previewsByThemselves && previewRemoved != linkNow && previewAsked != linkNow && previewQuiet != linkNow) {
                PreviewOffer(
                    onAdd = { previewAsked = linkNow },
                    modifier = Modifier.fillMaxWidth().padding(start = Space.s, end = Space.l),
                )
            }
        }
        if (draft !is Draft.Edit) {
            fresh?.let {
                JustTakenChip(
                    freshPicture,
                    onAdd = { freshDone(laid = true) },
                    onDismiss = { freshDone(laid = false) },
                    modifier = Modifier.padding(start = Space.l, end = Space.xs, top = Space.xs),
                )
            }
        }
        if (formatting) {
            // The formatting bar: the marks, then the way to close it. A mark keeps what is
            // selected, so that another can follow. (The cross stays in sight beside them, as on
            // the web: there are more of them than a narrow screen is wide.)
            Row(
                Modifier.fillMaxWidth().padding(horizontal = Space.s).testTag("format-bar").semantics { paneTitle = t("Text formatting") },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
                    for ((mark, drawing, label) in listOf(
                        Triple(Mark.BOLD, Drawing.Bold, t("Bold")),
                        Triple(Mark.ITALIC, Drawing.Italic, t("Italic")),
                        Triple(Mark.UNDERLINE, Drawing.Underline, t("Underline")),
                        Triple(Mark.STRIKE, Drawing.Strike, t("Strikethrough")),
                        Triple(Mark.SPOILER, Drawing.EyeOff, t("Spoiler")),
                        Triple(Mark.CODE, Drawing.Code, t("Code")),
                        Triple(Mark.LINK, Drawing.Link, t("Link")),
                        Triple(Mark.QUOTE, Drawing.Quote, t("Quote")),
                        Triple(Mark.BULLETS, Drawing.Bullets, t("Bulleted list")),
                        Triple(Mark.NUMBERS, Drawing.Numbers, t("Numbered list")),
                    )) {
                        DrawnButton(
                            drawing,
                            label,
                            enabled = timeline != null,
                            onClick = {
                                val selected = box.selection
                                val done = marked(box.text.toString(), selected.min, selected.max, mark)
                                box.edit {
                                    replace(0, length, done.text)
                                    selection = TextRange(done.start, done.end)
                                }
                            },
                            modifier = Modifier.testTag("format-${mark.name.lowercase()}"),
                        )
                    }
                }
                DrawnButton(Drawing.Close, t("Close text formatting"), onClick = { formatting = false }, modifier = Modifier.testTag("format-close"))
            }
        }
        // A poll or a place sent from its dialog is a message sent: it leads to the latest too.
        val reply = draft as? Draft.Reply
        val sentFromSheet = {
            if (reply != null && drafting === reply) onDone()
            toLatest()
        }
        if (polling) timeline?.let { open ->
            PollDialog(roomId, onDone = { polling = false }) { question, answers, several, hidden ->
                open.sendPoll(question, answers, several, hidden, reply?.to?.id)
                sentFromSheet()
            }
        }
        if (locating) timeline?.let { LocationSheet(client, roomId, it, reply?.to?.id, onSent = sentFromSheet) { locating = false } }
        // The people named in what is written as pills, as in the messages (and as Element has
        // them): their words in the colour for that, on a ground drawn behind them.
        val named = pillsIn(text, mentions, people, caret)
        val mentionsNow by rememberUpdatedState(mentions)
        val peopleNow by rememberUpdatedState(people)
        val caretNow by rememberUpdatedState(caret)
        val pillGround = MaterialTheme.colorScheme.primary
        val pillInk = MaterialTheme.colorScheme.onPrimary
        var laidOut by remember { mutableStateOf<TextLayoutResult?>(null) }
        val scrolled = rememberScrollState()
        // With nothing written and nothing picked, the button records instead of sending.
        // The one turns into the other in place (Swapping).
        val button = when {
            text.isBlank() && picked.isEmpty() && pickedStickers.isEmpty() && draft is Draft.New -> MainButton.RECORD
            draft is Draft.Edit -> MainButton.SAVE
            else -> MainButton.SEND
        }
        // The box a message is written in, the plus and the emoji inside it at its foot and
        // the button that sends beside it, as WhatsApp has it (ComposerRow.kt).
        ComposerRow(
            Modifier
                .leavingOffers(if (fitting.isEmpty()) 0 else offersLeast, oneLine + Space.s * 2)
                .fillMaxWidth()
                .padding(start = Space.m, end = Space.s, top = Space.s, bottom = Space.s),
            oneLine = oneLine,
            // What is being answered or corrected: a card at the top of the box, its sender over
            // up to two lines of it, as Element X has it.
            card = draftCard(draft)?.let { (heading, words) ->
                {
                    DraftCard(heading, words, spoken = draftLine(draft).orEmpty()) {
                        // The correction is given up; what was being written before it is
                        // back, with the people named in it.
                        if (draft is Draft.Edit) {
                            box.setTextAndPlaceCursorAtEnd(drafts[kept])
                            mentions = drafts.mentions(kept)
                        }
                        onDone()
                    }
                }
            },
            attach = {
                // What goes with a message besides words: a panel from below, recent photos and
                // videos at its top and round buttons under them, as Signal and WhatsApp have it
                // (AttachPanel.kt). Editing only offers text formatting.
                DrawnButton(
                    Drawing.Plus,
                    t("Attach"),
                    enabled = timeline != null,
                    onClick = { attaching = true },
                )
                if (attaching) {
                    AttachPanel(
                        canAttach = draft !is Draft.Edit,
                        formatting = formatting,
                        onDismiss = { attaching = false },
                        onPhotos = { lay(it) },
                        onGallery = {
                            try {
                                gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
                            } catch (_: ActivityNotFoundException) {
                                picker.launch("*/*")
                            }
                        },
                        onCamera = { take(video = false) },
                        onVideo = { take(video = true) },
                        onFile = { picker.launch("*/*") },
                        onPoll = { polling = true },
                        onLocation = { locating = true },
                        // Marks for bold, a list and so on, over the box (as in Element X): for an
                        // answer or a correction too.
                        onFormatting = { formatting = !formatting },
                    )
                }
            },
            field = {
                BasicTextField(
                    state = box,
                    // One for as long as the box is there, which reads who is named and
                    // where the cursor is as they change: a new one restarts the keyboard's
                    // connection to the box, which then loses what it was composing.
                    outputTransformation = remember(pillInk) {
                        OutputTransformation {
                            for (one in pillsIn(toString(), mentionsNow, peopleNow, caretNow)) {
                                addStyle(SpanStyle(color = pillInk), one.first, one.last + 1)
                            }
                        }
                    },
                    onTextLayout = { result -> laidOut = result() },
                    scrollState = scrolled,
                    lineLimits = TextFieldLineLimits.MultiLine(maxHeightInLines = 5),
                    // Written in the typeface chosen for conversations.
                    textStyle = MaterialTheme.typography.bodyLarge.inChat().copy(color = MaterialTheme.colorScheme.onSurface),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("composer")
                        .focusRequester(boxFocus)
                        .contentReceiver(receiver)
                        // As high as the buttons beside it, which stand at its foot: level with
                        // one line.
                        .heightIn(min = 48.dp),
                    decorator = { field ->
                        // (Its words start 12 after the plus's drawing and end 12 before the
                        // emoji's: the buttons' own room.)
                        Box(Modifier.roomAroundWords(Space.m, oneLine - Space.m * 2), contentAlignment = Alignment.CenterStart) {
                            if (text.isEmpty()) {
                                Text(
                                    if (picked.isNotEmpty() || pickedStickers.isNotEmpty()) t("Add a few words") else t("Message…"),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style = MaterialTheme.typography.bodyLarge.inChat(),
                                )
                            }
                            Box(
                                Modifier.drawBehind {
                                    val layout = laidOut
                                    if (layout != null && named.isNotEmpty()) pillGrounds(layout, named, scrolled.value, pillGround)
                                },
                            ) { field() }
                        }
                    },
                )
            },
            // Emoji, and for a new message GIFs and stickers too: all behind one button.
            // The picker takes the keyboard's place, and the keyboard the picker's: one or the
            // other, as in WhatsApp.
            emoji = {
                DrawnButton(
                    Drawing.Emoji,
                    // (Open, the picker has a tab of that name.)
                    if (stickers) t("Close emoji picker") else t("Emoji"),
                    enabled = timeline != null,
                    onClick = {
                        if (!stickers) keyboard?.hide()
                        stickers = !stickers
                    },
                )
            },
            main = {
                Swapping(button) { shown ->
                    if (shown == MainButton.RECORD) {
                        DrawnButton(
                            Drawing.Microphone,
                            t("Record a voice message"),
                            filled = true,
                            enabled = timeline != null,
                            onClick = {
                                val allowed = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
                                    PackageManager.PERMISSION_GRANTED
                                if (allowed) record() else microphone.launch(Manifest.permission.RECORD_AUDIO)
                            },
                        )
                        return@Swapping
                    }
                    DrawnButton(
                        if (shown == MainButton.SAVE) Drawing.Save else Drawing.Send,
                        if (shown == MainButton.SAVE) t("Save") else t("Send"),
                        filled = true,
                        enabled = timeline != null && preparing == 0 && !sendingReply && (text.isNotBlank() ||
                            filesToSend.isNotEmpty() || stickersToSend.isNotEmpty()),
                        onClick = {
                            val open = timeline ?: return@DrawnButton
                            if (preparing != 0) return@DrawnButton
                            val words = text.trim()
                            val writing = draft
                            val files = filesToSend
                            val answering = writing as? Draft.Reply
                            val chosen = stickersToSend
                            // Those whose name is still in what was written, each once.
                            val named = mentions.filter { words.contains(it.text) }.distinctBy { it.userId }
                            // What goes along of the preview: the card, or the word that none is
                            // wanted; else nothing is said of it. Not with files or stickers.
                            val link = linkNow
                            val previewChoice = when {
                                files.isNotEmpty() || chosen.isNotEmpty() || link == null -> null
                                previewRemoved == link -> OutgoingPreview.Removed(url = link)
                                outgoingCard != null -> OutgoingPreview.Bundle(outgoingCard)
                                else -> null
                            }
                            forgetPreview()
                            // After a correction, what was being written before it is back, with
                            // the people named in it.
                            if (answering != null) {
                                // Keep the reply and its files until the core accepts them.
                                if (sendingReply) return@DrawnButton
                                sendingReply = true
                            } else {
                                if (writing is Draft.Edit) box.setTextAndPlaceCursorAtEnd(drafts[kept]) else box.clearText()
                                mentions = if (writing is Draft.Edit) drafts.mentions(kept) else emptyList()
                                if (writing is Draft.New) {
                                    picked = emptyList()
                                    pickedStickers = emptyList()
                                }
                                onDone()
                            }
                            problem = null
                            notice.tell(false)
                            fun clearReplyText() {
                                if (drafting === answering && box.text.toString() == text) {
                                    box.clearText()
                                    mentions = emptyList()
                                }
                            }
                            // In its place among what is sent in the room, files and all, whatever
                            // is made ready before the core is called (SendOrder.kt).
                            SendOrder.launch(scope, roomId) {
                                try {
                                    // A command such as "/invite" or "/topic" is done and not
                                    // sent; anything else goes out as a message. A caption and
                                    // what a message is corrected to are never commands.
                                    val outcome =
                                        if (files.isEmpty() && chosen.isEmpty() && writing !is Draft.Edit) client.runCommand(roomId, words) else null
                                    when {
                                        outcome?.done == true -> onCommanded(outcome)
                                        // The words go under the first file; the others follow it.
                                        files.isNotEmpty() || chosen.isNotEmpty() -> {
                                            files.forEachIndexed { index, file ->
                                                val attachment = if (index == 0) file.copy(caption = words.ifEmpty { null }) else file
                                                open.sendFile(attachment, answering?.to?.id)
                                                if (answering != null) {
                                                    picked = picked.filterNot { it === file }
                                                    if (index == 0) clearReplyText()
                                                }
                                            }
                                            chosen.forEachIndexed { index, sticker ->
                                                if (index == 0 && files.isEmpty() && words.isNotEmpty()) {
                                                    // A sticker cannot carry words: with words it goes as the picture it is.
                                                    val bytes = client.media("{\"url\":${org.json.JSONObject.quote(sticker.url)}}")
                                                    open.sendFile(
                                                        Attachment(sticker.body.ifEmpty { sticker.name }, sticker.mime ?: "image/png", bytes, sticker.width, sticker.height, null, words, null, null),
                                                    )
                                                } else {
                                                    open.sendSticker(sticker)
                                                }
                                            }
                                        }
                                        else -> when (writing) {
                                            Draft.New -> if (named.isEmpty() && previewChoice == null) open.sendText(words) else open.sendMessage(words, named, previewChoice)
                                            is Draft.Reply -> open.sendReply(writing.to.id, words, named, previewChoice)
                                            is Draft.Edit -> open.edit(writing.item.id, words, previewChoice)
                                        }
                                    }
                                    if (answering != null && drafting === answering) {
                                        if (files.isEmpty()) clearReplyText()
                                        onDone()
                                        toLatest()
                                    }
                                } catch (e: ClientException) {
                                    problem = e.message
                                    if (answering != null) return@launch
                                    // Not lost: the message is corrected again, with these words.
                                    if (writing is Draft.Edit) return@launch drafts.giveBack(kept, writing.copy(words = words))
                                    // Back in the box, the people named in it with it, unless
                                    // something else was typed since.
                                    if (box.text.isEmpty()) {
                                        box.setTextAndPlaceCursorAtEnd(words)
                                        mentions = named
                                        // (Kept at once: sent from an older part of the room,
                                        // the box goes as the latest opens, and comes back there
                                        // with what was kept.)
                                        drafts[kept] = words
                                        drafts.keepMentions(kept, named)
                                    }
                                    if (picked.isEmpty()) picked = files
                                    if (pickedStickers.isEmpty()) pickedStickers = chosen
                                } finally {
                                    if (answering != null) sendingReply = false
                                }
                            }
                            // What is sent comes in at the end, and its writer is brought there to
                            // see it, from wherever in the conversation they were reading (as in
                            // Element). Not for the new words of a message: those stand where the
                            // message does. (After its place among what is sent: from an older
                            // part of the room the latest is opened behind it.)
                            if (writing is Draft.New) toLatest()
                        },
                    )
                }
            },
        )
        if (stickers && timeline != null) {
            // Under the box, in the keyboard's place (see Picker). An emoji goes where the
            // cursor stands, and the picker stays for more. A sticker or a GIF lies ready
            // above the box like a file: sent with "Send", with words or without, or taken
            // out again.
            Picker(
                client,
                roomId,
                onlyEmoji = draft !is Draft.New,
                onEmoji = { emoji ->
                    box.edit {
                        replace(selection.min, selection.max, emoji)
                    }
                },
                onErase = {
                    box.edit {
                        // (An emoji can be several characters that belong together.)
                        val whole = BreakIterator.getCharacterInstance().apply { setText(asCharSequence().toString()) }
                        val from = if (selection.collapsed && selection.min > 0) whole.preceding(selection.min) else selection.min
                        delete(from, selection.max)
                    }
                },
                onSticker = { pickedStickers = pickedStickers + it },
                onGif = { picked = picked + it },
                onDismiss = { stickers = false },
                onAddingEmoji = { addingEmoji = it },
                onSearching = { searchingPicker = it },
                room = pickerRoom,
            )
        }
    }
}

/** How many messages up from the end the reader is taken to have moved away from it. */
private const val AWAY_FROM_END = 3

/** How long, in milliseconds, a link in the box stands before its preview is fetched by itself. */
private const val PREVIEW_SETTLES = 700L

/** A finger can rest on the thumb before dragging. Leave only that slider out of the message's long press. */
private class SeekArea : (Offset) -> Boolean {
    private var row: LayoutCoordinates? = null
    private var bar: LayoutCoordinates? = null
    val message = Modifier.onPlaced { row = it }
    val slider = Modifier.onPlaced { bar = it }

    override fun invoke(at: Offset): Boolean {
        val parent = row?.takeIf { it.isAttached } ?: return false
        val control = bar?.takeIf { it.isAttached } ?: return false
        return parent.localBoundingBoxOf(control).contains(at)
    }
}

/**
 * Calls `onLongPress` when a finger rests on this or on anything inside it, whatever that
 * is: a link in a text takes touches for itself, and the long press its parent listens for
 * never comes. Seen before the children see it; once it is a long press, the rest of the
 * touch is kept from them, so that lifting the finger does not also follow the link.
 * A touch that begins where `except` says so is left alone. What is called is what was given
 * last: the listening itself goes on from the first time this was drawn, and would know what
 * was there then (a list as it was, OwnLists.kt).
 */
@Composable
internal fun Modifier.longPressAnywhere(
    except: ((Offset) -> Boolean)? = null,
    onLongPress: () -> Unit,
): Modifier {
    val latest by rememberUpdatedState(onLongPress)
    return listeningForLongPress(except) { latest() }
}

private fun Modifier.listeningForLongPress(except: ((Offset) -> Boolean)?, onLongPress: () -> Unit): Modifier = pointerInput(except) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        // A place that has a long press of its own keeps it.
        if (except?.invoke(down.position) == true) return@awaitEachGesture
        val held = try {
            withTimeout(viewConfiguration.longPressTimeoutMillis) {
                // Lifted, or moved as for scrolling: not a long press.
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val finger = event.changes.firstOrNull { it.id == down.id }
                    if (finger == null || !finger.pressed) break
                    if ((finger.position - down.position).getDistance() > viewConfiguration.touchSlop) break
                }
                false
            }
        } catch (_: PointerEventTimeoutCancellationException) {
            true
        }
        if (held) {
            onLongPress()
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                event.changes.forEach { it.consume() }
                if (event.changes.none { it.pressed }) break
            }
        }
    }
}

/**
 * A picture made small enough to show beside its name: read at a fraction of its size,
 * so that a photograph of many megapixels costs no more than a thumbnail of it. Null for
 * what Android cannot read as a picture.
 */
private fun smallPicture(bytes: ByteArray): ImageBitmap? = try {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
    var step = 1
    while (size.outWidth / (step * 2) >= 160 && size.outHeight / (step * 2) >= 160) step *= 2
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = step })?.asImageBitmap()
} catch (_: RuntimeException) {
    null
}

/**
 * A room that is still being opened: its bar with the way back to the list, as on the web,
 * and "Opening…" where the conversation will be.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OpeningScreen(onBack: () -> Unit, backToRooms: Boolean = true) {
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { if (backToRooms) DrawnButton(Drawing.Back, t("Back to rooms"), onClick = onBack) else ShowTheList() },
                title = {},
            )
        },
    ) { inner ->
        LoadingView(Modifier.fillMaxSize().padding(inner), words = t("Opening…"))
    }
}

/**
 * A poll asked from the attach panel, as Element X has it and as on the web, or one's own
 * ([original]) changed from its message before anyone voted: the question, two to twenty
 * answers (one more field whenever the last is filled in), and whether several may be chosen
 * and whether who chose what is kept until it has ended.
 */
@Composable
internal fun PollDialog(
    roomId: String,
    original: EventBody.Poll? = null,
    onDone: () -> Unit,
    /** Told as a change is on its way (true), and once that failed (false). */
    onSaving: (Boolean) -> Unit = {},
    submit: suspend (question: String, answers: List<String>, several: Boolean, hidden: Boolean) -> Unit,
) {
    val before = remember(original) { original?.answers?.map { it.text } }
    val wasSeveral = original != null && original.maxSelections > 1u
    val wasHidden = original != null && !original.showsVotes
    var question by rememberSaveable { mutableStateOf(original?.question.orEmpty()) }
    var answers by remember { mutableStateOf(before?.let { if (it.size < 20) it + "" else it } ?: listOf("", "")) }
    var several by rememberSaveable { mutableStateOf(wasSeveral) }
    var hidden by rememberSaveable { mutableStateOf(wasHidden) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val filled = answers.map(String::trim).filter(String::isNotEmpty)
    // (Nothing changed: nothing to save.)
    val changed = original == null || question.trim() != original.question || filled != before || several != wasSeveral || hidden != wasHidden
    // A change that is on its way cannot be taken back: the form stays until it is known how it went.
    val saving = original != null && busy
    AlertDialog(
        onDismissRequest = { if (!saving) onDone() },
        title = { Text(if (original == null) t("Poll") else t("Edit poll")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                TextInput(
                    question,
                    { question = it },
                    Modifier.fillMaxWidth().testTag("poll-question").focusedAtOnce(original == null),
                    label = t("Question"),
                    kind = FieldKind.Lines(4),
                    enabled = !saving,
                )
                answers.forEachIndexed { n, answer ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TextInput(
                            answer,
                            { now ->
                                answers = answers.toMutableList().also {
                                    it[n] = now
                                    // One more field once the last is written in, up to twenty.
                                    if (n == it.lastIndex && now.isNotBlank() && it.size < 20) it.add("")
                                }
                            },
                            Modifier.weight(1f).testTag("poll-answer-$n"),
                            label = t("Answer {n}", "n" to n + 1),
                            enabled = !saving,
                        )
                        if (answers.size > 2) {
                            DrawnButton(Drawing.Close, t("Remove answer {n}", "n" to n + 1), enabled = !saving, onClick = {
                                answers = answers.filterIndexed { m, _ -> m != n }
                                // (Out of the full twenty: again a field to fill in.)
                                if (answer.isNotBlank() && answers.last().isNotBlank()) answers = answers + ""
                            })
                        }
                    }
                }
                // Boxes the whole row ticks, reaching out over the dialog's padding, in line with the fields.
                ListRow(
                    t("Several answers may be chosen"),
                    Modifier.outset(),
                    leading = Leading.Check(several) { several = it },
                    enabled = !saving,
                    density = RowDensity.Compact,
                    wrap = true,
                )
                ListRow(
                    t("Results only when the poll has ended"),
                    Modifier.outset(),
                    supporting = t("Until then everyone sees only their own choice."),
                    leading = Leading.Check(hidden) { hidden = it },
                    enabled = !saving,
                    density = RowDensity.Compact,
                    wrap = true,
                )
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && changed && question.isNotBlank() && filled.size >= 2,
                onClick = {
                    busy = true
                    problem = null
                    val send: suspend () -> Unit = {
                        try {
                            submit(question, filled, several, hidden)
                            onDone()
                        } catch (e: ClientException) {
                            problem = errorWords(e)
                            busy = false
                            onSaving(false)
                        }
                    }
                    // A new poll goes in its place among what is sent. A change to one comes to
                    // the same before that as after it: it does not wait for a video that is
                    // being made ready (as on the web, `besideOrder`).
                    if (original == null) {
                        SendOrder.launch(scope, roomId, send)
                    } else {
                        onSaving(true)
                        scope.launch { send() }
                    }
                },
                modifier = Modifier.testTag(if (original == null) "poll-ask" else "poll-save"),
            ) {
                Text(
                    when {
                        original != null -> if (busy) t("Saving…") else t("Save")
                        busy -> t("Asking…")
                        else -> t("Ask")
                    },
                )
            }
        },
        dismissButton = { TextButton(onClick = onDone, enabled = !saving) { Text(t("Cancel")) } },
    )
}
