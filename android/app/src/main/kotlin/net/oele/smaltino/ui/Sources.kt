package net.oele.smaltino.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.AccountDataSource
import net.oele.smaltino.core.EventSource
import net.oele.smaltino.core.RoomSources
import net.oele.smaltino.core.StateSource
import net.oele.smaltino.t

// Developer mode, as Element has its /devtools: read-only. With it on,
// what can be done with a message offers "View source", and a room's info "Developer tools":
// what a message and a room are made of, as JSON, to read and to copy. What each holds is the
// core's to say (sources.rs); the same on the web (Sources.tsx) and iOS (Sources.swift), in
// the same words.

/** Whether developer mode is on: kept on this device, off unless switched on in the settings. */
object Developer {
    private fun kept(context: Context) = context.getSharedPreferences("developer", Context.MODE_PRIVATE)

    var on by mutableStateOf(false)
        private set

    /** Reads what was chosen before; called once, when the app starts. */
    fun load(context: Context) {
        on = kept(context).getBoolean("on", false)
    }

    fun choose(context: Context, on: Boolean) {
        this.on = on
        kept(context).edit().putBoolean("on", on).apply()
    }
}

/** In the settings: the switch for developer mode, with what it adds. */
@Composable
internal fun DeveloperSetting() {
    val context = LocalContext.current
    Setting(
        t("Developer mode"),
        t("Adds View source to what can be done with a message, and Developer tools to a room's info: the events as the server sent them, to read and to copy. Nothing is changed there."),
        Developer.on,
        "developer-mode",
    ) { Developer.choose(context, it) }
}

/** What is known, as the settings' facts are: what it is, its value under it, which can be selected and copied. */
@Composable
private fun SourceFact(label: String, value: String, modifier: Modifier = Modifier) {
    SelectionContainer {
        ListRow(label, modifier, supporting = value, wrap = true)
    }
}

/**
 * A block of JSON as it came: in letters of one width, its lines kept and broken at the
 * block's edge, selectable, on a ground of its own; what it is and the way to copy it over it.
 * Known to tests as [tag] (its words as "[tag]-json", its button as "[tag]-copy").
 */
@Composable
private fun SourceBlock(label: String?, json: String, tag: String) {
    val context = LocalContext.current
    var copied by remember(json) { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().testTag(tag), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            if (label != null) {
                Text(
                    label,
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f).semantics { heading() },
                )
            } else {
                Spacer(Modifier.weight(1f))
            }
            TextButton(
                onClick = {
                    context.getSystemService(ClipboardManager::class.java)
                        ?.setPrimaryClip(ClipData.newPlainText(label ?: "JSON", json))
                    copied = true
                },
                modifier = Modifier.testTag("$tag-copy"),
            ) {
                Icon(Drawing.Copy.image, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(Space.s))
                Text(if (copied) t("Copied") else t("Copy"))
            }
        }
        SelectionContainer {
            Text(
                json,
                fontFamily = FontFamily.Monospace,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(Radius.s))
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest)
                    .padding(Space.m)
                    .testTag("$tag-json"),
            )
        }
    }
}

/**
 * A dialog that fills the screen, as Material has one: the shared bar with "Close" (nothing
 * is lost here) and the title, and under it what it shows, scrolled as a page. Known to tests
 * as [tag], what it shows as "[tag]-page".
 */
@Composable
private fun FullScreen(title: String, onDismiss: () -> Unit, tag: String, content: @Composable ColumnScope.() -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize().semantics { paneTitle = title }.testTag(tag), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize().safeDrawingPadding()) {
                FullScreenDialogHeader(title, t("Close"), onDismiss)
                Column(
                    Modifier
                        .fillMaxWidth()
                        .weight(1f)
                        .verticalScroll(rememberScrollState())
                        .padding(start = Space.l, end = Space.l, bottom = Space.l)
                        .testTag("$tag-page"),
                    verticalArrangement = Arrangement.spacedBy(Space.m),
                    content = content,
                )
            }
        }
    }
}

/**
 * A message's source, from "View source" among what can be done with it: its event ID, who
 * sent it and the room's ID, then the event as the server sent it, and for an encrypted one
 * that this device could read, the event as decrypted.
 */
@Composable
fun EventSourceDialog(source: suspend () -> EventSource, onDismiss: () -> Unit) {
    var found by remember { mutableStateOf<EventSource?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        try {
            found = source()
        } catch (e: ClientException) {
            problem = e.message
        }
    }
    // Read here, in the composition that asked, not in the dialog's own, which is composed
    // anew as its window comes. An answer that landed just then was missed there, and the page
    // stayed "Loading" with the source already in (SourcesTest on Synapse, about one run in
    // five, where the tests write the answer from the core's thread).
    val shown = found
    val failed = problem
    FullScreen(t("View source"), onDismiss, "event-source") {
        failed?.let { ErrorText(it, urgent = true) }
        if (shown == null) {
            if (failed == null) LoadingView()
            return@FullScreen
        }
        Column(Modifier.outset()) {
            SourceFact(t("Event ID"), shown.eventId, Modifier.testTag("source-event-id"))
            SourceFact(t("Sender"), shown.sender)
            SourceFact(t("Room ID"), shown.roomId)
        }
        SourceBlock(t("As the server sent it"), shown.original, "source-original")
        shown.decrypted?.let { SourceBlock(t("Decrypted"), it, "source-decrypted") }
    }
}

/** One piece of state or of account data, opened: what it is, and all of it. */
private class Opened(val title: String, val subtitle: String?, val json: String)

/**
 * The room's developer tools, a page behind its info: its ID, version and creator; its state,
 * by kind (a kind with several events opens the list of their state keys first), and the
 * account data, the room's and the account's, by kind; each opens its JSON. Asked for once as
 * the page opens (the state of the server, the account data as sync brought it), and again by
 * "Try again" after a failure.
 */
@Composable
fun RoomDeveloperTools(client: Client, roomId: String, modifier: Modifier) {
    var problem by remember { mutableStateOf<String?>(null) }
    var asked by remember { mutableStateOf(0) }
    val sources by produceState<RoomSources?>(null, client, roomId, asked) {
        value = null
        problem = null
        value = try {
            client.roomSources(roomId)
        } catch (e: ClientException) {
            problem = e.message
            null
        }
    }
    var kind by remember { mutableStateOf<List<StateSource>?>(null) }
    var opened by remember { mutableStateOf<Opened?>(null) }
    val open = { one: StateSource -> opened = Opened(one.eventType, one.stateKey.ifEmpty { null }, one.json) }
    LazyColumn(
        modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).testTag("developer-tools"),
        contentPadding = PaddingValues(vertical = Space.s),
    ) {
        problem?.let { item { ErrorText(it, Modifier.padding(start = Space.l, end = Space.s), onRetry = { asked += 1 }) } }
        val shown = sources
        if (shown == null) {
            if (problem == null) item { LoadingRows(RowShape.TwoLine, 3, t("Loading…")) }
            return@LazyColumn
        }
        item {
            SourceFact(t("Room ID"), shown.roomId)
            SourceFact(t("Room version"), shown.version, Modifier.testTag("room-version"))
            SourceFact(t("Creator"), shown.creator ?: t("None"), Modifier.testTag("room-creator"))
            SectionHeader(t("Room state"), count = shown.state.size)
        }
        items(shown.state.groupBy { it.eventType }.toList(), key = { "state ${it.first}" }) { (type, events) ->
            ListRow(
                type,
                Modifier.testTag("state-$type"),
                supporting = if (events.size > 1) t("{n} events", "n" to events.size) else events.single().stateKey.ifEmpty { null },
                trailing = Trailing.Chevron(),
                onClick = { if (events.size > 1) kind = events else open(events.single()) },
            )
        }
        accountData(t("Account data in this room"), shown.roomAccountData, "room") { opened = it }
        accountData(t("Account data"), shown.accountData, "account") { opened = it }
    }
    kind?.let { events ->
        val type = events.first().eventType
        AlertDialog(
            onDismissRequest = { kind = null },
            confirmButton = { TextButton(onClick = { kind = null }) { Text(t("Close")) } },
            title = { Text(type) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()).testTag("state-keys")) {
                    for (one in events) {
                        ListRow(
                            one.stateKey.ifEmpty { " " },
                            Modifier.outset().testTag("state-key"),
                            density = RowDensity.Compact,
                            trailing = Trailing.Chevron(),
                            onClick = { open(one) },
                        )
                    }
                }
            },
        )
    }
    opened?.let { shown ->
        FullScreen(shown.title, { opened = null }, "source-opened") {
            shown.subtitle?.let { Column(Modifier.outset()) { SourceFact(t("State key"), it, Modifier.testTag("source-key")) } }
            SourceBlock(null, shown.json, "source-json")
        }
    }
}

/** The account data of one kind of place, under its header, by kind; "None" where there is none. */
private fun androidx.compose.foundation.lazy.LazyListScope.accountData(
    title: String,
    data: List<AccountDataSource>,
    tag: String,
    onOpen: (Opened) -> Unit,
) {
    item(key = "header $tag") { SectionHeader(title, count = data.size) }
    if (data.isEmpty()) {
        item(key = "none $tag") {
            Text(
                t("None"),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = Space.l, vertical = Space.s),
            )
        }
    }
    items(data, key = { "$tag ${it.eventType}" }) { one ->
        ListRow(
            one.eventType,
            Modifier.testTag("$tag-data-${one.eventType}"),
            trailing = Trailing.Chevron(),
            onClick = { onOpen(Opened(one.eventType, null, one.json)) },
        )
    }
}
