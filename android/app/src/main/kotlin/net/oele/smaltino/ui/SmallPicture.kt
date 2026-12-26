package net.oele.smaltino.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Client
import net.oele.smaltino.core.SmallPicture

/** How large the picture beside a line of words is, on every side: as on the web and iOS. */
private val SMALL = 40.dp

/**
 * A message's picture, small beside a line of its words: in what an answer quotes, and in the
 * list of pinned messages. Nothing where others' pictures wait to be asked for in the room and
 * this one was not (it is not loaded either), nor where it cannot be had: the words beside it
 * say that it is a picture. As on the web (SmallPicture.tsx) and iOS (SmallPicture.swift).
 */
@Composable
fun SmallPicture(client: Client, picture: SmallPicture, modifier: Modifier = Modifier) {
    val (asked, _) = askedFor(picture.source)
    if (!asked && mediaHidden(LocalPictureRules.current, LocalRoomPublic.current, picture.isOwn)) return
    val load = rememberPicture(client, picture.shown, picture.mime).load
    if (load is PictureLoad.Failed) return
    val shown = (load as? PictureLoad.Ready)?.picture
    Box(
        modifier
            .size(SMALL)
            .clip(RoundedCornerShape(Radius.xs))
            .then(if (shown == null) Modifier.background(MaterialTheme.colorScheme.surfaceVariant) else Modifier)
            .testTag("small-picture"),
    ) {
        if (shown != null) Image(shown, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.matchParentSize())
    }
}
