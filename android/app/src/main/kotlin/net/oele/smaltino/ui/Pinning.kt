package net.oele.smaltino.ui

import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Pins
import net.oele.smaltino.t

/**
 * What a room keeps pinned, as last asked, and the changing of it from here: one change at
 * a time. Each change writes the room's whole list of pins, so a second one sent before the
 * first is answered could write it away: while one is on its way ([changing]) no other is
 * offered (Unpin in the list, Pin or Unpin among what can be done with a message), until the
 * list it made has been read again, as on the web and iOS. (The core makes them one at a time
 * in each room as well.) A list asked for before a change was answered is older than it, and
 * is not shown: it would bring back what was just unpinned.
 *
 * Made once a room (Room.kt), and given to the conversation in it, its threads' too.
 */
@Stable
class Pinning(private val client: Client, private val roomId: String, private val scope: CoroutineScope) {
    /** The pins as last asked, and those of them that a conversation has shown as deleted since ([gone]). */
    private var listed by mutableStateOf<Pins?>(null)
    private var deleted by mutableStateOf(emptySet<String>())

    /** What the room keeps pinned, as last asked; none before the first answer. */
    val pins: Pins? by derivedStateOf {
        listed?.let { all -> if (deleted.isEmpty()) all else all.copy(messages = all.messages.filterNot { it.eventId in deleted }) }
    }

    /** Whether a pin or unpin is on its way, until the list it made is in. */
    var changing by mutableStateOf(false)
        private set

    /** Says why a change was refused, in the app's words ([pinFailure]): where the user is when it comes. */
    var refused: (String) -> Unit = {}

    /** Which list of ignored people the pins are shown by, as the core counts them ([see]). */
    var visibility by mutableStateOf<UInt?>(null)
        private set

    /** How many changes made here were answered, and how often [see] took the list away. */
    private var changes = 0

    /**
     * Someone was ignored, or is no more: what was shown goes at once, also where the list
     * cannot be asked anew, and an answer still on its way is too old to be shown. (The first
     * word of it only says that the list may be asked.)
     */
    fun see(revision: UInt) {
        if (visibility != null && visibility != revision) {
            changes += 1
            listed = null
        }
        visibility = revision
    }

    /** Asks what the room keeps pinned now; what was known stays where that cannot be asked. */
    suspend fun read() {
        val change = changes
        val now = try {
            client.pins(roomId)
        } catch (_: ClientException) {
            return
        }
        if (change == changes) listed = now
    }

    /**
     * These pinned messages are shown as deleted: they are listed no more from that very
     * moment, also by a list that was asked for before it. (The core leaves them out of the next.)
     */
    fun gone(eventIds: Set<String>) {
        deleted = deleted + eventIds
    }

    /** Pins a message, or takes it off the pinned ones: nothing while another change is on its way. */
    fun write(eventId: String, pinned: Boolean) {
        if (changing) return
        changing = true
        scope.launch {
            try {
                client.setPinned(roomId, eventId, pinned)
                changes += 1
                read()
            } catch (e: ClientException) {
                refused(pinFailure(e.message, pinned))
            } finally {
                changing = false
            }
        }
    }
}

/**
 * Why a pin or unpin was refused, in the app's words: the server's explanation can carry
 * technical details and private identifiers (as on the web and iOS).
 */
fun pinFailure(reason: String?, pinning: Boolean): String = when {
    // (The core's words, in the language the app speaks: see crates/smaltino-core/src/words.rs.)
    reason == t("your account is locked") -> t("Your account is locked")
    reason == t("your account is suspended: you can read, but not send") -> suspendedWords()
    reason == t("parental control does not allow that") -> t("Parental control on")
    reason == t("not signed in") -> t("This account is not signed in here.")
    reason == t("you are not in this room") -> t("Not in this room.")
    reason != null && ("M_FORBIDDEN" in reason || "[403]" in reason) ->
        if (pinning) t("You do not have permission to pin messages here.") else t("You do not have permission to unpin messages here.")
    else -> if (pinning) t("Could not pin this message.") else t("Could not unpin this message.")
}
