package net.oele.smaltino

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.Ringtone
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.MainScope
import net.oele.smaltino.core.Ring
import net.oele.smaltino.ui.ringKind
import net.oele.smaltino.ui.wording

/** A call the user is being rung for or told of, and for which of the accounts signed in here. */
data class Rung(val account: String, val ring: Ring) {
    fun belongsTo(user: String, room: String) = account == user && ring.roomId == room

    /** A caller's name can change. A new call in the same room needs a new tap. */
    fun sameCall(other: Rung) = other.belongsTo(account, ring.roomId) &&
        other.ring.eventId == ring.eventId && other.ring.rings == ring.rings

    fun stillOn(active: List<Rung>, now: ULong = System.currentTimeMillis().toULong()): Boolean =
        ring.until > now && active.any { sameCall(it) && it.ring.until > now }
}

/**
 * Being called: someone started a call and asked for the user to be rung, as a phone
 * rings, or to be told. What is on is the core's to say (see `rings.rs`: until it is
 * answered, here or on another device, given up, or run out). Here it is made heard and
 * seen: the phone's own ringtone, a bar over whatever screen is open, and a notification
 * with the same two answers while the app is not on screen.
 *
 * A push wakes the syncing. Only a live ring from the core, after checking the caller
 * and the account's rules, can ask Android to show the call over the lock screen.
 */
object Ringing {
    /** What is on, for the screen. */
    val rings = MutableStateFlow<List<Rung>>(emptyList())

    /** The exact call to answer, while opening its conversation and asking for the microphone. */
    private val waiting = MutableStateFlow<Rung?>(null)
    val answered = waiting.asStateFlow()

    private val listening = HashMap<Client, Subscription>()
    private var app: SmaltinoApplication? = null
    private var inFront = false
    private var sounding: Ringtone? = null

    /** Whether the ringtone plays now: for the tests. */
    internal val heard get() = sounding != null

    /** A notification that is up for a ring, and the account it was put up for. */
    private class Notice(val account: String, val notification: Notification?)

    /** The rings a notification is up for, by their event. */
    private val noticed = HashMap<String, Notice>()

    /** The latest rings whose notification was swiped away, by their event: silent out of sight, and not put up again. */
    private val putAway = ArrayDeque<String>()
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
                    if (client !in listening) return@onMain
                    this@Ringing.rings.value = this@Ringing.rings.value.filter { it.account != account } + rings.map { Rung(account, it) }
                    // Finish posting before letting a push service that woke us return.
                    follow()
                    for (ring in rings) {
                        if (ring.eventId !in wereOn) {
                            wereOn.addLast(ring.eventId)
                            app?.notifier?.ringsAgain(ring, account)
                            // A ring is the notice of its call, not a message the core
                            // announces: a push that woke the app for it is done now (Push).
                            app?.notifier?.announced?.tryEmit(ring.eventId)
                        }
                        if (wereOn.size > 32) wereOn.removeFirst()
                    }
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
        if (!now) waiting.value = null
        follow()
    }

    /** Silence the ring but keep hearing of a hangup until the conversation can actually join. */
    fun answer(rung: Rung) {
        val app = app ?: return
        val client = client(rung.account) ?: return
        if (!rung.stillOn(rings.value) || !app.account.mayAnswer(rung.account)) return
        // Past the step after signing in, should it still be open (ui/DeviceCheck.kt): the call would
        // wait behind it, and be joined with the microphone on whenever the step was done. The
        // conversations go on saying that this device is not verified. (Only now: the device and
        // the app are unlocked where the answer came from outside, see MainActivity.onResume.)
        app.account.confirmed(client)
        app.account.show(rung.account)
        waiting.value = rung
        app.notifier.wanted.value = rung.ring.roomId
        follow()
    }

    /** The server has locked or suspended this account while its call was being answered: not joined, then. */
    internal fun cancelAnswer(client: Client) {
        val pending = waiting.value ?: return
        if (client(pending.account) !== client) return
        waiting.value = null
        follow()
    }

    /** Called once the microphone question, if any, has been answered too. */
    fun takeAnswer(client: Client, roomId: String, rung: Rung): Boolean {
        val app = app ?: return false
        if (waiting.value != rung || !rung.belongsTo(client.userId(), roomId)) return false
        waiting.value = null
        if (!rung.stillOn(rings.value) || (app.account.stage.value as? Stage.SignedIn)?.client !== client ||
            !app.account.mayAnswer(rung.account) || AppLock.locked.value ||
            app.getSystemService(KeyguardManager::class.java).isKeyguardLocked
        ) {
            follow()
            return false
        }
        return try {
            client.dismissRingEvent(roomId, rung.ring.eventId)
            // One call rings once: another account here that it rings for falls silent too.
            for (other in rings.value.filter { it.ring.eventId == rung.ring.eventId && it.account != rung.account }) {
                runCatching { client(other.account)?.dismissRingEvent(roomId, rung.ring.eventId) }
            }
            true
        } catch (e: ClientException) {
            Log.w("smaltino-ring", "could not answer the call: $e")
            follow()
            false
        }
    }

    /**
     * Declines: the ring is over here, and the one who called is told, as are the account's
     * other devices, which stop ringing.
     */
    fun decline(rung: Rung) {
        val client = client(rung.account) ?: return
        if (waiting.value?.sameCall(rung) == true) waiting.value = null
        declining.launch {
            if (client !in listening || !rung.stillOn(rings.value)) return@launch
            try {
                // "Not now" on a group announcement must send no decline to the caller.
                if (rung.ring.rings) client.declineRingEvent(rung.ring.roomId, rung.ring.eventId)
                else client.declineRing(rung.ring.roomId)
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
        val now = System.currentTimeMillis().toULong()
        val pending = waiting.value?.takeIf { it.stillOn(rings.value, now) }
        waiting.value = pending
        // One that goes on from a ring swiped away is that same call.
        putAway += rings.value.map { it.ring }.filter { it.eventId !in putAway && it.goesOnFrom in putAway }.map { it.eventId }
        while (putAway.size > 32) putAway.removeFirst()
        val ringing = rings.value.filter {
            it.ring.rings && it.ring.until > now && pending?.ring?.eventId != it.ring.eventId && (inFront || it.ring.eventId !in putAway)
        }
        // Out of sight a ring is heard only where a notification can show it, with its answers:
        // with notifications off there would be nothing to stop the sound with.
        val announce = !inFront && app.notifier.enabled()
        if (ringing.isEmpty() || !inFront && !announce || app.notifier.silentRingtone()) {
            sounding?.stop()
            sounding = null
        } else if (sounding == null) {
            sounding = sound(app)
        }
        // (Syncing goes on out of sight while a ring is on, to hear what becomes of it: Resting.)
        val on = rings.value.any { it.ring.rings }
        if (wasRinging && !on) Resting.ringsOver()
        wasRinging = on
        val manager = NotificationManagerCompat.from(app)
        // One notification for a call, also where it rings for two of the accounts here: that of
        // the account it was put up for, or of the other one once that has declined.
        val wanted = if (announce) ringing.groupBy { it.ring.eventId } else emptyMap()
        for (gone in noticed.keys.filter { it !in wanted }) {
            manager.cancel(gone.hashCode())
            noticed.remove(gone)
        }
        for ((event, rungs) in wanted) {
            if (rungs.any { it.account == noticed[event]?.account }) continue
            noticed[event] = Notice(rungs.first().account, notify(app, manager, rungs.first()))
        }
        // And the app not frozen under them.
        RingingService.want(app, noticed.entries.mapNotNull { (event, up) -> up.notification?.let { event.hashCode() to it } }.toMap())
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

    /** A notification can outlive its call. Never let it act on the next one in that room. */
    internal fun live(intent: Intent): Rung? {
        val event = intent.getStringExtra(EVENT) ?: return null
        val account = intent.getStringExtra(Notifier.ACCOUNT) ?: return null
        val room = intent.getStringExtra(Notifier.ROOM) ?: return null
        return rings.value.firstOrNull {
            it.account == account && it.ring.roomId == room && it.ring.eventId == event &&
                it.ring.rings && it.ring.until > System.currentTimeMillis().toULong()
        }
    }

    private fun Intent.forRing(rung: Rung) = putExtra(Notifier.ROOM, rung.ring.roomId)
        .putExtra(Notifier.ACCOUNT, rung.account)
        .putExtra(EVENT, rung.ring.eventId)

    /** The call's window over the lock screen. (Its address keeps a second call's from bringing up the first one's.) */
    internal fun screen(context: Context, rung: Rung) = Intent(context, IncomingCallActivity::class.java)
        .setData(Uri.fromParts("ring", rung.ring.eventId, null))
        .forRing(rung)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS)

    internal fun opening(context: Context, rung: Rung, answer: Boolean) = Notifier.opening(context)
        .forRing(rung)
        .putExtra(ANSWER, answer)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)

    /** What every notification of a call here has, which says nothing yet. */
    private fun bare(context: Context): NotificationCompat.Builder {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                // Silent by itself: the ringtone is played here, so that it ends when the ring does.
                NotificationChannel(CHANNEL, t("Incoming calls"), NotificationManager.IMPORTANCE_HIGH).apply { setSound(null, null) },
            )
        }
        return NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setShowWhen(false)
    }

    /** What [RingingService] shows where the ring was over before it was there: gone again at once, and not at the top of the screen. */
    internal fun over(context: Context): Notification = bare(context).setContentTitle(t("Incoming call")).setSilent(true).build()

    /** Puts up the notification of a ring; none where Android does not let it. */
    private fun notify(app: SmaltinoApplication, manager: NotificationManagerCompat, rung: Rung): Notification? {
        if (!app.notifier.enabled()) return null
        val ring = rung.ring
        val id = ring.eventId.hashCode()
        val flags = PendingIntent.FLAG_CANCEL_CURRENT or PendingIntent.FLAG_IMMUTABLE
        val fullScreen = PendingIntent.getActivity(app, id, screen(app, rung), flags)
        val open = PendingIntent.getActivity(app, id, opening(app, rung, false).setAction(EVENT), flags)
        val answer = PendingIntent.getActivity(app, id, opening(app, rung, true).setAction(ANSWER), flags)
        val decline = PendingIntent.getBroadcast(
            app,
            id,
            Intent(app, Declined::class.java).forRing(rung),
            flags,
        )
        val away = PendingIntent.getBroadcast(app, id, Intent(app, PutAway::class.java).forRing(rung), flags)
        val hideNames = app.notifier.shows() == NotificationShows.NOTHING
        val notification = bare(app)
            // Who is calling, also with names only; where a notification shows nothing, that someone is.
            .setContentTitle(if (hideNames) t("Incoming call") else wording(ring))
            .setContentText(if (hideNames) null else ringKind(ring.video))
            // Where Android is to hide what notifications say on the lock screen.
            .setPublicVersion(bare(app).setContentTitle(t("Incoming call")).build())
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setOngoing(true)
            // Gone with the ring at the latest, whatever becomes of the app meanwhile.
            .setTimeoutAfter((ring.until.toLong() - System.currentTimeMillis()).coerceAtLeast(1000))
            // Over the lock screen, the call's own window. Android shows the notification
            // itself instead, at the top of the screen, while the device is in use or where
            // full-screen access was taken away (by the user, or by Google Play).
            .setFullScreenIntent(fullScreen, true)
            .setContentIntent(open)
            .setDeleteIntent(away)
            // Put up once more as the service's own (RingingService): the same call, not said anew.
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(0, t("Answer"), answer)
            .addAction(0, t("Decline"), decline)
            .apply { if (!hideNames && listening.size > 1) setSubText(rung.account) }
            .build()
        return try {
            manager.notify(id, notification)
            notification
        } catch (_: SecurityException) {
            // Taken back between the check and now.
            null
        }
    }

    /** The extra of an intent that says the ring it comes from was answered. */
    const val ANSWER = "net.oele.smaltino.answer"
    private const val EVENT = "net.oele.smaltino.ring.event"
    private const val CHANNEL = "rings"

    /** "Decline" on the notification of a ring. */
    class Declined : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            live(intent)?.let { decline(it) }
        }
    }

    /**
     * The notification of a ring went without its answer: swiped away, as Android lets the user
     * do from Android 14 on, or taken down by Android once the ring's time was up. With it
     * goes the sound, which nothing on the screen could stop any more. (Told by Android, this
     * also wakes an app that it had frozen, whose ringtone would go on without end.)
     */
    class PutAway : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            live(intent)?.let { putAway += it.ring.eventId }
            follow()
        }
    }
}
