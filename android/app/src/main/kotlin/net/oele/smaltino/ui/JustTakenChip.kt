package net.oele.smaltino.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/**
 * The photo just taken with the device's camera, offered above the box as WhatsApp does
 * (Distribution.kt's JustTaken, the website build): a chip with its small picture and what it
 * is, which lays it ready as one picked in the attach panel is ([onAdd]: it is not sent by
 * itself), and beside it the way to wave it away ([onDismiss]). As on iOS; the web has no
 * photos of the device to offer.
 */
@Composable
fun JustTakenChip(picture: ImageBitmap?, onAdd: () -> Unit, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val said = t("Photo just taken: add to message")
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Surface(
            onClick = onAdd,
            shape = RoundedCornerShape(Radius.s),
            color = scheme.surfaceContainerLow,
            border = BorderStroke(1.dp, scheme.outlineVariant),
            // (One thing to TalkBack: what it is and what a touch does.)
            modifier = Modifier.weight(1f, fill = false).semantics { contentDescription = said }.testTag("just-taken"),
        ) {
            Row(
                Modifier.heightIn(min = 48.dp).padding(start = Space.xs, end = Space.m, top = Space.xs, bottom = Space.xs),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                Box(
                    Modifier
                        .size(40.dp)
                        .clip(RoundedCornerShape(Radius.xs))
                        .background(scheme.surfaceContainerHighest)
                        .testTag("just-taken-picture"),
                ) {
                    picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
                }
                Text(
                    t("Photo just taken"),
                    style = MaterialTheme.typography.labelLarge,
                    color = scheme.onSurface,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }
        }
        DrawnButton(Drawing.Close, t("Not this one"), onClick = onDismiss, modifier = Modifier.testTag("just-taken-close"))
    }
}
