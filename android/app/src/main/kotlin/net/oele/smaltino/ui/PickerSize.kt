package net.oele.smaltino.ui

import android.content.Context
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import net.oele.smaltino.t

// How tall the picker under the box stands (Stickers.kt, `Picker`), and the handle on its top
// edge that changes that.
//
// It opens as tall as the keyboard was the last time it was up, and at least [OPEN_SHARE] of
// the window; where the window is short (a device on its side), no taller than leaves the box
// and a quarter of the conversation in sight. Its handle drags it between [LOW_SHARE] of the
// window and all of the messages but a strip ([HIGH_STRIP]) over the place they keep under the
// latest ([BELOW_LATEST], and their own padding), the box and what stands over the messages (the
// room's bar, the way up to what is new) staying; let go, it comes to rest at the nearest of
// three heights: low, as it opens, and nearly all. Which of the three was chosen is kept on the
// device, and the picker opens at it from then on. The same on the web (StickerPicker.tsx) and
// on iOS (ComposerPicker.swift).

/** The three heights the picker comes to rest at. */
enum class PickerStop { LOW, OPEN, HIGH }

/**
 * What the picker is measured against: the conversation it stands in (Room.kt), from under
 * the room's bar down to the keyboard or the window's foot, as it was last laid out. In
 * pixels from the top of the window.
 */
@Stable
class PickerRoom {
    var top by mutableFloatStateOf(0f)
    var foot by mutableFloatStateOf(0f)

    /**
     * How high the conversation may be, from under what stands over it to the window's foot, as it
     * is being measured. (Not observed: the list of messages, measured after it, looks at it.)
     */
    var given = 0

    /** Where the list of messages ends: the box stands under it, and the picker under that. */
    var listFoot by mutableFloatStateOf(0f)

    /**
     * Where the way up to what is new ends, which floats over the top of the messages (Room.kt,
     * `Messages`); 0 while it is not there. The messages that nothing covers begin under it.
     */
    var wayUpFoot by mutableFloatStateOf(0f)

    /** The place the messages keep under the latest: for who is typing, and their own. */
    var padding by mutableStateOf(Space.s)
}

/** The three heights for this window and this conversation, in pixels; low ≤ open ≤ high. */
data class PickerStops(val low: Float, val open: Float, val high: Float) {
    fun of(stop: PickerStop): Float = when (stop) {
        PickerStop.LOW -> low
        PickerStop.OPEN -> open
        PickerStop.HIGH -> high
    }

    /**
     * Where a drag let go at `height` comes to rest: at the nearest stop, or, after a flick
     * (`speed` in pixels a second, growing above 0), at the next one in its direction.
     */
    fun settle(height: Float, speed: Float, flick: Float): PickerStop {
        val all = PickerStop.entries
        return when {
            speed > flick -> all.firstOrNull { of(it) > height + 1f } ?: PickerStop.HIGH
            speed < -flick -> all.lastOrNull { of(it) < height - 1f } ?: PickerStop.LOW
            else -> all.minBy { abs(of(it) - height) }
        }
    }
}

/**
 * The stops for a window `window` high, a conversation `whole` high (from the top of the
 * messages that nothing covers, under the room's bar and the way up to what is new) with a box
 * `box` high at its foot (above the picker), and a keyboard that was `keyboard` high; `strip`
 * of the messages stays in sight at the highest, over `below` kept under the latest (the line
 * of who has read it, and the messages' padding). All in pixels.
 */
fun pickerStops(window: Float, whole: Float, box: Float, keyboard: Float, strip: Float, below: Float): PickerStops {
    if (whole <= 0f) {
        // Not laid out yet: by the window alone.
        val open = maxOf(keyboard, window * OPEN_SHARE)
        return PickerStops(window * LOW_SHARE, open, maxOf(open, window * (1f - LOW_SHARE)))
    }
    // The room for the messages and the picker together, under the bar and over the box.
    val room = (whole - box).coerceAtLeast(0f)
    // Room for the line under the latest even while there is none, so that its coming cannot
    // change the picker's height. On a short window that is given up before the lowest stop is.
    val ceiling = (room - strip).coerceAtLeast(0f)
    val lowest = window * LOW_SHARE
    val high = maxOf(ceiling - below, minOf(lowest, ceiling))
    // As it opens: the box and a quarter of the conversation stay in sight.
    val most = (room - whole * KEEP_SHARE).coerceIn(0f, high)
    val low = lowest.coerceAtMost(most)
    val open = maxOf(keyboard, window * OPEN_SHARE).coerceIn(low, most)
    return PickerStops(low, open, high)
}

/** At least this share of the window, as the picker opens: the keyboard's own panels have about as much. */
private const val OPEN_SHARE = 0.45f

/** The lowest it is dragged to: this share of the window. */
private const val LOW_SHARE = 0.30f

/** Of the conversation, at least this share stays in sight as the picker opens. */
private const val KEEP_SHARE = 0.25f

/** At its highest, this much of the messages stays in sight over the place they keep under the latest. */
private val HIGH_STRIP = 48.dp

/**
 * Under the latest message, kept at the highest stop besides the messages' padding: the line
 * that says who has read it or whether it was sent (24dp), and the space over it. Kept while
 * there is none, so that one coming does not change the picker's height. As iOS's
 * `MessageMeasure.receipt` and `Space.xxs`, and the web's BELOW_LATEST.
 */
private val BELOW_LATEST = 24.dp + Space.xxs

/** Under the way up to what is new, which floats over the top of the messages, as iOS keeps it. */
private val UNDER_WAY_UP = Space.s

/** Where the stop that was chosen, and how high the keyboard was, are kept (with the tab the picker was left on). */
private const val KEPT = "picker"
private const val KEPT_STOP = "size"
private const val KEPT_KEYBOARD = "keyboard"

/** A keyboard lower than this is a bar of suggestions over a keyboard of keys: not one to be as tall as. */
private val KEYBOARD_LEAST = 160.dp

/** How fast a drag let go has to be, to go on to the next stop. Material's sheets have 125dp a second. */
private val FLICK = 125.dp

/**
 * The picker's height as it is now, among the stops it has where it stands, and what changes
 * it: the handle's drag, and the actions read out for it.
 */
@Stable
class PickerSize internal constructor(context: Context, private val scope: CoroutineScope) {
    private val kept = context.getSharedPreferences(KEPT, Context.MODE_PRIVATE)

    /** The stop it rests at, or comes to rest at. */
    var stop by mutableStateOf(PickerStop.entries.firstOrNull { it.name == kept.getString(KEPT_STOP, null) } ?: PickerStop.OPEN)
        private set

    /** While a finger drags it: the height it has been dragged to. */
    private var dragged by mutableStateOf<Float?>(null)

    /** While it comes to rest after a drag or an action. */
    private val settling = Animatable(0f)
    private var moving by mutableStateOf(false)

    /** How high it stands now, in pixels. */
    fun height(stops: PickerStops): Float =
        (dragged ?: if (moving) settling.value else stops.of(stop)).coerceIn(0f, stops.high)

    fun drag(by: Float, stops: PickerStops) {
        // Upwards (a negative move) makes it taller.
        dragged = ((dragged ?: height(stops)) - by).coerceIn(minOf(stops.low, stops.high), stops.high)
    }

    fun release(speed: Float, flick: Float, stops: PickerStops) {
        val at = dragged ?: return
        goTo(stops.settle(at, speed, flick), from = at, stops)
    }

    /** To the next stop up (1) or down (-1); false where there is none. */
    fun step(by: Int, stops: PickerStops): Boolean {
        val next = PickerStop.entries.getOrNull(stop.ordinal + by) ?: return false
        goTo(next, from = height(stops), stops)
        return true
    }

    private fun goTo(next: PickerStop, from: Float, stops: PickerStops) {
        stop = next
        kept.edit().putString(KEPT_STOP, next.name).apply()
        scope.launch {
            settling.snapTo(from)
            moving = true
            dragged = null
            try {
                settling.animateTo(stops.of(next), tween(Motion.medium, easing = Motion.standard))
            } finally {
                moving = false
            }
        }
    }
}

/** The picker's height, kept on the device between one picker and the next. */
@Composable
fun rememberPickerSize(): PickerSize {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return remember(context) { PickerSize(context, scope) }
}

/** How high the keyboard was the last time it was up, in pixels: 0 where it never was. */
@Composable
fun keptKeyboard(): Float {
    val context = LocalContext.current
    val density = LocalDensity.current.density
    return remember(context) { context.getSharedPreferences(KEPT, Context.MODE_PRIVATE).getFloat(KEPT_KEYBOARD, 0f) } * density
}

/**
 * Keeps how high the keyboard stands while it is up (above the navigation bar, where the
 * picker stands too), for the picker to open as tall: in the conversation, where the keyboard
 * comes up for the box. Once it has stopped moving.
 */
@Composable
fun KeepKeyboardHeight() {
    val context = LocalContext.current
    val density = LocalDensity.current
    val ime = WindowInsets.ime
    val bars = WindowInsets.navigationBars
    LaunchedEffect(context, density) {
        val kept = context.getSharedPreferences(KEPT, Context.MODE_PRIVATE)
        snapshotFlow { ime.getBottom(density) - bars.getBottom(density) }.collectLatest { px ->
            delay(KEYBOARD_STILL_MS)
            val dp = px / density.density
            if (dp >= KEYBOARD_LEAST.value && dp != kept.getFloat(KEPT_KEYBOARD, 0f)) kept.edit().putFloat(KEPT_KEYBOARD, dp).apply()
        }
    }
}

/** How long the keyboard is to stand still before its height is taken: longer than it takes to come up. */
private const val KEYBOARD_STILL_MS = 600L

/**
 * The stops for the picker in this window, in the conversation as it was laid out, with the
 * picker's top `top` pixels from the top of the window (null before it is laid out).
 */
@Composable
fun pickerStopsHere(room: PickerRoom?, top: Float?): PickerStops {
    val density = LocalDensity.current
    val window = LocalWindowInfo.current.containerSize.height.toFloat()
    val keyboard = keptKeyboard()
    val strip = with(density) { HIGH_STRIP.toPx() }
    if (room == null) return pickerStops(window, 0f, 0f, keyboard, strip, 0f)
    // The box, and whatever else stands between the messages and the picker: down to the
    // picker, or, before it is there, down to the conversation's foot.
    val box = ((top ?: room.foot) - room.listFoot).coerceAtLeast(0f)
    // From the top of the messages that nothing covers: under the way up to what is new, where
    // it floats over them, and the space under it (as iOS measures from under the pin and the
    // way up, which stand over its messages).
    val clear = if (room.wayUpFoot > 0f) maxOf(room.top, room.wayUpFoot + with(density) { UNDER_WAY_UP.toPx() }) else room.top
    val below = with(density) { (BELOW_LATEST + room.padding).toPx() }
    return pickerStops(window, (room.foot - clear).coerceAtLeast(0f), box, keyboard, strip, below)
}

/**
 * The handle on the picker's top edge, Material's for a sheet: a short thick line in a strip
 * across the whole picker, which a drag up or down makes taller or lower. Read out as
 * "Resize", with "Larger" and "Smaller" as its actions, for whoever cannot drag.
 */
@Composable
fun PickerHandle(size: PickerSize, stops: PickerStops) {
    val density = LocalDensity.current
    val flick = with(density) { FLICK.toPx() }
    val now by rememberUpdatedState(stops)
    val dragging = rememberDraggableState { size.drag(it, now) }
    val stop = size.stop
    Box(
        Modifier
            .fillMaxWidth()
            .height(Space.xl)
            .draggable(
                dragging,
                Orientation.Vertical,
                // (Upwards, a negative speed, is taller.)
                onDragStopped = { speed -> size.release(-speed, flick, now) },
            )
            .semantics {
                contentDescription = t("Resize")
                customActions = listOfNotNull(
                    CustomAccessibilityAction(t("Larger")) { size.step(1, now) }.takeIf { stop != PickerStop.HIGH },
                    CustomAccessibilityAction(t("Smaller")) { size.step(-1, now) }.takeIf { stop != PickerStop.LOW },
                )
            }
            .testTag("picker-handle"),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(HANDLE_WIDE, HANDLE_HIGH).background(MaterialTheme.colorScheme.onSurfaceVariant, CircleShape))
    }
}

/** Material's handle on a sheet: 32 by 4. */
private val HANDLE_WIDE = 32.dp
private val HANDLE_HIGH = 4.dp
