package net.oele.smaltino.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateMap
import androidx.compose.runtime.staticCompositionLocalOf
import java.util.WeakHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.PictureRulesListener
import net.oele.smaltino.Subscription
import net.oele.smaltino.core.PictureRules
import net.oele.smaltino.core.ShowMedia
import net.oele.smaltino.onMain

// Hiding pictures from strangers, as the account keeps it (MSC4278, as Element X lets one):
// whether pictures and videos in conversations show by themselves, and whether invitations
// show pictures. Known to every screen of the account (Chat, in MainActivity). As on the web
// (pictures.ts).

/** Whether the room being shown is one anyone may join (as one is taken to be until known otherwise). */
val LocalRoomPublic = compositionLocalOf { true }

/** Nothing kept: pictures shown by themselves in private rooms only, as the core has it (pictures.rs). */
val NOTHING_CHOSEN = PictureRules(ShowMedia.PRIVATE_ROOMS, invitePictures = true, mediaChosen = false)

/**
 * Until the account's rules are known: as nothing kept, but without the offer of the choice
 * (MediaOffer.kt), which the account may well have made.
 */
val NOT_KNOWN_YET = NOTHING_CHOSEN.copy(mediaChosen = true)

val LocalPictureRules = compositionLocalOf { NOT_KNOWN_YET }

/** How `client`'s account wants pictures, kept up to date. */
@Composable
fun pictureRulesOf(client: Client): PictureRules {
    var kept by remember(client) { mutableStateOf(NOT_KNOWN_YET) }
    DisposableEffect(client) {
        var subscription: Subscription? = null
        var gone = false
        CoroutineScope(Dispatchers.IO).launch {
            val now = runCatching {
                client.subscribePictureRules(
                    object : PictureRulesListener {
                        override fun onUpdate(rules: PictureRules) = onMain { if (!gone) kept = rules }
                    },
                )
            }.getOrNull()
            onMain { if (gone) now?.cancel() else subscription = now }
        }
        onDispose {
            gone = true
            subscription?.cancel()
        }
    }
    return kept
}

/**
 * Whether a picture or video in a room waits to be asked for: not one's own, which is always
 * shown; others' as the rules say ("private rooms" are those not anyone may join).
 */
fun mediaHidden(rules: PictureRules, roomIsPublic: Boolean, own: Boolean): Boolean =
    !own && (rules.media == ShowMedia.NEVER || (rules.media == ShowMedia.PRIVATE_ROOMS && roomIsPublic))

/**
 * The pictures and videos the user asked for one by one, by where they are kept (their
 * source): one list for each signed-in account, for as long as the app runs. One asked for in
 * a conversation or thread shows there, among the room's files and in the viewer; one opened
 * from the files shows in the conversation too. So does the picture of a link's preview that
 * came with a message (LinkCard.kt): asked for on one card, it shows on every card that has it.
 * As on iOS (PictureRules.swift, `Shown.asked`) and the web (pictures.ts). A new sign-in starts
 * with an empty list.
 */
object MediaAsked {
    // (By the very client: one signed out and let go of takes its list with it.)
    private val lists = WeakHashMap<Client, SnapshotStateMap<String, Boolean>>()

    /** The list of `client`'s account. */
    fun of(client: Client): SnapshotStateMap<String, Boolean> = synchronized(lists) { lists.getOrPut(client) { mutableStateMapOf() } }
}

/** What the account on screen asked for ([MediaAsked]); provided by the chat (Chat, in MainActivity). */
val LocalMediaAsked = staticCompositionLocalOf<MutableMap<String, Boolean>> { mutableStateMapOf() }

/** Whether the picture or video kept at `source` was asked for, and the way to ask for it. */
@Composable
fun askedFor(source: String): Pair<Boolean, () -> Unit> {
    val asked = LocalMediaAsked.current
    return (asked[source] == true) to { asked[source] = true }
}
