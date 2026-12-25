package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Person
import net.oele.smaltino.t

/**
 * Someone a link leads to (`matrix:u/…`, `https://matrix.to/#/@…`), from outside a
 * conversation they are in: who they are, as their server tells, and the way to write to
 * them, in the conversation of two with them (found, or begun). Laid out as the room a link
 * leads to is (RoomPreviewCard). As on the web (LinkedPerson.tsx) and iOS (OutsideLinks.swift).
 */
@Composable
fun LinkedPerson(client: Client, userId: String, onDismiss: () -> Unit, onOpenRoom: (String) -> Unit) {
    // Null while it is asked; a failure where nobody has that address.
    val found by produceState<Result<Person?>?>(null, client, userId) {
        value = try {
            Result.success(client.findPerson(userId))
        } catch (e: ClientException) {
            Result.failure(e)
        }
    }
    val person = found?.getOrNull()
    val nobody = found != null && person == null
    val name = person?.displayName?.takeIf { it.isNotBlank() } ?: localpart(userId)
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    // (Writing to oneself is not a conversation of two.)
    val writable = person != null && userId != client.userId()
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag("linked-person"),
        title = { Text(name) },
        text = {
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                val picture = @Composable { Avatar(client, userId, person?.avatarUrl, name, 72.dp) }
                if (person != null) PersonLinkRow(userId, { !busy }, picture) else picture()
                Text(
                    userId,
                    Modifier.testTag("linked-person-id"),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
                if (found == null) LoadingInline()
                if (nobody) ErrorText(t("Nobody has that address."))
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            if (writable) {
                TextButton(
                    enabled = !busy,
                    modifier = Modifier.testTag("linked-person-message"),
                    onClick = {
                        busy = true
                        problem = null
                        scope.launch {
                            try {
                                val room = client.startDirectChat(userId)
                                onDismiss()
                                onOpenRoom(room)
                            } catch (e: ClientException) {
                                busy = false
                                problem = e.message ?: t("That did not work.")
                            }
                        }
                    },
                ) { Text(t("Message")) }
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Close")) } },
    )
}
