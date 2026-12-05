package net.oele.smaltino.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/*
 * The header over a part of a list, the same wherever a list has parts: titleSmall, in the
 * on-surface-variant (a group of settings has it in the primary), 16 dp in from the sides,
 * 16 above it and 4 under it, so that it stands with what it heads. It may say how many it
 * heads ("Admins (2)"), fold its part away and back (a chevron that turns, at `short`), and
 * carry a badge at its end. A heading to a screen reader.
 */

/** The colour of a header: quiet, as a list's parts have it, or the primary, as a group of settings has it. */
enum class HeaderTone { Quiet, Primary }

/**
 * A part's header: [title], with [count] after it where given. With [onFold] it folds its
 * part away and back: [expanded] says whether it is open. [atTop]: see [Header].
 */
@Composable
fun SectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    count: Int? = null,
    tone: HeaderTone = HeaderTone.Quiet,
    expanded: Boolean = true,
    onFold: (() -> Unit)? = null,
    badge: (@Composable () -> Unit)? = null,
    atTop: Boolean = false,
) {
    val color = tone.color()
    Header(
        modifier.then(
            if (onFold == null) Modifier
            else Modifier.clickable(
                onClickLabel = if (expanded) t("Hide {title}", "title" to title) else t("Show {title}", "title" to title),
                onClick = onFold,
            ),
        ),
        // (Touched to fold, it is as tall as a touch needs, its title where it would be.)
        folds = onFold != null,
        atTop = atTop,
    ) {
        if (onFold != null) {
            val turned by animateFloatAsState(
                if (expanded) 0f else if (LocalLayoutDirection.current == LayoutDirection.Rtl) 90f else -90f,
                tween(Motion.short, easing = Motion.standard),
                label = "fold",
            )
            Icon(Drawing.Down.image, contentDescription = null, tint = color, modifier = Modifier.size(FOLD).rotate(turned))
        }
        Text(
            if (count == null) title else "$title ($count)",
            style = MaterialTheme.typography.titleSmall,
            color = color,
            // Cut short where it is too long; with a badge, taking the room up to it, so that
            // the badge stands at the end, under those of the rows.
            modifier = Modifier.weight(1f, fill = badge != null),
        )
        badge?.invoke()
    }
}

/**
 * A part's header that is more than words: a reaction, say, which may be a picture. What
 * [title] writes is titleSmall in the header's colour.
 */
@Composable
fun SectionHeader(
    modifier: Modifier = Modifier,
    tone: HeaderTone = HeaderTone.Quiet,
    atTop: Boolean = false,
    title: @Composable RowScope.(style: TextStyle, color: Color) -> Unit,
) {
    val style = MaterialTheme.typography.titleSmall
    val color = tone.color()
    Header(modifier, folds = false, atTop = atTop) { title(style, color) }
}

/**
 * [atTop]: the first thing in a dialog or a card, whose own padding (or title) stands above
 * it already: without the header's own room above it.
 */
@Composable
private fun Header(modifier: Modifier, folds: Boolean, atTop: Boolean, content: @Composable RowScope.() -> Unit) {
    Row(
        modifier
            .fillMaxWidth()
            .then(if (folds) Modifier.heightIn(min = TOUCH) else Modifier)
            .padding(start = Space.l, end = Space.l, top = if (atTop) 0.dp else Space.l, bottom = Space.xs)
            .semantics(mergeDescendants = true) { heading() },
        verticalAlignment = if (folds) Alignment.Bottom else Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s),
        content = content,
    )
}

@Composable
private fun HeaderTone.color(): Color = when (this) {
    HeaderTone.Quiet -> MaterialTheme.colorScheme.onSurfaceVariant
    HeaderTone.Primary -> MaterialTheme.colorScheme.primary
}

/** The chevron of a header that folds: as tall as its title's line. */
private val FOLD = 20.dp

/** How tall a header that is touched to fold is at least: a touch's least. */
private val TOUCH = 48.dp
