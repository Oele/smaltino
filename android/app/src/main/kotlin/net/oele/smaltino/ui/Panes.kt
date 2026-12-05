package net.oele.smaltino.ui

import android.content.Context
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.VerticalDragHandle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/*
 * The room list and the open conversation side by side, on a window wide enough for both:
 * Material 3's list-detail layout, as the web has it beside its list. Where the window is
 * as narrow as a device's held upright, one screen shows at a time, as it always has.
 */

/**
 * Whether the window is wide enough for the list beside the conversation: Material's
 * "expanded" width (840dp and more: a tablet or an unfolded device held sideways, a large
 * window), and not of a "compact" height (under 480dp: a device held sideways, where two
 * panes leave too little of either; Android's guidance). Material's list-detail layout
 * shows one pane at a time below "expanded", which is the "medium" width of a tablet or an
 * unfolded device held upright too, as its adaptive library does by default: two panes
 * there would leave each too narrow.
 */
@Composable
fun wideWindow(): Boolean {
    val size = LocalWindowInfo.current.containerSize
    val (width, height) = with(LocalDensity.current) { size.width.toDp() to size.height.toDp() }
    return width >= WIDE_FROM && height >= LOW_UNDER
}

/** Material's "expanded" window, from this width on. */
private val WIDE_FROM = 840.dp

/** Material's "compact" height, under this. */
private val LOW_UNDER = 480.dp

/**
 * The list beside what is open ([detail]), on a [wide] window: the list as wide as the user
 * made it, a line between the two, and on that line the handle that makes the list wider or
 * narrower (dragged; a double touch puts it back). Not [wide]: [detail] alone, which then
 * holds the list itself. [detail] is drawn in one place either way, so that what it shows
 * stays as it was when the window changes between the two, as when the device is turned or
 * unfolded. [covered]: something lies over both, the whole window: what is under it is out
 * of reach of what reads the screen out.
 */
@Composable
fun ListBeside(wide: Boolean, list: @Composable () -> Unit, covered: Boolean = false, detail: @Composable () -> Unit) {
    val context = LocalContext.current
    val settings = remember { context.getSharedPreferences("smaltino", Context.MODE_PRIVATE) }
    val windowWidth = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() }
    // As wide as the user last made it, on this device; never wider than leaves enough of
    // the conversation (the limits are the web's).
    var chosen by remember { mutableStateOf(settings.getFloat(LIST_WIDTH, 0f).takeIf { it > 0f }?.dp) }
    val widest = maxOf(LIST_NARROWEST, minOf(LIST_WIDEST, windowWidth * WIDEST_SHARE))
    val width = (chosen ?: LIST_WIDTH_DEFAULT).coerceIn(LIST_NARROWEST, widest)
    // Kept once a drag ends, or at once where it is set otherwise.
    fun widen(to: Dp?, keep: Boolean) {
        chosen = to?.coerceIn(LIST_NARROWEST, widest)
        if (!keep) return
        val editor = settings.edit()
        chosen.let { if (it == null) editor.remove(LIST_WIDTH) else editor.putFloat(LIST_WIDTH, it.value) }
        editor.apply()
    }
    Box(Modifier.fillMaxSize().then(if (covered) Modifier.clearAndSetSemantics {} else Modifier)) {
        Row(Modifier.fillMaxSize()) {
            if (wide) {
                // (What lies at the window's far end, as a navigation bar there, is the
                // conversation's to keep clear of, not the list's; and the other way round.)
                Box(
                    Modifier.width(width).fillMaxHeight().testTag("list-pane")
                        .consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.End)),
                ) { list() }
                VerticalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            }
            Box(
                Modifier.weight(1f).fillMaxHeight().then(
                    if (wide) {
                        Modifier.clipToBounds().testTag("detail-pane")
                            .consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.Start))
                    } else {
                        Modifier
                    },
                ),
            ) { detail() }
        }
        if (wide) ListEdge(width, widest, ::widen)
    }
}

/**
 * The handle on the line between the list and the conversation: Material's drag handle, in
 * a strip down the whole line that takes a drag. For those who cannot drag, it is a control
 * of the list's width, which a screen reader can set.
 */
@Composable
private fun ListEdge(width: Dp, widest: Dp, widen: (Dp?, Boolean) -> Unit) {
    val source = remember { MutableInteractionSource() }
    val density = LocalDensity.current.density
    val now by rememberUpdatedState(width)
    // Where the drag has taken the edge so far: the list follows it, within its limits.
    var at by remember { mutableStateOf(width) }
    val dragging = rememberDraggableState { moved ->
        at += (moved / density).dp
        widen(at, false)
    }
    Box(
        Modifier
            .offset { IntOffset((width - EDGE_STRIP / 2).roundToPx(), 0) }
            .width(EDGE_STRIP)
            .fillMaxHeight()
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical))
            .testTag("list-edge")
            .draggable(
                dragging,
                Orientation.Horizontal,
                interactionSource = source,
                // (Right to left, the list is at the right: a drag to the left widens it.)
                reverseDirection = LocalLayoutDirection.current == LayoutDirection.Rtl,
                onDragStarted = { at = now },
                onDragStopped = { widen(at, true) },
            )
            .pointerInput(Unit) { detectTapGestures(onDoubleTap = { widen(null, true) }) }
            .semantics {
                contentDescription = t("Width of the list")
                progressBarRangeInfo = ProgressBarRangeInfo(width.value, LIST_NARROWEST.value..widest.value)
                setProgress { to ->
                    widen(to.dp, true)
                    true
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        VerticalDragHandle(interactionSource = source)
    }
}

/**
 * One conversation taking the place of another beside the list, or of the empty pane: the
 * new one fades in, quickly, as on the web. (What lies further in, the room's info or the
 * search, still slides in over it: [screenChange].)
 */
fun besideChange(): ContentTransform =
    fadeIn(tween(Motion.short, easing = Motion.standard)) togetherWith fadeOut(tween(Motion.short, easing = Motion.exit))

/**
 * The pane beside the list while no conversation is open in it: what it is for, as the web
 * says it.
 */
@Composable
fun NothingOpen() {
    Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).testTag("nothing-open")) {
        EmptyState(t("Pick a conversation, or start a new one."), size = EmptySize.Page, icon = Drawing.Chat)
    }
}

/** The list's width as Material has a fixed pane beside another; the user can change it. */
private val LIST_WIDTH_DEFAULT = 360.dp

/** No narrower than its rows can be read at, nor wider than this or [WIDEST_SHARE] of the window: the web's limits. */
private val LIST_NARROWEST = 224.dp
private val LIST_WIDEST = 640.dp
private const val WIDEST_SHARE = 0.6f

/** How wide the strip down the line between the panes is that takes a drag: the web's, about. */
private val EDGE_STRIP = 16.dp

/** Where the list's width is kept, in dp, once the user has changed it. */
private const val LIST_WIDTH = "list-width"
