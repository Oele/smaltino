package net.oele.smaltino.ui

import net.oele.smaltino.t
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import kotlinx.coroutines.delay
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Person

private val FULL_ID = Regex("^@[^:\\s]+:\\S+$")

/** How many people a search of the server's directory shows. */
private const val FOUND_AT_MOST = 8u

/** How long after the last key the server is asked. */
private const val PAUSE = 250L

/**
 * Someone, in a row of two lines ([ListRow]): their picture, their name, and their address
 * under it; at its end what marks them ([marks]: "You · Admin"), or [trailing]. Where a touch
 * leads to who they are, [about] says so to a screen reader ("About Ada").
 */
@Composable
fun PersonRow(
    client: Client,
    person: Person,
    marks: String? = null,
    modifier: Modifier = Modifier,
    trailing: Trailing = Trailing.None,
    about: Boolean = false,
    onClick: (() -> Unit)? = null,
) {
    val name = person.displayName ?: localpart(person.userId)
    ListRow(
        name,
        modifier,
        supporting = person.userId,
        leading = Leading.Picture(client, person.userId, person.avatarUrl, name),
        trailing = marks?.let { Trailing.Meta(it) } ?: trailing,
        density = RowDensity.TwoLine,
        onClickLabel = if (about) t("About {sender}", "sender" to name) else null,
        onClick = onClick,
    )
}

/**
 * A field for finding someone: type a name to search the server's directory, or a full
 * Matrix ID (@name:server) to look that exact person up.
 */
@Composable
fun PeoplePicker(
    client: Client,
    label: String,
    exclude: Set<String> = emptySet(),
    /** Whether the field is the one to write in when it comes on screen. */
    focus: Boolean = true,
    /** The sender filter can also search the account's own profile, which the directory omits. */
    ownProfile: Person? = null,
    onPick: (Person) -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    val text = query.trim()
    val enoughText = text.length >= 2
    val exact = FULL_ID.matches(text)
    val ownMatch = ownProfile?.takeIf { person ->
        enoughText && person.userId !in exclude &&
            (person.userId.contains(text, ignoreCase = true) || person.displayName?.contains(text, ignoreCase = true) == true)
    }
    var people by remember(client, text) { mutableStateOf<List<Person>?>(null) }
    var failed by remember(client, text) { mutableStateOf(false) }

    // Asked a moment after the last key; typing on drops the question that was on its way.
    LaunchedEffect(client, text) {
        if (!enoughText) return@LaunchedEffect
        delay(PAUSE)
        try {
            people = if (exact) listOfNotNull(client.findPerson(text)) else client.searchPeople(text.removePrefix("@"), FOUND_AT_MOST)
        } catch (_: ClientException) {
            failed = true
        }
    }
    val status = when {
        !enoughText -> null
        failed -> t("The search failed. Try again.")
        people == null -> t("Searching…")
        !people.isNullOrEmpty() || ownMatch != null -> null
        exact -> t("Nobody has that address.")
        else -> t("Nobody found. Try their full address, like @name:server.")
    }
    val rows = listOfNotNull(ownMatch) + people.orEmpty().filterNot { it.userId in exclude || it.userId == ownMatch?.userId }

    Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
        // A question with an answer to look up, not a search: a field with a label, and no cross.
        TextInput(
            query,
            { query = it },
            Modifier.fillMaxWidth().testTag("people").then(if (focus) Modifier.focusedAtOnce() else Modifier),
            label = label,
            placeholder = t("Name or @user:server"),
            keyboard = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false),
        )
        // What the search found: nobody (heard as it comes), or that it failed.
        status?.let {
            if (failed) {
                ErrorText(it)
            } else {
                Text(
                    it,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        }
        // (In a dialog or on a page of fields: the rows reach out over its padding.)
        Column {
            for (person in rows) {
                PersonRow(client, person, modifier = Modifier.outset()) {
                    onPick(person)
                    query = ""
                }
            }
        }
    }
}
