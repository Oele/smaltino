package net.oele.smaltino.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/** How long something said in a [Toast] stays, in milliseconds. */
const val TOAST_FOR = 4_000L

/**
 * Something done, said for a moment ("Reported.", "Forwarded to Notes."). Each is one of its
 * own, also in the same words as the one before: it is said again, and stays its full time.
 * One that [failed] (an action in the conversation that could not be done: nothing was
 * recorded) is said to a screen reader at once, as an error where the user just pressed
 * what failed is (design step 7, ErrorText).
 */
class Told(val words: String, val failed: Boolean = false)

/**
 * What was done, said for a moment over the foot of what it was done in (the conversation),
 * where it can be seen without moving anything: on the inverse surface, as Material's
 * snackbar, for [TOAST_FOR], one at a time. Something new said takes the place of what is
 * there, with its own time. It comes in fading and rising, and fades as it goes (both as
 * the system's animator scale says, and not at all where it asks for no motion).
 *
 * [told] is cleared here when the time is up. iOS's `ToldLine` and the web's toast are the
 * same thing.
 */
@Composable
fun Toast(told: MutableState<Told?>, modifier: Modifier = Modifier) {
    val now = told.value
    LaunchedEffect(now) {
        if (now != null) {
            delay(TOAST_FOR)
            if (told.value === now) told.value = null
        }
    }
    val rise = with(LocalDensity.current) { Space.s.roundToPx() }
    AnimatedContent(
        targetState = now,
        transitionSpec = {
            (fadeIn(tween(Motion.medium, easing = Motion.enter)) + slideInVertically(tween(Motion.medium, easing = Motion.enter)) { rise }) togetherWith
                fadeOut(tween(Motion.short, easing = Motion.exit)) using SizeTransform(clip = false)
        },
        contentAlignment = Alignment.BottomCenter,
        label = "toast",
        modifier = modifier,
    ) { shown ->
        if (shown != null) Surface(
            color = MaterialTheme.colorScheme.inverseSurface,
            contentColor = MaterialTheme.colorScheme.inverseOnSurface,
            shape = RoundedCornerShape(Radius.xs),
            shadowElevation = Elevation.raised,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = Space.m, vertical = Space.s)
                .semantics { liveRegion = if (shown.failed) LiveRegionMode.Assertive else LiveRegionMode.Polite }
                .testTag("toast"),
        ) {
            Box(Modifier.heightIn(min = 48.dp).padding(horizontal = Space.l, vertical = Space.m), contentAlignment = Alignment.CenterStart) {
                Text(shown.words, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}
