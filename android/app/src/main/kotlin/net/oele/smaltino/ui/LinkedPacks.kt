package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.Access
import net.oele.smaltino.core.LinkedPacks
import net.oele.smaltino.t

/** How many of a pack's pictures are shown to choose by. */
private const val PICTURES_SHOWN = 8

/**
 * Packs of another room, by the link to it, to have in every room: the link shows the room and
 * its packs first, and nothing is added or joined before the user says so. Packs can only be
 * had from a room one is in: where the user is not, it is said that adding them joins the
 * room, and what that means; where they are not shown to those outside, joining comes first
 * and the packs are chosen after it. As the web's LinkedPacks.tsx and iOS's LinkedPacks.swift.
 */
@Composable
internal fun AddLinkedPacks(client: Client, onAdded: () -> Unit, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val join = rememberRoomJoin()
    var link by rememberSaveable { mutableStateOf("") }
    var found by remember { mutableStateOf<LinkedPacks?>(null) }
    // The packs not wanted, by key: all of them are taken unless said otherwise.
    var without by remember { mutableStateOf(emptySet<String>()) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun attempt(what: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            val failed = try {
                what()
                null
            } catch (e: ClientException) {
                errorWords(e)
            }
            backOnMain {
                problem = failed
                busy = false
            }
        }
    }
    fun look() = attempt {
        val seen = client.packsBehind(link)
        backOnMain {
            without = emptySet()
            found = seen
        }
    }
    fun add(roomId: String, keys: List<String>) = attempt {
        client.addPacks(roomId, keys)
        backOnMain { onAdded() }
    }
    val waiting = busy || join.joining
    val seen = found
    if (seen == null) {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(t("Add packs from a link")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    TextInput(
                        link,
                        { link = it },
                        Modifier.fillMaxWidth().testTag("packs-link").focusedAtOnce(),
                        label = t("Link to a room"),
                        supporting = t("You see the room and its packs first. Nothing is added or joined yet."),
                        keyboard = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None,
                            autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Uri,
                        ),
                    )
                    if (busy) LoadingInline(words = t("Looking the room up…"))
                    problem?.let { ErrorText(it) }
                }
            },
            confirmButton = {
                TextButton(onClick = ::look, enabled = link.isNotBlank() && !waiting, modifier = Modifier.testTag("packs-look")) {
                    Text(t("Show packs"))
                }
            },
            dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
        )
        return
    }
    val packs = seen.packs
    val chosen = packs.orEmpty().filter { !it.everywhere && it.key !in without }.map { it.key }
    val outside = !seen.room.joined
    val address = seen.address
    val mayJoin = outside && address != null && seen.room.access != Access.INVITED && seen.room.access != Access.ASKING
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("Add packs from a link")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                RoomSeen(client, seen.room)
                if (packs?.isEmpty() == true) Text(t("This room has no emoji or stickers of its own."))
                if (!packs.isNullOrEmpty()) {
                    SectionHeader(t("Use in every room"), Modifier.outset(), tone = HeaderTone.Primary)
                    for (pack in packs) {
                        ListRow(
                            pack.name,
                            Modifier.outset().testTag("linked-pack"),
                            supporting = if (pack.everywhere) t("You have this pack in every room already.") else packAbout(pack),
                            leading = Leading.Check(pack.everywhere || pack.key !in without) { on ->
                                without = if (on) without - pack.key else without + pack.key
                            },
                            enabled = !pack.everywhere && !waiting,
                            wrap = true,
                        )
                        FlowRow(
                            Modifier.padding(start = Space.xl, bottom = Space.s).clearAndSetSemantics {},
                            horizontalArrangement = Arrangement.spacedBy(Space.xs),
                        ) {
                            for (image in pack.images.take(PICTURES_SHOWN)) PackPicture(client, image, Modifier.size(32.dp))
                        }
                    }
                }
                if (outside && packs?.isEmpty() != true) {
                    Text(
                        when {
                            !mayJoin -> t("Its packs can only be used by people in the room.")
                            packs != null -> t("You are not in this room. Adding its packs joins it first: the people there can see that you are in it.")
                            else -> t("The packs are shown only to people in the room. If you join, the people there can see that you are in it.")
                        },
                        Modifier.testTag("packs-joining"),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                if (join.joining) LoadingView(words = t("Joining…"))
                JoiningLong(join)
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            if (!outside && !packs.isNullOrEmpty()) {
                TextButton(
                    onClick = { add(seen.room.id, chosen) },
                    enabled = !waiting && chosen.isNotEmpty(),
                    modifier = Modifier.testTag("packs-add"),
                ) { Text(t("Add")) }
            }
            if (mayJoin && address != null && packs?.isEmpty() != true) {
                TextButton(
                    onClick = {
                        problem = null
                        join.join(
                            seen.room.name ?: address,
                            ask = { client.join(address) },
                            onFailed = { problem = it },
                            // Chosen already: added now. Not to be seen from outside: shown now, to choose from.
                            onJoined = { if (packs != null) add(it, chosen) else look() },
                        )
                    },
                    enabled = !waiting && (packs == null || chosen.isNotEmpty()),
                    modifier = Modifier.testTag("packs-join"),
                ) { Text(if (packs != null) t("Join and add") else t("Join and show packs")) }
            }
        },
        dismissButton = {
            Row {
                if (!waiting) {
                    TextButton(
                        onClick = {
                            found = null
                            problem = null
                        },
                    ) { Text(t("Another link")) }
                }
                TextButton(onClick = onDismiss) { Text(if (join.joining) t("Close") else t("Cancel")) }
            }
        },
    )
}
