package net.oele.smaltino.ui

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.snap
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
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.VerticalDragHandle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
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

/** Whether the window is of Material's "compact" height: a device held sideways. */
@Composable
fun lowWindow(): Boolean = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() } < LOW_UNDER

/** How wide a page of rows, settings or words is at most: as wide as Material's sheets. */
private val PAGE_WIDEST = 640.dp

/**
 * What a page that scrolls holds, in its middle and no wider than [PAGE_WIDEST]: on a tablet its
 * rows ran from side to side, their words at one end and their buttons at the other. Put it
 * after `verticalScroll`: the page itself is as wide as it is given, so that it is scrolled
 * from its sides too. A list that scrolls is a [PageList].
 */
fun Modifier.pageWide(): Modifier = fillMaxWidth().wrapContentWidth().widthIn(max = PAGE_WIDEST).fillMaxWidth()

/** A page's list, its rows no wider than a page ([pageWide]) and scrolled over its whole width. */
@Composable
fun PageList(modifier: Modifier, top: Dp = 0.dp, bottom: Dp = Space.xl, content: LazyListScope.() -> Unit) {
    BoxWithConstraints(propagateMinConstraints = true) {
        val sides = ((maxWidth - PAGE_WIDEST) / 2).coerceAtLeast(0.dp)
        LazyColumn(modifier, contentPadding = PaddingValues(start = sides, end = sides, top = top, bottom = bottom), content = content)
    }
}

/** Material's "expanded" window, from this width on. */
private val WIDE_FROM = 840.dp

/** Material's "compact" height, under this. */
private val LOW_UNDER = 480.dp

/**
 * How much of the list shows beside the conversation, on a wide window, as the user chose it
 * over the list ("List view"): in [FULL], as a rail of the rooms' pictures ([COMPACT], as
 * wide as Material's navigation rail), or not at all ([HIDDEN]: the conversation alone, its
 * bar with the way to show the list again). Kept on the device, as [kept]. As on the web and
 * iOS.
 */
enum class ListFold(val kept: String) {
    FULL("full"),
    COMPACT("compact"),
    HIDDEN("hidden"),
}

/**
 * The list's [fold] beside the conversation, and the ways to change it: given to what is
 * drawn beside the conversation ([LocalListFolding]) where the window is wide.
 */
class ListFolding internal constructor(private val settings: SharedPreferences) {
    /** How much of the list shows now. */
    var fold by mutableStateOf(read(LIST_FOLD) ?: ListFold.FULL)
        private set

    /** How it last showed, full or compact: what "Show the list" brings back. */
    private var lastShown by mutableStateOf(read(LIST_FOLD_SHOWN)?.takeIf { it != ListFold.HIDDEN } ?: ListFold.FULL)

    /** How the list is drawn: as it shows, or while hidden as it last showed (as it goes). */
    val drawn: ListFold get() = if (fold == ListFold.HIDDEN) lastShown else fold

    /** Whether the list's width is on its way to the fold just chosen. */
    internal var moving by mutableStateOf(false)

    init {
        if (fold != ListFold.HIDDEN) lastShown = fold
    }

    private fun read(key: String) = settings.getString(key, null)?.let { kept -> ListFold.entries.firstOrNull { it.kept == kept } }

    /** Shows the list as [to], from now on on this device. */
    fun choose(to: ListFold) {
        if (to == fold) return
        moving = true
        fold = to
        if (to != ListFold.HIDDEN) lastShown = to
        settings.edit().putString(LIST_FOLD, to.kept).putString(LIST_FOLD_SHOWN, lastShown.kept).apply()
    }

    /** Shows the hidden list again, as it last showed. */
    fun show() = choose(lastShown)
}

/** The list's fold, beside the conversation on a wide window; null where the window is narrow. */
val LocalListFolding = compositionLocalOf<ListFolding?> { null }

/**
 * Whether the list is compact or hidden beside the conversation, on a wide window, as chosen:
 * what it says over itself in full ([ListNotices]) stands over the conversation then, as on
 * the web. (By the fold chosen, not the one drawn: while the full list moves out of sight, they
 * stand over the conversation already, never in both places at once.)
 */
@Composable
fun listFoldedAway(): Boolean = LocalListFolding.current.let { it != null && it.fold != ListFold.FULL }

/**
 * The list beside what is open ([detail]), on a [wide] window: the list as wide as the user
 * made it, a line between the two, and on that line the handle that makes the list wider or
 * narrower (dragged; a double touch puts it back). Or, as chosen over it ([ListFold]), a rail
 * of its rooms' pictures in its place, or nothing: [detail] takes the window's width then.
 * The list's width moves to the one chosen at `medium`, as something that changes inside the
 * screen (Moving.kt: the system's animator scale skips it where a user asks for less motion).
 * Not [wide]: [detail] alone, which then holds the list itself. [detail] is drawn in one place either way, so that what it shows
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
    val folding = remember(settings) { ListFolding(settings) }
    val fold = folding.fold
    // The rail and the full list are drawn as they are while the pane moves to its width:
    // what does not fit yet, or no longer, is cut off at the pane's end.
    val goal = when (fold) {
        ListFold.FULL -> width
        ListFold.COMPACT -> RAIL_WIDTH
        ListFold.HIDDEN -> 0.dp
    }
    val drawnWidth = if (folding.drawn == ListFold.COMPACT) RAIL_WIDTH else width
    // (A drag of the edge, or a window that changes, sets the width at once.)
    val pane by animateDpAsState(
        goal,
        if (folding.moving) tween(Motion.medium, easing = Motion.standard) else snap(),
        label = "list width",
        finishedListener = { folding.moving = false },
    )
    val listShown = wide && (fold != ListFold.HIDDEN || pane > 0.dp)
    Box(Modifier.fillMaxSize().then(if (covered) Modifier.clearAndSetSemantics {} else Modifier)) {
        CompositionLocalProvider(LocalListFolding provides folding.takeIf { wide }) {
        Row(Modifier.fillMaxSize()) {
            if (listShown) {
                // (What lies at the window's far end, as a navigation bar there, is the
                // conversation's to keep clear of, not the list's; and the other way round.)
                Box(
                    Modifier.width(pane).fillMaxHeight().clipToBounds()
                        .testTag(if (folding.drawn == ListFold.COMPACT) "list-rail" else "list-pane")
                        .consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.End)),
                ) {
                    Box(Modifier.wrapContentWidth(Alignment.Start, unbounded = true).width(maxOf(pane, drawnWidth)).fillMaxHeight()) { list() }
                }
                VerticalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            }
            Box(
                Modifier.weight(1f).fillMaxHeight().then(
                    if (listShown) {
                        Modifier.clipToBounds().testTag("detail-pane")
                            .consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.Start))
                    } else if (wide) {
                        Modifier.clipToBounds().testTag("detail-pane")
                    } else {
                        Modifier
                    },
                ),
            ) { detail() }
        }
        if (wide && fold == ListFold.FULL && !folding.moving) ListEdge(width, widest, ::widen)
        }
    }
}

/**
 * Over the list, on a wide window: the way to choose how it shows beside the conversation,
 * in full, compact or not at all ([ListFold]), in a menu of the three, the one it is now
 * ticked (and chosen, to what reads the screen out). Nothing where the window is narrow.
 */
@Composable
fun ListViewButton() {
    val folding = LocalListFolding.current ?: return
    var open by remember { mutableStateOf(false) }
    val label = t("List view")
    Box {
        DrawnButton(Drawing.Panel, label, onClick = { open = true }, modifier = Modifier.testTag("list-view"))
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            modifier = Modifier.semantics { paneTitle = label }.testTag("list-view-menu"),
        ) {
            for ((fold, words) in listOf(
                ListFold.FULL to t("Full list"),
                ListFold.COMPACT to t("Compact list"),
                ListFold.HIDDEN to t("Hide the list"),
            )) {
                val now = folding.fold == fold
                DropdownMenuItem(
                    text = { Text(words) },
                    modifier = Modifier.semantics { role = Role.RadioButton; selected = now }.testTag("list-fold-${fold.kept}"),
                    trailingIcon = if (now) { { Icon(Drawing.Save.image, contentDescription = null) } } else null,
                    onClick = {
                        open = false
                        folding.choose(fold)
                    },
                )
            }
        }
    }
}

/**
 * Where the list is hidden beside the conversation: the way to show it again, as it last
 * showed, at the start of the bar over what is open (where the way back to the rooms is on a
 * narrow screen). Nothing while the list is in sight, or where the window is narrow.
 */
@Composable
fun ShowTheList(modifier: Modifier = Modifier) {
    val folding = LocalListFolding.current ?: return
    if (folding.fold != ListFold.HIDDEN) return
    DrawnButton(Drawing.Panel, t("Show the list"), onClick = folding::show, modifier = modifier.testTag("show-list"))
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
 * says it. At its top the [notices] the list would say over itself while it is compact or
 * hidden ([FoldedListNotices]), as over a conversation, and what it is for under them; beside
 * the way to show a hidden list, as the web has them.
 */
@Composable
fun NothingOpen(notices: @Composable () -> Unit = {}) {
    val hidden = LocalListFolding.current?.fold == ListFold.HIDDEN
    Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).testTag("nothing-open")) {
        Column(Modifier.fillMaxSize()) {
            // (Nothing, and no room taken, where there is nothing to say.)
            Column(Modifier.fillMaxWidth().padding(start = if (hidden) Space.xxxl + Space.s else 0.dp)) { notices() }
            EmptyState(t("Pick a conversation, or start a new one."), size = EmptySize.Page, icon = Drawing.Chat)
        }
        // (Where the list is hidden: the way to show it, where a bar's would be.)
        ShowTheList(Modifier.align(Alignment.TopStart).padding(Space.xs))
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

/** Where the list's fold is kept ([ListFold.kept]), and how it last showed, full or compact. */
private const val LIST_FOLD = "list-fold"
private const val LIST_FOLD_SHOWN = "list-fold-shown"

/** The compact list's width: Material's navigation rail. */
val RAIL_WIDTH = 80.dp
