package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import net.oele.smaltino.carriedThrough
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.RoomDetailsListener
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.Role
import net.oele.smaltino.core.RoomDetails
import net.oele.smaltino.core.Standing
import net.oele.smaltino.onMain
import net.oele.smaltino.t

/**
 * What a person's menu in a conversation does beyond the core's calls, which the room
 * provides: show them in the sheet about them (with a question asked there at once for
 * "remove", "ban" or "report", which are asked about first), and do something that may fail
 * in a scope that outlives the menu and the message it was opened from, saying there what
 * went wrong.
 */
class PersonWays(
    val show: (userId: String, ask: String?) -> Unit,
    val run: (suspend () -> Unit) -> Unit,
    val openRoom: (String) -> Unit,
    val onVerifying: () -> Unit,
    /** Whether the room is a conversation of two, which "Message" would only open again. */
    val roomIsDirect: Boolean,
)

val LocalPersonWays = compositionLocalOf<PersonWays?> { null }

/**
 * Names someone in the box to write in, by their Matrix ID and the name they go by: there
 * only where there is a box under the messages.
 */
val LocalMention = compositionLocalOf<((String, String) -> Unit)?> { null }

/**
 * Someone's menu, after a long press on their name or picture beside a message: what the
 * sheet about them offers, in its order, as on the web and on iOS. Each is done at once, but
 * taking them out of the room, banning them and reporting them, which are asked about first:
 * those open the sheet with the question asked there. It opens once the room has said what
 * the user may do about them, or after a moment without.
 */
@Composable
fun PersonMenu(client: Client, roomId: String, userId: String, name: String, expanded: Boolean, onDismiss: () -> Unit) {
    val ways = LocalPersonWays.current ?: return
    val mention = LocalMention.current
    // What the room says of them, asked for while the menu is wanted.
    val arriving = remember(client, roomId) { MutableStateFlow<RoomDetails?>(null) }
    val details by arriving.collectAsStateWithLifecycle()
    DisposableEffect(client, roomId, expanded) {
        val subscription = if (!expanded) {
            null
        } else {
            try {
                client.subscribeRoomDetails(
                    roomId,
                    object : RoomDetailsListener {
                        override fun onUpdate(details: RoomDetails) = onMain { arriving.value = details }
                    },
                )
            } catch (_: ClientException) {
                null
            }
        }
        onDispose { subscription?.cancel() }
    }
    // (A failure stands for "could not be asked".)
    val standing by produceState<Result<Standing>?>(null, client, roomId, userId, expanded) {
        value = null
        if (expanded) {
            value = try {
                Result.success(client.standing(roomId, userId))
            } catch (e: ClientException) {
                Result.failure(e)
            }
        }
    }
    val mayGiveRoles by produceState<Boolean?>(null, client, roomId, expanded) {
        if (expanded) {
            value = try {
                client.roomSettings(roomId).maySetLevels
            } catch (_: ClientException) {
                false
            }
        }
    }
    var waited by remember { mutableStateOf(false) }
    LaunchedEffect(expanded) {
        waited = false
        if (expanded) {
            delay(1500)
            waited = true
        }
    }
    val ready = waited || (details != null && standing != null && mayGiveRoles != null)
    val member = details?.members?.find { it.userId == userId }
    val now = standing?.getOrNull()
    val isOwn = userId == client.userId()
    val invited = member?.membership == Membership.INVITED
    val label = t("Actions for {name}", "name" to name)
    // Read here, not in the menu's own composition, made anew as its window comes: an answer
    // that landed just then (where the menu no longer waited for it) was missed there (as in
    // EventSourceDialog, Sources.kt).
    val givesRoles = mayGiveRoles == true
    // Each thing chosen puts the menu away first.
    val entry: @Composable (String, String, Drawing?, Boolean, Boolean?, () -> Unit) -> Unit = { text, tag, drawing, danger, chosen, onClick ->
        PersonEntry(text, tag, drawing, danger, chosen) {
            onDismiss()
            onClick()
        }
    }
    DropdownMenu(
        expanded = expanded && ready,
        onDismissRequest = onDismiss,
        modifier = Modifier.semantics { paneTitle = label }.testTag("person-menu"),
    ) {
        entry(t("About {name}", "name" to name), "about", Drawing.Account, false, null) { ways.show(userId, null) }
        if (!isOwn && mention != null) {
            entry(t("Mention"), "mention", Drawing.Edit, false, null) { mention(userId, member?.displayName ?: name) }
        }
        // In a conversation between two, this is that conversation already.
        if (!isOwn && !(ways.roomIsDirect && member?.membership == Membership.JOINED)) {
            entry(t("Message"), "message", Drawing.Send, false, null) { ways.run { ways.openRoom(carriedThrough { client.startDirectChat(userId) }) } }
        }
        // Someone whose keys are known and who has not been verified yet.
        if (member?.verified == false && !isOwn && !invited) {
            entry(t("Verify"), "verify", Drawing.Verified, false, null) {
                ways.run {
                    client.requestVerificationOfPerson(userId)
                    ways.onVerifying()
                }
            }
        }
        // The trout, as mIRC had it, for someone who is in this room to feel it.
        if (!isOwn && member != null && !invited) {
            entry(t("Slap"), "slap", Drawing.Emoji, false, null) { ways.run { client.slap(roomId, userId) } }
        }
        // Their role, for those who may give roles: not one's own, and not the creator's.
        if (member != null && !isOwn && !invited && member.role != Role.CREATOR && givesRoles) {
            HorizontalDivider()
            for ((role, word) in listOf(Role.MEMBER to t("Member"), Role.MODERATOR to t("Moderator"), Role.ADMIN to t("Admin"))) {
                entry(word, "role-${role.name.lowercase()}", null, false, member.role == role) {
                    if (member.role != role) ways.run { client.setRole(roomId, userId, role) }
                }
            }
        }
        val removable = member?.removable == true
        if (removable || now?.canBan == true || now?.canUnban == true || !isOwn) HorizontalDivider()
        if (removable) {
            entry(if (invited) t("Take back invitation") else t("Remove from room"), "remove", Drawing.Leave, true, null) { ways.show(userId, "remove") }
        }
        // Also for someone who has left: banned, they cannot come back.
        if (now?.canBan == true) entry(t("Ban from room"), "ban", Drawing.Lock, true, null) { ways.show(userId, "ban") }
        if (now?.canUnban == true) entry(t("Unban"), "unban", Drawing.Lock, false, null) { ways.run { client.unbanMember(roomId, userId) } }
        // Nothing they write is shown any more, in any room; they are not told.
        if (!isOwn && now != null) {
            val ignored = now.ignored
            entry(if (ignored) t("Stop ignoring") else t("Ignore"), "ignore", Drawing.Minus, false, null) {
                ways.run { client.setIgnored(userId, !ignored) }
            }
        }
        // To those who run the server, with why: asked in the sheet, as there. Red, as every
        // "Report" is.
        if (!isOwn) entry(t("Report"), "report", Drawing.Report, true, null) { ways.show(userId, "report") }
    }
}

/**
 * One thing a person's menu offers; `chosen` for one of several of which one holds. Material's
 * menu item (48 dp, as Material's menus have their items), its drawing at 24 as a list row's
 * is; one of several is ticked where the others have their drawing, and the rest have room
 * left there, so that the words of all of them line up.
 */
@Composable
private fun PersonEntry(text: String, tag: String, drawing: Drawing?, danger: Boolean, chosen: Boolean?, onClick: () -> Unit) {
    val colour = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface
    DropdownMenuItem(
        text = { Text(text, color = colour) },
        leadingIcon = {
            when {
                drawing != null -> Icon(drawing.image, contentDescription = null, tint = if (danger) colour else MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(ICON))
                chosen == true -> Icon(Drawing.Save.image, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(ICON))
                else -> Spacer(Modifier.size(ICON))
            }
        },
        onClick = onClick,
        modifier = Modifier.testTag("person-menu-$tag").then(if (chosen != null) Modifier.semantics { selected = chosen } else Modifier),
    )
}

/** A drawing in a menu: as large as a list row's. */
private val ICON = 24.dp
