package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SheetState
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Surface
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.AppLock

// What the app shows in windows of their own, over its window: dialogs, sheets from below,
// menus. Android draws those over the app's own window, and so over the app lock too, which
// is drawn inside that: a picture or a message's actions stayed there, readable and
// touchable, beside the code. These stand in for Material's of the same names (each file
// of the app takes them by not importing Material's, which scripts/check-compose.py sees
// to), and show nothing while the app is locked. Whoever opened one keeps it open, so it is
// back as it was once the code is given.
// The lock screen's own dialogs are Material's (Lock.kt).

/** Whether the app lock lies over the app now. */
@Composable
fun appLocked(): Boolean {
    val locked by AppLock.locked.collectAsState()
    return locked
}

/** Material's AlertDialog, while the app is not locked. */
@Composable
fun AlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    dismissButton: @Composable (() -> Unit)? = null,
    icon: @Composable (() -> Unit)? = null,
    title: @Composable (() -> Unit)? = null,
    text: @Composable (() -> Unit)? = null,
    properties: DialogProperties = DialogProperties(),
) {
    if (appLocked()) return
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onDismissRequest,
        confirmButton = confirmButton,
        modifier = modifier,
        dismissButton = dismissButton,
        icon = icon,
        title = title,
        text = text,
        properties = properties,
    )
}

/** Material's DatePickerDialog, while the app is not locked. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DatePickerDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    dismissButton: @Composable (() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    if (appLocked()) return
    androidx.compose.material3.DatePickerDialog(
        onDismissRequest = onDismissRequest,
        confirmButton = confirmButton,
        dismissButton = dismissButton,
        content = content,
    )
}

/** Compose's Dialog, while the app is not locked. */
@Composable
fun Dialog(onDismissRequest: () -> Unit, properties: DialogProperties = DialogProperties(), content: @Composable () -> Unit) {
    if (appLocked()) return
    androidx.compose.ui.window.Dialog(onDismissRequest, properties, content)
}

/**
 * What a window over the whole screen is asked for with: under the system's bars too, where
 * the screen behind it showed dimmed, as a grey band above and below a light page. What such
 * a window holds keeps clear of the bars itself.
 */
val WholeScreen = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false, dismissOnClickOutside = false)

/**
 * A page over the whole screen, as Material's full-screen dialog: the bar with its [title], the
 * cross that leaves it (called [closeLabel]) and its [action] ([FullScreenDialogHeader]), and
 * under it what it holds, clear of the system's bars and of the keyboard.
 */
@Composable
fun FullScreenDialog(
    title: String,
    closeLabel: String,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    Dialog(onDismissRequest = onClose, properties = WholeScreen) {
        Surface(Modifier.fillMaxSize().semantics { paneTitle = title }.then(modifier), color = MaterialTheme.colorScheme.surface) {
            BarsOfWindow()
            Column(Modifier.fillMaxSize().safeDrawingPadding()) {
                FullScreenDialogHeader(title, closeLabel, onClose, action = action)
                content()
            }
        }
    }
}

/**
 * How a sheet comes up: halfway where it is higher than that, to be drawn up from there. All the
 * way where the window is low, as half of it shows little more than the sheet's handle (a
 * device held sideways), and where it is wide enough for two panes: a sheet leaves enough of
 * those in sight beside it, and a mouse draws nothing up.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun rememberSheetState(): SheetState = rememberModalBottomSheetState(skipPartiallyExpanded = lowWindow() || wideWindow())

/**
 * Short sheets fit their contents. Taller ones open halfway ([rememberSheetState]), with Material's handle
 * to expand or collapse them. Keep the pane title on the moving content so its
 * accessibility bounds follow the sheet when dragged.
 *
 * Material's sheet chooses between halfway and all the way up as it begins to come up, by
 * what it holds at that moment. Where rows come a moment later (a message's actions the
 * first time they open in a room: "Select" and "Forward" wait for the rooms to send it to),
 * it went all the way up, and the back key then only let it down to halfway. Such a sheet
 * goes on to halfway as it opens ([halfwayAsItOpens]), so that one back sends it away, as
 * it does every sheet here.
 *
 * Material chooses the colour of the status bar's icons (and the navigation bar's) for the
 * sheet's window once, as it opens. They follow the colours of an open sheet too
 * ([BarsOfWindow]).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ModalBottomSheet(
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    sheetState: SheetState = rememberSheetState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    if (appLocked()) return
    LaunchedEffect(sheetState) { halfwayAsItOpens(sheetState) }
    androidx.compose.material3.ModalBottomSheet(
        onDismissRequest = onDismissRequest,
        modifier = modifier,
        sheetState = sheetState,
    ) {
        BarsOfWindow()
        content()
    }
}

/**
 * The icons of the bars over the sheet or page this is in, dark on a light one and light on a
 * dark one, as Material sets them when a sheet opens; here again whenever the colours change
 * while it is up (the device going dark at sunset, say), which left white icons on a light
 * screen until the sheet was closed.
 */
@Composable
fun BarsOfWindow() {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window ?: return
    val light = LocalContentColor.current.luminance() <= 0.5f
    LaunchedEffect(window, light) {
        WindowCompat.getInsetsController(window, window.decorView).run {
            isAppearanceLightStatusBars = light
            isAppearanceLightNavigationBars = light
        }
    }
}

/**
 * Sends [sheet] on to halfway where it came all the way up as it opened, and could stand
 * halfway now or within a moment ([OPENING]): what it holds was less than half the screen
 * when it began to come up, and grew after. Drawn up by hand later, it stays up.
 */
@OptIn(ExperimentalMaterial3Api::class)
private suspend fun halfwayAsItOpens(sheet: SheetState) {
    snapshotFlow { sheet.currentValue }.first { it != SheetValue.Hidden }
    if (sheet.currentValue != SheetValue.Expanded) return
    withTimeoutOrNull(OPENING) {
        snapshotFlow { sheet.hasPartiallyExpandedState && sheet.currentValue == SheetValue.Expanded && sheet.targetValue == SheetValue.Expanded }
            .first { it }
    } ?: return
    sheet.partialExpand()
}

/** How long after a sheet came up rows that come late still send it on to halfway, in milliseconds. */
private const val OPENING = 1_000L

/** Material's menu, folded away while the app is locked. */
@Composable
fun DropdownMenu(
    expanded: Boolean,
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    androidx.compose.material3.DropdownMenu(
        expanded = expanded && !appLocked(),
        onDismissRequest = onDismissRequest,
        modifier = modifier,
        content = content,
    )
}
