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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/*
 * The buttons at the end of the bar over a conversation (Room.kt): what is pinned, the call,
 * the reading view, the search. At an accessibility size of text (LargeText.kt) the bar is one
 * row, as at the usual sizes (the owner's choice, 2026-12-11; as the web's RoomView.tsx and
 * iOS's RoomBarButtons.swift have it): the way back, the room's picture, its name on one line,
 * and "More" in the place of these, a menu that holds them, in their order, and the room's info
 * after them, apart. Below those sizes they stand in the bar as buttons, and the room's info is
 * behind the room's name (as it is at those sizes too).
 */

/**
 * One button of the bar over a conversation: [drawing] and [label], [selected] where it is on
 * or off (the reading view), [tag] for the tests, as a button ([buttonTag], where it has one)
 * and as an item of the menu ("room-more-[tag]").
 */
internal class BarAction(
    val drawing: Drawing,
    val label: String,
    val tag: String,
    val buttonTag: String? = null,
    val selected: Boolean? = null,
    val onClick: () -> Unit,
)

/**
 * The bar's [actions]: as buttons, or, where [large] (an accessibility size of text), as one
 * "More" whose menu holds them and, apart after them, the room's info ([info], for those in the
 * room).
 */
@Composable
internal fun RoomBarActions(actions: List<BarAction>, large: Boolean, info: (() -> Unit)?) {
    if (!large) {
        for (action in actions) {
            DrawnButton(
                action.drawing,
                action.label,
                onClick = action.onClick,
                selected = action.selected,
                modifier = action.buttonTag?.let { Modifier.testTag(it) } ?: Modifier,
            )
        }
        return
    }
    if (actions.isEmpty() && info == null) return
    var open by remember { mutableStateOf(false) }
    val more = t("More")
    Box {
        DrawnButton(Drawing.More, more, onClick = { open = true }, modifier = Modifier.testTag("room-more"))
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            modifier = Modifier.semantics { paneTitle = more }.testTag("room-more-menu"),
        ) {
            for (action in actions) {
                BarEntry(action.label, action.tag, action.drawing, action.selected) {
                    open = false
                    action.onClick()
                }
            }
            if (info != null) {
                if (actions.isNotEmpty()) HorizontalDivider()
                BarEntry(t("Room info"), "info", Drawing.Info, null) {
                    open = false
                    info()
                }
            }
        }
    }
}

/**
 * One item of the bar's menu: Material's menu item, its drawing at 24 as a list row's is; one
 * that is on or off ([on]: the reading view) is a box to tick to a screen reader, ticked where
 * it is on, in the place of its drawing, as a chosen one is in a person's menu (PersonMenu.kt).
 */
@Composable
private fun BarEntry(text: String, tag: String, drawing: Drawing, on: Boolean?, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(text) },
        leadingIcon = {
            if (on == true) {
                Icon(Drawing.Save.image, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(ICON))
            } else {
                Icon(drawing.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(ICON))
            }
        },
        onClick = onClick,
        modifier = Modifier.testTag("room-more-$tag").then(
            if (on != null) {
                Modifier.semantics {
                    role = Role.Checkbox
                    toggleableState = ToggleableState(on)
                }
            } else {
                Modifier
            },
        ),
    )
}

/** A drawing in a menu: as large as a list row's. */
private val ICON = 24.dp
