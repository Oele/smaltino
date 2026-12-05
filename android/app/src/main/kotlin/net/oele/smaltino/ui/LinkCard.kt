package net.oele.smaltino.ui

import net.oele.smaltino.t
import android.content.Context
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.LinkPreview

/**
 * Previews of links: what a page says of itself, under the message that names it.
 *
 * The homeserver fetches the page, so it learns the link. For a room it can read anyway
 * that is nothing new, and such rooms always get previews. For an encrypted room the core
 * asks the server only when the user has switched that on, on this device.
 */
object Previews {
    private const val SEALED = "sealed"

    private fun settings(context: Context) = context.getSharedPreferences("previews", Context.MODE_PRIVATE)

    /** Whether links from encrypted rooms may be shown to the homeserver, for their previews. */
    fun sealedToo(context: Context): Boolean = settings(context).getBoolean(SEALED, false)

    fun allowSealed(context: Context, allowed: Boolean) {
        settings(context).edit().putBoolean(SEALED, allowed).apply()
    }
}

/** The room whose messages are being shown, for what is drawn deep inside one. */
val LocalRoomId = compositionLocalOf { "" }

/** The name of the room being shown: what back from a picture in it leads to. */
val LocalRoomName = compositionLocalOf { "" }

/** The formatted words of a message, where it has them: its preview is of a link shown there. */
fun formattedOf(body: EventBody): String? = when (body) {
    is EventBody.Text -> body.html
    is EventBody.Emote -> body.html
    is EventBody.Notice -> body.html
    else -> null
}

/**
 * The preview of the first link in a message, once the homeserver has given one: of the
 * first link its formatted words show (`html`), where it has those, else of the first
 * address in `text`. Not of an address in plain words that the formatted ones do not show.
 */
@Composable
fun LinkCard(client: Client, text: String, html: String?) {
    val roomId = LocalRoomId.current
    if (roomId.isEmpty() || !(ADDRESS.containsMatchIn(text) || html?.contains("href=") == true)) return
    val sealedToo = Previews.sealedToo(LocalContext.current)
    val preview by produceState<LinkPreview?>(null, client, roomId, text, html, sealedToo) {
        value = try {
            client.linkPreview(roomId, text, html, sealedToo)
        } catch (_: ClientException) {
            null
        }
    }
    val shown = preview ?: return
    val picture by produceState<ImageBitmap?>(Pictures.avatarAtHand(shown.image), client, shown.image) {
        value = Pictures.avatarAtHand(shown.image) ?: shown.image?.let { Pictures.avatar(client, it) }
    }
    val opener = LocalUriHandler.current
    // The name the page gives itself beside the host its link leads to: a page can call
    // itself anything, and the words of the message can show another address than the link's.
    val host = shown.host.ifEmpty { shown.url.substringAfter("://").substringBefore('/') }
    val site = shown.site?.takeUnless { it.equals(host, ignoreCase = true) }?.let { "$it · $host" } ?: host
    Row(
        Modifier
            .padding(top = Space.xs)
            .fillMaxWidth()
            .testTag("link-card")
            .clip(RoundedCornerShape(Radius.s))
            // The conversation's ground, on the message's grey one (Room.kt, messageGround).
            .background(MaterialTheme.colorScheme.background)
            // No app for it, or an address Android will not open: then nothing happens.
            .clickable(onClickLabel = t("Open the link")) { runCatching { opener.openUri(shown.url) } }
            .padding(Space.s),
        horizontalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        // The picture's place is there from the start, wherever the page has one: the words
        // beside it do not move when it comes (nor when it does not).
        if (shown.image != null) {
            Box(
                Modifier
                    .size(56.dp)
                    .clip(RoundedCornerShape(Radius.xs))
                    .background(MaterialTheme.colorScheme.surfaceVariant)
                    .testTag("link-picture"),
            ) {
                picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.matchParentSize()) }
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                site,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            shown.title?.let { Text(it, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis) }
            shown.description?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}
