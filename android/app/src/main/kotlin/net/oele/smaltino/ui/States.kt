package net.oele.smaltino.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import net.oele.smaltino.ClientException
import net.oele.smaltino.t

/*
 * What stands where something has not come, has nothing, or could not be had (design step 7):
 * an empty list or view (EmptyState), what is on its way (LoadingRows, LoadingView,
 * LoadingInline, all after a moment's wait: Shown), and what went wrong (ErrorText,
 * ErrorView). None of them fetches anything: the screen says what is, and these draw it. The
 * same set as the web's and iOS's. (Banners, over a list or a conversation, are Banner.kt's.)
 */

/** How much an empty state takes. */
enum class EmptySize {
    /** Inside a list, a section, a picker, a dialog, a search's status line. */
    Inline,

    /** The view is that list: the room list, a room's threads, its files. */
    Page,
}

/**
 * What stands where a list or a view has nothing: [text], the "No … yet" words. As a [page],
 * centred across 48 under the top of the free space, at most 20rem wide: [icon], [text] as a
 * title, [words] (one sentence of what to do, where that helps) and one [action]. Inline,
 * the words alone, dimmed, in line with a row's words.
 */
@Composable
fun EmptyState(
    text: String,
    modifier: Modifier = Modifier,
    size: EmptySize = EmptySize.Inline,
    words: String? = null,
    icon: Drawing? = null,
    action: Pair<String, () -> Unit>? = null,
) {
    if (size == EmptySize.Inline) {
        Text(
            text,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = modifier.padding(horizontal = Space.l, vertical = Space.xl),
        )
        return
    }
    Box(modifier.fillMaxWidth().padding(top = Space.xxxl, start = Space.l, end = Space.l).testTag("empty-state"), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = PAGE_WIDTH), horizontalAlignment = Alignment.CenterHorizontally) {
            icon?.let {
                Icon(it.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Space.xxxl))
                Spacer(Modifier.height(Space.l))
            }
            Text(text, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
            words?.let {
                Spacer(Modifier.height(Space.s))
                Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            }
            action?.let { (label, onClick) ->
                Spacer(Modifier.height(Space.xl))
                TextButton(onClick = onClick) { Text(label) }
            }
        }
    }
}

/** How wide a page's empty state or error is at most: 20rem, as on the web. */
private val PAGE_WIDTH = 320.dp

/**
 * Shows [content] only once [after] milliseconds have gone by (the frames' clock, which a
 * test can hold), fading it in: what comes sooner never flashes a spinner or grey rows.
 */
@Composable
fun Shown(after: Int = Motion.medium, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    var due by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        val began = withFrameMillis { it }
        while (withFrameMillis { it } - began < after) Unit
        due = true
    }
    AnimatedVisibility(due, modifier, enter = fadeIn(tween(Motion.short, easing = Motion.enter))) { content() }
}

/** The shape of the rows a list is waiting for: ListRow's, so that nothing moves as they come. */
enum class RowShape(val height: Dp, val picture: Dp, val bars: List<Dp>, val square: Boolean = false) {
    /** Rooms, people, devices, what is pinned, the allowed list. */
    TwoLine(72.dp, 40.dp, listOf(12.dp, 10.dp)),

    /** A headline alone, on a page. */
    OneLine(56.dp, 40.dp, listOf(12.dp)),

    /** A list in a dialog. */
    Compact(48.dp, 36.dp, listOf(12.dp)),

    /** Files: a square picture. */
    Thumbnail(72.dp, 56.dp, listOf(12.dp, 10.dp), square = true),

    /** Threads, public rooms. */
    ThreeLine(84.dp, 40.dp, listOf(12.dp, 10.dp, 10.dp)),
}

/** How wide each bar of a placeholder row is, of the room for words: fixed, so that pictures of it compare. */
private val HEADLINES = listOf(0.55f, 0.4f, 0.6f, 0.45f, 0.5f, 0.42f, 0.58f, 0.48f)
private val SUPPORTING = listOf(0.8f, 0.72f, 0.85f, 0.7f, 0.78f, 0.83f, 0.75f, 0.71f)

/**
 * A list on its way: [count] rows of [shape], their pictures and words as grey shapes that
 * pulse together (not at all where the system asks for less motion), after a moment's wait.
 * One thing to a screen reader: [words] ("Loading people…").
 */
@Composable
fun LoadingRows(shape: RowShape, count: Int, words: String, modifier: Modifier = Modifier) {
    Shown(modifier = modifier) {
        val pulse = rememberInfiniteTransition(label = "placeholder rows")
        val seen by pulse.animateFloat(
            1f,
            0.6f,
            infiniteRepeatable(tween(2 * Motion.long, easing = Motion.standard), RepeatMode.Reverse),
            label = "placeholder pulse",
        )
        val grey = MaterialTheme.colorScheme.surfaceContainerHighest
        Column(
            Modifier.fillMaxWidth().alpha(seen).clearAndSetSemantics {
                contentDescription = words
                testTag = "loading-rows"
            },
        ) {
            repeat(count) { at ->
                Row(Modifier.fillMaxWidth().height(shape.height).padding(horizontal = Space.l), verticalAlignment = Alignment.CenterVertically) {
                    Box(
                        Modifier.size(shape.picture)
                            .clip(if (shape.square) RoundedCornerShape(Radius.s) else CircleShape)
                            .background(grey),
                    )
                    Spacer(Modifier.size(Space.l))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                        shape.bars.forEachIndexed { bar, high ->
                            val wide = if (bar == 0) HEADLINES[at % HEADLINES.size] else SUPPORTING[(at + bar) % SUPPORTING.size]
                            Box(Modifier.fillMaxWidth(wide).height(high).clip(RoundedCornerShape(Radius.xs)).background(grey))
                        }
                    }
                }
            }
        }
    }
}

/**
 * A view on its way: a spinner, 40, centred across 48 under the top, with [words] under it
 * where they say more than "Loading" ("Opening…"), after a moment's wait ([after]; none
 * where the user asked for it again, as "Try again" does). [colour]: white on the viewer's
 * black.
 */
@Composable
fun LoadingView(
    modifier: Modifier = Modifier,
    words: String? = null,
    colour: androidx.compose.ui.graphics.Color = MaterialTheme.colorScheme.primary,
    after: Int = Motion.medium,
) {
    Shown(after, modifier.fillMaxWidth()) {
        Column(
            Modifier.fillMaxWidth().padding(top = Space.xxxl).testTag("loading-view").semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Space.l),
        ) {
            CircularProgressIndicator(Modifier.size(SPINNER_VIEW), color = colour)
            words?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}

/** A view's spinner: Material's own, 40 with its stroke of 4. */
private val SPINNER_VIEW = 40.dp

/**
 * Part of a view on its way: a small spinner and [words] on one line, dimmed, in line with a
 * row's words; without words, the spinner alone (older messages at the top of a
 * conversation). After a moment's wait.
 */
@Composable
fun LoadingInline(modifier: Modifier = Modifier, words: String? = null) {
    Shown(modifier = modifier) {
        Row(
            Modifier.padding(horizontal = Space.l, vertical = Space.s).semantics(mergeDescendants = true) {
                if (words == null) contentDescription = t("Loading…")
            },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.m),
        ) {
            CircularProgressIndicator(Modifier.size(SPINNER_SMALL), strokeWidth = Space.xxs, color = MaterialTheme.colorScheme.onSurfaceVariant)
            words?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}

/**
 * A part of a view asked for anew while what it showed stays (the room list while the rooms of
 * a space just chosen are asked for): Material's linear indicator, indeterminate, 4 dp along
 * the top of what it is about, laid over it so that nothing moves (its place, [modifier]).
 * After a moment's wait; at once ([atOnce]) where the user just asked again ("Try again"). One
 * node to a screen reader: [words]. As the web's and iOS's LoadingBar.
 */
@Composable
fun LoadingBar(words: String, modifier: Modifier = Modifier, atOnce: Boolean = false) {
    Shown(if (atOnce) 0 else Motion.medium, modifier.fillMaxWidth()) {
        LinearProgressIndicator(
            Modifier.fillMaxWidth().clearAndSetSemantics {
                contentDescription = words
                testTag = "loading-bar"
            },
        )
    }
}

/** What an error is about. */
enum class ErrorKind {
    /** A field: under it, in Material's supporting text (step 8 marks the field in error). */
    Field,

    /** What the user just did, or a part that could not be had: in a dialog, a sheet, a form, a page or a banner. */
    Block,
}

/**
 * What went wrong, in words for the user, as it is to be shown in an [ErrorText]: the core's own,
 * except where one of the account's own actions (its password, deleting it, signing devices
 * out, its email addresses, its recovery) or joining a room did not reach the server, or the
 * server refused it, which the core tells apart ([ClientException.NoConnection], [ClientException.Refused]).
 * Those are said in the app's own plain words: never the core's, which name the request's
 * address and the system's words for a broken connection ("error sending request for url
 * (…/account/deactivate): … os error 54"), and which the core puts in Android's log. A refusal
 * says what the server said in its own words, where it said something. As the web's
 * `errorWords` and iOS's `said`.
 */
fun errorWords(e: ClientException): String = when (e) {
    is ClientException.NoConnection -> t("Smaltino could not reach your server. Try again.")
    is ClientException.Refused -> e.message.orEmpty().let { words ->
        if (words.isEmpty()) t("Your server refused this.") else t("Your server refused this. It said: {words}", "words" to words)
    }
    else -> e.message.orEmpty()
}

/**
 * What went wrong, in the error colour, said to a screen reader as it appears: at once
 * ([urgent]) where the user just pressed what failed, politely otherwise. A part that could
 * not be loaded offers [onRetry] ("Try again", a text button after the words). A field's
 * error goes in the field's supporting text, the field marked in error.
 */
@Composable
fun ErrorText(
    text: String,
    modifier: Modifier = Modifier,
    kind: ErrorKind = ErrorKind.Block,
    urgent: Boolean = false,
    textAlign: TextAlign? = null,
    onRetry: (() -> Unit)? = null,
) {
    val words = @Composable { around: Modifier ->
        Text(
            text,
            style = if (kind == ErrorKind.Field) MaterialTheme.typography.bodySmall else MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.error,
            textAlign = textAlign,
            modifier = around.semantics { liveRegion = if (urgent) LiveRegionMode.Assertive else LiveRegionMode.Polite },
        )
    }
    if (onRetry == null) {
        words(modifier)
        return
    }
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
        words(Modifier.weight(1f, fill = false))
        TextButton(onClick = onRetry) { Text(t("Try again")) }
    }
}

/**
 * A whole view that could not be had (a conversation that does not open): in the place of
 * what was on its way, as an empty page is: the error drawing in the error colour, [title],
 * the [reason] (two lines, the whole of it said to a screen reader), and "Try again",
 * outlined, as a failure is not what the view is for.
 */
@Composable
fun ErrorView(title: String, reason: String?, onRetry: (() -> Unit)?, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().padding(top = Space.xxxl, start = Space.l, end = Space.l).testTag("error-view"), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier.widthIn(max = PAGE_WIDTH).semantics { liveRegion = LiveRegionMode.Polite },
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(Drawing.Warning.image, contentDescription = null, tint = MaterialTheme.colorScheme.error, modifier = Modifier.size(Space.xxxl))
            Spacer(Modifier.height(Space.l))
            Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
            reason?.let {
                Spacer(Modifier.height(Space.s))
                Text(
                    it,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                    maxLines = lines(2),
                    overflow = TextOverflow.Ellipsis,
                )
            }
            onRetry?.let {
                Spacer(Modifier.height(Space.xl))
                OutlinedButton(onClick = it) { Text(t("Try again")) }
            }
        }
    }
}
