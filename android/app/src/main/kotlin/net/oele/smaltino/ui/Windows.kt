package net.oele.smaltino.ui

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SheetState
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.window.DialogProperties
import net.oele.smaltino.AppLock

// What the app shows in windows of their own, over its window: dialogs, sheets from below,
// menus. Android draws those over the app's own window, and so over the app lock too, which
// is drawn inside that: a picture or a message's actions stayed there, readable and
// touchable, beside the code. These stand in for Material's of the same names (each file
// of the app takes them by not importing Material's), and show nothing while the app is
// locked. Whoever opened one keeps it open, so it is back as it was once the code is given.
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

/** Compose's Dialog, while the app is not locked. */
@Composable
fun Dialog(onDismissRequest: () -> Unit, properties: DialogProperties = DialogProperties(), content: @Composable () -> Unit) {
    if (appLocked()) return
    androidx.compose.ui.window.Dialog(onDismissRequest, properties, content)
}

/**
 * Short sheets fit their contents. Taller ones open halfway, with Material's handle
 * to expand or collapse them. Keep the pane title on the moving content so its
 * accessibility bounds follow the sheet when dragged.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ModalBottomSheet(
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    sheetState: SheetState = rememberModalBottomSheetState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    if (appLocked()) return
    androidx.compose.material3.ModalBottomSheet(
        onDismissRequest = onDismissRequest,
        modifier = modifier,
        sheetState = sheetState,
        content = content,
    )
}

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
