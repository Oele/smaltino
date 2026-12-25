package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/*
 * The buttons at the end of the bar over a conversation (Room.kt): what is pinned, the call,
 * the search. At an accessibility size of text (LargeText.kt) the bar is one
 * row, as at the usual sizes (the owner's choice, 2026-12-11; as the web's RoomView.tsx and
 * iOS's RoomBarButtons.swift have it): the way back, the room's picture, its name on one line,
 * and "More" in the place of these, a menu that holds them, in their order, and the room's info
 * after them, apart. A narrow DM can also put some or all of its actions under More. The
 * room's name always leads to its info.
 */

/**
 * One button of the bar over a conversation: [drawing] and [label], [tag] for the tests, as a
 * button ([buttonTag], where it has one) and as an item of the menu ("room-more-[tag]").
 */
internal class BarAction(
    val drawing: Drawing,
    val label: String,
    val tag: String,
    val buttonTag: String? = null,
    val onClick: () -> Unit,
)

/**
 * The bar's [actions]: as buttons, or, where [large] (an accessibility size of text), as one
 * "More" whose menu holds them and, apart after them, the room's info ([info], for those in the
 * room).
 */
@Composable
internal fun RoomBarActions(actions: List<BarAction>, large: Boolean, width: Dp, info: (() -> Unit)?) {
    // Keep the DM buttons together. Reserve room for Back, picture, lock and name, putting
    // the other actions under More first. On the smallest bars both calls go there too.
    val calls = actions.filter { it.tag == "voice-call" || it.tag == "video-call" }
    val space = width - 192.dp
    val buttons = when {
        large -> emptyList()
        calls.isEmpty() || space >= 48.dp * actions.size -> actions
        space >= 48.dp * (calls.size + 1) -> calls
        else -> emptyList()
    }
    for (action in buttons) {
        // (Each by what it is, not by its place: a press begun on one that goes, as "Video call"
        // does once a call is under way, is not that of the button that takes its place.)
        key(action.tag) {
            DrawnButton(
                action.drawing,
                action.label,
                onClick = action.onClick,
                modifier = action.buttonTag?.let { Modifier.testTag(it) } ?: Modifier,
            )
        }
    }
    val menu = actions - buttons.toSet()
    if (menu.isEmpty() && (!large || info == null)) return
    var open by remember { mutableStateOf(false) }
    val more = t("More")
    Box {
        DrawnButton(Drawing.More, more, onClick = { open = true }, modifier = Modifier.testTag("room-more"))
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            modifier = Modifier.semantics { paneTitle = more }.testTag("room-more-menu"),
        ) {
            for (action in menu) {
                BarEntry(action.label, action.tag, action.drawing) {
                    open = false
                    action.onClick()
                }
            }
            if (info != null) {
                if (menu.isNotEmpty()) HorizontalDivider()
                BarEntry(t("Room info"), "info", Drawing.Info) {
                    open = false
                    info()
                }
            }
        }
    }
}

/** One item of the bar's menu: Material's menu item, its drawing at 24 as a list row's is. */
@Composable
private fun BarEntry(text: String, tag: String, drawing: Drawing, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(text) },
        leadingIcon = {
            Icon(drawing.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(ICON))
        },
        onClick = onClick,
        modifier = Modifier.testTag("room-more-$tag"),
    )
}

/** A drawing in a menu: as large as a list row's. */
private val ICON = 24.dp
