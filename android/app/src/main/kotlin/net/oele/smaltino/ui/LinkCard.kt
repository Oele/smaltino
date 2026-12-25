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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.BundledPreview
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.LinkPreview

/**
 * Previews of links: what a page says of itself, under the message that names it.
 *
 * The homeserver fetches the page, so it learns the link. For a room it can read anyway
 * that is nothing new, and such rooms always get previews. For an encrypted room the core
 * asks the server only when the user has switched that on, on this device.
 *
 * A preview its sender sent along with a message (MSC4095, the core's `bundled.rs`) is shown
 * as it came, and no server is asked: the sender's app got it once from its own homeserver
 * as the message was written (the composer's card, [OutgoingPreviewCard]), in an encrypted
 * room only when the sender asked for it ([PreviewOffer]). As on the web and iOS.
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
 * The preview of the first link in a message: the one its sender sent along (`bundled`, as
 * the core read it from the message, MSC4095), shown without asking any server; else, once
 * the homeserver has given one, of the first link its formatted words show (`html`), where
 * it has those, or of the first address in `text`. Not of an address in plain words that the
 * formatted ones do not show. A sender who wanted none shown, or sent one of a link the
 * message does not hold, gets none, and the server is not asked. A picture sent along is the
 * sender's choice, not the page's: it waits as other pictures do where the account hides
 * them (PictureRules.kt), unless the message is the user's own (`own`). Of a message that
 * hides a part of itself, only a link that its reader can see has a card, and only those are
 * asked about: [inSight] ([linksInSight]).
 */
@Composable
fun LinkCard(
    client: Client,
    text: String,
    html: String?,
    bundled: BundledPreview = BundledPreview.Absent,
    own: Boolean = false,
    inSight: List<String>? = null,
) {
    val roomId = LocalRoomId.current
    if (roomId.isEmpty()) return
    when (bundled) {
        is BundledPreview.Refused -> return
        is BundledPreview.Given -> {
            if (inSight != null && bundled.preview.url !in inSight) return
            PreviewCard(
                client,
                bundled.preview,
                Modifier.padding(top = Space.xs),
                waits = mediaHidden(LocalPictureRules.current, LocalRoomPublic.current, own),
            )
            return
        }
        else -> {}
    }
    // The link the sender pointed at, without a preview of it; else the message's own.
    val pointedAt = (bundled as? BundledPreview.AskFor)?.url
    val (asked, formatted) = when {
        inSight != null -> (if (pointedAt == null) inSight.firstOrNull() else pointedAt.takeIf { it in inSight })?.let { it to null } ?: return
        pointedAt != null -> pointedAt to null
        else -> text to html
    }
    if (!(ADDRESS.containsMatchIn(asked) || formatted?.contains("href=") == true)) return
    val sealedToo = Previews.sealedToo(LocalContext.current)
    val preview by produceState<LinkPreview?>(null, client, roomId, asked, formatted, sealedToo) {
        value = try {
            client.linkPreview(roomId, asked, formatted, sealedToo)
        } catch (_: ClientException) {
            null
        }
    }
    val shown = preview ?: return
    PreviewCard(client, shown, Modifier.padding(top = Space.xs))
}

/**
 * Above the box a message is written in: the preview that goes along with it (the core's
 * `OutgoingPreview`), as readers will see it, with the way to take it away. The sender's
 * homeserver fetched it, once; no reader's need.
 */
@Composable
fun OutgoingPreviewCard(client: Client, shown: LinkPreview, onRemove: () -> Unit, modifier: Modifier = Modifier) {
    PreviewCard(
        client,
        shown,
        modifier,
        tag = "outgoing-preview",
        ground = MaterialTheme.colorScheme.surfaceContainerHigh,
        opens = false,
        end = { DrawnButton(Drawing.Close, t("Remove the preview"), onClick = onRemove, modifier = Modifier.testTag("remove-preview")) },
    )
}

/**
 * Above the box, in an encrypted room: the offer of a preview of the link in what is
 * written. Fetching it shows the link to the user's homeserver, which in such a room it
 * would not learn otherwise; so it is fetched only when asked for (or where the user let
 * the homeserver see such links, `Previews.sealedToo`: then it comes by itself).
 */
@Composable
fun PreviewOffer(onAdd: () -> Unit, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
        TextButton(onClick = onAdd, modifier = Modifier.testTag("add-preview")) {
            Icon(Drawing.Link.image, contentDescription = null, modifier = Modifier.size(ButtonDefaults.IconSize))
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
            Text(t("Add a preview"))
        }
        Text(
            t("Your homeserver fetches it, and so learns this link."),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
        )
    }
}

/**
 * Above the box, where the preview of the link in what is written could not be had (the
 * homeserver failed, or had none): that, and the way to ask again. Not asked again by itself.
 */
@Composable
fun PreviewFailed(onRetry: () -> Unit, modifier: Modifier = Modifier) {
    Row(modifier.testTag("preview-failed"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
        Text(
            t("Could not get a preview."),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = onRetry) { Text(t("Try again")) }
    }
}

/**
 * A preview as a card: the page's picture beside what the page calls itself and where the
 * link really leads, its title and what it says of itself. One that `opens` leads to the
 * link when touched; `end` stands at its end (the composer's way to take it away). A
 * picture that `waits` is shown when asked for, as others are: it is one of the account's
 * list of pictures asked for, by where it is kept ([MediaAsked]), so the same picture shows on
 * every card that has it (the same link sent again) and in a message, for as long as the app
 * runs, as on the web and iOS.
 */
@Composable
private fun PreviewCard(
    client: Client,
    shown: LinkPreview,
    modifier: Modifier = Modifier,
    tag: String = "link-card",
    ground: Color = MaterialTheme.colorScheme.background,
    opens: Boolean = true,
    waits: Boolean = false,
    end: (@Composable () -> Unit)? = null,
) {
    val (asked, ask) = askedFor(shown.image.orEmpty())
    val hidden = waits && shown.image != null && !asked
    val picture by produceState<ImageBitmap?>(Pictures.avatarAtHand(shown.image), client, shown.image, hidden) {
        if (!hidden) value = Pictures.avatarAtHand(shown.image) ?: shown.image?.let { Pictures.avatar(client, it) }
    }
    val opener = LocalUriHandler.current
    // The name the page gives itself beside the host its link leads to: a page can call
    // itself anything, and the words of the message can show another address than the link's.
    // So can a preview sent along, whatever it says: the host is the link's own.
    val host = shown.host.ifEmpty { shown.url.substringAfter("://").substringBefore('/') }
    val site = shown.site?.takeUnless { it.equals(host, ignoreCase = true) }?.let { "$it · $host" } ?: host
    Row(
        modifier
            .fillMaxWidth()
            .testTag(tag)
            .clip(RoundedCornerShape(Radius.s))
            // The conversation's ground, on the message's grey one (Room.kt, messageGround).
            .background(ground)
            // No app for it, or an address Android will not open: then nothing happens.
            .then(if (opens) Modifier.clickable(onClickLabel = t("Open the link")) { runCatching { opener.openUri(shown.url) } } else Modifier)
            .padding(start = Space.s, top = Space.s, bottom = Space.s, end = if (end != null) 0.dp else Space.s),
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
                    .then(
                        if (hidden) {
                            Modifier
                                .clickable(onClickLabel = t("Show the picture"), onClick = ask)
                                .semantics { contentDescription = t("Show the picture") }
                                .testTag("link-picture-hidden")
                        } else {
                            Modifier.testTag("link-picture")
                        },
                    ),
                contentAlignment = Alignment.Center,
            ) {
                if (hidden) {
                    Icon(Drawing.Gallery.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
                } else {
                    picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.matchParentSize()) }
                }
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
        end?.invoke()
    }
}
