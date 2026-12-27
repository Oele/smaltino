package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.BundledPreview
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.ShowMedia
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.t

// The choice of when others' pictures and videos show, offered by the latest of them that
// waits to be asked for, until it is made. As the web's MediaOffer.tsx and iOS's
// MediaOffer.swift.

/** The way to the setting of when pictures show (the settings' page of conversations, at it); given by the chat (MainActivity). */
val LocalPictureSetting = staticCompositionLocalOf<(() -> Unit)?> { null }

/**
 * Whether the choice is to be offered: the account's rules are known, no client has made it
 * (pictures.rs, `media_chosen`), and parental control does not hold (which keeps the settings
 * behind its code).
 */
@Composable
fun mediaOffered(): Boolean = !LocalPictureRules.current.mediaChosen && !LocalParentalLock.current

/**
 * Whether a message of someone else's has something that waits to be asked for, where the
 * room hides others' pictures: its picture or video, or the picture of the link's preview it
 * brought along (LinkCard.kt), not asked for yet.
 */
fun waitsInMessage(item: TimelineItem.Event, asked: Map<String, Boolean>): Boolean {
    if (item.isOwn) return false
    val files = filesOf(item)
    if (files.isNotEmpty()) return files.any { (it.body.media == MediaKind.IMAGE || it.body.media == MediaKind.VIDEO) && asked[it.body.source] != true }
    val image = (item.linkPreview as? BundledPreview.Given)?.preview?.image ?: return false
    return asked[image] != true
}

/**
 * The offer, as a card under what waits (in a conversation, a thread or the room's files):
 * what waits and why; "Always show" (which shows what waits at once) and "Keep as is" (in
 * private rooms only, written out), each kept with the account (under both names of the
 * config, pictures.rs) so that no device of it offers this again; and the way to the setting
 * with all the choices. Not a dialog: to a screen reader one group, its words then its
 * actions, read as it is reached and not said as it comes.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MediaOffer(client: Client, modifier: Modifier = Modifier) {
    val openSetting = LocalPictureSetting.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun choose(media: ShowMedia) {
        busy = true
        problem = null
        scope.launch {
            try {
                client.setMediaShown(media)
            } catch (e: ClientException) {
                problem = e.message
            } finally {
                busy = false
            }
        }
    }
    OutlinedCard(
        modifier
            .widthIn(max = MEDIA_OFFER_WIDEST)
            .semantics(mergeDescendants = true) { isTraversalGroup = true }
            .testTag("media-offer"),
    ) {
        Row(Modifier.padding(start = Space.l, top = Space.m, end = Space.l), horizontalArrangement = Arrangement.spacedBy(Space.m)) {
            Icon(Drawing.EyeOff.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
            Text(t("Pictures and videos from others in public rooms wait until you tap them, for your privacy."), style = MaterialTheme.typography.bodyMedium)
        }
        FlowRow(
            Modifier.fillMaxWidth().padding(start = Space.s, end = Space.s, bottom = Space.xs),
            horizontalArrangement = Arrangement.spacedBy(Space.xs, Alignment.End),
            verticalArrangement = Arrangement.Center,
        ) {
            if (openSetting != null) {
                TextButton(onClick = openSetting, modifier = Modifier.testTag("media-offer-more")) { Text(t("More choices")) }
                Spacer(Modifier.weight(1f))
            }
            TextButton(onClick = { choose(ShowMedia.ALWAYS) }, enabled = !busy, modifier = Modifier.testTag("media-offer-always")) {
                Text(t("Always show"))
            }
            TextButton(onClick = { choose(ShowMedia.PRIVATE_ROOMS) }, enabled = !busy, modifier = Modifier.testTag("media-offer-keep")) {
                Text(t("Keep as is"))
            }
        }
        problem?.let { ErrorText(it, Modifier.padding(start = Space.l, end = Space.l, bottom = Space.s), urgent = true) }
    }
}

/** The widest the card is: as a message's ground may be on a wide window. */
private val MEDIA_OFFER_WIDEST = 448.dp
