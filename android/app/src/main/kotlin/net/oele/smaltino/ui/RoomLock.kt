package net.oele.smaltino.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.MutableStateFlow
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.RoomDetailsListener
import net.oele.smaltino.core.Member
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomDetails
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.onMain
import net.oele.smaltino.t

/*
 * Whether a room is end-to-end encrypted, as a browser's address bar shows whether a page's
 * connection is secure: a small lock before the room's name, in the
 * name's colour, open where the room is not encrypted. It is a button: a touch shows a sheet
 * with what that means, as the browser's "Connection is secure", and the way on from there.
 * As the web's RoomLock.tsx and iOS's RoomLock.swift.
 */

/**
 * Whether the line under a room's name begins with "Not encrypted", as a browser says "Not
 * secure" before an address: in a conversation of two and in a room not open to all that are
 * not encrypted. In a public room that is how it is meant: the open lock, and no word.
 */
fun warnsUnencrypted(room: RoomSummary): Boolean =
    room.membership == Membership.JOINED && !room.isEncrypted && (room.isDirect || !room.isPublic)

/** Who in a room is verified, in a line ([text]), and whether that is everyone ([all]). */
class VerifiedLine(val text: String, val all: Boolean)

/**
 * Who in the room is verified: everyone, or how many are not. Nothing while nothing can be said
 * of anyone (on a device that is not verified itself, which cannot vouch for anyone), nor where
 * the user is alone. Someone whose keys are not known is not verified.
 */
fun verifiedLine(members: List<Member>): VerifiedLine? {
    val others = members.filter { !it.isOwn }
    if (others.isEmpty() || others.all { it.verified == null }) return null
    return when (val not = others.count { it.verified != true }) {
        0 -> VerifiedLine(t("Everyone here is verified."), true)
        1 -> VerifiedLine(t("1 person here is not verified."), false)
        else -> VerifiedLine(t("{n} people here are not verified.", "n" to not), false)
    }
}

/** Whether the other one of a conversation of two is verified, kept up to date. */
@Composable
fun otherVerified(client: Client, room: RoomSummary): Boolean {
    if (!room.isDirect || room.directWith == null || room.membership != Membership.JOINED) return false
    return membersOf(client, room.id).any { it.userId == room.directWith && it.verified == true }
}

/**
 * The lock before a room's name, 16 across in the colour of the words around it, and its sheet.
 * Compose takes a touch within 48 dp of it as one on it (Touch.kt), but not one on the name or
 * the line under it ([besideTheLock]); its ripple is 40 wide.
 * [onPeople] and [onSettings] lead on from the sheet: to the room's people, and to its settings,
 * where encryption is switched on (never here: it cannot be undone).
 */
@Composable
fun RoomLock(client: Client, room: RoomSummary, onPeople: () -> Unit, onSettings: () -> Unit) {
    var open by rememberSaveable(room.id) { mutableStateOf(false) }
    val words = if (room.isEncrypted) t("Encrypted") else t("Not encrypted")
    Box(
        Modifier
            .clickable(interactionSource = null, indication = ripple(bounded = false, radius = 20.dp), role = Role.Button) { open = true }
            .semantics { contentDescription = words }
            .testTag("room-lock"),
    ) {
        Icon((if (room.isEncrypted) Drawing.Lock else Drawing.LockOpen).image, contentDescription = null, modifier = Modifier.size(16.dp))
    }
    if (open) {
        LockSheet(
            client,
            room,
            words,
            onDismiss = { open = false },
            onPeople = {
                open = false
                onPeople()
            },
            onSettings = {
                open = false
                onSettings()
            },
        )
    }
}

/**
 * How wide the name and the line under it are at least, in the bar: so that the middle of the
 * title, where a touch on the title as a whole lands (the tests'), is past the lock's reach
 * (60 dp from the title's start, and 16 more) also for a short name. A touch beside a short name
 * is the title's too.
 */
val TITLE_WORDS_LEAST: Dp = 120.dp

/**
 * For the name and the line under it, beside the lock in the bar: a touch on them stays the
 * title's (the room's info), and is not the lock's. Compose takes a touch within 48 dp of
 * something as small as the lock as one on it, over the start of both, unless it falls on
 * something else that is touched itself (Touch.kt); this is such a thing, which does nothing
 * with the touch and leaves it to the title.
 */
fun Modifier.besideTheLock(): Modifier = pointerInput(Unit) {}

/**
 * What the lock means, in a sheet from below (the browser's bubble, as Android has such things):
 * its title, a line on who can read what is said, and for an encrypted room who is verified and
 * the way to its people; for one that is not, the way to its settings where the user may switch
 * encryption on there.
 */
@Composable
private fun LockSheet(client: Client, room: RoomSummary, title: String, onDismiss: () -> Unit, onPeople: () -> Unit, onSettings: () -> Unit) {
    val members = if (room.isEncrypted) membersOf(client, room.id) else emptyList()
    val locked = LocalParentalLock.current
    var mayEncrypt by remember(room.id) { mutableStateOf(false) }
    LaunchedEffect(client, room.id, room.isEncrypted) {
        if (room.isEncrypted) return@LaunchedEffect
        mayEncrypt = try {
            client.roomSettings(room.id).mayEncrypt
        } catch (_: ClientException) {
            false
        }
    }
    // Read here, not in the sheet's own composition, made anew as its window comes: an answer
    // that landed just then was missed there (as in EventSourceDialog, Sources.kt).
    val settingsOffered = mayEncrypt && !locked
    ListSheet(title, onDismiss) {
        Column(Modifier.padding(bottom = Space.l)) {
            Text(
                if (room.isEncrypted) t("Only the people in this room can read its messages.") else t("The server can read these messages."),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = Space.l, end = Space.l, bottom = Space.s).testTag("lock-words"),
            )
            if (room.isEncrypted) {
                verifiedLine(members)?.let { line ->
                    ListRow(
                        line.text,
                        Modifier.testTag("lock-verified"),
                        leading = Leading.Icon(if (line.all) Drawing.Verified else Drawing.Unverified),
                        wrap = true,
                    )
                }
                ListRow(
                    t("People"),
                    Modifier.testTag("lock-people"),
                    leading = Leading.Icon(Drawing.People),
                    trailing = Trailing.Chevron(),
                    onClickLabel = t("Show the people"),
                    onClick = onPeople,
                )
            } else if (settingsOffered) {
                ListRow(
                    t("Security & privacy"),
                    Modifier.testTag("lock-settings"),
                    leading = Leading.Icon(Drawing.Lock),
                    trailing = Trailing.Chevron(),
                    onClickLabel = t("Show who may join and read"),
                    onClick = onSettings,
                )
            }
        }
    }
}

/** The people of a room, for as long as the caller is on screen; empty until they are known. */
@Composable
private fun membersOf(client: Client, roomId: String): List<Member> {
    val known = remember(client, roomId) { MutableStateFlow<List<Member>>(emptyList()) }
    DisposableEffect(client, roomId) {
        val subscription = try {
            client.subscribeRoomDetails(
                roomId,
                object : RoomDetailsListener {
                    override fun onUpdate(details: RoomDetails) = onMain { known.value = details.members }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { subscription?.cancel() }
    }
    val members by known.collectAsStateWithLifecycle()
    return members
}
