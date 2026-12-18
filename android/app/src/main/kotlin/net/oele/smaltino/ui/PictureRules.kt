package net.oele.smaltino.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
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

/** Nothing kept (and until the account's rules are known): pictures shown by themselves in private rooms only, as the core has it (pictures.rs). */
val NOTHING_CHOSEN = PictureRules(ShowMedia.PRIVATE_ROOMS, invitePictures = true)

val LocalPictureRules = compositionLocalOf { NOTHING_CHOSEN }

/** How `client`'s account wants pictures, kept up to date. */
@Composable
fun pictureRulesOf(client: Client): PictureRules {
    var kept by remember(client) { mutableStateOf(NOTHING_CHOSEN) }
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
 * The pictures and videos of the conversation on screen that were asked for one by one, by
 * their messages: they show, and its viewer moves to them as well (as on the web and iOS).
 * Kept by the conversation (ConversationAt, in Room.kt), as long as it is open.
 */
val LocalMediaAsked = staticCompositionLocalOf<MutableMap<String, Boolean>?> { null }

/** Whether the picture or video of message `id` was asked for, and the way to ask for it. */
@Composable
fun askedFor(id: String): Pair<Boolean, () -> Unit> {
    val conversation = LocalMediaAsked.current
    // (Outside a conversation, as before: one asked for stays shown while its row is there.)
    var alone by remember(id) { mutableStateOf(false) }
    val asked = alone || conversation?.get(id) == true
    return asked to {
        alone = true
        conversation?.set(id, true)
    }
}
