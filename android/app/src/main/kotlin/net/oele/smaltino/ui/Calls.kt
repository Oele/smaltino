package net.oele.smaltino.ui

import android.Manifest
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.TextButton
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.core.view.WindowCompat
import androidx.compose.ui.platform.LocalView
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import android.content.ContextWrapper
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.view.ViewGroup
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.material3.Surface
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberTooltipState
import androidx.compose.ui.unit.Dp
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import io.livekit.android.renderer.TextureViewRenderer
import net.oele.smaltino.Ringing
import net.oele.smaltino.Rung
import net.oele.smaltino.CallDevice
import net.oele.smaltino.CallPicture
import net.oele.smaltino.CallState
import net.oele.smaltino.Calls
import net.oele.smaltino.Client
import net.oele.smaltino.AppLock
import net.oele.smaltino.Stage
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.Membership
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.core.CallLeaver
import net.oele.smaltino.core.CallMember
import net.oele.smaltino.core.CallStatus
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.t

private fun allowed(context: Context, permission: String) =
    ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED

/** A call to one person needs the microphone, and the camera only where video was chosen. */
internal fun callPermissions(video: Boolean) = if (video) {
    arrayOf(Manifest.permission.RECORD_AUDIO, Manifest.permission.CAMERA)
} else {
    arrayOf(Manifest.permission.RECORD_AUDIO)
}

internal fun callAllowed(context: Context, video: Boolean) = callPermissions(video).all { allowed(context, it) }

/** What can be done about a call in a room: the same over the conversation and at the head of its info. */
internal class RoomCallAction(
    val drawing: Drawing,
    val label: String,
    val tag: String,
    val infoLabel: String = label,
    val start: () -> Unit,
)

/** Whether [client] is the account on screen, unlocked and past its first steps, and may call. */
internal fun mayCall(context: Context, client: Client): Boolean {
    val account = (context.applicationContext as SmaltinoApplication).account
    val stage = account.stage.value as? Stage.SignedIn ?: return false
    return stage.client === client && !stage.confirming && !AppLock.locked.value && account.accountState.value == AccountState.Usable
}

/**
 * The calls [room] offers, none while the app is in its call: joined where one is going on; in a
 * conversation of two begun by voice or by video; else begun with [join], as before. [denied] is
 * called where Android does not let the app use what the call needs.
 */
@Composable
internal fun roomCallActions(client: Client, room: RoomSummary, join: () -> Unit, denied: () -> Unit): List<RoomCallAction> {
    if (room.isSpace || room.membership != Membership.JOINED || LocalSuspended.current || appLocked()) return emptyList()
    val other = room.callPartner
    val going = room.inCall.isNotEmpty()
    if (going || other == null) {
        return listOf(
            RoomCallAction(
                Drawing.Call, if (going) t("Join the call") else t("Start a call"), "call",
                if (going) t("Join") else t("Call"),
                start = join,
            ),
        )
    }

    // A call to one person takes no other call's place, nor that of a ring being answered.
    val call by Calls.state.collectAsStateWithLifecycle()
    val answer by Ringing.answered.collectAsStateWithLifecycle()
    if (call?.over == false || answer != null) return emptyList()

    return key(client, room.id, other) {
        val context = LocalContext.current
        val latest by rememberUpdatedState(room)
        var mounted by remember { mutableStateOf(true) }
        var pending by remember { mutableStateOf<Boolean?>(null) }
        DisposableEffect(Unit) { onDispose { mounted = false } }

        fun current() = mounted && mayCall(context, client) && Calls.canCallPerson() &&
            latest.inCall.isEmpty() && latest.callPartner == other
        fun begin(video: Boolean) {
            if (!current()) return
            if (!callAllowed(context, video)) return denied()
            // The core looks at the room and at who is in it again before it joins: refused, it
            // is not begun as a call of the room instead.
            Calls.joinPerson(context, client, latest, other, latest.name, video)
        }
        val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            val video = pending ?: return@rememberLauncherForActivityResult
            pending = null
            begin(video)
        }
        fun start(video: Boolean) {
            if (pending != null || !current()) return
            if (callAllowed(context, video)) {
                begin(video)
            } else {
                pending = video
                request.launch(callPermissions(video))
            }
        }
        listOf(
            RoomCallAction(Drawing.Phone, t("Voice call"), "voice-call") { start(false) },
            RoomCallAction(Drawing.Call, t("Video call"), "video-call") { start(true) },
        )
    }
}

/**
 * The way into [room]'s call: joins it, or starts it; null where this account cannot, or the
 * room keeps calls to others (a ring is answered all the same: the core knows more). Android is
 * asked for the microphone first where it has not been; refused, the call is joined all the same,
 * to listen. The conversation itself ([answerHere]) also joins it for a ring that was answered.
 */
@Composable
fun rememberCallJoining(client: Client, room: RoomSummary, answerHere: Boolean = false): (() -> Unit)? {
    if (room.isSpace || room.membership != Membership.JOINED || LocalSuspended.current || appLocked()) return null
    return key(client, room.id) {
        val context = LocalContext.current
        val latest by rememberUpdatedState(room)
        var mounted by remember { mutableStateOf(true) }
        var wanted by remember { mutableStateOf<(() -> Unit)?>(null) }
        DisposableEffect(Unit) { onDispose { mounted = false } }

        fun current() = mounted && mayCall(context, client) && latest.membership == Membership.JOINED
        val microphone = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
            val join = wanted
            wanted = null
            join?.invoke()
        }
        fun start(answer: Rung?) {
            // A ring being answered goes before a call the user begins.
            if (!current() || (answer == null && Ringing.answered.value != null)) return
            val before = Calls.state.value
            val going = latest.inCall.isNotEmpty()
            fun join() {
                // While Android asked, the account or the app may have been locked.
                if (!current()) return
                if (answer != null) {
                    if (!Ringing.takeAnswer(client, room.id, answer)) return
                } else {
                    // Nor is what was asked for then begun after a ring that was answered since, or
                    // another call; and a call that was to be joined is not begun anew, ringing
                    // everyone, because the others have left it.
                    if (Ringing.answered.value != null || Calls.state.value !== before) return
                    if (going && latest.inCall.isEmpty()) return
                }
                Calls.join(context, client, room.id, latest.name.ifEmpty { t("Unnamed room") }, latest.isEncrypted)
            }
            if (wanted != null) {
                // Android is asking already: its answer is for the ring too.
                if (answer != null) wanted = ::join
            } else if (allowed(context, Manifest.permission.RECORD_AUDIO)) {
                join()
            } else {
                wanted = ::join
                microphone.launch(Manifest.permission.RECORD_AUDIO)
            }
        }
        if (answerHere) {
            val answered by Ringing.answered.collectAsStateWithLifecycle()
            LaunchedEffect(answered) {
                val rung = answered ?: return@LaunchedEffect
                if (rung.belongsTo(client.userId(), room.id)) start(rung)
            }
        }
        val manual: () -> Unit = { start(null) }
        manual.takeIf { room.mayCall }
    }
}

/**
 * That someone left the call, said where nobody else is in it any more: in a call of two,
 * until it ends here a moment later (as on iOS and the web).
 */
private fun leftWords(left: CallLeaver): String = t("{who} left", "who" to (left.name ?: localpart(left.userId)))

/**
 * That someone is waited for, if anyone is: the homeserver has not heard from them for a while,
 * and they are in the call still (as on iOS and the web).
 */
private fun waitWords(state: CallState): String? {
    val names = state.away.map { it.name ?: localpart(it.userId) }.distinct()
    return if (names.isEmpty()) null else t("Waiting for {name}…", "name" to names.joinToString(", "))
}

/** Whether nobody else is in the call but people who are waited for. */
private fun onlyWaiting(state: CallState, others: List<CallMember>) = others.isNotEmpty() && others.all { other -> state.away.any { it.memberId == other.memberId } }

/** What a member goes by: as the room has them in its call ([people]), or, waited for, as the call has them. */
private fun memberName(state: CallState, people: List<Person>, userId: String) =
    people.firstOrNull { it.userId == userId }?.displayName ?: state.away.firstOrNull { it.userId == userId }?.name ?: localpart(userId)

/**
 * What the bar says of where the call stands. [people] are the room's people in the call, for
 * their names; none while they are not known yet (see [CallScreen]).
 */
private fun standing(state: CallState, people: List<Person>?, ownId: String): String {
    if (state.over && state.notBegun) return state.problem.orEmpty()
    if (state.over) return state.problem?.let { t("The call ended: {problem}", "problem" to it) } ?: t("You left the call.")
    return when (state.status) {
        null, CallStatus.JOINING -> t("Joining the call…")
        CallStatus.DISCONNECTED -> t("The call lost its connection, and is trying to get it back…")
        CallStatus.LEAVING, CallStatus.LEFT -> t("Leaving the call…")
        else -> {
            val others = state.members.filter { !it.own && it.userId != ownId }
            val waiting = waitWords(state)
            // Nobody else is there to talk to for sure: that is all there is to say.
            if (waiting != null && onlyWaiting(state, others)) return waiting
            // Nobody named while their names are not known: not by a user ID that gives way
            // to their name a moment later.
            if (people == null && others.isNotEmpty()) return t("You are in the call.")
            val names = others
                .map { member -> memberName(state, people.orEmpty(), member.userId) }
                .distinct()
            val inIt = when (names.size) {
                0 -> state.left?.let(::leftWords) ?: t("You are in the call. Nobody else is yet.")
                1 -> t("In the call with {name}.", "name" to names[0])
                else -> t("In the call with {names}.", "names" to names.joinToString(", "))
            }
            if (waiting == null) inIt else "$inIt $waiting"
        }
    }
}

/**
 * The bar of the call that is going on: who one is in it with, the microphone and the way
 * out, and the way to the call's own screen. It stands in the conversation the call is in;
 * [elsewhere] says that it stands outside it, and then it names the room and a touch on it
 * leads there. On the call's own screen ([onBack] given) it has all of the call's buttons,
 * under what it says, and the way back to the conversation.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun CallBar(
    client: Client,
    state: CallState,
    people: List<Person>?,
    elsewhere: Boolean = false,
    onOpen: () -> Unit = {},
    onBack: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    val failed = state.over && state.problem != null
    val inScreen = onBack != null
    val ground = if (failed) MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.secondaryContainer
    val ink = if (failed) MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onSecondaryContainer
    // Asked for when first wanted; allowed or not, the switch is then thrown, and says what came of it.
    val microphone = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { Calls.mute(false) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { Calls.film(true) }
    // Android's own question, whether the app may capture the screen (and which of it: the
    // whole of it, or one app, from Android 14). Its yes holds for this once; a no is no more
    // than the user changing their mind, and says nothing.
    val capture = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { answer ->
        if (answer.resultCode == Activity.RESULT_OK && answer.data != null) Calls.share(true, answer.data)
    }
    val told = buildString {
        if (elsewhere) append(state.roomName).append(": ")
        append(standing(state, people, client.userId()))
        if (!state.over) state.problem?.let { append(' ').append(it) }
        if (!state.over && state.unsaid) append(' ').append(t("Could not send the reaction."))
    }
    val bar = Modifier
        .fillMaxWidth()
        .background(ground)
        .testTag("in-call-bar")
        .semantics {
            liveRegion = LiveRegionMode.Polite
            // For who cannot hear whether it has: whether the SFU is reached, and
            // whether anyone's sound or picture has come through.
            stateDescription = listOfNotNull("connected".takeIf { state.connected }, "heard".takeIf { state.heard.isNotEmpty() }).joinToString(" ")
        }
    val saying: @Composable (Modifier) -> Unit = { modifier ->
        Text(
            told,
            color = ink,
            style = MaterialTheme.typography.bodyMedium,
            modifier = modifier
                .then(
                    when {
                        elsewhere -> Modifier.clickable(onClickLabel = t("Open"), onClick = onOpen)
                        !inScreen && !state.over -> Modifier.clickable(onClickLabel = t("Show the call")) { Calls.showScreen(true) }
                        else -> Modifier
                    },
                )
                .testTag("call-told"),
        )
    }
    val buttons: @Composable () -> Unit = {
        if (state.over) {
            DrawnButton(Drawing.Close, t("Close"), onClick = Calls::dismiss)
        } else {
            DrawnButton(
                if (state.muted) Drawing.MicrophoneOff else Drawing.Microphone,
                if (state.muted) t("Unmute the microphone") else t("Mute the microphone"),
                onClick = {
                    if (state.muted && !allowed(context, Manifest.permission.RECORD_AUDIO)) {
                        microphone.launch(Manifest.permission.RECORD_AUDIO)
                    } else {
                        Calls.mute(!state.muted)
                    }
                },
                modifier = Modifier.testTag("call-microphone"),
            )
            if (inScreen) {
                DrawnButton(
                    if (state.camera) Drawing.Call else Drawing.CameraOff,
                    if (state.camera) t("Turn the camera off") else t("Turn the camera on"),
                    onClick = {
                        if (!state.camera && !allowed(context, Manifest.permission.CAMERA)) {
                            camera.launch(Manifest.permission.CAMERA)
                        } else {
                            Calls.film(!state.camera)
                        }
                    },
                    modifier = Modifier.testTag("call-camera"),
                )
                // The other camera, front or back: while one is on, on a phone that has two.
                if (state.camera && state.cameraChoice) {
                    DrawnButton(
                        Drawing.TurnCamera,
                        if (state.backCamera) t("Switch to the front camera") else t("Switch to the back camera"),
                        onClick = Calls::turnCamera,
                        modifier = Modifier.testTag("call-turn-camera"),
                    )
                }
                // (Only where there is something else than the loudspeaker: not on a tablet.)
                if (state.speakerChoice) {
                    DrawnButton(
                        if (state.speaker) Drawing.Speaker else Drawing.SpeakerOff,
                        if (state.speaker) t("Turn the loudspeaker off") else t("Turn the loudspeaker on"),
                        onClick = { Calls.speak(!state.speaker) },
                        modifier = Modifier.testTag("call-speaker"),
                    )
                }
                if (state.offersDevices) {
                    var choosing by remember(state.account, state.roomId) { mutableStateOf(false) }
                    DrawnButton(
                        Drawing.Settings,
                        t("Call devices"),
                        onClick = { choosing = true },
                        modifier = Modifier.testTag("call-devices"),
                    )
                    if (choosing) CallDevices(state, onDismiss = { choosing = false })
                }
                // Lit while it is shown, as on the web.
                DrawnButton(
                    Drawing.Screen,
                    if (state.screen) t("Stop showing your screen") else t("Show your screen"),
                    onClick = {
                        if (state.screen) {
                            Calls.share(false)
                        } else {
                            context.getSystemService(MediaProjectionManager::class.java)?.let { capture.launch(it.createScreenCaptureIntent()) }
                        }
                    },
                    selected = state.screen,
                    modifier = Modifier.testTag("call-share-screen"),
                )
                state.ownHand?.let { up ->
                    var choosing by remember(state.account, state.roomId) { mutableStateOf(false) }
                    // Lit while our hand is up, as on the web.
                    DrawnButton(
                        if (up) Drawing.Hand else Drawing.Emoji,
                        if (up) t("Reactions, your hand is up") else t("Reactions"),
                        onClick = { choosing = true },
                        selected = up,
                        modifier = Modifier.testTag("call-reactions"),
                    )
                    if (choosing) CallReactions(up, onDismiss = { choosing = false })
                }
                DrawnButton(Drawing.Chat, t("Back to the conversation"), onClick = onBack!!, modifier = Modifier.testTag("call-back"))
            } else if (!elsewhere) {
                DrawnButton(Drawing.Open, t("Show the call"), onClick = { Calls.showScreen(true) }, modifier = Modifier.testTag("call-show"))
            }
            // The handset put down, as on iOS and the web.
            RoundDrawnButton(
                Drawing.HangUp,
                t("Leave the call"),
                ground = MaterialTheme.colorScheme.error,
                ink = MaterialTheme.colorScheme.onError,
                onClick = { Calls.leave() },
                modifier = Modifier.testTag("call-leave"),
            )
        }
    }
    if (inScreen) {
        Column(
            bar.navigationBarsPadding().padding(horizontal = Space.l, vertical = Space.s),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Space.xs),
        ) {
            saying(Modifier)
            // On two lines where one is too narrow for them all (a phone with two cameras and
            // an earpiece, with the camera on), as on the web.
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(Space.xs, Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(Space.xs),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) { buttons() }
        }
    } else {
        Row(
            bar.padding(start = Space.l, end = Space.s, top = Space.xs, bottom = Space.xs),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.xs),
        ) {
            Icon(Drawing.Call.image, contentDescription = null, tint = ink, modifier = Modifier.size(18.dp))
            saying(Modifier.weight(1f).padding(horizontal = Space.s))
            buttons()
        }
    }
}

/**
 * What can be said in a call without a sound, as on the web and iOS: an emoji for a moment, and
 * a raised hand, which stays up until it is lowered.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun CallReactions(up: Boolean, onDismiss: () -> Unit) {
    val title = t("Reactions")
    // The sheet has its own window, which otherwise loses the app's text size.
    val density = LocalDensity.current
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        modifier = Modifier.semantics { paneTitle = title },
    ) {
        CompositionLocalProvider(LocalDensity provides density) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = Space.l)) {
                Text(
                    title,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.padding(horizontal = Space.l).semantics { heading() },
                )
                FlowRow(
                    Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.s),
                    horizontalArrangement = Arrangement.spacedBy(Space.xs, Alignment.CenterHorizontally),
                ) {
                    for ((emoji, label) in listOf(
                        "👍" to t("Thumbs up"), "🎉" to t("Party"), "👏" to t("Clapping"),
                        "🥰" to t("Love"), "😄" to t("Laugh"), "👎" to t("Thumbs down"),
                    )) {
                        TextButton(
                            onClick = {
                                Calls.react(emoji)
                                onDismiss()
                            },
                            contentPadding = PaddingValues(Space.xs),
                            modifier = Modifier.testTag("call-react-$emoji").semantics { contentDescription = label },
                        ) {
                            Text(emoji, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.clearAndSetSemantics {})
                        }
                    }
                }
                ListRow(
                    if (up) t("Lower hand") else t("Raise hand"),
                    Modifier.testTag("call-hand"),
                    leading = Leading.Icon(Drawing.Hand),
                    onClick = {
                        Calls.raiseHand(!up)
                        onDismiss()
                    },
                )
            }
        }
    }
}

/** That whoever is [unheard] hears and sees nothing of us, and why: the first by name, the others counted (as on the web and iOS). */
private fun unheardWords(unheard: List<Person>): String {
    val name = unheard.first().let { it.displayName ?: localpart(it.userId) }
    return when (unheard.size) {
        1 -> t("{name} can't hear or see you: their identity changed.", "name" to name)
        2 -> t("{name} and 1 other can't hear or see you: their identity changed.", "name" to name)
        else -> t("{name} and {n} others can't hear or see you: their identity changed.", "name" to name, "n" to unheard.size - 1)
    }
}

/** The two ways to settle somebody's changed identity from the call, each by their Matrix ID. */
@Immutable
internal class IdentityWays(val withdraw: suspend (String) -> Unit = {}, val verify: suspend (String) -> Unit = {})

/**
 * That whoever is [unheard] hears and sees nothing of us, for as long as it is so; with the two
 * [ways] to settle it that the notice in the conversation has (Identities.kt), for the one who is
 * named: the next is named then. Once it is settled they hear and see us at once.
 */
@Composable
private fun CallUnheard(unheard: List<Person>, ways: IdentityWays) {
    val userId = unheard.first().userId
    val settling = rememberSettling(userId)
    val ink = MaterialTheme.colorScheme.onErrorContainer
    Surface(
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = ink,
        shape = RoundedCornerShape(Radius.l),
        modifier = Modifier.testTag("call-unheard"),
    ) {
        Column(Modifier.padding(start = Space.m, end = Space.m, top = Space.xs), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                unheardWords(unheard),
                style = MaterialTheme.typography.bodyMedium,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
            settling.problem?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.bodyMedium,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(top = Space.xs).semantics { liveRegion = LiveRegionMode.Assertive },
                )
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.CenterHorizontally)) {
                val colours = ButtonDefaults.textButtonColors(contentColor = ink)
                TextButton(
                    onClick = { settling.by { ways.withdraw(userId) } },
                    enabled = !settling.busy,
                    colors = colours,
                    modifier = Modifier.testTag("call-identity-settle"),
                ) { Text(t("Withdraw verification")) }
                TextButton(
                    onClick = { settling.by { ways.verify(userId) } },
                    enabled = !settling.busy,
                    colors = colours,
                    modifier = Modifier.testTag("call-identity-verify"),
                ) { Text(t("Verify again")) }
            }
        }
    }
}

/**
 * Over the top of the call: who cannot be heard or seen, and why (on an SFU this device may not
 * use), in the core's words, as on the web and iOS, in the order they are in it, a person's
 * devices once; who cannot hear or see us, with the [ways] to settle that (CallUnheard); and under
 * them who has a hand up (CallGestures). They scroll where there is no
 * room for all of them, with large text or in a low window: those further down lay under the
 * call's bar, where nobody saw them.
 */
@Composable
internal fun CallOver(state: CallState, nameOf: (String) -> String, modifier: Modifier = Modifier, ways: IdentityWays = IdentityWays()) {
    val unreachable = if (state.over) emptyList() else state.members.mapNotNull { state.unreachable[it.memberId] }.distinct()
    Column(
        modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        if (unreachable.isNotEmpty()) {
            Column(
                Modifier.testTag("call-unreachable").semantics { liveRegion = LiveRegionMode.Polite },
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                for (why in unreachable) {
                    Surface(
                        color = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        shape = RoundedCornerShape(Radius.l),
                    ) {
                        Text(
                            why,
                            style = MaterialTheme.typography.bodyMedium,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(horizontal = Space.m, vertical = Space.xs),
                        )
                    }
                }
            }
        }
        if (!state.over && state.unheard.isNotEmpty()) CallUnheard(state.unheard, ways)
        CallGestures(state, nameOf)
    }
}

/** Who has a hand up, and the emoji shown just now, each with whose it is: over the top of the call. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CallGestures(state: CallState, nameOf: (String) -> String) {
    // (Whether it is a hand, by itself: a ✋ can also be sent as an emoji.)
    val said = state.hands.map { Triple(it, "✋", true) } + state.emoji.map { Triple(it.memberId, it.emoji, false) }
    if (state.over || said.isEmpty()) return
    FlowRow(
        Modifier.testTag("call-gestures"),
        horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        for ((of, emoji, hand) in said) {
            key(of, emoji, hand) {
                val name = if (state.members.any { it.own && it.memberId == of }) t("You") else nameOf(of)
                val words = if (hand) t("{name} raised a hand", "name" to name) else t("{name} reacted with {emoji}", "name" to name, "emoji" to emoji)
                Surface(
                    color = MaterialTheme.colorScheme.secondaryContainer,
                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                    shape = CircleShape,
                    modifier = Modifier.clearAndSetSemantics {
                        contentDescription = words
                        liveRegion = LiveRegionMode.Polite
                    },
                ) {
                    Row(
                        Modifier.padding(horizontal = Space.m, vertical = Space.xs),
                        horizontalArrangement = Arrangement.spacedBy(Space.s),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(emoji, style = MaterialTheme.typography.titleLarge)
                        Text(name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

private val CallState.offersDevices: Boolean
    get() = !over && status != CallStatus.LEAVING && status != CallStatus.LEFT &&
        (outputs.isNotEmpty() || microphones.isNotEmpty() || (camera && cameras.isNotEmpty()))

/** Leave the choices open so a headset's output and microphone can be picked together. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun CallDevices(
    state: CallState,
    onDismiss: () -> Unit,
    chooseOutput: (String) -> Unit = Calls::chooseOutput,
    preferMicrophone: (String) -> Unit = Calls::preferMicrophone,
    chooseCamera: (String) -> Unit = Calls::chooseCamera,
) {
    if (!state.offersDevices) return
    val title = t("Call devices")
    // The sheet has its own window, which otherwise loses the app's text size.
    val density = LocalDensity.current
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        modifier = Modifier.semantics { paneTitle = title },
    ) {
        CompositionLocalProvider(LocalDensity provides density) {
            Column(Modifier.fillMaxWidth().testTag("call-devices-sheet").verticalScroll(rememberScrollState()).padding(bottom = Space.l)) {
                Text(
                    title,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.padding(horizontal = Space.l).semantics { heading() },
                )
                DeviceChoices(t("Audio output"), "output", state.outputs, chooseOutput)
                DeviceChoices(
                    t("Preferred microphone"), "input", state.microphones, preferMicrophone,
                    note = t("Android may use a different microphone."),
                )
                if (state.camera) DeviceChoices(t("Camera"), "camera", state.cameras, chooseCamera)
            }
        }
    }
}

/** Read the choices and selection afresh from the call, including when a device goes away. */
@Composable
private fun DeviceChoices(title: String, kind: String, devices: List<CallDevice>, choose: (String) -> Unit, note: String? = null) {
    if (devices.isEmpty()) return
    SectionHeader(title)
    if (note != null) {
        Text(
            note,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = Space.l),
        )
    }
    Column(Modifier.selectableGroup()) {
        for (device in devices) {
            key(device.id) {
                ListRow(
                    device.name,
                    Modifier.testTag("call-$kind-${device.id}"),
                    leading = Leading.Radio(device.selected) { if (!device.selected) choose(device.id) },
                    wrap = true,
                )
            }
        }
    }
}

/**
 * What there is to see in the call that is going on: cameras and screens side by side, above
 * the conversation the call is in, a screen with twice the width of a camera. Nothing when
 * nobody shows anything.
 */
@Composable
fun CallStage(state: CallState, people: List<Person>) {
    if (state.over || state.pictures.isEmpty()) return
    fun nameOf(of: String): String {
        if (of == CallPicture.OWN) return t("You")
        val member = state.members.firstOrNull { it.memberId == of } ?: return t("Someone")
        return memberName(state, people, member.userId)
    }
    Row(
        Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainerHighest)
            .padding(Space.s)
            .testTag("call-stage"),
        horizontalArrangement = Arrangement.spacedBy(Space.s),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for (picture in state.pictures) {
            key(picture.id) {
                val name = nameOf(picture.of)
                // Each gets as much of the width as the others, and no more height than leaves
                // the conversation in view. Within that a picture has the shape of what is
                // filmed, upright or lying: the view works that out as the frames come, when
                // it is left to choose its own size, and stands in the middle of what is left.
                Box(Modifier.weight(if (picture.screen) 2f else 1f).heightIn(max = PICTURE_HEIGHT), contentAlignment = Alignment.Center) {
                    PictureView(picture, name, mirrored = picture.of == CallPicture.OWN && !state.backCamera)
                }
            }
        }
    }
}

/**
 * One picture of a call, with whose it is. Within the room it is given, it has the shape of
 * what is filmed or shown, upright or lying: LiveKit's view works that out as the frames
 * come, when it is left to choose its own size, and stands in the middle of what is left.
 */
@Composable
private fun PictureView(
    picture: CallPicture,
    name: String,
    modifier: Modifier = Modifier,
    caption: Boolean = true,
    mirrored: Boolean = picture.of == CallPicture.OWN && !picture.screen,
) {
    Box(modifier.clip(MaterialTheme.shapes.medium).background(Color.Black)) {
        AndroidView(
            factory = { context ->
                TextureViewRenderer(context).also { view ->
                    view.layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    picture.room.initVideoRenderer(view)
                    picture.track.addRenderer(view)
                }
            },
            // One's own camera facing one as a mirror shows it, as people expect to see
            // themselves; the one on the back of the phone as it is.
            update = { view -> view.setMirror(mirrored) },
            onRelease = { view ->
                // The track may be gone before its picture is: then there is nothing to take it off.
                runCatching { picture.track.removeRenderer(view) }
                view.release()
            },
            modifier = Modifier
                .testTag("call-picture")
                .semantics { contentDescription = if (picture.screen) t("Screen of {name}", "name" to name) else t("Camera of {name}", "name" to name) },
        )
        if (caption) {
            Text(
                name,
                color = Color.White,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .padding(Space.s)
                    .background(Color.Black.copy(alpha = 0.6f), CircleShape)
                    .padding(horizontal = Space.s, vertical = Space.xxs),
            )
        }
    }
}

/** The colours of a call's own screen: dark, as a call is shown on a phone. */
private val CallGround = Color(0xFF16120E)
private val CallInk = Color(0xFFF1E8DE)

/**
 * The call with the whole screen, as a phone shows one: the others large (their screens on
 * top, with twice the room of a camera; their camera, or who they are while they show
 * nothing), our own camera small in a corner, and the call's bar below with all its buttons.
 * [room] is the room as the list knows it, for its picture and who is who in the call; [known]
 * says whether the list is there yet. Until it is (in a window made anew, a moment), nobody is
 * named: not by their user ID, which would give way to their name a moment later.
 */
@Composable
fun CallScreen(client: Client, state: CallState, room: RoomSummary?, known: Boolean, onVerifying: () -> Unit, onBack: () -> Unit) {
    val people = if (known) room?.inCall.orEmpty() else null
    fun nameOf(of: String): String {
        val member = state.members.firstOrNull { it.memberId == of } ?: return t("Someone")
        if (people == null) return t("Someone")
        return memberName(state, people, member.userId)
    }
    val theirs = state.pictures.filter { it.of != CallPicture.OWN }.sortedByDescending { it.screen }
    val ours = state.pictures.firstOrNull { it.of == CallPicture.OWN }
    val others = state.members.filter { !it.own && it.userId != client.userId() }
    val name = state.roomName
    // The status bar's own words and signs light, on the dark of this screen, while it is there.
    val view = LocalView.current
    DisposableEffect(view) {
        val activity = generateSequence(view.context) { (it as? ContextWrapper)?.baseContext }.filterIsInstance<Activity>().firstOrNull()
        val bars = activity?.window?.let { WindowCompat.getInsetsController(it, view) }
        val before = bars?.isAppearanceLightStatusBars
        bars?.isAppearanceLightStatusBars = false
        onDispose { if (before != null) bars.isAppearanceLightStatusBars = before }
    }
    // A pane of its own, named as the web names it, which covers what lies under it for a
    // screen reader as it does for the eye: otherwise the conversation under it is read out
    // too, wherever no picture lies over it.
    Column(
        Modifier
            .fillMaxSize()
            .background(CallGround)
            .testTag("call-screen")
            .semantics { paneTitle = t("The call") },
    ) {
        Box(Modifier.weight(1f).fillMaxWidth().statusBarsPadding().padding(Space.m)) {
            if (theirs.isEmpty()) {
                Column(
                    Modifier.align(Alignment.Center).padding(Space.l),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(Space.m),
                ) {
                    Avatar(client, room?.pictureId ?: state.roomId, room?.avatarUrl, name, 128.dp)
                    Text(name, color = CallInk, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
                    // Nobody else in it: they are being called, while nobody has been here
                    // yet; once someone was, who left last, until the call ends.
                    if (!state.over && others.isEmpty()) {
                        val left = state.left
                        val two = (room?.memberCount ?: 0uL) <= 2uL
                        Text(
                            when {
                                left != null -> leftWords(left)
                                two -> t("Calling {name}…", "name" to name)
                                else -> t("Waiting for the others…")
                            },
                            color = CallInk.copy(alpha = 0.8f),
                            style = MaterialTheme.typography.bodyLarge,
                            modifier = Modifier.testTag(if (left != null) "call-left" else "call-calling"),
                        )
                    }
                    // Or the other is waited for, who may be back any moment.
                    val waiting = if (!state.over && onlyWaiting(state, others)) waitWords(state) else null
                    if (waiting != null) {
                        Text(
                            waiting,
                            color = CallInk.copy(alpha = 0.8f),
                            style = MaterialTheme.typography.bodyLarge,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.testTag("call-waiting"),
                        )
                    }
                }
            } else {
                Column(
                    Modifier.fillMaxSize().testTag("call-stage"),
                    verticalArrangement = Arrangement.spacedBy(Space.s, Alignment.CenterVertically),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    for (picture in theirs) {
                        key(picture.id) {
                            Box(Modifier.weight(if (picture.screen) 2f else 1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                                PictureView(picture, nameOf(picture.of))
                            }
                        }
                    }
                }
            }
            if (ours != null) {
                key(ours.id) {
                    PictureView(
                        ours,
                        t("You"),
                        Modifier.align(Alignment.BottomEnd).widthIn(max = 120.dp).heightIn(max = 180.dp),
                        mirrored = !state.backCamera,
                    )
                }
            }
            // (Comparing emoji is in the settings, under Security, as from the conversation: the
            // call goes on in its bar meanwhile.)
            val verifying by rememberUpdatedState(onVerifying)
            val ways = remember(client) {
                IdentityWays(client::withdrawVerification) {
                    client.requestVerificationOfPerson(it)
                    verifying()
                }
            }
            CallOver(state, ::nameOf, Modifier.align(Alignment.TopCenter), ways)
        }
        CallBar(client, state, people, onBack = onBack)
    }
}

/**
 * The call in Android's own small window, over other apps (picture in picture): a screen the
 * others show, or their camera, or the first letter of who is called. No buttons: a touch on
 * it opens the app. Over the app, which stays as it was underneath (MainActivity); with no
 * call (in the moment between its end and the window's), the call's ground alone.
 */
@Composable
fun CallPip(state: CallState?) {
    val theirs = state?.pictures?.filter { it.of != CallPicture.OWN }?.maxByOrNull { it.screen }
    Box(Modifier.fillMaxSize().background(CallGround).testTag("call-pip"), contentAlignment = Alignment.Center) {
        when {
            state == null -> Unit
            theirs != null -> key(theirs.id) { PictureView(theirs, state.roomName, caption = false) }
            else -> Text(initial(state.roomName), color = CallInk, style = MaterialTheme.typography.displayMedium)
        }
    }
}

private val PICTURE_HEIGHT = 220.dp

/**
 * Being called, said above whatever screen is open: who is calling, the way into the call
 * and the way to be left alone. (Away from the app a notification says the same: Ringing.kt.)
 */
/** The green of answering a call: the same on the web (styles.css) and iOS (Ringing.swift). */
internal val AnswerGreen = Color(0xFF1E8E3E)

/**
 * A drawing on a round ground of its own colour: a call's answers and leaving it. `label` is
 * what a screen reader says, and what a long press shows.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RoundDrawnButton(
    drawing: Drawing,
    label: String,
    ground: Color,
    ink: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 40.dp,
) {
    TooltipBox(
        positionProvider = TooltipDefaults.rememberPlainTooltipPositionProvider(),
        tooltip = { PlainTooltip { Text(label) } },
        state = rememberTooltipState(),
    ) {
        FilledIconButton(
            onClick = onClick,
            colors = IconButtonDefaults.filledIconButtonColors(containerColor = ground, contentColor = ink),
            modifier = modifier.size(size),
        ) {
            Icon(drawing.image, contentDescription = label, modifier = Modifier.size(24.dp))
        }
    }
}

@Composable
fun RingingBar(modifier: Modifier = Modifier) {
    val rings by Ringing.rings.collectAsStateWithLifecycle()
    if (rings.isEmpty()) return
    // The caller's picture is fetched by the account that is rung.
    val account = (LocalContext.current.applicationContext as SmaltinoApplication).account
    Column(
        modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = Space.m, vertical = Space.s),
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        for (rung in rings) {
            key(rung.account, rung.ring.eventId) {
                Surface(
                    shape = MaterialTheme.shapes.large,
                    color = MaterialTheme.colorScheme.surfaceContainerHighest,
                    shadowElevation = Elevation.overlay,
                    modifier = Modifier.fillMaxWidth().testTag("ring").semantics { liveRegion = LiveRegionMode.Assertive },
                ) {
                    // Who is calling, by their picture, as on the web.
                    val caller = rung.ring.caller
                    val rungBy = account.everyone().firstOrNull { it.userId() == rung.account }
                    RingCard(
                        picture = {
                            if (rungBy != null) {
                                Avatar(rungBy, caller.userId, caller.avatarUrl, caller.displayName ?: localpart(caller.userId), 36.dp)
                            } else {
                                Icon(Drawing.Call.image, contentDescription = null, modifier = Modifier.size(20.dp))
                            }
                        },
                        words = wording(rung.ring),
                        kind = ringKind(rung.ring.video).takeIf { rung.ring.rings },
                    ) {
                        // Drawn as a telephone's, without words: the words are
                        // what a screen reader says, and what a long press shows. (Not
                        // offered while the server has this account locked or suspended.)
                        if (account.mayAnswer(rung.account)) RoundDrawnButton(
                            Drawing.Phone,
                            if (rung.ring.rings) t("Answer") else t("Join the call"),
                            ground = AnswerGreen,
                            ink = Color.White,
                            onClick = { Ringing.answer(rung) },
                            modifier = Modifier.testTag("ring-answer"),
                            size = 48.dp,
                        )
                        if (rung.ring.rings) {
                            RoundDrawnButton(
                                Drawing.HangUp,
                                t("Decline"),
                                ground = MaterialTheme.colorScheme.error,
                                ink = MaterialTheme.colorScheme.onError,
                                onClick = { Ringing.decline(rung) },
                                modifier = Modifier.testTag("ring-decline"),
                                size = 48.dp,
                            )
                        } else {
                            DrawnButton(
                                Drawing.Close,
                                t("Not now"),
                                onClick = { Ringing.decline(rung) },
                                modifier = Modifier.testTag("ring-decline"),
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * What the window of a ringing call shows, over the lock screen too: who calls, by voice or by
 * [video] where that is known, and at its foot, in reach of a thumb, the two answers, drawn as
 * the ring's bar has them ([RingingBar]), larger, far apart and with their words under them.
 * Without a [caller] (where notifications are to show nothing) only that there is a call. Nothing
 * of where the call is.
 */
@Composable
internal fun IncomingCall(client: Client?, caller: Person?, video: Boolean?, onAnswer: () -> Unit, onDecline: () -> Unit) {
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
            // (As high as the window, so that the answers stand at its foot; higher where that is
            // not enough, and then it scrolls.)
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = maxHeight).padding(Space.xl).testTag("incoming-call"),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(Modifier.padding(top = Space.xxl), horizontalAlignment = Alignment.CenterHorizontally) {
                    if (caller == null) {
                        Text(t("Incoming call"), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
                    } else {
                        val name = caller.displayName ?: localpart(caller.userId)
                        if (client != null) Avatar(client, caller.userId, caller.avatarUrl, name, 96.dp, Modifier.padding(bottom = Space.l))
                        Text(name, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
                        Text(
                            ringKind(video),
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = Space.xs),
                        )
                    }
                }
                Row(Modifier.padding(top = Space.xxl, bottom = Space.l).widthIn(max = 480.dp).fillMaxWidth()) {
                    IncomingAnswer(
                        Drawing.HangUp, t("Decline"), MaterialTheme.colorScheme.error, MaterialTheme.colorScheme.onError,
                        onDecline, Modifier.testTag("incoming-decline"),
                    )
                    IncomingAnswer(Drawing.Phone, t("Answer"), AnswerGreen, Color.White, onAnswer, Modifier.testTag("incoming-answer"))
                }
            }
        }
    }
}

/** One of the two answers in the window of a ringing call, in the middle of its half: a round button, and its word under it. */
@Composable
private fun RowScope.IncomingAnswer(drawing: Drawing, label: String, ground: Color, ink: Color, onClick: () -> Unit, modifier: Modifier) {
    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
        RoundDrawnButton(drawing, label, ground, ink, onClick, modifier, size = 64.dp)
        // (To a screen reader the button has said it.)
        Text(
            label,
            style = MaterialTheme.typography.labelLarge,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = Space.s).semantics { hideFromAccessibility() },
        )
    }
}

/**
 * The inside of a ring's card: the caller's [picture], who is calling and where ([words]),
 * under it by voice or by video ([kind]), and the two [answers], side by side. At an
 * accessibility size of text (LargeText.kt) the two answers stand under the words, together,
 * where the words begin, where beside them the longest of the words would break
 * ([BesideOrUnder], as a row's button does): beside the picture and the two round buttons of
 * 48, a caller's name broke ("Bartholome", "w"). The picture stays beside the words.
 */
@Composable
internal fun RingCard(picture: @Composable () -> Unit, words: String, kind: String? = null, answers: @Composable RowScope.() -> Unit) {
    Row(
        Modifier.padding(start = Space.l, end = Space.s, top = Space.s, bottom = Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        picture()
        val told: @Composable (Modifier) -> Unit = { place ->
            Column(place) {
                Text(words, style = MaterialTheme.typography.titleSmall, modifier = Modifier.testTag("ring-told"))
                if (kind != null) {
                    Text(
                        kind,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.testTag("ring-kind"),
                    )
                }
            }
        }
        if (largeText) {
            BesideOrUnder(
                Modifier.weight(1f),
                top = false,
                words = { told(Modifier) },
                control = {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) { answers() }
                },
                gap = Space.s,
            )
        } else {
            told(Modifier.weight(1f))
            answers()
        }
    }
}
