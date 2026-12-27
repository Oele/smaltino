package net.oele.smaltino.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridItemScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.IntOffset

/*
 * How things come, go and change inside a screen, by the motion tokens (Tokens.kt): one
 * screen giving way to another, rows of a list, the bands over a list or a conversation, a
 * button that turns into another. All of it is Compose's animation, which the system's
 * animator scale stretches or skips: where a user asks for less motion, it is not there.
 */

/**
 * From one screen to another, or one page of a screen to the next: what comes slides in
 * from the end and slows to a stop, what goes gives way a little and fades; back out, the
 * other way round. In Material's time and with its easing (`long`, "emphasized
 * decelerate").
 */
fun screenChange(inward: Boolean): ContentTransform {
    val pace = tween<IntOffset>(Motion.long, easing = Motion.enter)
    val fade = tween<Float>(Motion.long / 2)
    return if (inward) {
        (slideInHorizontally(pace) { it } togetherWith (slideOutHorizontally(pace) { -it / 4 } + fadeOut(fade)))
            .apply { targetContentZIndex = 1f }
    } else {
        ((slideInHorizontally(pace) { -it / 4 } + fadeIn(fade)) togetherWith slideOutHorizontally(pace) { it })
            .apply { targetContentZIndex = -1f }
    }
}

/**
 * A row of a list that comes, goes or moves to another place does so in sight: it fades in
 * and moves at `medium`, and fades out at `short`. [appear]: whether a row that comes fades
 * in; not while the list is first filled ([filled]), which shows at once.
 */
fun LazyItemScope.moving(appear: Boolean = true): Modifier = Modifier.animateItem(
    fadeInSpec = if (appear) tween(Motion.medium, easing = Motion.standard) else null,
    placementSpec = tween(Motion.medium, easing = Motion.standard),
    fadeOutSpec = tween(Motion.short, easing = Motion.exit),
)

/** The same for what stands in a grid. */
fun LazyGridItemScope.moving(appear: Boolean = true): Modifier = Modifier.animateItem(
    fadeInSpec = if (appear) tween(Motion.medium, easing = Motion.standard) else null,
    placementSpec = tween(Motion.medium, easing = Motion.standard),
    fadeOutSpec = tween(Motion.short, easing = Motion.exit),
)

/**
 * Whether a list has been on the screen with what it was first filled with ([holds]: it
 * holds that now): from the frame after, rows that come into it come in sight ([moving]).
 */
@Composable
fun filled(holds: Boolean): Boolean {
    var once by remember { mutableStateOf(false) }
    LaunchedEffect(holds) {
        if (holds && !once) {
            withFrameNanos {}
            once = true
        }
    }
    return once
}

/**
 * The state of a list that stays at its top where it stands there, whatever comes in above
 * the row that was first, whenever [first] changes: the key of the first row it has now, or
 * the words that its rows are found by. By itself a list holds on to the row that was first in
 * sight: a conversation that moved to the top as something was said in it stood above the edge,
 * out of sight, and so did what was found besides as a letter of the words was taken out.
 */
@Composable
fun keepingItsTop(first: Any?): LazyListState {
    val state = rememberLazyListState()
    val was = remember { arrayOf(first) }
    // Before the list is measured with its new rows. Not while the reader moves it.
    SideEffect {
        if (was[0] != first) {
            was[0] = first
            if (state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0 && !state.isScrollInProgress) {
                state.requestScrollToItem(0)
            }
        }
    }
    return state
}

/**
 * A band over a list or a conversation (a call, who asks to join, the connection, a notice)
 * that opens out and fades in as it comes, and fades and folds away as it goes, rather than
 * pushing what is under it at once. One that is there from the start is simply there.
 */
@Composable
fun Band(visible: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    AnimatedVisibility(
        visible,
        modifier,
        enter = expandVertically(tween(Motion.medium, easing = Motion.standard), expandFrom = Alignment.Top) +
            fadeIn(tween(Motion.medium, easing = Motion.enter)),
        exit = shrinkVertically(tween(Motion.medium, easing = Motion.standard), shrinkTowards = Alignment.Top) +
            fadeOut(tween(Motion.short, easing = Motion.exit)),
    ) { content() }
}

/**
 * A [Band] for as long as there is something for it to say: [value], drawn by [content]. As
 * it goes, it keeps saying the last there was until it has folded away.
 */
@Composable
fun <T : Any> BandOf(value: T?, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
    val last = remember { Kept<T>() }
    if (value != null) last.value = value
    Band(value != null, modifier) { last.value?.let { content(it) } }
}

/** What a band said last; not state of its own, as it changes only with what it is given. */
private class Kept<T> {
    var value: T? = null
}

/**
 * One button or icon that turns into another in the same place ([shown] says which): the
 * one fades and shrinks a little as the other fades and grows in, at `short`.
 */
@Composable
fun <T> Swapping(shown: T, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
    AnimatedContent(
        shown,
        modifier,
        transitionSpec = {
            (fadeIn(tween(Motion.short, easing = Motion.standard)) + scaleIn(tween(Motion.short, easing = Motion.standard), initialScale = SWAP_SCALE))
                .togetherWith(fadeOut(tween(Motion.short, easing = Motion.standard)) + scaleOut(tween(Motion.short, easing = Motion.standard), targetScale = SWAP_SCALE))
        },
        contentAlignment = Alignment.Center,
        label = "swapping",
    ) { content(it) }
}

/** How small a button is as it comes or goes in a [Swapping]. */
private const val SWAP_SCALE = 0.8f
