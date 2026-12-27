package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import android.content.BroadcastReceiver
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import androidx.core.content.ContextCompat
import kotlinx.coroutines.flow.MutableStateFlow
import android.os.SystemClock
import net.oele.smaltino.core.Announcement
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.NotSent
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.Ring
import net.oele.smaltino.ui.localpart
import net.oele.smaltino.ui.oneLine
import net.oele.smaltino.ui.unexplained
import net.oele.smaltino.ui.wording

/**
 * How much a notification shows, as Signal and WhatsApp let one choose: who wrote, where and
 * what ([ALL], as it comes); who and where, without the words ([NAMES]); or only that
 * something came, "New message" or "Incoming call" ([NOTHING]). Chosen for this device, which
 * is where the notifications are seen (as on the web for its browser, and on iOS); every
 * notification of a message, an invitation, a ring and a missed call follows it. `kept` is
 * how it is kept, as the web keeps it.
 */
enum class NotificationShows(val kept: String) {
    ALL("all"),
    NAMES("names"),
    NOTHING("nothing"),
}

/**
 * Tells the user of new messages and invitations: while the app is not in front of them, and
 * while it is, of every room but the conversation on screen, as Element X does.
 *
 * What deserves a notification is the core's decision (the user's own notification
 * settings on the server, applied to what arrives). The app decides whether it would be
 * noise: what comes in the conversation on screen, while the app is in front, the user
 * sees as it comes. It hears of things for as long as Android lets it run in the
 * background, which is minutes rather than hours, and when push wakes it (Push.kt).
 */
class Notifier(private val context: Context, private val settings: SharedPreferences) :
    Application.ActivityLifecycleCallbacks {
    private val manager = NotificationManagerCompat.from(context)
    private var inFront = 0

    /**
     * The conversation on screen, by its account and room ([showing]): while the app is in
     * front, what comes there is not announced.
     */
    private var onScreen: Pair<String, String>? = null
    private val listening = HashMap<Client, Subscription>()
    private val missing = HashMap<Client, Subscription>()

    /** Each account's room list, followed for what gets read, and its rooms that had something unread. */
    private val reading = HashMap<Client, RoomListSubscription>()
    private val unread = HashMap<Client, HashSet<String>>()

    /** Each account's conversations with something new, for the number on the app's icon: see [recount]. */
    private val news = HashMap<Client, Set<String>>()

    /** Each account's rooms by their names, as its room list has them: for what is said of a room without a message from it ([notSent]). */
    private val names = HashMap<String, Map<String, String>>()

    /** The room a touched notification asks for, until a screen has taken it up. */
    val wanted = MutableStateFlow<String?>(null)

    /** Counts up whenever a notification setting may have changed. */
    val changes = MutableStateFlow(0)

    /**
     * What was announced lately, shown or not: the event of a message, the room of an
     * invitation. For whoever keeps the app awake until something has arrived (Push.kt).
     */
    val announced = Announced(SystemClock::elapsedRealtime)

    init {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val system = context.getSystemService(NotificationManager::class.java)
            system.createNotificationChannel(
                NotificationChannel(MESSAGES, t("Messages"), NotificationManager.IMPORTANCE_HIGH),
            )
            system.createNotificationChannel(
                NotificationChannel(INVITATIONS, t("Invitations"), NotificationManager.IMPORTANCE_DEFAULT),
            )
        }
    }

    /**
     * For the tests: whether Android is said to let the app show notifications, whatever it
     * says itself. (A permission taken back stops the app, and the test with it.)
     */
    @Volatile var allowedForTests: Boolean? = null

    /**
     * Android owns the message sound once the channel above exists. Some phones have
     * no separate screen for a channel, or even for this app's notifications.
     */
    internal fun openSettings(messages: Boolean = false): Boolean {
        fun open(intent: Intent): Boolean = try {
            context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        } catch (_: android.content.ActivityNotFoundException) {
            false
        } catch (_: SecurityException) {
            false
        }
        val name = context.packageName
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            if (messages && manager.getNotificationChannel(MESSAGES) != null) {
                val channel = Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, name)
                    .putExtra(Settings.EXTRA_CHANNEL_ID, MESSAGES)
                if (open(channel)) return true
            }
            if (open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, name))) return true
        }
        return open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", name, null)))
    }

    /** The incoming ringtone is played by the app. A missed call uses the Messages channel. */
    internal fun silentRingtone(): Boolean = settings.getBoolean(SILENT_RINGTONE, false)

    internal fun silenceRingtone(silent: Boolean) {
        settings.edit().putBoolean(SILENT_RINGTONE, silent).apply()
        changes.value += 1
        Ringing.ringtoneChanged()
    }

    /** Whether Android lets the app show notifications at all. From Android 13 on it has to be asked. */
    fun allowed(): Boolean = allowedForTests ?: (
        (
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
                PackageManager.PERMISSION_GRANTED
            ) && manager.areNotificationsEnabled()
        )

    /** Whether notifications are shown: Android allows them and the user has not turned them off here. */
    fun enabled(): Boolean = allowed() && wanted()

    /** Whether the user wants notifications, whatever Android lets the app show. */
    fun wanted(): Boolean = settings.getBoolean(WANTED, true)

    /** Whether the user has been asked, or has said on their own, what they want. */
    fun decided(): Boolean = settings.contains(WANTED)

    fun want(notifications: Boolean) {
        settings.edit().putBoolean(WANTED, notifications).apply()
        if (!notifications) takeAll()
        changes.value += 1
    }

    /** How much a notification shows on this device, as chosen in the settings ([NotificationShows]). */
    fun shows(): NotificationShows = NotificationShows.entries.firstOrNull { it.kept == settings.getString(SHOWS, null) } ?: NotificationShows.ALL

    /** Chooses how much a notification shows on this device; what comes from now on follows it. */
    fun show(shows: NotificationShows) {
        settings.edit().putString(SHOWS, shows.kept).apply()
        changes.value += 1
    }

    /** Announces what arrives for this account too. */
    fun watch(client: Client) {
        listening.remove(client)?.cancel()
        listening[client] = client.subscribeAnnouncements(
            object : AnnouncementListener {
                override fun onAnnouncement(announcement: Announcement) = onMain {
                    announce(announcement, client.userId())
                    announced.add(announcement.eventId ?: announcement.roomId)
                }
            },
        )
        // A call that rang unanswered is said so, as Element X does.
        missing.remove(client)?.cancel()
        missing[client] = client.subscribeMissedCalls(
            object : MissedCallListener {
                override fun onMissed(ring: Ring) = onMain {
                    missed(ring, client.userId())
                    // (A ring missed before it rang: what a push woke the app for, said.)
                    announced.add(ring.eventId)
                }
            },
        )
        // A room that has been read, here or on another device, is no longer announced, nor an
        // invitation that has been answered: whether the app is on screen or not, and without
        // a touch on the notification.
        reading.remove(client)?.cancel()
        val had = HashSet<String>().also { unread[client] = it }
        val account = client.userId()
        reading[client] = client.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = onMain {
                    val there = HashSet<String>()
                    for (room in list.rooms) {
                        there.add(room.id)
                        // An invitation waits too: for its answer, which may be given on another device.
                        val waiting = room.membership == Membership.INVITED ||
                            room.unreadMessages > 0u || room.unreadNotifications > 0u || room.unreadMentions > 0u
                        if (waiting) had.add(room.id) else if (had.remove(room.id)) read(room.id, account)
                    }
                    // Declined, withdrawn or left elsewhere: no longer in the list at all.
                    if (!list.hasMore) {
                        val gone = had.filter { it !in there }
                        had.removeAll(gone.toSet())
                        for (room in gone) seen(room, account)
                    }
                    // What is new, as iOS counts it for its icon: an invitation, something that
                    // notifies unread, or a room the user marked unread.
                    news[client] = list.rooms
                        .filter { it.membership == Membership.INVITED || it.unreadNotifications > 0u || it.markedUnread }
                        .mapTo(HashSet()) { it.id }
                    names[account] = list.rooms.associate { it.id to it.name }
                    recount()
                }
            },
        )
    }

    /** No longer for this account. What was said for it is taken away with the last one. */
    fun stop(client: Client) {
        listening.remove(client)?.cancel()
        missing.remove(client)?.cancel()
        reading.remove(client)?.cancel()
        unread.remove(client)
        news.remove(client)
        names.remove(client.userId())
        if (listening.isEmpty()) takeAll() else recount()
    }

    /**
     * The conversation `roomId` of this account is on screen, or none of its own (null): while
     * the app is in front, what comes there the user sees as it comes, and it is not
     * announced. Another room's is, and any room's of another account.
     */
    fun showing(account: String, roomId: String?) {
        onScreen = if (roomId != null) account to roomId else onScreen?.takeIf { it.first != account }
    }

    /** The room of this account is on screen: what was said about it is seen, the calls missed there too. */
    fun seen(roomId: String, account: String) {
        if (shownOf(roomId, account) != null) take(roomId.hashCode())
        take(missedId(account, roomId))
        take(replyErrorId(account, roomId))
        recount()
    }

    /**
     * What is in the room of this account has been read, here or on another device. Read in the
     * conversation on screen here, as it came, the calls missed there stand: they are only then
     * being said, and go when the room is opened again or a call there answered.
     */
    private fun read(roomId: String, account: String) {
        if (inFront == 0 || onScreen != account to roomId) return seen(roomId, account)
        if (shownOf(roomId, account) != null) take(roomId.hashCode())
        recount()
    }

    /**
     * A call in the room of this account was answered or joined here: the calls missed there
     * are answered for too, and their notification goes.
     */
    fun callAnswered(roomId: String, account: String) {
        take(missedId(account, roomId))
        recount()
    }

    /**
     * The notifications of rooms that are up, by their ID: each as it was put up, and when.
     * Android takes in what is put up and taken away a moment later, and lists it
     * ([NotificationManager.getActiveNotifications]) only then: so this is what [recount] goes
     * by, and it never puts up again what was just taken away. What an earlier run of the app
     * put up, and is still there, is taken in when it is seen (see [recount]).
     */
    private val posted = LinkedHashMap<Int, Pair<android.app.Notification, Long>>()

    /** What was taken away lately, by ID, and when; for all of it, when that last was. */
    private val taken = HashMap<Int, Long>()
    private var allTaken = 0L

    /** Puts up a notification of a room. */
    private fun put(id: Int, notification: android.app.Notification) {
        try {
            manager.notify(id, notification)
        } catch (_: SecurityException) {
            // Taken back between the check and now.
            return
        }
        posted[id] = notification to SystemClock.elapsedRealtime()
        taken.remove(id)
    }

    /** Takes a notification of a room away. */
    private fun take(id: Int) {
        manager.cancel(id)
        posted.remove(id)
        taken[id] = SystemClock.elapsedRealtime()
    }

    private fun takeAll() {
        manager.cancelAll()
        posted.clear()
        allTaken = SystemClock.elapsedRealtime()
    }

    /**
     * The number on the app's icon, where the launcher shows one (Samsung's and several
     * others; Google's Pixel launcher draws a dot). Android has no number for the icon itself:
     * a launcher adds up the numbers of the app's notifications, each counting at least one,
     * and leaves out the summary of a group (as Android's own launcher does, Launcher3) and
     * what goes on a channel without a badge (staying connected, a call, a shared place). So
     * the numbers are set to make the sum what iOS shows on its icon: the conversations with
     * something new ([news]), also those that have no notification (what came in the
     * conversation on screen, or was read nowhere yet). Each notification of a room counts one, and one
     * of them (the one that did before, or else the newest) carries the rest. Only while a
     * notification shows: without one there is nothing for a launcher to count, and the icon
     * says nothing. Where there are more notifications than such conversations (a missed call
     * beside the messages of its room), the sum is how many there are.
     */
    private fun recount() {
        val system = context.getSystemService(NotificationManager::class.java)
        val shown = try {
            system.activeNotifications.toList()
        } catch (_: RuntimeException) {
            return
        }
        // What the user swiped away or touched is gone from Android's list; what was put up a
        // moment ago may not be in it yet, and what was taken away a moment ago still is.
        val now = SystemClock.elapsedRealtime()
        val there = shown.mapTo(HashSet()) { it.id }
        posted.entries.removeAll { (id, was) -> id !in there && now - was.second > JUST_PUT }
        taken.entries.removeAll { now - it.value > JUST_PUT }
        if (now - allTaken > JUST_PUT) {
            for (one in shown) {
                if (one.id in posted || one.id in taken || one.notification.extras.getString(ROOM) == null) continue
                // Put up by an earlier run of the app, and still there: when, in this clock.
                posted[one.id] = one.notification to now - (System.currentTimeMillis() - one.postTime)
            }
        }
        val ours = posted.filterValues { counts(system, it.first) }
        if (ours.isEmpty()) return
        // Everything else of the app that a launcher counts: a ring, the test of push.
        val others = shown
            .filter { it.notification.extras.getString(ROOM) == null && counts(system, it.notification) }
            .sumOf { maxOf(1, it.notification.number) }
        val rest = maxOf(0, news.values.sumOf { it.size } - others - ours.size)
        val carrier = ours.entries.filter { it.value.first.number > 1 }.maxByOrNull { it.value.second }
            ?: ours.entries.maxBy { it.value.second }
        for ((id, was) in ours) {
            val number = if (id == carrier.key) 1 + rest else 1
            val notification = was.first
            if (notification.number == number) continue
            // Put up again with the new number, without a sound: nothing new has come.
            notification.number = number
            notification.flags = notification.flags or android.app.Notification.FLAG_ONLY_ALERT_ONCE
            try {
                manager.notify(id, notification)
            } catch (_: SecurityException) {
                // Taken back between the check and now.
            }
        }
    }

    /** Whether a launcher counts this notification for the icon (see [recount]). */
    private fun counts(system: NotificationManager, notification: android.app.Notification): Boolean {
        if (notification.flags and android.app.Notification.FLAG_GROUP_SUMMARY != 0) return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
            system.getNotificationChannel(notification.channelId)?.canShowBadge() == false
        ) {
            return false
        }
        val said = notification.extras
        return !said.getCharSequence(android.app.Notification.EXTRA_TITLE).isNullOrEmpty() ||
            !said.getCharSequence(android.app.Notification.EXTRA_TEXT).isNullOrEmpty()
    }

    /** What marks a notification as about a room, and counted for it on the icon: its ID. */
    private fun about(room: String) = Bundle().apply { putString(ROOM, room) }

    /** A notification of its own for the calls missed in a room, for each account, beside that of its messages. */
    private fun missedId(account: String, roomId: String) = "missed $account $roomId".hashCode()

    /** Delivery errors have their own notification so a failed reply cannot replace a new message. */
    private fun replyErrorId(account: String, roomId: String) = "reply error $account $roomId".hashCode()

    /**
     * The notification with this ID that stands now, as Android lists it; or one put up a
     * moment ago, which it may not list yet. Not one taken away a moment ago, which it may
     * still list (see [posted]).
     */
    private fun standing(id: Int): android.app.Notification? {
        val now = SystemClock.elapsedRealtime()
        if (taken[id]?.let { now - it <= JUST_PUT } == true) return null
        val listed = try {
            context.getSystemService(NotificationManager::class.java).activeNotifications.firstOrNull { it.id == id }?.notification
        } catch (_: RuntimeException) {
            null
        }
        return posted[id]?.takeIf { now - it.second <= JUST_PUT }?.first ?: listed
    }

    /**
     * Says that a call the user was rung for was missed: whether the app is in front or not
     * (it rang there, unanswered). A touch leads to the room. One notification for a room, as
     * Android's own Phone app has one for all missed calls: another call missed there while
     * it stands takes its place, saying how many were missed since it came, who called last
     * and when; without a sound again, as the Phone app's (only alert once). It goes when the
     * user answers for them ([seen], [callAnswered]); swiped away, the count starts again
     * from nothing, as it does once it went: the count is kept with the notification. Without
     * a sound at all for a ring that never rang here ([Ringing.wasOn]): its caller had left
     * before the app heard it. A ring that went on from the one counted last is the same call.
     */
    private fun missed(ring: Ring, account: String) {
        if (!enabled()) return
        val before = standing(missedId(account, ring.roomId))?.extras
        val counted = before?.getInt(MISSED) ?: 0
        val same = ring.goesOnFrom != null && before?.getString(MISSED_LAST) == ring.goesOnFrom
        sayMissed(ring, account, if (same) counted else counted + 1, ring.eventId, quietly = !Ringing.wasOn(ring.eventId))
    }

    /**
     * A ring is on that goes on from an earlier one, whose caller was gone for a moment
     * ([Ring.goesOnFrom]): the call said to be missed then is not, and goes from the
     * notification of missed calls; what else that counted stays.
     */
    fun ringsAgain(ring: Ring, account: String) {
        val from = ring.goesOnFrom ?: return
        val id = missedId(account, ring.roomId)
        val before = standing(id)?.extras ?: return
        if (before.getString(MISSED_LAST) != from) return
        val others = before.getInt(MISSED) - 1
        if (others > 0) sayMissed(ring, account, others, null, quietly = true) else take(id)
        recount()
    }

    /** Has the notification of missed calls in the room of `ring` say that `calls` were, by who rang it last; `last` is the last one's event. */
    private fun sayMissed(ring: Ring, account: String, calls: Int, last: String?, quietly: Boolean) {
        val id = missedId(account, ring.roomId)
        val name = ring.caller.displayName ?: localpart(ring.caller.userId)
        // Who called, and where; nothing of that where a notification is to say nothing of who.
        val text = when {
            shows() == NotificationShows.NOTHING -> null
            ring.roomName.isEmpty() || ring.roomName == name -> name
            else -> t("{name} in {room}", "name" to name, "room" to ring.roomName)
        }
        val open = PendingIntent.getActivity(
            context,
            id,
            opening(context)
                .putExtra(ROOM, ring.roomId)
                .putExtra(ACCOUNT, account)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setContentTitle(if (calls > 1) t("{n} missed calls", "n" to calls) else t("Missed call"))
            .setContentText(text)
            .setWhen(System.currentTimeMillis())
            .setShowWhen(true)
            .setOnlyAlertOnce(true)
            .setSilent(quietly)
            .setCategory(NotificationCompat.CATEGORY_MISSED_CALL)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setContentIntent(open)
            .apply { if (listening.size > 1) setSubText(account) }
            // One on the icon, where the launcher counts (see [recount]).
            .setNumber(1)
            .addExtras(
                about(ring.roomId).apply {
                    putInt(MISSED, calls)
                    putString(MISSED_LAST, last)
                },
            )
            .build()
        put(id, notification)
        recount()
    }

    private fun announce(announcement: Announcement, account: String) {
        // (In front, the conversation on screen shows what comes there: nothing over it.)
        if (!enabled() || inFront > 0 && onScreen == account to announcement.roomId) return
        val shows = shows()
        val (title, body) = wording(announcement, shows)
        val open = PendingIntent.getActivity(
            context,
            announcement.roomId.hashCode(),
            opening(context)
                .putExtra(ROOM, announcement.roomId)
                .putExtra(ACCOUNT, account)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(context, if (announcement.isInvitation) INVITATIONS else MESSAGES)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setContentTitle(title)
            .setContentText(body.ifEmpty { null })
            .setStyle(
                when {
                    // Only that something came: nothing of who, where or what in a style either.
                    shows == NotificationShows.NOTHING -> null
                    announcement.isInvitation -> NotificationCompat.BigTextStyle().bigText(body)
                    else -> conversation(announcement, account, shows)
                },
            )
            .setWhen(announcement.timestamp.toLong())
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setContentIntent(open)
            // With several accounts, whose this is.
            .apply { if (listening.size > 1) setSubText(account) }
            // A message is answered, or marked as read, from here, as in Element X; not one
            // that does not say who wrote it, where an answer would go to someone unseen.
            .apply {
                if (shows != NotificationShows.NOTHING) {
                    announcement.eventId?.let { actionsFor(announcement.roomId, account, it).forEach(::addAction) }
                }
            }
            // The room counts one on the icon, however many messages are in it (see [recount]).
            .setNumber(1)
            .addExtras(about(announcement.roomId).apply {
                putString(ACCOUNT, account)
                putString(EVENT, announcement.eventId)
            })
            .build()
        // One for each room: a newer one takes the place of the older.
        put(announcement.roomId.hashCode(), notification)
        recount()
    }

    /**
     * A message as part of its conversation (Android's MessagingStyle): who said what, after
     * what the room's notification still shows. Android shows it so on the phone and a watch,
     * and Android Auto reads it out in the car and takes an answer by voice ("Reply"). With
     * names only ([NotificationShows.NAMES]), each message says "New message" in its words'
     * place, also those still shown from before that was chosen.
     */
    private fun conversation(announcement: Announcement, account: String, shows: NotificationShows): NotificationCompat.MessagingStyle {
        val sender = announcement.sender
        val them = Person.Builder()
            .setName(sender.displayName ?: localpart(sender.userId))
            .setKey(sender.userId)
            .build()
        val style = NotificationCompat.MessagingStyle(Person.Builder().setName(t("You")).setKey(account).build())
        val wordless = shows != NotificationShows.ALL
        // What is still shown of the room goes before it: all of it is new to the user.
        shownOf(announcement.roomId, account)
            ?.let { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it) }
            ?.messages
            ?.takeLast(KEPT - 1)
            ?.forEach {
                // (What the app said itself, that an answer was not sent, holds none of the conversation's words.)
                val own = it.person?.key == APP
                style.addMessage(if (wordless && !own) NotificationCompat.MessagingStyle.Message(t("New message"), it.timestamp, it.person) else it)
            }
        val said = if (wordless) t("New message") else oneLine(announcement.text)
        style.addMessage(NotificationCompat.MessagingStyle.Message(said, announcement.timestamp.toLong(), them))
        // A conversation of two is named after the other, as each message already says.
        if (!announcement.isDirect && announcement.roomName.isNotEmpty()) style.setConversationTitle(announcement.roomName)
        style.setGroupConversation(!announcement.isDirect)
        return style
    }

    /** A room has one message notification; another account may also be in that room. */
    private fun shownOf(room: String, account: String): android.app.Notification? =
        standing(room.hashCode())?.takeIf {
            // Before the account was put in the extras it was the user in MessagingStyle.
            val owner = it.extras.getString(ACCOUNT)
                ?: NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it)?.user?.key
            it.extras.getString(ROOM) == room && (owner == null || owner == account)
        }

    /** "Reply", with a field in the notification, and "Mark as read": for a message in `room`. */
    private fun actionsFor(room: String, account: String, event: String): List<NotificationCompat.Action> {
        // Android shares PendingIntents with the same component and data, regardless of
        // their extras. A watch can still be holding the action for an earlier message.
        val message = Uri.Builder().scheme("smaltino").authority("notification")
            .appendPath(account).appendPath(room).appendPath(event).build()
        fun intent(to: Class<*>) = Intent(context, to).setData(message).putExtra(ROOM, room).putExtra(ACCOUNT, account)
        val answer = PendingIntent.getBroadcast(
            context,
            0,
            intent(Answered::class.java),
            // The field's words are put into it: so it may not be immutable.
            PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0),
        )
        val read = PendingIntent.getBroadcast(
            context,
            0,
            intent(Read::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return listOf(
            NotificationCompat.Action.Builder(R.drawable.ic_notification, t("Reply"), answer)
                .addRemoteInput(RemoteInput.Builder(WORDS).setLabel(t("Message…")).build())
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
                .setShowsUserInterface(false)
                .setAllowGeneratedReplies(true)
                .build(),
            NotificationCompat.Action.Builder(R.drawable.ic_notification, t("Mark as read"), read)
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
                .setShowsUserInterface(false)
                .build(),
        )
    }

    /**
     * Whether the action belongs to the message shown now, including one posted before an app
     * update. With `askedAt` (the clock of [SystemClock.elapsedRealtime]), only if it was put up
     * before then: what was said after the action was asked for (that an answer did not go
     * out, [notSent]) is not what it was about.
     */
    private fun stillShowing(room: String, account: String, event: String?, askedAt: Long? = null): Boolean {
        val extras = shownOf(room, account)?.extras ?: return false
        if (askedAt != null && (posted[room.hashCode()]?.second ?: 0L) > askedAt) return false
        if (event == null) return !extras.containsKey(EVENT)
        return extras.getString(EVENT) == event
    }

    /**
     * What came of an answer from a notification: the notification goes, as the room was
     * read; one that did not go out says so ([notSent]).
     */
    private fun answered(room: String, account: String, event: String?, problem: String?) {
        if (problem != null && allowed()) {
            notSent(room, account, event, problem)
            return
        }
        if (stillShowing(room, account, event)) take(room.hashCode())
        recount()
    }

    /**
     * Says that an answer from a notification of `room` did not go out, and why: in words of
     * the app's own for the kind of failure the core tells from its `problem`, with the
     * server's words after them where it refused it (as they come: in its language).
     *
     * Said as a message of the app's own ([APP]) in the room's notification, after what that
     * still shows, under the room's name, with its actions: Android Auto pops that up and reads
     * it out in the car as it does a message, and a driver who answered there hears that it did
     * not go out (the car itself says "sent" as soon as it has handed the answer over). The
     * answer can be given again from it, and it goes as the room's notification goes: the room
     * opened or read, here or elsewhere. Where notifications say nothing of who or where
     * ([NotificationShows.NOTHING]), a notification of its own says only that, and why.
     */
    private fun notSent(room: String, account: String, event: String?, problem: String) {
        val told = notSentOf(problem)
        val why = when (told.why) {
            NotSent.NOT_ALLOWED -> t("Your answer was not sent: you may not write in this conversation.")
            NotSent.TOO_LARGE -> t("Your answer was not sent: it is too large for the server.")
            NotSent.TOO_MANY -> t("Your answer was not sent: too many at once. Try again in a moment.")
            NotSent.NO_CONNECTION -> t("Your answer was not sent: no connection to the server.")
            NotSent.ROOM_GONE -> t("Your answer was not sent: the conversation is gone or was replaced.")
            NotSent.SUSPENDED -> t("Your answer was not sent: your account is suspended.")
            NotSent.IDENTITY_CHANGED ->
                t("Your answer was not sent: someone's identity has changed since you verified them. Open the conversation to settle that.")
            NotSent.UNREADABLE, NotSent.NOT_FETCHED, NotSent.TOO_LARGE_HERE, NotSent.OTHER -> t("Your answer was not sent.")
        }
        // After it, what the server said; where it said nothing, what the core or the app did,
        // for a failure the words above do not name.
        val after = told.serverSaid?.let { t("The server said: {words}", "words" to it) }
            ?: problem.takeIf { unexplained(told.why) }
        val said = listOfNotNull(why, after).joinToString("\n")
        val shows = shows()
        if (shows != NotificationShows.NOTHING) {
            notSentInConversation(room, account, event, said)
            return
        }
        val open = PendingIntent.getActivity(
            context,
            replyErrorId(account, room),
            opening(context)
                .putExtra(ROOM, room)
                .putExtra(ACCOUNT, account)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            // (No title: the words begin with what it is about.)
            .setContentText(said)
            .setStyle(NotificationCompat.BigTextStyle().bigText(said))
            .setAutoCancel(true)
            .setContentIntent(open)
            .setNumber(1)
            .addExtras(about(room))
            .build()
        if (stillShowing(room, account, event)) take(room.hashCode())
        put(replyErrorId(account, room), notification)
        recount()
    }

    /** [notSent], in the room's notification: `said` as the app's message there, after what it still shows. */
    private fun notSentInConversation(room: String, account: String, event: String?, said: String) {
        val standing = shownOf(room, account)
        val style = NotificationCompat.MessagingStyle(Person.Builder().setName(t("You")).setKey(account).build())
        standing?.let { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it) }
            ?.messages
            ?.takeLast(KEPT - 1)
            ?.forEach(style::addMessage)
        val app = Person.Builder().setName("Smaltino").setKey(APP).build()
        style.addMessage(NotificationCompat.MessagingStyle.Message(said, System.currentTimeMillis(), app))
        // Under the room's name, a conversation of two as well: the app is the one who says
        // this, and the name says where.
        val title = names[account]?.get(room)?.takeIf { it.isNotEmpty() }
            ?: standing?.let { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it) }?.conversationTitle?.toString()
        if (title != null) style.setConversationTitle(title)
        style.setGroupConversation(true)
        // The actions of the message it is about: of the one shown now, where a newer one came meanwhile.
        val about = standing?.extras?.getString(EVENT) ?: event
        val open = PendingIntent.getActivity(
            context,
            room.hashCode(),
            opening(context)
                .putExtra(ROOM, room)
                .putExtra(ACCOUNT, account)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setStyle(style)
            .setWhen(System.currentTimeMillis())
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setContentIntent(open)
            .apply { if (listening.size > 1) setSubText(account) }
            .apply { about?.let { actionsFor(room, account, it).forEach(::addAction) } }
            .setNumber(1)
            .addExtras(about(room).apply {
                putString(ACCOUNT, account)
                putString(EVENT, about)
            })
            .build()
        take(replyErrorId(account, room))
        put(room.hashCode(), notification)
        recount()
    }

    /** "Reply" on a notification of a message: the words go to the room, which is then read. */
    class Answered : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val room = intent.getStringExtra(ROOM) ?: return
            val account = intent.getStringExtra(ACCOUNT) ?: return
            val words = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(WORDS)?.toString()?.trim().orEmpty()
            if (words.isEmpty()) return
            act(context) { app ->
                val client = app.account.clientOf(account)
                val problem = if (client == null) {
                    t("This account is not signed in here.")
                } else {
                    try {
                        client.answer(room, words)
                        null
                    } catch (e: ClientException) {
                        e.message ?: t("That did not work.")
                    }
                }
                backOnMain { app.notifier.answered(room, account, intent.data?.lastPathSegment, problem) }
            }
        }
    }

    /** "Mark as read" on a notification of a message. */
    class Read : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val room = intent.getStringExtra(ROOM) ?: return
            val account = intent.getStringExtra(ACCOUNT) ?: return
            // (What was said after this was asked for stays: see [stillShowing].)
            val askedAt = SystemClock.elapsedRealtime()
            act(context) { app ->
                val client = app.account.clientOf(account) ?: return@act
                val event = intent.data?.lastPathSegment
                try {
                    if (event != null) {
                        client.markNotificationRead(room, event)
                    } else if (backOnMain { app.notifier.stillShowing(room, account, null) }) {
                        // An action Android kept across an update has no event ID.
                        client.markRoomUnread(room, false)
                    }
                } catch (_: ClientException) {
                    return@act
                }
                backOnMain {
                    if (app.notifier.stillShowing(room, account, event, askedAt)) app.notifier.seen(room, account)
                }
            }
        }
    }

    /** The notification a test of push brings, when it arrives: shown even while smaltino is in front. */
    fun showTest() {
        if (!allowed()) return
        val notification = NotificationCompat.Builder(context, MESSAGES)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setContentTitle(t("Test notification"))
            .setContentText(t("Push works: this came through Google's push service."))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .build()
        try {
            manager.notify(TEST_ID, notification)
        } catch (_: SecurityException) {
            // Taken back between the check and now.
        }
    }

    override fun onActivityStarted(activity: Activity) {
        // The call screen belongs to its notification. The app itself is still out of
        // sight, so keep that notification (and don't post it again as the screen goes).
        if (activity is IncomingCallActivity) return
        inFront += 1
        Ringing.shown(true)
    }

    override fun onActivityStopped(activity: Activity) {
        if (activity is IncomingCallActivity) return
        inFront -= 1
        Ringing.shown(inFront > 0)
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit

    // Back from Android's settings, where notifications may have been allowed or not.
    override fun onActivityResumed(activity: Activity) {
        changes.value += 1
    }

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit

    companion object {
        /** The extra of an intent that says which room to show. */
        const val ROOM = "net.oele.smaltino.room"

        /** The extra that says for which account, by Matrix ID. */
        const val ACCOUNT = "net.oele.smaltino.account"

        /**
         * The way into [MainActivity] that only the app itself can take (an `activity-alias`
         * that is not exported): what the extras above say, and [Ringing.ANSWER] and
         * [Calls.SCREEN], is taken only from it.
         */
        const val NOTIFIED = "net.oele.smaltino.Notified"

        /** An intent that opens the app as its own notifications do ([NOTIFIED]). */
        fun opening(context: Context): Intent = Intent().setClassName(context, NOTIFIED)

        /** The extra of a notification of missed calls that says how many calls it counts. */
        private const val MISSED = "net.oele.smaltino.missed"

        /** Beside it: the ring counted last (its event's ID). */
        private const val MISSED_LAST = "net.oele.smaltino.missed_last"

        /** The most recent event in a conversation notification, for actions that complete later. */
        private const val EVENT = "net.oele.smaltino.event"

        /** The key of the words typed into a notification's field. */
        private const val WORDS = "words"

        /** Who says, in a conversation's notification, what the app says there itself ([notSent]). */
        private const val APP = "net.oele.smaltino"

        /** How many messages of a room its notification holds at most (Android keeps 25). */
        private const val KEPT = 25

        /**
         * Does what a touch on a notification's action asks, in the background: Android
         * gives a receiver some seconds for that, which [BroadcastReceiver.goAsync] keeps.
         */
        private fun BroadcastReceiver.act(context: Context, work: suspend (SmaltinoApplication) -> Unit) {
            val app = context.applicationContext as SmaltinoApplication
            val pending = goAsync()
            CoroutineScope(Dispatchers.Default).launch {
                try {
                    work(app)
                } finally {
                    pending.finish()
                }
            }
        }

        private const val MESSAGES = "messages"
        private const val INVITATIONS = "invitations"
        private const val WANTED = "notify"
        private const val SHOWS = "notification-shows"
        private const val SILENT_RINGTONE = "silent-ringtone"
        private const val TEST_ID = 0x7e57

        /**
         * How long a notification just put up may be missing from what Android lists (it
         * takes it in a moment later) and still count as there: see [posted].
         */
        private const val JUST_PUT = 5_000L
    }
}
