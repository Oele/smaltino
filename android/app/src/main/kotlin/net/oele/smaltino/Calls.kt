package net.oele.smaltino

import net.oele.smaltino.ui.localpart
import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.ContextCompat
import io.livekit.android.ConnectOptions
import io.livekit.android.LiveKit
import io.livekit.android.LiveKitOverrides
import io.livekit.android.room.track.LocalVideoTrack
import io.livekit.android.room.track.LocalVideoTrackOptions
import io.livekit.android.room.track.VideoCaptureParameter
import io.livekit.android.room.track.VideoEncoding
import io.livekit.android.room.track.screencapture.ScreenCaptureParams
import io.livekit.android.room.participant.VideoTrackPublishDefaults
import io.livekit.android.RoomOptions
import io.livekit.android.e2ee.BaseKeyProvider
import io.livekit.android.e2ee.E2EEManager
import io.livekit.android.e2ee.E2EEOptions
import io.livekit.android.e2ee.E2EEState
import io.livekit.android.e2ee.KeyProvider
import io.livekit.android.events.DisconnectReason
import io.livekit.android.events.RoomEvent
import io.livekit.android.events.collect
import io.livekit.android.room.Room
import io.livekit.android.room.participant.LocalParticipant
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.VideoTrack
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import livekit.org.webrtc.FrameCryptor
import livekit.org.webrtc.FrameCryptorKeyDerivationAlgorithm
import livekit.org.webrtc.FrameCryptorKeyProvider
import livekit.org.webrtc.ScreenCapturerAndroid
import livekit.org.webrtc.SurfaceTextureHelper
import net.oele.smaltino.core.CallKey
import net.oele.smaltino.core.CallLeaver
import net.oele.smaltino.core.CallAway
import net.oele.smaltino.core.CallEmoji
import net.oele.smaltino.core.CallMember
import net.oele.smaltino.core.CallSfu
import net.oele.smaltino.core.CallStatus
import net.oele.smaltino.core.CallUpdate
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RoomSummary

/** What a call looks like from outside, for whatever shows it. */
data class CallState(
    /** Whose call it is: the account that is in it, of those signed in here. */
    val account: String,
    val roomId: String,
    /** What the room is called, for where the call is shown outside it. */
    val roomName: String,
    /** Our own standing in the call, as the core tells it; none before it has told. */
    val status: CallStatus? = null,
    /** Who is in it, longest first: ourselves among them once others can see us. */
    val members: List<CallMember> = emptyList(),
    /** Those of them who are waited for: their homeserver has not heard from them for a while, and they are there still. */
    val away: List<CallAway> = emptyList(),
    /**
     * Who left it last, of those who were in it with us, if anyone has: with nobody else in
     * it, that they left is said, not that they are being called.
     */
    val left: CallLeaver? = null,
    /** Who has a hand up, longest up first, and the emoji shown for a moment: by the ids the members go by. */
    val hands: List<String> = emptyList(),
    val emoji: List<CallEmoji> = emptyList(),
    /** An emoji of ours, or our hand, that could not be sent: said until the next one. */
    val unsaid: Boolean = false,
    /** Whether the SFU our own sound goes to has been reached. */
    val connected: Boolean = false,
    /** Whether our microphone is kept silent. */
    val muted: Boolean = false,
    /** Whether our camera is on. */
    val camera: Boolean = false,
    /** Whether it is the one on the back of the phone, rather than the one facing us. */
    val backCamera: Boolean = false,
    /** Whether the quick switch between front and back is available. */
    val cameraChoice: Boolean = false,
    /**
     * Whether our screen is shown to the others. (Not among [pictures]: the screen it shows
     * would show itself, again and again.)
     */
    val screen: Boolean = false,
    /** Whether what the others say comes from the loudspeaker, rather than the earpiece (or a headset). */
    val speaker: Boolean = false,
    /** Whether there is a choice: the loudspeaker and something else (not so on a tablet). */
    val speakerChoice: Boolean = false,
    /** Routes offered by the call, including any headset connected during it. */
    val outputs: List<CallDevice> = emptyList(),
    /** The selected input is a preference. Android decides the actual route. */
    val microphones: List<CallDevice> = emptyList(),
    /** Offered only while our camera is on. */
    val cameras: List<CallDevice> = emptyList(),
    /** What there is to see, our own first. */
    val pictures: List<CallPicture> = emptyList(),
    /** The members, by the id they go by, whose sound or picture reached us and could be decrypted. */
    val heard: Set<String> = emptySet(),
    /** Why it is not going as it should, if it is not: said to the user as it is. */
    val problem: String? = null,
    /** It was not begun at all, somebody's changed identity being in the way: [problem] is all there is to say of it. */
    val notBegun: Boolean = false,
    /**
     * Members whose sound and pictures cannot be had, by the id they go by: on an SFU this
     * device may not use (on plain HTTP elsewhere). Each with the core's words for who and
     * why, said beside the call until they leave it or can be reached. As the web's.
     */
    val unreachable: Map<String, String> = emptyMap(),
    /**
     * Whoever in it hears and sees nothing of us, longest in it first: their identity changed
     * since the user verified them, and they get no key until that is settled. Said beside the
     * call. As the web's.
     */
    val unheard: List<Person> = emptyList(),
    /** The call is over; nothing more will come of it. */
    val over: Boolean = false,
) {
    /** Whether our hand is up; none while an emoji or a hand of ours could reach nobody. */
    val ownHand: Boolean?
        get() = if (over || status != CallStatus.JOINED) null else members.firstOrNull { it.own }?.let { it.memberId in hands }
}

/** Something to see in a call: someone's camera or screen, to be drawn by a view of the room it came through. */
class CallPicture(
    /** Tells it apart from the others, for as long as it lasts. */
    val id: String,
    /** Whose it is: the id a member goes by, or [OWN] for ours. */
    val of: String,
    val room: Room,
    val track: VideoTrack,
    /** Whether it is their screen, rather than their camera. */
    val screen: Boolean = false,
    /**
     * The identity it came from on the SFU, by which whose it is is asked again whenever the
     * core tells of the members; none for our own.
     */
    val identity: String? = null,
) {
    /** The same picture, as someone else's: a member's once the core told of them. */
    fun ownedBy(member: String) = CallPicture(id, member, room, track, screen, identity)

    companion object {
        const val OWN = "own"
    }
}

/**
 * The one call this app can be in, kept for as long as the app runs, whatever is on screen.
 *
 * The Matrix side of a call is the core's (who is in it, the keys, the way into the SFU:
 * crates/smaltino-core/src/calls.rs, which is vermiculatum's work). The media is LiveKit's
 * Android library, here: the microphone and the camera go out, what the others say is
 * played and what they show is handed to the screen. In an encrypted room the media is
 * encrypted end to end, each device's with its own key, which the core hands over for
 * every member as it arrives. The web client does the same in web/src/call.ts.
 */
object Calls {
    /** The call that is going on, or was and has something left to say; none otherwise. */
    val state = MutableStateFlow<CallState?>(null)

    /**
     * Whether the call has the whole screen (CallScreen), as against a bar over its
     * conversation: from when it is started or answered, until the way back is taken.
     */
    val screen = MutableStateFlow(false)
    private var session: CallSession? = null

    /** The extra of an intent that opens the app at the call's own screen (InCall's notification). */
    const val SCREEN = "net.oele.smaltino.CALL_SCREEN"

    /** Joins the call of a room, or starts it; leaves the one that was going on elsewhere. */
    fun join(context: Context, client: Client, roomId: String, roomName: String, encrypted: Boolean) {
        session?.leave()
        begin(context, client, roomId, roomName, encrypted, person = null, video = false)
    }

    /** Whether one person can be called now: not from within a call, nor before a ring that is being answered. */
    internal fun canCallPerson() = state.value?.over != false && Ringing.answered.value == null

    /**
     * Calls one person, with the camera on for a [video] call, in the encrypted conversation
     * with them, which the core looks at again before it joins. Never in the place of another
     * call: one may have been answered while the conversation was looked for. The call goes by
     * their [name]: a conversation just made may have none until they join.
     */
    fun joinPerson(context: Context, client: Client, room: RoomSummary, userId: String, name: String, video: Boolean) {
        if (!canCallPerson() || room.callPartner != userId) return
        begin(context, client, room.id, name.ifBlank { userId }, room.isEncrypted, userId, video)
    }

    private fun begin(
        context: Context,
        client: Client,
        roomId: String,
        roomName: String,
        encrypted: Boolean,
        person: String?,
        video: Boolean,
    ) {
        val app = context.applicationContext
        // Answered or joined: the calls missed there are answered for too.
        (app as? SmaltinoApplication)?.notifier?.callAnswered(roomId, client.userId())
        lateinit var begun: CallSession
        begun = CallSession(app, client, roomId, roomName, encrypted) { now ->
            if (session === begun) {
                // A call that was left has nothing more to say. One that ended some other
                // way says why, until that is closed (dismiss).
                val left = now.over && now.problem == null
                state.value = if (left) null else now
                if (left) {
                    session = null
                    screen.value = false
                }
                // For as long as it lasts, Android is told: the microphone stays ours
                // while something else is on screen, and the call can be left from there.
                InCall.want(app, !now.over)
            }
        }
        session = begun
        screen.value = true
        begun.start(person, video)
    }

    /** Gives the call the whole screen, or goes back to the conversation. */
    fun showScreen(on: Boolean) {
        screen.value = on && state.value != null
    }

    /** Has what the others say come from the loudspeaker, or not. */
    fun speak(on: Boolean) = session?.speak(on)

    /** Turns to the other camera of the phone. */
    fun turnCamera() = session?.turnCamera()

    fun chooseOutput(id: String) { session?.devices?.chooseOutput(id) }

    fun preferMicrophone(id: String) { session?.devices?.preferMicrophone(id) }

    fun chooseCamera(id: String) { session?.devices?.chooseCamera(id) }

    /** Keeps the microphone silent, or lets it be heard again. */
    fun mute(muted: Boolean) = session?.mute(muted)

    /** Turns the camera on or off. */
    fun film(on: Boolean) = session?.film(on)

    /**
     * Shows our screen to the others, with [consent]: Android's answer to the user having been
     * asked (MediaProjection), good for this once. Or stops showing it.
     */
    fun share(on: Boolean, consent: Intent? = null) = session?.share(on, consent)

    /** Shows an emoji in the call for a moment. */
    fun react(emoji: String) = session?.gesture { it.react(emoji) }

    /** Raises our hand, or lowers it. */
    fun raiseHand(up: Boolean) = session?.gesture { it.setHand(up) }

    fun leave() = session?.leave()

    /** An account is signed out: a call it is in is left, and nothing is left to read of it. */
    fun forget(context: Context, account: String) {
        if (state.value?.account != account) return
        session?.leave()
        session = null
        state.value = null
        screen.value = false
        InCall.want(context.applicationContext, false)
    }

    /** Takes away what is left to read of a call that is over. */
    fun dismiss() {
        if (state.value?.over == true) {
            session = null
            state.value = null
            screen.value = false
        }
    }
}

/**
 * The keys of a call, as LiveKit wants them: for one identity on the SFU, by index, as
 * the bytes they are. (LiveKit's own provider takes a key as text, which a key is not.)
 */
private class Keys : KeyProvider {
    // A key to a device, a ring of 256 and keys derived with HKDF, as MatrixRTC has it;
    // nothing is ratcheted.
    private val made = BaseKeyProvider(
        ratchetWindowSize = 0,
        enableSharedKey = false,
        failureTolerance = -1,
        keyRingSize = 256,
        keyDerivationAlgorithm = FrameCryptorKeyDerivationAlgorithm.HKDF,
    )
    private val latest = ConcurrentHashMap<String, Int>()

    override val rtcKeyProvider: FrameCryptorKeyProvider get() = made.rtcKeyProvider
    override var enableSharedKey: Boolean
        get() = false
        set(_) = Unit

    /** A device goes by one of these on the SFU, depending on how it got its token: set for each. */
    fun set(key: CallKey) {
        val index = key.index.toInt()
        for (identity in key.identities) {
            rtcKeyProvider.setKey(identity, index, key.key)
            latest[identity] = index
        }
    }

    // What media of an identity is encrypted with when its sending begins.
    override fun getLatestKeyIndex(participantId: String): Int = latest[participantId] ?: 0

    // Keys come from the core and as bytes: the rest of what a provider may be asked is not used.
    override fun setSharedKey(key: String, keyIndex: Int?): Boolean = false

    override fun ratchetSharedKey(keyIndex: Int?): ByteArray = ByteArray(0)

    override fun exportSharedKey(keyIndex: Int?): ByteArray = ByteArray(0)

    override fun setKey(key: String, participantId: String?, keyIndex: Int?) = Unit

    override fun ratchetKey(participantId: String, keyIndex: Int?): ByteArray = rtcKeyProvider.ratchetKey(participantId, keyIndex ?: 0)

    override fun exportKey(participantId: String, keyIndex: Int?): ByteArray = rtcKeyProvider.exportKey(participantId, keyIndex ?: 0)

    override fun setSifTrailer(trailer: ByteArray) = rtcKeyProvider.setSifTrailer(trailer)
}

/**
 * One connection to an SFU: our own (`own`), the one our sound and pictures go to, or that of
 * members on another homeserver. Losing it only counts once it was reached (`up`).
 */
private class Connection(val url: String, val room: Room, val keys: Keys?, val own: Boolean) {
    var up = false

    /** Whether LiveKit's library is getting the connection back, by resuming it or by joining again. */
    var reconnecting = false

    /**
     * The identities whose sound or pictures came through it and could be decrypted, until
     * they are gone from it: kept also for those the core has not told of yet, whose sound
     * may well be decrypted first (the library says so once a track, not again).
     */
    val decrypted = mutableSetOf<String>()
}

/**
 * One microphone or camera, on the main thread. The user's choice outlives a connection.
 * Serialize changes on that connection so a slow enable cannot finish after a disable.
 * A new connection need not wait for the old one, whose results no longer count.
 */
internal class CallInput(initiallyOn: Boolean) {
    var wanted = initiallyOn
        private set
    private var revision = 0L
    private var changes = Mutex()

    fun choose(on: Boolean) {
        wanted = on
        revision++
    }

    fun disconnected() {
        revision++
        changes = Mutex()
    }

    suspend fun publish(apply: suspend (on: Boolean, current: () -> Boolean) -> Unit) {
        val request = revision
        changes.withLock {
            if (request == revision) apply(wanted) { request == revision }
        }
    }
}

/**
 * A call from its beginning to its end. Everything in it happens on the main thread.
 * (Not private to this file: a test has a second one talk to the app's own.)
 */
internal class CallSession(
    private val context: Context,
    private val client: Client,
    roomId: String,
    roomName: String,
    private val encrypted: Boolean,
    private val tell: (CallState) -> Unit,
) {
    private val scope: CoroutineScope = MainScope()
    private var state = CallState(client.userId(), roomId, roomName)
    val devices = CallDevices(context, scope, ::change)
    private var joined: Call? = null
    private val connections = mutableListOf<Connection>()
    private val keys = mutableListOf<CallKey>()

    /** Through which SFU each member was heard. */
    private val heardThrough = mutableMapOf<String, Room>()

    /** Our own SFU, if it is reached: what we say and show goes there. */
    private fun ownConnection() = connections.firstOrNull { it.own }

    // What the core tells, taken up one after the other: one thing told may take a while
    // to act on (reaching another SFU), and the next must not overtake it.
    private val told = Channel<CallUpdate>(Channel.UNLIMITED)
    private var leaving = false
    private var ended = false

    private val cameraInput = CallInput(false)
    private val microphone = CallInput(true)

    /** Why the call was left, when that is to be said: a ring that was declined. */
    private var reason: String? = null

    private fun change(with: CallState.() -> CallState) {
        state = state.with()
        tell(state)
    }

    private fun allowed(permission: String) = ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED

    /** Begins: the membership first, then the SFU and the microphone. */
    fun start(person: String? = null, video: Boolean = false) {
        // A video call begins with the camera on: shown so at once, sent once the SFU is
        // reached, and off again if that is chosen before then.
        if (video) film(true) else tell(state)
        scope.launch {
            for (update in told) hear(update)
        }
        scope.launch {
            try {
                val listener = object : CallListener {
                    override fun onUpdate(update: CallUpdate) {
                        told.trySend(update)
                    }
                }
                // (For one person: only where the conversation is with just them still.)
                val call = if (person == null) client.joinCall(state.roomId, listener)
                    else client.joinPersonCall(state.roomId, person, video, listener)
                joined = call
                // Left before it had begun: said to the others now that it can be, and over
                // when the core says so.
                if (leaving) return@launch call.leave()
                val sfu = call.ownSfu()
                if (ended || leaving) return@launch
                val own = connect(sfu, own = true)
                if (ended || leaving) return@launch
                change { copy(connected = true) }
                // (A camera asked for before the SFU was reached goes out now. Without the
                // microphone allowed, one is in the call all the same, to listen.)
                if (cameraInput.wanted) scope.launch { publishCamera(own) }
                if (microphone.wanted) publishMicrophone(own)
            } catch (e: ClientException.CallNotBegun) {
                finish(e.message, notBegun = true)
            } catch (e: ClientException) {
                finish(e.message)
            } catch (e: Exception) {
                if (!ended) finish(e.message ?: e.toString())
            }
        }
    }

    /** What the core tells of the call. */
    private suspend fun hear(update: CallUpdate) {
        when (update) {
            is CallUpdate.Status -> change { copy(status = update.status) }
            is CallUpdate.Members -> {
                val now = update.members
                // Heard as well: a member whose sound was decrypted before the core told of
                // them, or who was away from the core's list for a moment (as a homeserver
                // that restarts may have them) while their sound went on coming.
                val kept = state.heard.filterTo(HashSet()) { id -> now.any { it.memberId == id } }
                val through = mutableMapOf<String, Room>()
                for (member in now) {
                    if (member.own || member.memberId in kept) continue
                    connections.firstOrNull { connection -> member.identities.any { it in connection.decrypted } }
                        ?.let { through[member.memberId] = it.room }
                }
                heardThrough.putAll(through)
                if (through.isNotEmpty()) Log.i(TAG, "${through.size} heard once the core told of them")
                // Whose each picture is, as the core now tells it: one that came before the
                // core told of its member (as it may well, while the core lets its list
                // settle, or from an SFU that is back before the homeserver) is theirs from
                // now on, by name.
                var late = 0
                val pictures = state.pictures.map { picture ->
                    val identity = picture.identity ?: return@map picture
                    val of = memberIn(now, identity)?.memberId ?: identity
                    if (of == picture.of) return@map picture
                    if (picture.of == identity) late++
                    picture.ownedBy(of)
                }
                if (late > 0) Log.i(TAG, "$late picture(s) named once the core told of their member")
                change {
                    copy(
                        members = now,
                        away = update.away,
                        left = update.left,
                        unheard = update.unheard,
                        heard = kept + through.keys,
                        pictures = pictures,
                        unreachable = unreachable.filterKeys { id -> now.any { it.memberId == id } },
                    )
                }
                // Members of another homeserver publish on an SFU of their own: their
                // sound is fetched there. One this device may not use is said beside the
                // call, by who it is (until the core answers otherwise for them), rather than
                // leave them unheard without a word; what else asking fails with (it could
                // not be asked now) is not.
                for (member in now) {
                    val call = joined ?: break
                    if (member.own || ended) continue
                    val sfu = try {
                        call.sfuOf(member.memberId).also { unreached(member.memberId, null) }
                    } catch (e: ClientException.MemberNotSecure) {
                        unreached(member.memberId, e.message)
                        null
                    } catch (_: ClientException) {
                        unreached(member.memberId, null)
                        null
                    } ?: continue
                    if (connections.isEmpty()) continue
                    if (connections.any { it.url == sfu.url }) continue
                    try {
                        connect(sfu, own = false)
                    } catch (e: Exception) {
                        Log.w(TAG, "could not reach the SFU of ${member.userId}: $e")
                    }
                }
            }
            is CallUpdate.Gestures -> change { copy(hands = update.hands, emoji = update.emoji) }
            is CallUpdate.Key -> {
                keys += update.key
                for (connection in connections) connection.keys?.set(update.key)
                // Our own key is the one to encrypt with from now on, and LiveKit leaves
                // moving on to it to us: without that, what we send stays on a key that
                // those who came later never got.
                if (update.key.own) ownConnection()?.let { useOwnKey(it.room, update.key.index.toInt()) }
            }
            is CallUpdate.Declined -> {
                // A ring declined, with nobody else in the call: there is no one to wait for.
                // The one who called is told, and leaves.
                if (state.members.all { it.own } && !ended && !leaving) {
                    reason = t("{name} declined the call.", "name" to (update.name ?: localpart(update.userId)))
                    leave()
                }
            }
            is CallUpdate.Ended -> finish(update.problem)
        }
    }

    /**
     * Notes why a member's sound and pictures cannot be had, in the core's words, or that
     * nothing is to be said of it (`why` null): only while they are in the call.
     */
    private fun unreached(memberId: String, why: String?) {
        if (ended || state.unreachable[memberId] == why) return
        if (why != null && state.members.none { it.memberId == memberId }) return
        change { copy(unreachable = if (why == null) unreachable - memberId else unreachable + (memberId to why)) }
    }

    private suspend fun connect(sfu: CallSfu, own: Boolean): Connection {
        // The room first: making it is what loads WebRTC, which the keys are kept in. Its
        // connection to the media server names the app, as every request does.
        val room = LiveKit.create(context, OPTIONS, LiveKitOverrides(okHttpClient = Platform.http))
        val provider = if (encrypted) Keys() else null
        if (provider != null) room.e2eeOptions = E2EEOptions(keyProvider = provider)
        val connection = Connection(sfu.url, room, provider, own)
        if (own) connections.add(0, connection) else connections += connection
        // The keys that came before this connection was there: known before anything is sent.
        for (key in keys) provider?.set(key)
        scope.launch {
            room.events.collect { event -> on(connection, event) }
        }
        try {
            room.connect(sfu.url, sfu.token, CONNECTION)
        } catch (e: Exception) {
            connections.remove(connection)
            room.disconnect()
            room.release()
            throw e
        }
        connection.up = true
        tellAtSfu()
        // Also on getting a new connection after losing the old one. The rooms through
        // which we only hear other members must never supply our controls.
        if (own && !ended && !leaving) devices.bind(room)
        return connection
    }

    /** Whom the core was last told the SFUs have. */
    private var toldAtSfu: List<String>? = null

    /**
     * Tells the core whom the SFUs have besides us, or that we cannot know while a connection to
     * one is being got back: someone whose homeserver loses them for a while is waited for as
     * long as they are there, rather than taken to have left. As the web's.
     */
    private fun tellAtSfu() {
        val call = joined ?: return
        if (ended || leaving) return
        val reached = connections.filter { it.up }
        val known = reached.any { it.own } && reached.all { !it.reconnecting && it.room.state == Room.State.CONNECTED }
        val there = if (known) reached.flatMap { it.room.remoteParticipants.keys }.map { it.value }.sorted() else null
        if (there == toldAtSfu) return
        toldAtSfu = there
        call.atSfu(there)
    }

    /**
     * An SFU has let go of us for good, as far as LiveKit's library goes: it gave up getting
     * the connection back (after some 60 seconds), or the SFU sent us away (a leave with action
     * DISCONNECT, as a LiveKit that shuts down sends everyone). Unless the reason says to stay
     * away, we try on ourselves, with a new token, for as long as the call lasts.
     */
    private fun lost(connection: Connection, reason: DisconnectReason?) {
        if (ended || !connection.up || !connections.remove(connection)) return
        tellAtSfu()
        val room = connection.room
        if (connection.own) {
            microphone.disconnected()
            cameraInput.disconnected()
            devices.unbind()
        }
        // What came through it is gone.
        val unheard = heardThrough.filterValues { it === room }.keys
        heardThrough.keys.removeAll(unheard)
        change {
            copy(
                pictures = pictures.filter { it.room !== room },
                heard = heard - unheard,
                connected = if (connection.own) false else connected,
                muted = if (connection.own) !microphone.wanted else muted,
                camera = if (connection.own) cameraInput.wanted else camera,
                // A screen is shown again only when the user asks: Android asks them anew.
                screen = if (connection.own) false else screen,
            )
        }
        Handler(Looper.getMainLooper()).postDelayed({ room.release() }, RELEASE_AFTER_MS)
        if (reason in STAYS_AWAY) {
            if (connection.own) change { copy(problem = t("The connection to the call was lost.")) }
            return
        }
        scope.launch { getBack(connection) }
    }

    private suspend fun getBack(lost: Connection) {
        if (lost.own) change { copy(problem = t("Reconnecting to the call…")) }
        var attempt = 0
        while (true) {
            delay(BACK_AFTER_MS[minOf(attempt, BACK_AFTER_MS.size - 1)])
            attempt += 1
            val call = joined ?: return
            if (ended || leaving) return
            try {
                if (lost.own) {
                    // (A token does not last: the core asks for a new one.)
                    val sfu = call.ownSfu()
                    if (ended || leaving) return
                    val own = connect(sfu, own = true)
                    // Left while it was being reached: let go of it again.
                    if (ended || leaving) return hangUp()
                    change { copy(connected = true, problem = null) }
                    // A mute or camera-off during the outage also applies to the new room.
                    if (microphone.wanted) publishMicrophone(own)
                    if (cameraInput.wanted) publishCamera(own)
                } else {
                    // Only while a member who is still in the call is reached through it.
                    for (member in state.members) {
                        if (member.own || ended || connections.any { it.url == lost.url }) continue
                        val sfu = try {
                            call.sfuOf(member.memberId)
                        } catch (_: ClientException) {
                            null
                        }
                        if (sfu?.url == lost.url) connect(sfu, own = false)
                    }
                }
                return
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                Log.w(TAG, "could not get the SFU of the call back yet: $e")
            }
        }
    }

    /** What an SFU tells of what comes through it. */
    private fun on(connection: Connection, event: RoomEvent) {
        if (connection !in connections) return
        val room = connection.room
        when (event) {
            is RoomEvent.Reconnecting -> connection.reconnecting = true
            is RoomEvent.Reconnected -> connection.reconnecting = false
            else -> Unit
        }
        when (event) {
            // (Connected too: LiveKit's connect may come back before the connection stands, and whom
            // the SFU had before us comes with no event of theirs.)
            is RoomEvent.Connected, is RoomEvent.ParticipantConnected, is RoomEvent.ParticipantDisconnected,
            is RoomEvent.Reconnecting, is RoomEvent.Reconnected -> tellAtSfu()
            else -> Unit
        }
        when (event) {
            // On a full reconnect LiveKit can announce Reconnected before republishing
            // the camera. Follow the local track when it actually comes back, too.
            is RoomEvent.TrackPublished -> if (event.participant === room.localParticipant && event.publication.source == Track.Source.CAMERA) {
                followCamera(connection)
            }
            is RoomEvent.TrackSubscribed -> (event.track as? VideoTrack)?.let {
                see(room, event.publication.sid, event.participant.identity?.value, it, event.publication.source == Track.Source.SCREEN_SHARE)
            }
            is RoomEvent.TrackUnsubscribed -> unsee(event.publications.sid)
            // A camera that is turned off is not taken away but kept dark: nothing to show then.
            is RoomEvent.TrackMuted -> if (event.participant !is LocalParticipant) unsee(event.publication.sid)
            is RoomEvent.TrackUnmuted -> if (event.participant !is LocalParticipant) {
                (event.publication.track as? VideoTrack)?.let {
                    see(room, event.publication.sid, event.participant.identity?.value, it, event.publication.source == Track.Source.SCREEN_SHARE)
                }
            }
            // Sound or pictures of someone that could be decrypted: their key reached us.
            is RoomEvent.TrackE2EEStateEvent -> if (event.state == E2EEState.OK && event.participant !is LocalParticipant) {
                val identity = event.participant.identity?.value ?: return
                connection.decrypted += identity
                val member = memberOf(identity)
                if (member == null) {
                    // Heard once the core tells of them (see hear).
                    Log.i(TAG, "sound or pictures decrypted of someone the core has not told of yet")
                    return
                }
                heardThrough[member.memberId] = room
                if (member.memberId !in state.heard) change { copy(heard = heard + member.memberId) }
            }
            // Heard is what is heard now: someone who is gone from the SFU (as everyone is for
            // a moment when the library joins again) is heard again when their sound comes back.
            is RoomEvent.ParticipantDisconnected -> {
                val identity = event.participant.identity?.value
                if (identity != null) connection.decrypted -= identity
                memberOf(identity)?.let { member ->
                    if (heardThrough[member.memberId] === room) {
                        heardThrough.remove(member.memberId)
                        change { copy(heard = heard - member.memberId) }
                    }
                }
            }
            // LiveKit's library gets a connection back by itself when it can: by resuming it,
            // or by joining again when the SFU says so (a leave with action RECONNECT, as an SFU
            // that was restarted answers). Meanwhile the user is told.
            is RoomEvent.Reconnecting -> if (connection.own && connection.up && !ended) change { copy(problem = t("Reconnecting to the call…")) }
            is RoomEvent.Reconnected -> if (connection.own) {
                devices.refresh()
                // LiveKit can restore old publications itself. Recheck a mute or camera-off
                // requested while it was getting those tracks back.
                val me = room.localParticipant
                if (!microphone.wanted && me.getTrackPublication(Track.Source.MICROPHONE)?.muted == false) {
                    scope.launch { if (!microphone.wanted) publishMicrophone(connection) }
                }
                followCamera(connection)
                change { copy(connected = true, problem = null) }
            }
            // What it does not get back, or what the SFU sent away for good, is ours to get back.
            is RoomEvent.Disconnected -> lost(connection, event.reason)
            else -> Unit
        }
    }

    private fun followCamera(connection: Connection) {
        if (ended || leaving || connection !== ownConnection()) return
        // A queued event can refer to an older publication. Use the one in the room now.
        val video = connection.room.localParticipant.getTrackPublication(Track.Source.CAMERA)
        if (!cameraInput.wanted) {
            if (video?.muted == false) scope.launch { if (!cameraInput.wanted) publishCamera(connection) }
        } else if (state.camera) {
            // The camera selection belongs to the track even while LiveKit has it muted.
            devices.watchCamera(video?.track as? LocalVideoTrack)
        }
    }

    /** The member that goes by an identity on the SFU: the core knows which it may have there. */
    private fun memberOf(identity: String?) = memberIn(state.members, identity)

    /** Of these members, the one that goes by an identity on the SFU, if any: never ourselves. */
    private fun memberIn(members: List<CallMember>, identity: String?) =
        members.firstOrNull { !it.own && identity != null && identity in it.identities }

    private fun see(room: Room, id: String, identity: String?, track: VideoTrack, screen: Boolean) {
        // Whose it is is asked again whenever the core tells of the members (see hear): it
        // may well come before the core has told of them.
        val member = memberOf(identity)
        if (member == null) Log.i(TAG, "a picture of someone the core has not told of yet")
        val picture = CallPicture(id, member?.memberId ?: identity.orEmpty(), room, track, screen, identity)
        change { copy(pictures = (pictures.filter { it.id != id } + picture).sortedByDescending { it.of == CallPicture.OWN }) }
    }

    private fun unsee(id: String) {
        if (state.pictures.any { it.id == id }) change { copy(pictures = pictures.filter { it.id != id }) }
    }

    /**
     * Our own SFU, once LiveKit's library is not busy getting the connection to it back: what
     * is asked of it meanwhile (a camera turned on) can come to nothing, without a word. None
     * while we are getting it back ourselves.
     */
    private suspend fun settledOwn(current: () -> Boolean = { true }): Connection? {
        var own = ownConnection()
        while (own != null && current() && own.room.state == Room.State.RECONNECTING) {
            delay(100)
            own = ownConnection()
        }
        return own
    }

    /** Keeps the microphone silent, or lets it be heard again. */
    fun mute(muted: Boolean) {
        if (ended || leaving) return
        microphone.choose(!muted)
        val own = ownConnection()?.takeIf { it.up } ?: return change { copy(muted = muted) }
        scope.launch { publishMicrophone(own) }
    }

    private suspend fun publishMicrophone(own: Connection) {
        if (own !== ownConnection() || ended || leaving) return
        microphone.publish { on, current ->
            // Stopping local capture need not wait for the server to come back.
            if ((on && settledOwn(current) !== own) || !current() || ended || leaving) return@publish
            try {
                if (on && !allowed(Manifest.permission.RECORD_AUDIO)) error(t("Android has not allowed it."))
                if (on) beHeard(own, current) else own.room.localParticipant.setMicrophoneEnabled(false)
                if (current() && !ended && !leaving) change { copy(muted = !on, problem = if (muted == !on) problem else null) }
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                if (current() && !ended && !leaving) microphoneFailed(e)
            }
        }
    }

    /**
     * Lets our microphone be heard through our own SFU, for as long as that is wanted. A
     * publication on its way to the SFU when the connection goes comes to nothing in LiveKit's
     * library ("pending track aborted", and no more than `false`), which publishes again only
     * what was published already: a microphone that is still wanted is asked for again a moment
     * later, once the library has the connection back, as the camera is ([publishCamera]).
     * Where the connection is given up instead, it goes out on the new one (see getBack). One
     * that still does not go out is said to be unusable, and kept muted. (On 2026-12-11 a
     * homeserver restarted for a deploy right as the web app joined a call, and its microphone
     * stayed off for the rest of the call: here it would have stayed off without a word.)
     */
    private suspend fun beHeard(own: Connection, current: () -> Boolean, tries: Int = 0) {
        // The user may just have allowed the microphone when unmuting.
        if (tries == 0) devices.refreshInputs()
        val me = own.room.localParticipant
        var failure: Exception? = null
        val published = try {
            me.setMicrophoneEnabled(true) && me.getTrackPublication(Track.Source.MICROPHONE)?.track != null
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            failure = e
            false
        }
        if (published || !current() || ended || leaving) return
        if (tries < 3) {
            Log.i(TAG, "the microphone came to nothing, tried again (${tries + 1})${failure?.let { ": $it" }.orEmpty()}")
            delay(1000)
            // (Got back by us meanwhile: it goes out on the new connection.)
            if (settledOwn(current) !== own || !current() || ended || leaving) return
            return beHeard(own, current, tries + 1)
        }
        microphoneFailed(failure ?: IllegalStateException("LiveKit's library did not publish it"))
    }

    private fun microphoneFailed(e: Exception) {
        microphone.choose(false)
        change { copy(muted = true, problem = t("The microphone could not be used: {problem}", "problem" to (e.message ?: e.toString()))) }
    }

    /**
     * Has what the others say come from the loudspeaker, or from where it would otherwise:
     * the earpiece, or a headset that is connected.
     */
    fun speak(on: Boolean) = devices.speak(on)

    /** Turns to the other camera of the phone: the one on its back, or the one facing us. */
    fun turnCamera() = devices.turnCamera()

    /** Turns our camera on or off. */
    fun film(on: Boolean) {
        if (ended || leaving) return
        cameraInput.choose(on)
        val own = ownConnection()?.takeIf { it.up } ?: return change { copy(camera = on) }
        scope.launch { publishCamera(own) }
    }

    private suspend fun publishCamera(own: Connection) {
        if (own !== ownConnection() || ended || leaving) return
        cameraInput.publish { on, current -> publishCamera(own, on, current) }
    }

    private suspend fun publishCamera(own: Connection, on: Boolean, current: () -> Boolean, tries: Int = 0) {
        if ((on && settledOwn(current) !== own) || !current() || ended || leaving) return
        // A camera on its way to the SFU when the connection goes comes to nothing in LiveKit's
        // library, which says no more than that, and may notice the loss only afterwards, or
        // not at all when it resumes the connection (it reports no resuming). So a camera that
        // is still wanted is tried again a moment later, through the connection as it is
        // then, as when a homeserver with the SFU inside it restarted within a second.
        val refused = on && !allowed(Manifest.permission.CAMERA)
        fun again() = on && !refused && tries < 3
        try {
            if (refused) error(t("Android has not allowed it."))
            own.room.localParticipant.setCameraEnabled(on)
            if (!current() || ended || leaving) return
            val track = own.room.localParticipant.getTrackPublication(Track.Source.CAMERA)?.track as? VideoTrack
            if (on && track == null && again()) {
                delay(1000)
                return publishCamera(own, on, current, tries + 1)
            }
            devices.watchCamera(if (on) track as? LocalVideoTrack else null)
            if (on && track != null) {
                val picture = CallPicture(OWN_CAMERA, CallPicture.OWN, own.room, track)
                change { copy(camera = true, problem = null, pictures = listOf(picture) + pictures.filter { it.id != OWN_CAMERA }) }
                // Android wants to be told what a call uses while it is not on screen.
                InCall.want(context, true)
            } else {
                if (on) cameraInput.choose(false)
                change { copy(camera = false, problem = null, pictures = pictures.filter { it.id != OWN_CAMERA }) }
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            if (!current() || ended || leaving) return
            if (again()) {
                delay(1000)
                return publishCamera(own, on, current, tries + 1)
            }
            cameraInput.choose(false)
            devices.watchCamera(null)
            change {
                copy(
                    camera = false,
                    pictures = pictures.filter { it.id != OWN_CAMERA },
                    problem = t("The camera could not be used: {problem}", "problem" to (e.message ?: e.toString())),
                )
            }
        }
    }

    /** Shows our screen to the others, or stops: see [Calls.share]. */
    fun share(on: Boolean, consent: Intent?) {
        if (ownConnection() == null) return
        scope.launch { publishScreen(on, consent) }
    }

    /**
     * LiveKit's library captures the screen and sends it as a track of its own, encrypted as
     * the camera is. It does so in a service of its own, which tells Android that it captures
     * the screen: Android 14 on wants that told before the capture begins. That service is
     * given the call's own notification, under the same number ([InCall]), so that there is
     * one notification, which says the screen is shown and has the way to stop it.
     */
    private suspend fun publishScreen(on: Boolean, consent: Intent?) {
        // Being got back: nothing to show it through. (Nor later: Android would ask anew.)
        val own = settledOwn() ?: return
        val me = own.room.localParticipant
        try {
            if (on) {
                val params = ScreenCaptureParams(
                    consent ?: error(t("Android has not allowed it.")),
                    InCall.NOTIFICATION,
                    InCall.notification(context, screen = true),
                    // Stopped otherwise: from Android's own controls, or by another app that
                    // took the screen. The library has taken it off the SFU already.
                    onStop = { scope.launch { if (ownConnection() === own && state.screen) change { copy(screen = false) } } },
                )
                me.setScreenShareEnabled(true, params)
                val shown = me.getTrackPublication(Track.Source.SCREEN_SHARE)?.track as? LocalVideoTrack
                    ?: error(t("Something went wrong"))
                change { copy(screen = true, problem = null) }
                scope.launch { drawStill(own, shown) }
            } else {
                me.setScreenShareEnabled(false)
                change { copy(screen = false, problem = null) }
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            change { copy(screen = false, problem = t("The screen could not be shown: {problem}", "problem" to (e.message ?: e.toString()))) }
        }
    }

    /**
     * Goes on giving frames of our screen, `shown` to the others, while nothing on it changes.
     * Android gives one only where something does: who came into the call while the screen
     * stood still saw nothing of it until something moved, and nobody saw anything where it had
     * come to rest before the SFU was ready for it. So where no frame came for a while, the
     * last one is given once more, as WebRTC does by itself on the iPhone. (To give the capture
     * the size it has once more did nothing: Android draws nothing anew for that.)
     */
    private suspend fun drawStill(own: Connection, shown: LocalVideoTrack) {
        val capturer = shown.capturer as? ScreenCapturerAndroid ?: return
        var given = capturer.numCapturedFrames
        while (true) {
            delay(STILL_MS)
            if (own.room.localParticipant.getTrackPublication(Track.Source.SCREEN_SHARE)?.track !== shown) return
            val now = capturer.numCapturedFrames
            given = if (now > given) now else now + 1
            // (Nothing for a capturer that has stopped: it has no pictures then.)
            if (given > now) capturer.pictures()?.forceFrame()
        }
    }

    /**
     * Where the pictures of the screen come in, which can give the last of them again. WebRTC
     * keeps that to itself, and LiveKit's library makes the capturer, so it is asked for by
     * name; where a later release calls it otherwise, a still screen is as it was
     * (CallsTest.aScreenThatStandsStillGoesOnBeingSent says so).
     */
    private fun ScreenCapturerAndroid.pictures(): SurfaceTextureHelper? = try {
        ScreenCapturerAndroid::class.java.getDeclaredField("surfaceTextureHelper").apply { isAccessible = true }.get(this) as? SurfaceTextureHelper
    } catch (e: ReflectiveOperationException) {
        Log.w(TAG, "the last picture of the screen is out of reach: $e")
        null
    }

    /** An emoji or a hand of ours. (What is seen of it, the core tells.) */
    fun gesture(send: suspend (Call) -> Unit) {
        val call = joined ?: return
        if (ended || leaving) return
        change { copy(unsaid = false) }
        scope.launch {
            try {
                send(call)
            } catch (e: ClientException) {
                Log.w(TAG, "a gesture was not sent: $e")
                if (!ended && !leaving) change { copy(unsaid = true) }
            }
        }
    }

    /** Leaves the call. */
    fun leave() {
        if (ended || leaving) return
        leaving = true
        // Not in it yet: what was asked of the homeserver is taken back as soon as it has
        // answered ([start] sees to that), and then the call is over.
        joined?.leave() ?: change { copy(status = CallStatus.LEAVING) }
        // Nothing more is said or heard from this moment, whatever the homeserver takes.
        hangUp()
    }

    private fun hangUp() {
        val rooms = connections.map { it.room }
        connections.clear()
        devices.unbind()
        heardThrough.clear()
        if (state.pictures.isNotEmpty() || state.camera || state.screen || state.connected) {
            change { copy(pictures = emptyList(), camera = false, screen = false, connected = false) }
        }
        for (room in rooms) room.disconnect()
        // Let go of a moment later: what was on screen of them is taken down first.
        Handler(Looper.getMainLooper()).postDelayed({ for (room in rooms) room.release() }, RELEASE_AFTER_MS)
    }

    private fun finish(problem: String?, notBegun: Boolean = false) {
        if (ended) return
        ended = true
        hangUp()
        told.close()
        // Asked to leave, it ends without a word, unless it was left for a reason; what broke
        // it off otherwise is said.
        change {
            copy(status = CallStatus.LEFT, over = true, problem = if (leaving) reason else problem ?: reason, notBegun = notBegun && !leaving)
        }
        joined?.close()
        scope.cancel()
    }

    companion object {
        private const val TAG = "smaltino-call"
        private const val OWN_CAMERA = "own camera"
        private const val RELEASE_AFTER_MS = 1000L
        private const val SCREEN_FPS = 15

        /** How long our screen may stand still before a frame of it is asked for ([drawStill]). */
        private const val STILL_MS = 1000L

        // One connection for what is sent and one for what is received, as before LiveKit 2.32,
        // which puts both on one by default: not every SFU a homeserver names answers that alike.
        private val CONNECTION = ConnectOptions(singlePeerConnection = false)

        /**
         * A screen as the web sends one (LiveKit's 1080p at 15 frames a second, 2.5 Mbit/s),
         * but at the size the device has: a screen of a phone is not 16 to 9, and would be
         * sent with black beside it.
         */
        private val OPTIONS = RoomOptions(
            screenShareTrackCaptureDefaults = LocalVideoTrackOptions(
                isScreencast = true,
                captureParams = VideoCaptureParameter(0, 0, SCREEN_FPS, adaptOutputToDimensions = false),
            ),
            screenShareTrackPublishDefaults = VideoTrackPublishDefaults(videoEncoding = VideoEncoding(2_500_000, SCREEN_FPS)),
        )

        /**
         * Why an SFU may send us away for good that coming back would go against: we left,
         * our own device took our place, someone put us out, the room was done away with.
         */
        private val STAYS_AWAY = setOf(
            DisconnectReason.CLIENT_INITIATED,
            DisconnectReason.DUPLICATE_IDENTITY,
            DisconnectReason.PARTICIPANT_REMOVED,
            DisconnectReason.ROOM_DELETED,
        )

        /** How long to wait before each try at getting a lost SFU back; the last for as long as the call lasts. */
        private val BACK_AFTER_MS = longArrayOf(1000, 2000, 4000, 8000, 15_000, 30_000)

        /**
         * Has what we send through a room encrypted with our key of this index from now on.
         * LiveKit's library sets the index of a sender when the sender is made and has no
         * way to move it on afterwards, so its senders are reached where it keeps them.
         */
        private fun useOwnKey(room: Room, index: Int) {
            val manager = room.e2eeManager ?: return
            val own = room.localParticipant.identity ?: return
            try {
                // The one table it has: by track and identity, the cryptor of each.
                val kept = E2EEManager::class.java.declaredFields.firstOrNull { Map::class.java.isAssignableFrom(it.type) } ?: return
                kept.isAccessible = true
                for ((key, cryptor) in kept.get(manager) as? Map<*, *> ?: return) {
                    if ((key as? Pair<*, *>)?.second == own && cryptor is FrameCryptor) cryptor.keyIndex = index
                }
            } catch (e: ReflectiveOperationException) {
                Log.w(TAG, "could not move on to our own key $index: $e")
            }
        }
    }
}
