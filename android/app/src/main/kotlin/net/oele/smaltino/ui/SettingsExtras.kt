package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Person
import net.oele.smaltino.t
import org.json.JSONObject

/*
 * Three things the account's screen has that Element has under its settings, the same on the
 * web (IgnoredPeople.tsx, Licences.tsx) and iOS: the people one ignores, each to be let go
 * again; and under About, the privacy policy and the open-source licences of what the app
 * holds that others made.
 */

/** The project's privacy policy, under About, as on the web and iOS. */
const val PRIVACY_PAGE = "https://smaltino.org/privacy/"

/** Where the source code is, with the full texts of the licences (NOTICE). */
const val SOURCE_PAGE = "https://github.com/Oele/smaltino"

/** The way to the people the user ignores, among the privacy settings: a row that opens them. */
@Composable
internal fun IgnoredPeopleRow(client: Client) {
    var open by remember { mutableStateOf(false) }
    ListRow(
        t("Ignored people"),
        Modifier.outset().testTag("ignored-people"),
        leading = Leading.Icon(Drawing.Account),
        trailing = Trailing.Chevron(),
    ) { open = true }
    if (open) IgnoredPeoplePage(client) { open = false }
}

/**
 * Who the user ignores (the account's `m.ignored_user_list`), by name and Matrix ID, each with
 * a way to stop ignoring them: read when it opens and again after each one is let go (the core
 * waits for the change to come back before it answers, so the list asked then holds it).
 */
@Composable
private fun IgnoredPeoplePage(client: Client, onClose: () -> Unit) {
    var people by remember { mutableStateOf<List<Person>?>(null) }
    var busy by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(client) {
        try {
            people = client.ignoredPeople()
        } catch (e: ClientException) {
            problem = e.message
        }
    }
    fun stopIgnoring(userId: String) {
        busy = userId
        problem = null
        scope.launch {
            try {
                client.setIgnored(userId, false)
                people = client.ignoredPeople()
            } catch (e: ClientException) {
                problem = e.message
            } finally {
                busy = null
            }
        }
    }
    // Read here, not in the page's own composition, made anew as its window comes: an answer
    // that landed just then was missed there (as in EventSourceDialog, Sources.kt).
    val known = people
    val failed = problem
    Page(t("Ignored people"), "ignored-page", onClose) {
        item {
            Text(
                t("You do not see what the people you ignore write, and they cannot invite you. They are not told."),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = Space.l, vertical = Space.s),
            )
        }
        failed?.let { item { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true) } }
        when {
            known == null -> if (failed == null) item { LoadingRows(RowShape.TwoLine, 2, t("Loading people…")) }
            known.isEmpty() -> item { EmptyState(t("You are not ignoring anyone."), Modifier.padding(horizontal = Space.l).testTag("ignored-none")) }
            else -> items(known, key = { it.userId }) { person ->
                val name = person.displayName ?: person.userId
                ListRow(
                    name,
                    Modifier.testTag("ignored ${person.userId}"),
                    supporting = person.userId.takeIf { person.displayName != null },
                    leading = Leading.Picture(client, person.userId, person.avatarUrl, name),
                    trailing = Trailing.Control {
                        TextButton(
                            enabled = busy == null,
                            onClick = { stopIgnoring(person.userId) },
                            modifier = Modifier
                                .testTag("unignore ${person.userId}")
                                .semantics { contentDescription = t("Stop ignoring {name}", "name" to name) },
                        ) { Text(t("Stop ignoring")) }
                    },
                )
            }
        }
    }
}

/** One part of what the app holds that others made. */
private class LicencedPart(val name: String, val version: String, val licence: String)

/**
 * What the app holds that others made, as scripts/licences.py lists it when the app is built
 * (scripts/build-android.sh: assets/licences.json): the core's Rust crates, the app's own
 * libraries, and fonts, emoji and pictures.
 */
private fun licencedParts(json: String): List<Pair<String, List<LicencedPart>>> {
    val listed = JSONObject(json)
    return listOf("core", "libraries", "material").map { group ->
        val parts = listed.getJSONArray(group)
        group to (0 until parts.length()).map { at ->
            val part = parts.getJSONObject(at)
            LicencedPart(part.getString("name"), part.getString("version"), part.getString("licence"))
        }
    }
}

/** The way to the open-source licences, under About: a row that opens them. */
@Composable
internal fun LicencesRow() {
    var open by remember { mutableStateOf(false) }
    ListRow(
        t("Open-source licences"),
        Modifier.outset().testTag("about-licences"),
        leading = Leading.Icon(Drawing.File),
        trailing = Trailing.Chevron(),
    ) { open = true }
    if (open) LicencesPage { open = false }
}

/**
 * The open-source licences: that Smaltino is open source and under which licence, the way to
 * its source code (where the full texts are), and each part the app holds that others made,
 * with its version and licence, in three groups.
 */
@Composable
private fun LicencesPage(onClose: () -> Unit) {
    val context = LocalContext.current
    var groups by remember { mutableStateOf<List<Pair<String, List<LicencedPart>>>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        try {
            groups = withContext(Dispatchers.IO) {
                licencedParts(context.assets.open("licences.json").bufferedReader().use { it.readText() })
            }
        } catch (e: Exception) {
            problem = e.message ?: e.toString()
        }
    }
    val titles = mapOf("core" to t("The core (Rust)"), "libraries" to t("Libraries of the app"), "material" to t("Fonts, emoji and pictures"))
    // Read here, not in the page's own composition (see IgnoredPeoplePage).
    val listed = groups
    val failed = problem
    Page(t("Open-source licences"), "licences-page", onClose) {
        item {
            Column(Modifier.padding(horizontal = Space.l)) {
                Text(
                    t("Smaltino is open source, under the Apache License 2.0. It is built with the work of others: what the app holds of it is listed here, each part with the licence it comes under. Their full texts come with the source code."),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = Space.s),
                )
                LinkFact(Drawing.Code, t("Source code"), "github.com/Oele/smaltino", SOURCE_PAGE, "licences-source")
            }
        }
        failed?.let { item { ErrorText(it, Modifier.padding(horizontal = Space.l)) } }
        for ((group, parts) in listed.orEmpty()) {
            item(key = "header $group") {
                SectionHeader(titles.getValue(group), Modifier.padding(horizontal = Space.l), count = parts.size, tone = HeaderTone.Primary)
            }
            items(parts, key = { "$group ${it.name} ${it.version}" }) { part ->
                ListRow(
                    part.name,
                    Modifier.testTag("licence ${part.name}"),
                    supporting = listOf(part.version, part.licence).filter { it.isNotEmpty() }.joinToString(" · "),
                    wrap = true,
                )
            }
        }
    }
}

/** A page over the account's screen, as Material's full-screen dialog: a cross that closes it, its title, and a list. */
@Composable
private fun Page(title: String, tag: String, onClose: () -> Unit, content: androidx.compose.foundation.lazy.LazyListScope.() -> Unit) {
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize().testTag(tag), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize().systemBarsPadding()) {
                FullScreenDialogHeader(title, t("Close"), onClose)
                LazyColumn(Modifier.weight(1f).fillMaxWidth().testTag("$tag-list"), contentPadding = PaddingValues(bottom = Space.l), content = content)
            }
        }
    }
}
