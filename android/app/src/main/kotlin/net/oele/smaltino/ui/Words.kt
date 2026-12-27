package net.oele.smaltino.ui

import android.content.Context
import android.text.format.DateUtils
import java.util.Calendar
import java.util.Locale
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.core.Ring
import net.oele.smaltino.core.Announcement
import net.oele.smaltino.core.CallStanding
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.Person
import net.oele.smaltino.NotificationShows
import net.oele.smaltino.t

// Turning view models into words. The core hands over structure; language lives here, as
// it does in the web client's format.ts, which this follows.

private const val DAY = 24L * 60 * 60 * 1000

/**
 * What time it is, for what says which day something was. The instrumented tests move it a
 * day on, so that what was said today is seen as what was said yesterday.
 */
internal var clock: () -> Long = { System.currentTimeMillis() }

fun clockTime(context: Context, timestamp: Long): String =
    DateUtils.formatDateTime(context, timestamp, DateUtils.FORMAT_SHOW_TIME)

/** The day and the time something happened, shortly ("1 Dec 2026, 19:52"): a forward's original. */
fun dayAndTime(context: Context, timestamp: Long): String =
    DateUtils.formatDateTime(
        context,
        timestamp,
        DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR or DateUtils.FORMAT_ABBREV_MONTH or DateUtils.FORMAT_SHOW_TIME,
    )

/** The day and the time, as said when exactly something happened. */
fun fullTime(context: Context, timestamp: Long): String =
    DateUtils.formatDateTime(context, timestamp, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR or DateUtils.FORMAT_SHOW_TIME)

/** Compact "when" for the room list: a time today, a weekday this week, else a date. */
fun recency(context: Context, timestamp: Long, now: Long = System.currentTimeMillis()): String = when {
    sameDay(timestamp, now) -> clockTime(context, timestamp)
    now - timestamp < 6 * DAY ->
        DateUtils.formatDateTime(context, timestamp, DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_ABBREV_WEEKDAY)
    else ->
        DateUtils.formatDateTime(
            context,
            timestamp,
            DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH or DateUtils.FORMAT_NO_YEAR,
        )
}

/** The words on a line between two days of a conversation. */
fun dayLabel(context: Context, timestamp: Long, now: Long = clock()): String = when {
    sameDay(timestamp, now) -> t("Today")
    sameDay(timestamp, now - DAY) -> t("Yesterday")
    else -> {
        val year = if (sameYear(timestamp, now)) DateUtils.FORMAT_NO_YEAR else DateUtils.FORMAT_SHOW_YEAR
        DateUtils.formatDateTime(context, timestamp, DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_SHOW_DATE or year)
    }
}

/**
 * When someone read a message, shortly, at the end of their row in "Read by": the time alone
 * today ("04:32"), as Element X has it; "Yesterday, 04:32" as the line between two days and a
 * search's finding say yesterday; an earlier day by its date ("30 Nov, 04:32"), with its year
 * where that is another year's. As on the web and iOS.
 */
fun readAt(context: Context, timestamp: Long, now: Long = clock()): String = when {
    sameDay(timestamp, now) -> clockTime(context, timestamp)
    sameDay(timestamp, now - DAY) -> "${dayLabel(context, timestamp, now)}, ${clockTime(context, timestamp)}"
    sameYear(timestamp, now) ->
        DateUtils.formatDateTime(
            context,
            timestamp,
            DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH or DateUtils.FORMAT_NO_YEAR or DateUtils.FORMAT_SHOW_TIME,
        )
    else -> dayAndTime(context, timestamp)
}

private fun calendar(timestamp: Long): Calendar = Calendar.getInstance().apply { timeInMillis = timestamp }

private fun sameYear(a: Long, b: Long): Boolean = calendar(a).get(Calendar.YEAR) == calendar(b).get(Calendar.YEAR)

private fun sameDay(a: Long, b: Long): Boolean =
    sameYear(a, b) && calendar(a).get(Calendar.DAY_OF_YEAR) == calendar(b).get(Calendar.DAY_OF_YEAR)

/** The Matrix ID without its server part, for when there is no display name. */
fun localpart(userId: String): String = userId.removePrefix("@").substringBefore(':')

/** The letter that stands in for a picture. */
fun initial(name: String): String {
    val plain = if (name.firstOrNull() in setOf('@', '#', '!')) name.drop(1) else name
    if (plain.isEmpty()) return "?"
    return plain.substring(0, plain.offsetByCodePoints(0, 1)).uppercase()
}

/** Each change of someone's standing in a room, as a sentence about them. */
private fun membership(change: String, who: String): String? = when (change) {
    "joined", "invitation_accepted" -> t("{who} joined", "who" to who)
    "left" -> t("{who} left", "who" to who)
    "invited" -> t("{who} was invited", "who" to who)
    "banned" -> t("{who} was banned", "who" to who)
    "unbanned" -> t("{who} was unbanned", "who" to who)
    "kicked" -> t("{who} was removed", "who" to who)
    "kicked_and_banned" -> t("{who} was removed and banned", "who" to who)
    "invitation_rejected" -> t("{who} declined the invitation", "who" to who)
    "invitation_revoked" -> t("{who} had the invitation withdrawn", "who" to who)
    "knocked" -> t("{who} asked to join", "who" to who)
    "knock_accepted" -> t("{who} was let in", "who" to who)
    "knock_retracted" -> t("{who} no longer asks to join", "who" to who)
    "knock_denied" -> t("{who} was refused", "who" to who)
    else -> null
}

/** The changes someone makes to another's standing, as a sentence that names who made it. */
private fun doneTo(change: String, actor: String, who: String): String? = when (change) {
    "invited" -> t("{actor} invited {who}", "actor" to actor, "who" to who)
    "banned" -> t("{actor} banned {who}", "actor" to actor, "who" to who)
    "unbanned" -> t("{actor} unbanned {who}", "actor" to actor, "who" to who)
    "kicked" -> t("{actor} removed {who}", "actor" to actor, "who" to who)
    "kicked_and_banned" -> t("{actor} removed and banned {who}", "actor" to actor, "who" to who)
    "invitation_revoked" -> t("{actor} withdrew {who}'s invitation", "actor" to actor, "who" to who)
    "knock_accepted" -> t("{actor} let {who} in", "actor" to actor, "who" to who)
    "knock_denied" -> t("{actor} refused {who}", "actor" to actor, "who" to who)
    else -> null
}

/** The same, made by the user. */
private fun doneByYou(change: String, who: String): String? = when (change) {
    "invited" -> t("You invited {who}", "who" to who)
    "banned" -> t("You banned {who}", "who" to who)
    "unbanned" -> t("You unbanned {who}", "who" to who)
    "kicked" -> t("You removed {who}", "who" to who)
    "kicked_and_banned" -> t("You removed and banned {who}", "who" to who)
    "invitation_revoked" -> t("You withdrew {who}'s invitation", "who" to who)
    "knock_accepted" -> t("You let {who} in", "who" to who)
    "knock_denied" -> t("You refused {who}", "who" to who)
    else -> null
}

/**
 * Text for events that are shown as a line of narration rather than a message, or null for
 * events that are messages. An event that is neither is not shown: see [isVisible]. [own]
 * says that the user sent the event: a change they made to someone else's standing says
 * "You" (as the room list does), not their name.
 */
fun narration(body: EventBody, sender: String, own: Boolean = false): String? = when (body) {
    is EventBody.Membership -> body.change?.let { change ->
        val who = body.displayName ?: localpart(body.userId)
        // Who made a change to someone else is named; what one does oneself says only who.
        val line = when {
            body.actor == body.userId -> membership(change, who)
            own -> doneByYou(change, who)
            else -> doneTo(change, body.actorName ?: localpart(body.actor), who)
        } ?: membership(change, who)
        // Why, where it was said: as the words it is, never as markup.
        val reason = body.reason
        if (line != null && reason != null) "$line: $reason" else line
    }
    is EventBody.ProfileChange -> {
        val who = localpart(body.userId)
        when {
            body.nameChanged && body.avatarChanged -> t("{who} changed their name and picture", "who" to who)
            body.nameChanged -> t("{who} changed their name", "who" to who)
            else -> t("{who} changed their picture", "who" to who)
        }
    }
    is EventBody.State -> when (body.eventType) {
        "m.room.create" -> t("{who} created the room", "who" to sender)
        "m.room.name" -> t("{who} changed the room name", "who" to sender)
        "m.room.topic" -> t("{who} changed the topic", "who" to sender)
        "m.room.avatar" -> t("{who} changed the room picture", "who" to sender)
        "m.room.encryption" -> t("Messages here are end-to-end encrypted")
        else -> null
    }
    is EventBody.Call -> callLine(body.standing, sender)
    is EventBody.VerificationRequest -> if (own) t("You asked to verify") else t("{who} asked to verify", "who" to sender)
    else -> null
}

/**
 * The word of a call, as the call stands (the core follows it): who started it while it is
 * on (or where a later word says how it stands), what became of it once it is over. As on
 * the web and iOS.
 */
fun callLine(standing: CallStanding, sender: String): String = when (standing) {
    is CallStanding.Ended -> standing.durationMs?.let { t("Call ended · {length}", "length" to callLength(it.toLong())) }
        ?: t("Call ended")
    is CallStanding.Unanswered -> t("No answer")
    is CallStanding.Missed -> t("Missed call")
    else -> t("{who} started a call", "who" to sender)
}

/** How long a call lasted: "0:12", "12:40", "1:02:05", as the web says it. */
fun callLength(milliseconds: Long): String {
    val seconds = (milliseconds + 500) / 1000
    val (hours, minutes) = seconds / 3600 to seconds % 3600 / 60
    return if (hours > 0) "%d:%02d:%02d".format(hours, minutes, seconds % 60) else "%d:%02d".format(minutes, seconds % 60)
}

/** Whether an event with this body is drawn at all. */
/**
 * A conversation without the lines of days of which nothing is shown: a day's line stands
 * over at least one event. (What is not shown is taken out before this: a day can hold
 * nothing but that.)
 */
fun withoutEmptyDays(items: List<TimelineItem>): List<TimelineItem> {
    val kept = ArrayList<TimelineItem>(items.size)
    var something = false
    for (item in items.asReversed()) {
        if (item is TimelineItem.DateDivider) {
            if (something) kept.add(item)
            something = false
        } else {
            if (item is TimelineItem.Event) something = true
            kept.add(item)
        }
    }
    return kept.asReversed()
}

fun isVisible(body: EventBody): Boolean = when (body) {
    is EventBody.Membership, is EventBody.ProfileChange, is EventBody.State, is EventBody.Call ->
        narration(body, "") != null
    else -> true
}

/** The words of a message, and whether they stand in for one that cannot be shown. */
fun messageText(body: EventBody): Pair<String, Boolean> = when (body) {
    is EventBody.Text -> body.text to false
    is EventBody.Notice -> body.text to false
    is EventBody.Emote -> body.text to false
    // A place that can be shown is drawn by itself (PlaceCard), its words with it.
    is EventBody.Location -> (if (body.place != null) "" else body.description ?: body.text) to false
    is EventBody.Media -> body.text to false
    is EventBody.Gallery -> body.text to false
    is EventBody.Redacted -> t("Message deleted") to true
    is EventBody.UnableToDecrypt -> t("Waiting for the key to this message…") to true
    // Drawn by itself (with its answers; on a map).
    is EventBody.Poll, is EventBody.LiveLocation -> "" to false
    else -> t("Unsupported message") to true
}

/**
 * What a picture or another file is called: by its caption, or else by its name. [words] are the
 * core's, of its message (or of a room's file): there where the caption as it was sent is
 * Markdown, or tells what a spoiler hides. As the web's format.ts.
 */
fun fileTitle(media: EventBody.Media, words: String?): String = words?.let(::oneLine) ?: media.text.ifEmpty { media.filename }

/**
 * The words of a notification: who and where on top, what below; as much of that as `shows`
 * lets it say ([NotificationShows]). An invitation says who invited, and where to, also with
 * names only: nobody wrote anything in it. As the web's notify.ts.
 */
fun wording(announcement: Announcement, shows: NotificationShows = NotificationShows.ALL): Pair<String, String> {
    if (shows == NotificationShows.NOTHING) return t("New message") to ""
    val who = announcement.sender.displayName ?: localpart(announcement.sender.userId)
    val room = announcement.roomName
    if (announcement.isInvitation) {
        return t("{who} invited you", "who" to who) to if (announcement.isDirect || room.isEmpty()) t("to talk") else t("to {room}", "room" to room)
    }
    // A conversation between two is named after the other person.
    val title = if (announcement.isDirect || room.isEmpty() || room == who) who else t("{who} in {room}", "who" to who, "room" to room)
    return title to if (shows == NotificationShows.NAMES) t("New message") else oneLine(announcement.text)
}

/** What a ring says, in one line: who is calling, and where if that is not said by who. */
fun wording(ring: Ring): String {
    val name = ring.caller.displayName ?: localpart(ring.caller.userId)
    val room = ring.roomName
    // A conversation of two is named after the other: saying it twice says nothing.
    val elsewhere = room.isNotEmpty() && room != name
    return when {
        ring.rings && elsewhere -> t("{name} is calling, in {room}", "name" to name, "room" to room)
        ring.rings -> t("{name} is calling", "name" to name)
        elsewhere -> t("{name} started a call in {room}", "name" to name, "room" to room)
        else -> t("{name} started a call", "name" to name)
    }
}

/** Whether a ring is for a voice or a video call ([Ring.video]), said under who is calling; not where the caller's app does not say. */
fun ringKind(video: Boolean?): String = when (video) {
    true -> t("Incoming video call")
    false -> t("Incoming voice call")
    null -> t("Incoming call")
}

/**
 * One file of a message, by an ID of its own (which the core forwards that file alone by): what it
 * is called, and what was said under it, or else under all that were sent with it.
 */
class OneFile(val id: String, val body: EventBody.Media, val title: String, val caption: String?)

/**
 * What a message holds to be looked at, listened to or kept: its one file, or the several that
 * were sent together (a gallery).
 */
fun filesOf(item: TimelineItem.Event): List<OneFile> = when (val body = item.body) {
    is EventBody.Media -> fileTitle(body, item.words).let { listOf(OneFile(item.id, body, it, it.takeIf { body.text.isNotEmpty() })) }
    is EventBody.Gallery -> {
        val together = body.text.ifEmpty { null }?.let { item.words?.let(::oneLine) ?: it }
        body.files.withIndex().mapNotNull { (at, file) ->
            // (Of a file among others the core gives the plain words already.)
            (file as? EventBody.Media)?.let {
                val words = it.text.ifEmpty { null }
                OneFile("${item.id} $at", it, fileTitle(it, words), words?.let(::oneLine) ?: together)
            }
        }
    }
    else -> emptyList()
}

/** The kind of a file, by the end of its name ("PDF"); none where it has no such end. */
fun fileKind(name: String): String? = Regex("[^.]\\.([A-Za-z0-9]{1,5})$").find(name)?.groupValues?.get(1)?.uppercase(Locale.ROOT)

/** A file's size as people read it. */
fun fileSize(bytes: Long): String = when {
    bytes < 1000 -> "$bytes B"
    bytes < 1000 * 1000 -> "${(bytes + 500) / 1000} kB"
    else -> "%.1f MB".format(bytes / 1_000_000.0)
}

/**
 * A message in one line, as the core words it for the list of rooms, a notification or a
 * thread's latest answer, in the user's language. The core writes these in English, the
 * same few forms every time; what a person wrote is left as it is.
 */
fun oneLine(text: String): String {
    when (text) {
        "Voice message", "Message deleted", "Waiting for this message", "Room updated", "Call", "Verification request", "Unsupported message" -> return t(text)
        // What a notification says of a sticker, a poll, or a message this device cannot read yet.
        "Sticker", "Poll", "New message", "Message with a spoiler" -> return t(text)
        "[Live location]" -> return "[${t("Live location")}]"
    }
    for ((kind, name) in listOf("image" to "picture", "video" to "video", "audio" to "sound", "file" to "file")) {
        if (text.startsWith("[$kind] ")) return "[${t(name)}] ${text.removePrefix("[$kind] ")}"
    }
    if (text == "[Location]") return "[${t("Location")}]"
    if (text.startsWith("[Location] ")) return "[${t("Location")}] ${text.removePrefix("[Location] ")}"
    // A message with something hidden in it, and why, in its writer's words.
    if (text.startsWith("Message with a spoiler (")) return t("Message with a spoiler") + text.removePrefix("Message with a spoiler")
    return if (text.startsWith("Poll: ")) t("Poll: {question}", "question" to text.removePrefix("Poll: ")) else text
}

/**
 * Who is in a room's call, in a sentence; null when nobody is. The user's own presence in
 * it can only be on another device or in another app: calls cannot be joined from here yet.
 */
fun inCallLine(people: List<Person>, ownId: String): String? {
    if (people.isEmpty()) return null
    val names = people.filter { it.userId != ownId }.map { it.displayName ?: localpart(it.userId) }
    return when (names.size) {
        0 -> t("You are in a call here, on another device.")
        1 -> t("{name} is in a call here.", "name" to names[0])
        2 -> t("{one} and {other} are in a call here.", "one" to names[0], "other" to names[1])
        3 -> t("{one}, {other} and 1 other are in a call here.", "one" to names[0], "other" to names[1])
        else -> t("{one}, {other} and {n} others are in a call here.", "one" to names[0], "other" to names[1], "n" to names.size - 2)
    }
}
