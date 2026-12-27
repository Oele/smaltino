package net.oele.smaltino.ui

import androidx.compose.ui.semantics.contentDescription
import net.oele.smaltino.t
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.SearchAbilities
import net.oele.smaltino.core.SearchFilter
import net.oele.smaltino.core.SearchHit
import net.oele.smaltino.core.SearchKind
import net.oele.smaltino.core.SearchResults
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DateRangePicker
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.rememberDateRangePickerState
import androidx.compose.material3.SelectableDates

/** A search starts with this many letters; the homeserver takes no fewer either. */
private const val SHORTEST = 3

/** How long after the last key a search starts. */
private const val PAUSE = 300L

/**
 * A search as it stands: where it looks, what is typed, and what that found. It is kept
 * above the screens, so that it is still there when one of its finds has been looked at.
 */
class Search {
    /** All conversations, rather than the one the search was opened from. */
    var everywhere by mutableStateOf(false)

    /** What is looked for: conversations by their name, or messages by what they say. */
    var tab by mutableStateOf(SearchTab.MESSAGES)
    var text by mutableStateOf("")
    var results by mutableStateOf<SearchResults?>(null)

    /** Keep the active filters effective while returning to the list from a message. */
    var abilities by mutableStateOf<Pair<String?, SearchAbilities>?>(null)

    /** What [results] were found for: the place searched, the words and the filters. */
    var resultsFor by mutableStateOf<String?>(null)

    /** Who said it: their Matrix ID, and their name to show on the chip. */
    var sender by mutableStateOf<Pair<String, String>?>(null)

    /** When it was said. */
    var period by mutableStateOf<Period?>(null)

    /** What kind of message it is. */
    var kind by mutableStateOf<SearchKind?>(null)

    /** The period, if it can be asked where the search is (`can`, the core's). */
    fun periodIn(can: SearchAbilities?): Period? = period.takeIf { can?.period == true }

    /** The kind, if it can be asked where the search is (`can`, the core's). */
    fun kindIn(can: SearchAbilities?): SearchKind? = kind.takeIf { can?.kinds?.contains(it) == true }

    /** The filters that can be asked where the search is, as the key of what was found says them. */
    fun filtersKey(can: SearchAbilities?): String = "${sender?.first}|${periodIn(can)}|${kindIn(can)}"

    /**
     * The filter for the core, as of now ("the last 7 days" are counted back from this
     * moment), as far as it can be asked where the search is: in a room the server
     * searches, only what the server applies itself.
     */
    fun filter(can: SearchAbilities?, now: Long = System.currentTimeMillis()): SearchFilter {
        val (after, before) = when (val period = periodIn(can)) {
            null -> null to null
            is Period.Last -> (now - period.span.millis) to null
            // From the first moment of the year to the first of the next, in the user's own time.
            is Period.Year -> startOfYear(period.year) to startOfYear(period.year + 1)
            // From the start of the first day to the end of the last, in the user's own time.
            is Period.Between -> period.from to period.to?.let { it + DAY }
        }
        return SearchFilter(
            senders = listOfNotNull(sender?.first),
            after = after?.toULong(),
            before = before?.toULong(),
            kind = kindIn(can),
        )
    }
}

private const val DAY = 24L * 60 * 60 * 1000

/** When a message was said, as the search's chip chooses it. */
sealed interface Period {
    /** In the last 7 or 30 days or 12 months, counted back from now. */
    data class Last(val span: Span) : Period

    /** In one year of the calendar. */
    data class Year(val year: Int) : Period

    /** Between two days, both included, given as the start of each here; either can be open. */
    data class Between(val from: Long?, val to: Long?) : Period
}

enum class Span(val millis: Long) { WEEK(7 * DAY), MONTH(30 * DAY), YEAR(365 * DAY) }

/** The first moment of `year`, here. */
private fun startOfYear(year: Int): Long = java.util.Calendar.getInstance().apply {
    clear()
    set(year, java.util.Calendar.JANUARY, 1)
}.timeInMillis

/** This year of the calendar, here. */
private fun thisYear(): Int = java.util.Calendar.getInstance().get(java.util.Calendar.YEAR)

/** A kind of message, by its name. */
private fun kindName(kind: SearchKind): String = when (kind) {
    SearchKind.PICTURES -> t("Pictures and videos")
    SearchKind.FILES -> t("Files")
    SearchKind.LINKS -> t("Links")
    SearchKind.ATTACHMENTS -> t("With an attachment")
}

/**
 * A period counted back from now, by its name. Not "last year": that was read as the year
 * before this one, so the years of the calendar are choices of their own.
 */
private fun spanName(span: Span): String = when (span) {
    Span.WEEK -> t("Last 7 days")
    Span.MONTH -> t("Last 30 days")
    Span.YEAR -> t("Last 12 months")
}

/** What the chip of a period says. */
private fun periodName(period: Period): String = when (period) {
    is Period.Last -> spanName(period.span)
    is Period.Year -> period.year.toString()
    is Period.Between -> {
        val day = { at: Long -> java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM).format(java.util.Date(at)) }
        when {
            period.from != null && period.to != null -> "${day(period.from)} – ${day(period.to)}"
            period.from != null -> t("Since {day}", "day" to day(period.from))
            period.to != null -> t("Until {day}", "day" to day(period.to))
            else -> t("Any time")
        }
    }
}

/** Where the reader was in this list of message results, kept while its conversation is open. */
class SearchPosition {
    val list = LazyListState()
    var opened by mutableStateOf<Pair<String, String>?>(null)
}

/** The two sides of the search: conversations by name, and messages by what they say. */
enum class SearchTab { CHATS, MESSAGES }

/**
 * The one search of the app, from the room list or from a conversation: one box, and as
 * soon as something is typed two tabs. Chats are the conversations whose name has it (as
 * the room list's own finding did), a touch opens one. Messages are those that say it: in
 * `room` when the search was opened from it, else in all conversations; a touch on one
 * goes to it, in its own room.
 *
 * Where a message search happens is the core's decision, room by room, and is said under
 * the results: the server searches a room it can read, and this device searches an
 * encrypted one, among the messages it holds.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SearchScreen(
    client: Client,
    room: RoomSummary?,
    search: Search,
    position: SearchPosition,
    rooms: Rooms,
    onBack: () -> Unit,
    onJump: (roomId: String, eventId: String) -> Unit,
    onOpenRoom: (roomId: String) -> Unit,
    /**
     * Beside a list that is compact or hidden on a wide window, what the list would say over
     * itself ([FoldedListNotices]): under the bar, over the field, as over a conversation.
     */
    notices: @Composable () -> Unit = {},
) {
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val everywhere = search.everywhere || room == null
    // Parental control refuses a search of all messages: then there are only chats.
    val messagesToo = !(everywhere && LocalParentalLock.current)
    val tab = if (messagesToo) search.tab else SearchTab.CHATS
    val wanted = search.text.trim()
    // Chats: the room list, narrowed down to the names that have it; whole again after.
    val listed by rooms.list.collectAsStateWithLifecycle()
    LaunchedEffect(wanted, tab) { if (tab == SearchTab.CHATS) rooms.find(wanted) }
    DisposableEffect(rooms) { onDispose { rooms.find("") } }
    // What can be asked beside the words where the search is: the core's to say.
    val searched = if (everywhere) null else room?.id
    LaunchedEffect(client, searched) {
        try {
            search.abilities = searched to client.searchAbilities(searched)
        } catch (_: ClientException) {
        }
    }
    val can = search.abilities?.takeIf { it.first == searched }?.second
    val key = (if (everywhere) "" else room?.id.orEmpty()) + "\n" + wanted + "\n" + search.filtersKey(can)
    // Enough to search for: some words, or a filter alone where that can be searched for
    // (the device always; a server that says it takes it).
    val filtered = search.sender != null || search.periodIn(can) != null || search.kindIn(can) != null
    val enough = wanted.length >= SHORTEST || (wanted.isEmpty() && filtered && can?.withoutWords == true)
    val results = search.results.takeIf { search.resultsFor == key }
    suspend fun ask(more: String?): SearchResults {
        val filter = search.filter(can)
        return if (everywhere) client.searchAll(wanted, filter, more) else client.searchRoom(room?.id.orEmpty(), wanted, filter, more)
    }
    /** Loading older messages, for a search here that reaches further back. */
    var reaching by remember { mutableStateOf(false) }

    // A moment after the last key; typing on drops the search that was on its way. What
    // is already found for these words is not looked for again.
    LaunchedEffect(client, key, tab, enough) {
        problem = null
        // (Not waiting for what can be asked: who said it always can, the rest once known.)
        if (tab != SearchTab.MESSAGES || !enough || search.resultsFor == key) {
            busy = false
            return@LaunchedEffect
        }
        busy = true
        delay(PAUSE)
        try {
            search.results = ask(null)
            search.resultsFor = key
        } catch (e: ClientException) {
            problem = e.message
        }
        busy = false
    }

    // Looked for before this device had caught up with the server (the app just started):
    // once more when it has, in place, for what came meanwhile.
    val behind = results?.behind == true
    LaunchedEffect(client, key, behind) {
        if (!behind || !client.caughtUp()) return@LaunchedEffect
        try {
            val again = ask(null)
            if (search.resultsFor == key) search.results = again.copy(behind = false)
        } catch (_: ClientException) {
            // What was found stays.
        }
    }

    BackHandler(onBack = onBack)
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { DrawnButton(Drawing.Back, t("Back"), onClick = onBack) },
                title = { Text(t("Search")) },
            )
        },
    ) { inner ->
        Column(Modifier.fillMaxSize().padding(inner).consumeWindowInsets(inner).imePadding()) {
            notices()
            Column(Modifier.padding(horizontal = Space.l), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                // (Emptied by its cross, it shows what it shows with nothing sought.)
                SearchField(
                    search.text,
                    { search.text = it },
                    if (everywhere) t("Search") else t("Search this conversation"),
                    "search",
                    Modifier.focusedAtOnce(search.text.isEmpty()).semantics {
                        // Empty, it says what it searches, apart from the heading "Search" and, beside
                        // the list, the button of that name. With words in it, those are read.
                        if (everywhere && search.text.isEmpty()) {
                            contentDescription = if (messagesToo) t("Search chats and messages") else t("Search conversations")
                        }
                    },
                )
                // Chats or messages, once something is typed: segmented, as on iOS and the web.
                if (search.text.isNotEmpty() && messagesToo) {
                    Segmented(
                        tab,
                        listOf(SearchTab.CHATS to t("Chats"), SearchTab.MESSAGES to t("Messages")),
                        { search.tab = it },
                        tag = { "search-tab-${it.name.lowercase()}" },
                    )
                }
                if (tab == SearchTab.MESSAGES) SearchFilters(client, search, can)
                val count = results?.hits?.size ?: 0
                if (tab == SearchTab.MESSAGES) Text(
                    when {
                        reaching -> t("Loading older messages…")
                        busy -> t("Searching…")
                        results == null && can?.withoutWords == true ->
                            t("Type {SHORTEST} letters or more, or choose a filter.", "SHORTEST" to SHORTEST)
                        results == null -> t("Type {SHORTEST} letters or more.", "SHORTEST" to SHORTEST)
                        count == 0 -> t("No message says that.")
                        else -> (if (count == 1) t("1 message") else t("{n} messages", "n" to count.toString())) +
                            (if (results?.more != null) t(", and more") else "")
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                if (tab == SearchTab.MESSAGES && !busy && (results == null || count == 0)) {
                    Text(
                        t("\"Quotes\" find words together, -word leaves a word out, and or finds either."),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                problem?.let { ErrorText(it, urgent = true) }
            }
            if (tab == SearchTab.CHATS) {
                val found = listed?.rooms.orEmpty().takeIf { wanted.isNotEmpty() }.orEmpty()
                if (wanted.isNotEmpty() && listed != null && found.isEmpty()) {
                    EmptyState(t("No conversation by that name."))
                }
                // As more is typed, the conversations that no longer match go and the others
                // close up, in sight; those found first are simply there.
                val settled = filled(found.isNotEmpty())
                // Each as the room list has it: the rows reach to the sides, their pictures in
                // line with the field.
                LazyColumn(
                    Modifier.fillMaxWidth().weight(1f).testTag("chats"),
                    state = keepingItsTop(found.firstOrNull()?.id),
                    contentPadding = PaddingValues(vertical = Space.s),
                ) {
                    items(found, key = { it.id }) { chat ->
                        RoomRow(client, chat, moving(settled).testTag("chat ${chat.id}")) { onOpenRoom(chat.id) }
                    }
                }
            } else if (results != null) {
                val colors = MaterialTheme.colorScheme
                val mark = SpanStyle(background = colors.primaryContainer, color = colors.onPrimaryContainer)
                // A further page, or older messages searched too, come in among those found.
                val settled = filled(results.hits.isNotEmpty())
                LazyColumn(
                    Modifier.fillMaxWidth().weight(1f).testTag("results"),
                    state = position.list,
                    contentPadding = PaddingValues(horizontal = Space.s, vertical = Space.s),
                ) {
                    items(results.hits, key = { it.roomId to it.eventId }) { hit ->
                        val id = hit.roomId to hit.eventId
                        // What of it says what was searched for (the core's excerpt), marked.
                        Box(moving(settled)) {
                            Hit(hit, everywhere, context, marked(hit.excerpt, results.marks, mark), position.opened == id) {
                                position.opened = id
                                onJump(hit.roomId, hit.eventId)
                            }
                        }
                    }
                    results.more?.let { more ->
                        item {
                            TextButton(
                                enabled = !busy,
                                onClick = {
                                    busy = true
                                    scope.launch {
                                        try {
                                            val next = ask(more)
                                            // The server's next results can be older than some, and
                                            // newer than others, of what this device found.
                                            if (search.resultsFor == key) {
                                                search.results = results.copy(
                                                    hits = (results.hits + next.hits).sortedByDescending { it.timestamp },
                                                    more = next.more,
                                                )
                                            }
                                        } catch (e: ClientException) {
                                            problem = e.message
                                        }
                                        busy = false
                                    }
                                },
                            ) { Text(t("More results")) }
                        }
                    }
                    item {
                        Text(
                            if (everywhere) searchedEverywhere(context, results) else searchedHere(context, results),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = Space.s, vertical = Space.m),
                        )
                    }
                    // Older messages of what this device searches, loaded and searched too.
                    if (results.roomsHere > 0uL && !results.wholeHistoryHere) {
                        item {
                            TextButton(
                                enabled = !busy && !reaching,
                                onClick = {
                                    reaching = true
                                    problem = null
                                    scope.launch {
                                        try {
                                            client.searchFurtherBack(if (everywhere) null else room?.id)
                                            val found = ask(null)
                                            if (search.resultsFor == key) search.results = found
                                        } catch (e: ClientException) {
                                            problem = e.message
                                        }
                                        reaching = false
                                    }
                                },
                                modifier = Modifier.testTag("search-further"),
                            ) { Text(t("Search further back")) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Hit(
    hit: SearchHit,
    withRoom: Boolean,
    context: Context,
    text: AnnotatedString,
    opened: Boolean,
    onClick: () -> Unit,
) {
    val shape = MaterialTheme.shapes.small
    val colors = MaterialTheme.colorScheme
    val ink = if (opened) colors.onTertiaryContainer else colors.onSurface
    val details = if (opened) ink else colors.onSurfaceVariant
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .then(if (opened) Modifier.background(foundColor()).border(2.dp, ink, shape) else Modifier)
            .semantics { selected = opened }
            .clickable(onClick = onClick)
            .padding(horizontal = Space.s, vertical = Space.s),
    ) {
        if (withRoom) {
            Text(
                hit.roomName.ifEmpty { t("Unnamed room") },
                style = MaterialTheme.typography.labelSmall,
                color = details,
                maxLines = lines(1),
                overflow = TextOverflow.Ellipsis,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
            Text(
                hit.sender.displayName ?: localpart(hit.sender.userId),
                color = ink,
                fontWeight = FontWeight.SemiBold,
                maxLines = lines(1),
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Text(
                "${dayLabel(context, hit.timestamp.toLong())}, ${clockTime(context, hit.timestamp.toLong())}",
                style = MaterialTheme.typography.labelSmall,
                color = details,
                modifier = Modifier.alignByBaseline(),
            )
        }
        // Not cut short: the excerpt is short already, and shows each place that matches.
        Text(text, color = ink)
    }
}

/** `text` with every word and phrase that was searched for (`marks`, the core's) marked in it. */
private fun marked(text: String, marks: List<String>, mark: SpanStyle): AnnotatedString {
    val words = marks.filter(String::isNotEmpty)
    if (words.isEmpty()) return AnnotatedString(text)
    val pattern = Regex(words.joinToString("|") { Regex.escape(it) }, RegexOption.IGNORE_CASE)
    return buildAnnotatedString {
        append(text)
        for (match in pattern.findAll(text)) addStyle(mark, match.range.first, match.range.last + 1)
    }
}

/** A day as it reads inside a sentence: "today" and "yesterday" without their capital. */
private fun since(context: Context, timestamp: ULong): String {
    val day = dayLabel(context, timestamp.toLong())
    return if (day == t("Today") || day == t("Yesterday")) day.lowercase() else day
}

/** Who searched one room, and how far. */
private fun searchedHere(context: Context, results: SearchResults): String {
    val oldest = results.oldest
    return when {
        results.onServer -> t("The server searched all of this room's history.")
        oldest == null -> t("Searched on this device, which holds no messages of this room yet.")
        else ->
            t("Searched on this device: the {n} messages it holds of this room, back to {since}. The room is encrypted, so the server cannot search it.", "n" to results.lookedThrough, "since" to since(context, oldest)) +
                (if (results.wholeHistoryHere) " " + t("That is all of its history.") else "")
    }
}

/** Who searched which conversations, and how far. */
private fun searchedEverywhere(context: Context, results: SearchResults): String {
    // Each with one conversation and with several: languages differ in more than a letter.
    val said = mutableListOf<String>()
    val there = results.roomsOnServer
    val here = results.roomsHere
    if (there > 0uL) {
        said += if (there == 1uL) {
            t("The server searched all the history of the 1 conversation it can read.")
        } else {
            t("The server searched all the history of the {n} conversations it can read.", "n" to there)
        }
    }
    if (here > 0uL) {
        val oldest = results.oldest
        said += when {
            oldest == null && here == 1uL ->
                t("This device holds no messages yet of the 1 encrypted conversation, which the server cannot search.")
            oldest == null ->
                t("This device holds no messages yet of the {n} encrypted conversations, which the server cannot search.", "n" to here)
            here == 1uL ->
                t(
                    t("This device searched the 1 encrypted conversation, which the server cannot search: the {messages} messages it holds of them, back to {since}."),
                    "messages" to results.lookedThrough,
                    "since" to since(context, oldest),
                )
            else ->
                t(
                    t("This device searched the {n} encrypted conversations, which the server cannot search: the {messages} messages it holds of them, back to {since}."),
                    "n" to here,
                    "messages" to results.lookedThrough,
                    "since" to since(context, oldest),
                )
        }
        if (results.wholeHistoryHere && oldest != null) {
            said += if (here == 1uL) t("That is all of its history.") else t("That is all of their history.")
        }
    }
    return said.joinToString(" ")
}

/**
 * The background of a message that a link, a search or what is pinned has led to, for as
 * long as the reader is there (Room.kt, `Messages`).
 */
@Composable
fun foundColor(): Color = MaterialTheme.colorScheme.tertiaryContainer

/** What such a message says of itself, to a screen reader; which says it as it is marked. */
fun SemanticsPropertyReceiver.foundMessage() {
    stateDescription = t("Linked message")
    liveRegion = LiveRegionMode.Polite
}

/**
 * The search's filters, as chips: who said it, when, and what kind of message it is. Each
 * opens its choices; "anyone", "any time" and "any kind" are among them.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SearchFilters(client: Client, search: Search, can: SearchAbilities?) {
    val myId = remember(client) { client.userId() }
    var choosing by remember { mutableStateOf<String?>(null) }
    ChipSet(Modifier.fillMaxWidth().testTag("search-filters"), scroll = true) {
        val sender = search.sender
        Chip(
            when (sender?.first) {
                null -> t("From anyone")
                myId -> t("From me")
                else -> t("From {name}", "name" to sender.second)
            },
            onClick = { choosing = "sender" },
            Modifier.testTag("search-from"),
            kind = ChipKind.Filter,
            chosen = sender != null,
        )
        // Only what can be asked here: in a room the server searches, what the server applies.
        if (can?.period == true) Box {
            val period = search.period
            Chip(
                if (period != null) periodName(period) else t("Any time"),
                onClick = { choosing = "period" },
                Modifier.testTag("search-when"),
                kind = ChipKind.Filter,
                chosen = period != null,
            )
            DropdownMenu(expanded = choosing == "period", onDismissRequest = { choosing = null }) {
                DropdownMenuItem(text = { Text(t("Any time")) }, onClick = { search.period = null; choosing = null })
                for (span in Span.entries) {
                    DropdownMenuItem(
                        text = { Text(spanName(span)) },
                        onClick = { search.period = Period.Last(span); choosing = null },
                        modifier = Modifier.testTag("search-last-${span.name.lowercase()}"),
                    )
                }
                for ((which, year) in listOf("this" to thisYear(), "before" to thisYear() - 1)) {
                    DropdownMenuItem(
                        text = { Text(year.toString()) },
                        onClick = { search.period = Period.Year(year); choosing = null },
                        modifier = Modifier.testTag("search-year-$which"),
                    )
                }
                DropdownMenuItem(
                    text = { Text(t("Between these days") + "…") },
                    onClick = { choosing = "days" },
                    modifier = Modifier.testTag("search-between"),
                )
            }
        }
        if (can != null && can.kinds.isNotEmpty()) Box {
            val kind = search.kindIn(can)
            Chip(
                kind?.let(::kindName) ?: t("Any kind"),
                onClick = { choosing = "kind" },
                Modifier.testTag("search-kind"),
                kind = ChipKind.Filter,
                chosen = kind != null,
            )
            DropdownMenu(expanded = choosing == "kind", onDismissRequest = { choosing = null }) {
                DropdownMenuItem(text = { Text(t("Any kind")) }, onClick = { search.kind = null; choosing = null })
                for (which in can.kinds) {
                    DropdownMenuItem(
                        text = { Text(kindName(which)) },
                        onClick = { search.kind = which; choosing = null },
                        modifier = Modifier.testTag("search-kind-${which.name.lowercase()}"),
                    )
                }
            }
        }
    }
    when (choosing) {
        "sender" -> AlertDialog(
            onDismissRequest = { choosing = null },
            title = { Text(t("From whom?")) },
            text = {
                var ownProfile by remember(client) { mutableStateOf(Person(myId, null, null)) }
                LaunchedEffect(client) {
                    try {
                        ownProfile = client.profile()
                    } catch (_: ClientException) {
                        // The ID comes from the signed-in session and stays searchable offline.
                    }
                }
                Column {
                    TextButton(
                        onClick = {
                            search.sender = myId to localpart(myId)
                            choosing = null
                        },
                        modifier = Modifier.testTag("search-from-me").semantics { selected = search.sender?.first == myId },
                    ) { Text(t("From me")) }
                    // Keep the shortcut in view when directory results scroll above the keyboard.
                    Box(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                        PeoplePicker(client, t("From whom?"), ownProfile = ownProfile) { person ->
                            search.sender = person.userId to (person.displayName ?: localpart(person.userId))
                            choosing = null
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { search.sender = null; choosing = null }, modifier = Modifier.testTag("search-from-anyone")) {
                    Text(t("From anyone"))
                }
            },
            dismissButton = { TextButton(onClick = { choosing = null }) { Text(t("Cancel")) } },
        )
        "days" -> ChooseDaysDialog(
            onDismiss = { choosing = null },
            onDays = { from, to ->
                search.period = Period.Between(from, to)
                choosing = null
            },
        )
    }
}

/** Choosing two days, up to today; each given as the start of that day, here. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChooseDaysDialog(onDismiss: () -> Unit, onDays: (Long?, Long?) -> Unit) {
    val now = System.currentTimeMillis()
    // (Material's date picker counts in days of UTC.)
    val today = now + java.util.TimeZone.getDefault().getOffset(now)
    val picking = rememberDateRangePickerState(
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis <= today
        },
    )
    /** A day of UTC, as the start of that day here. */
    fun here(utcDay: Long): Long {
        val utc = java.util.Calendar.getInstance(java.util.TimeZone.getTimeZone("UTC")).apply { timeInMillis = utcDay }
        return java.util.Calendar.getInstance().apply {
            clear()
            set(utc.get(java.util.Calendar.YEAR), utc.get(java.util.Calendar.MONTH), utc.get(java.util.Calendar.DAY_OF_MONTH))
        }.timeInMillis
    }
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                enabled = picking.selectedStartDateMillis != null,
                onClick = {
                    val from = picking.selectedStartDateMillis ?: return@TextButton
                    // One day chosen is that day alone.
                    onDays(here(from), here(picking.selectedEndDateMillis ?: from))
                },
                modifier = Modifier.testTag("search-days-go"),
            ) { Text(t("Between these days")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    ) { DateRangePicker(state = picking, modifier = Modifier.weight(1f)) }
}
