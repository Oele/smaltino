package net.oele.smaltino.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import kotlinx.coroutines.launch
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.t

// Room upgrades: a room moved to a newer version, which made a new room in its place. The old
// one leads to the new one, and the new one back to what was said before. As on the web.

/** In place of the box of a room that was replaced: what happened, and the way to the new room. */
@Composable
fun Replaced(client: Client, roomId: String, onOpenRoom: (String) -> Unit) {
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    Banner(
        Tone.Info,
        t("This room has been replaced, and is no longer used. The conversation goes on in the new room."),
        Modifier.testTag("replaced"),
        icon = Drawing.Upgrade,
        actions = listOf(
            BannerAction(
                // (Its words say what goes on while it does.)
                if (busy) t("Joining…") else t("Go to the new room"),
                {
                    busy = true
                    problem = null
                    scope.launch {
                        try {
                            // (A join: to its end, wherever the user goes meanwhile.)
                            onOpenRoom(carriedThrough { client.followUpgrade(roomId) })
                        } catch (e: ClientException) {
                            problem = e.message
                            busy = false
                        }
                    }
                },
                main = true,
                enabled = !busy,
                tag = "follow-upgrade",
            ),
        ),
        problem = problem,
        placement = Placement.Foot,
    )
}

/** Over a room that replaced another: the way back to what was said there. */
@Composable
fun ContinuesBar(onOlder: () -> Unit) {
    Banner(
        Tone.Info,
        t("This room continues an older one."),
        Modifier.testTag("continues"),
        actions = listOf(BannerAction(t("Older messages"), onOlder, main = true, tag = "older-messages")),
    )
}
