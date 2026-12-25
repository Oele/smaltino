package net.oele.smaltino

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.MainScope
import net.oele.smaltino.core.Ring
import net.oele.smaltino.ui.wording

/** A call the user is being rung for or told of, and for which of the accounts signed in here. */
data class Rung(val account: String, val ring: Ring)

/**
 * Being called: someone started a call and asked for the user to be rung, as a phone
 * rings, or to be told. What is on is the core's to say (see `rings.rs`: until it is
 * answered, here or on another device, given up, or run out). Here it is made heard and
 * seen: the phone's own ringtone, a bar over whatever screen is open, and a notification
 * with the same two answers while the app is not on screen.
 *
 * Only for as long as the app runs or stays connected: a ring does not wake it.
 */
object Ringing {
    /** What is on, for the screen. */
    val rings = MutableStateFlow<List<Rung>>(emptyList())

    /** The room of a ring that was answered, until the screen of that conversation has joined its call. */
    val answered = MutableStateFlow<String?>(null)

    private val listening = HashMap<Client, Subscription>()
    private var app: SmaltinoApplication? = null
    private var inFront = false
    private var sounding: Ringtone? = null

    /** Whether the ringtone plays now: for the tests. */
    internal val heard get() = sounding != null

    private val noticed = HashSet<String>()
    private var wasRinging = false

    /**
     * The rings that were on lately (their events' IDs): a call missed that never rang here is
     * said quietly ([Notifier]). The core says a ring missed without ringing where the one who
     * called had left before it was heard, as when the app starts after they hung up: an
     * iPhone rang again then, with its sound, before it said the call was missed (3 December 2026).
     */
    private val wereOn = ArrayDeque<String>()

    /** Whether the ring [eventId] was on here at some time. */
    fun wasOn(eventId: String): Boolean = eventId in wereOn

    /** Hears of rings for this account too. */
    fun watch(context: Context, client: Client) {
        app = context.applicationContext as SmaltinoApplication
        listening.remove(client)?.cancel()
        val account = client.userId()
        listening[client] = client.subscribeRings(
            object : RingListener {
                override fun onRings(rings: List<Ring>) = onMain {
                    for (ring in rings) {
                        if (ring.eventId !in wereOn) {
                            wereOn.addLast(ring.eventId)
                            // A ring is the notice of its call, not a message the core
                            // announces: a push that woke the app for it is done now (Push).
                            app?.notifier?.announced?.tryEmit(ring.eventId)
                        }
                        if (wereOn.size > 32) wereOn.removeFirst()
                    }
                    this@Ringing.rings.value = this@Ringing.rings.value.filter { it.account != account } + rings.map { Rung(account, it) }
                    follow()
                }
            },
        )
    }

    /** No longer for this account. */
    fun stop(client: Client) {
        listening.remove(client)?.cancel()
        val account = client.userId()
        rings.value = rings.value.filter { it.account != account }
        follow()
    }

    /** Whether the app is on screen: there the bar says it, elsewhere a notification does. */
    fun shown(now: Boolean) {
        if (inFront == now) return
        inFront = now
        follow()
    }

    /** Answers: the ring is over, and the conversation is opened, where its call is joined. */
    fun answer(account: String, roomId: String) {
        // Only a ring that is on: an answer joins the call, with the microphone on.
        if (rings.value.none { it.account == account && it.ring.roomId == roomId }) return
        client(account)?.dismissRing(roomId)
        val app = app ?: return
        app.notifier.callAnswered(roomId, account)
        // Past the step after signing in, should it still be open (ui/DeviceCheck.kt): the call would
        // wait behind it, and be joined with the microphone on whenever the step was done. The
        // conversations go on saying that this device is not verified.
        client(account)?.let(app.account::confirmed)
        app.account.show(account)
        answered.value = roomId
        app.notifier.wanted.value = roomId
    }

    /**
     * Declines: the ring is over here, and the one who called is told, as are the account's
     * other devices, which stop ringing.
     */
    fun decline(account: String, roomId: String) {
        val client = client(account) ?: return
        declining.launch {
            try {
                client.declineRing(roomId)
            } catch (e: ClientException) {
                Log.w("smaltino-ring", "could not decline the call: $e")
            }
        }
    }

    /** Where the word of a decline is sent from (the ring itself is gone at once). */
    private val declining = MainScope()

    private fun client(account: String) = listening.keys.firstOrNull { it.userId() == account }

    /** Apply the preference even if a call arrived with settings open. */
    internal fun ringtoneChanged() = follow()

    /** Has the sound and the notifications follow what is on. */
    private fun follow() {
        val app = app ?: return
        val ringing = rings.value.filter { it.ring.rings }
        if (ringing.isEmpty() || app.notifier.silentRingtone()) {
            sounding?.stop()
            sounding = null
        } else if (sounding == null) {
            sounding = sound(app)
        }
        // (Syncing goes on out of sight while a ring is on, to hear what becomes of it: Resting.)
        if (wasRinging && ringing.isEmpty()) Resting.ringsOver()
        wasRinging = ringing.isNotEmpty()
        val manager = NotificationManagerCompat.from(app)
        val wanted = if (inFront) emptyList() else ringing
        val keys = wanted.map { it.ring.eventId }.toSet()
        for (gone in noticed.filter { it !in keys }) {
            manager.cancel(gone.hashCode())
            noticed.remove(gone)
        }
        for (rung in wanted) {
            if (noticed.add(rung.ring.eventId)) notify(app, manager, rung)
        }
    }

    /** The phone's own ringtone, over and over, as loud as the phone is set to ring. */
    private fun sound(context: Context): Ringtone? = try {
        RingtoneManager.getRingtone(context, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE))?.apply {
            audioAttributes = AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) isLooping = true
            play()
        }
    } catch (e: Exception) {
        // A phone without a ringtone, or one that will not play it: seen, then, not heard.
        Log.w("smaltino-call", "no ringtone: $e")
        null
    }

    private fun notify(app: SmaltinoApplication, manager: NotificationManagerCompat, rung: Rung) {
        if (!app.notifier.enabled()) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            app.getSystemService(NotificationManager::class.java).createNotificationChannel(
                // Silent by itself: the ringtone is played here, so that it ends when the ring does.
                NotificationChannel(CHANNEL, t("Incoming calls"), NotificationManager.IMPORTANCE_HIGH).apply { setSound(null, null) },
            )
        }
        val ring = rung.ring
        val id = ring.eventId.hashCode()
        fun toRoom(answer: Boolean) = PendingIntent.getActivity(
            app,
            id + if (answer) 1 else 0,
            Notifier.opening(app)
                .putExtra(Notifier.ROOM, ring.roomId)
                .putExtra(Notifier.ACCOUNT, rung.account)
                .putExtra(ANSWER, answer)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val decline = PendingIntent.getBroadcast(
            app,
            id,
            Intent(app, Declined::class.java).putExtra(Notifier.ROOM, ring.roomId).putExtra(Notifier.ACCOUNT, rung.account),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            // Who is calling, also with names only; where a notification shows nothing, that someone is.
            .setContentTitle(if (app.notifier.shows() == NotificationShows.NOTHING) t("Incoming call") else wording(ring))
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setOngoing(true)
            .setShowWhen(false)
            // Gone with the ring at the latest, whatever becomes of the app meanwhile.
            .setTimeoutAfter((ring.until.toLong() - System.currentTimeMillis()).coerceAtLeast(1000))
            .setContentIntent(toRoom(false))
            .addAction(0, t("Answer"), toRoom(true))
            .addAction(0, t("Decline"), decline)
            .apply { if (listening.size > 1) setSubText(rung.account) }
            .build()
        try {
            manager.notify(id, notification)
        } catch (_: SecurityException) {
            // Taken back between the check and now.
        }
    }

    /** The extra of an intent that says the ring it comes from was answered. */
    const val ANSWER = "net.oele.smaltino.answer"
    private const val CHANNEL = "rings"

    /** "Decline" on the notification of a ring. */
    class Declined : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val room = intent.getStringExtra(Notifier.ROOM) ?: return
            val account = intent.getStringExtra(Notifier.ACCOUNT) ?: return
            decline(account, room)
        }
    }
}
