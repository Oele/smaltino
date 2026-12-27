package net.oele.smaltino.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DatePicker
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import java.text.DateFormat
import java.util.Calendar
import java.util.Date
import java.util.TimeZone
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.ExportListener
import net.oele.smaltino.Language
import net.oele.smaltino.core.ExportPeriod
import net.oele.smaltino.core.ExportProgress
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.ExportedEvent
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// Exporting a conversation, from its start or over the days the user chooses (as Element
// offers it): as text, written here in the user's language and time, or as JSON as the core
// describes messages; saved where the user says. As on the web, which hands the browser the
// file. A big room takes a while, so the dialog shows how far back in time it has come.

/** For the tests: where an export is saved, instead of asking Android where. */
object Exporting {
    @Volatile var saveForTests: ((name: String, contents: String) -> Unit)? = null
}

/** A moment as it is written in an export: date and time of day, here. */
private fun stamp(timestamp: Long): String {
    val at = Calendar.getInstance().apply { timeInMillis = timestamp }
    return String.format(
        java.util.Locale.ROOT,
        "%04d-%02d-%02d %02d:%02d",
        at.get(Calendar.YEAR),
        at.get(Calendar.MONTH) + 1,
        at.get(Calendar.DAY_OF_MONTH),
        at.get(Calendar.HOUR_OF_DAY),
        at.get(Calendar.MINUTE),
    )
}

/** What a kind of file is called in an export. */
private fun mediaName(body: EventBody.Media): String = when {
    body.voice -> t("Voice message")
    body.media == MediaKind.IMAGE -> t("Picture")
    body.media == MediaKind.VIDEO -> t("Video")
    body.media == MediaKind.AUDIO -> t("Sound")
    else -> t("File")
}

/** What an event says, in one or more lines of text; nothing for what is not shown in a conversation. */
private fun said(event: ExportedEvent, name: String): String? = when (val body = event.body) {
    is EventBody.Text -> "$name: ${body.text}"
    is EventBody.Notice -> "$name: ${body.text}"
    is EventBody.Emote -> "* $name ${body.text}"
    is EventBody.Media -> {
        val words = if (body.text.isNotEmpty() && body.text != body.filename) " ${body.text}" else ""
        "$name: [${mediaName(body)}: ${body.filename}]$words"
    }
    is EventBody.Gallery ->
        "$name: " + (body.files.filterIsInstance<EventBody.Media>().map { "[${mediaName(it)}: ${it.filename}]" } + body.text).filter { it.isNotEmpty() }.joinToString(" ")
    is EventBody.Location -> {
        val what = body.description ?: if (body.senderWasThere) t("Location") else t("Place")
        "$name: [$what]" + (body.place?.let { " " + degrees(it.latitude, it.longitude) } ?: "")
    }
    is EventBody.LiveLocation -> "$name: [${t("Live location")}]" + (body.place?.let { " " + degrees(it.latitude, it.longitude) } ?: "")
    is EventBody.Poll -> "$name: [${t("Poll: {question}", "question" to body.question)}] " + body.answers.joinToString(" / ") { it.text }
    is EventBody.Redacted -> "$name: [${t("Message deleted")}]"
    is EventBody.UnableToDecrypt -> "$name: [${t("Not readable on this device")}]"
    is EventBody.Unsupported -> null
    else -> narration(body, name)?.let { "— $it" }
}

/** A conversation as text: a line on top, then each event with when and who. As on the web. */
fun exportText(roomName: String, events: List<ExportedEvent>, now: Long = System.currentTimeMillis()): String = buildString {
    append(t("{room}, exported by Smaltino on {time}", "room" to roomName, "time" to stamp(now))).append("\n\n")
    for (event in events) {
        val name = event.senderName ?: localpart(event.sender)
        val words = said(event, name) ?: continue
        // An answer in a thread is set apart; what was changed says so.
        val thread = if (event.inThread) "↳ " else ""
        val edited = if (event.edited) " " + t("(edited)") else ""
        append("[").append(stamp(event.timestamp.toLong())).append("] ").append(thread).append(words).append(edited).append("\n")
    }
}

/** A name for the file: the room's name and the day, without what file names may not hold. */
private fun fileName(roomName: String, extension: String): String {
    val safe = roomName.replace(Regex("[\\\\/:*?\"<>|\\u0000-\\u001f]+"), " ").trim().ifEmpty { t("Conversation") }
    return "$safe ${stamp(System.currentTimeMillis()).take(10)}.$extension"
}

/** A day as the user reads it, in the app's language: "3 Mar 2024", "3 mrt 2024". */
private fun dayName(at: Long): String = DateFormat.getDateInstance(DateFormat.MEDIUM, Language.locale).format(Date(at))

/** The start of the day that `at` falls on, here. */
private fun startOfDay(at: Long): Long = Calendar.getInstance().apply {
    timeInMillis = at
    set(Calendar.HOUR_OF_DAY, 0)
    set(Calendar.MINUTE, 0)
    set(Calendar.SECOND, 0)
    set(Calendar.MILLISECOND, 0)
}.timeInMillis

/**
 * The start of the day so many days and months on from the day that starts at `day` (back,
 * where they are less than nought): by the calendar, so a day of 23 hours counts as one.
 */
private fun dayAfter(day: Long, days: Int = 0, months: Int = 0): Long = Calendar.getInstance().apply {
    timeInMillis = day
    add(Calendar.MONTH, months)
    add(Calendar.DAY_OF_MONTH, days)
}.timeInMillis

/** A day here as Material's date picker counts days: the start of that day in UTC. */
private fun pickerDay(day: Long): Long {
    val here = Calendar.getInstance().apply { timeInMillis = day }
    return Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply {
        clear()
        set(here.get(Calendar.YEAR), here.get(Calendar.MONTH), here.get(Calendar.DAY_OF_MONTH))
    }.timeInMillis
}

/** A day of Material's date picker, as the start of that day here. */
private fun hereDay(utcDay: Long): Long {
    val utc = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply { timeInMillis = utcDay }
    return Calendar.getInstance().apply {
        clear()
        set(utc.get(Calendar.YEAR), utc.get(Calendar.MONTH), utc.get(Calendar.DAY_OF_MONTH))
    }.timeInMillis
}

/** Which end of the period is being chosen. */
private enum class End { FIRST, LAST }

/**
 * Exporting a room's conversation: which form, which days (all of them, or from one day to
 * another, both included), where to; then the events from now back, with how far back in
 * time it has come.
 */
@Composable
fun ExportDialog(client: Client, roomId: String, roomName: String, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var json by remember { mutableStateOf(false) }
    // All of it, or a period: from the start of its first day to the end of its last, here.
    // Until the user chooses others, the month up to today.
    var period by remember { mutableStateOf(false) }
    val today = remember { startOfDay(System.currentTimeMillis()) }
    var firstDay by remember { mutableLongStateOf(dayAfter(today, months = -1)) }
    var lastDay by remember { mutableLongStateOf(today) }
    var choosing by remember { mutableStateOf<End?>(null) }
    // How far the export has come while it goes; nothing before it starts.
    var going by remember { mutableStateOf<ExportProgress?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var closed by remember { mutableStateOf(false) }
    val close = {
        closed = true
        onDismiss()
    }
    val idle = going == null
    val outOfOrder = period && firstDay > lastDay

    /** Gathers the events and hands them to `save`; then the dialog goes. */
    fun run(save: suspend (String) -> Unit) {
        going = ExportProgress(gathered = 0u, reached = null, done = null)
        problem = null
        // (A day before 1970 is as early as any: nothing was said then.)
        val wanted = if (period) {
            ExportPeriod(
                from = firstDay.coerceAtLeast(0).toULong(),
                until = (dayAfter(lastDay, days = 1) - 1).coerceAtLeast(0).toULong(),
            )
        } else {
            ExportPeriod(from = null, until = null)
        }
        scope.launch {
            try {
                val told = object : ExportListener {
                    override fun onProgress(progress: ExportProgress) = onMain { going = progress }
                }
                val contents = if (json) client.exportRoomJson(roomId, wanted, told) else exportText(roomName, client.exportRoom(roomId, wanted, told))
                if (!closed) {
                    save(contents)
                    close()
                }
            } catch (e: ClientException) {
                problem = e.message
                going = null
            } catch (e: java.io.IOException) {
                problem = e.message
                going = null
            }
        }
    }
    fun writeTo(uri: Uri?) {
        if (uri == null) return
        run { contents ->
            withContext(Dispatchers.IO) {
                context.contentResolver.openOutputStream(uri)?.use { it.write(contents.toByteArray()) }
            }
        }
    }
    val asText = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { writeTo(it) }
    val asJson = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { writeTo(it) }

    AlertDialog(
        onDismissRequest = close,
        title = { Text(t("Export conversation")) },
        text = {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).testTag("export"),
                verticalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                Text(
                    t("Everything from the start of this conversation that this device can read, saved as a file. Pictures and other files are named, not included."),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Choice(
                    listOf(Triple(false, t("Text, to read"), "export-text"), Triple(true, t("JSON, for programs"), "export-json")),
                    chosen = json,
                    enabled = idle,
                ) { json = it }
                SectionHeader(t("Period"), Modifier.outset(), tone = HeaderTone.Primary)
                Choice(
                    listOf(Triple(false, t("All of it"), "export-all"), Triple(true, t("Only a period"), "export-period")),
                    chosen = period,
                    enabled = idle,
                ) { period = it }
                if (period) {
                    DayField(t("First day"), firstDay, enabled = idle, outOfOrder = outOfOrder, tag = "export-first") { choosing = End.FIRST }
                    DayField(t("Last day"), lastDay, enabled = idle, outOfOrder = outOfOrder, tag = "export-last") { choosing = End.LAST }
                    // (About both fields, which are marked in error: under them, where a field's words begin.)
                    if (outOfOrder) {
                        ErrorText(t("The first day comes after the last."), Modifier.padding(start = Space.l).testTag("export-order"), kind = ErrorKind.Field)
                    }
                }
                going?.let { Progress(it) }
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = idle && !outOfOrder,
                onClick = {
                    val name = fileName(roomName, if (json) "json" else "txt")
                    val forTests = Exporting.saveForTests
                    when {
                        // (Off the main thread, as a file is written: a test can keep the save
                        // waiting and look at how far the dialog says it came.)
                        forTests != null -> run { withContext(Dispatchers.IO) { forTests(name, it) } }
                        json -> asJson.launch(name)
                        else -> asText.launch(name)
                    }
                },
                modifier = Modifier.testTag("export-go"),
            ) { Text(t("Export")) }
        },
        dismissButton = { TextButton(onClick = close) { Text(t("Cancel")) } },
    )
    choosing?.let { end ->
        ChooseDayDialog(
            label = if (end == End.FIRST) t("First day") else t("Last day"),
            day = if (end == End.FIRST) firstDay else lastDay,
            onDismiss = { choosing = null },
        ) { day ->
            if (end == End.FIRST) firstDay = day else lastDay = day
            choosing = null
        }
    }
}

/**
 * One of two or more, as a list's rows with a choice at their start: each row is one touch
 * target, its words included, reaching out over the dialog's padding so that the choices
 * stand in line with its title.
 */
@Composable
private fun <T> Choice(options: List<Triple<T, String, String>>, chosen: T, enabled: Boolean, onChoose: (T) -> Unit) {
    Column(Modifier.selectableGroup()) {
        for ((value, label, tag) in options) {
            ListRow(
                label,
                Modifier.outset().testTag(tag),
                leading = Leading.Radio(chosen == value) { onChoose(value) },
                density = RowDensity.Compact,
                enabled = enabled,
                wrap = true,
            )
        }
    }
}

/**
 * A day of the period, in a field that opens Material's date picker (TextInput's day). Both
 * days are marked when they are out of order, which the page says once, under both.
 */
@Composable
private fun DayField(label: String, day: Long, enabled: Boolean, outOfOrder: Boolean, tag: String, onChoose: () -> Unit) {
    TextInput(
        dayName(day),
        {},
        Modifier.testTag(tag),
        label = label,
        error = t("The first day comes after the last.").takeIf { outOfOrder },
        saysError = false,
        kind = FieldKind.Day,
        enabled = enabled,
        onClick = onChoose,
    )
}

/**
 * Choosing a day of the period in Material's date picker, up to today (as on the web and iOS:
 * nothing was said after it); given as the start of that day, here.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChooseDayDialog(label: String, day: Long, onDismiss: () -> Unit, onDay: (Long) -> Unit) {
    // (Material's date picker counts in days of UTC.)
    val today = pickerDay(System.currentTimeMillis())
    val picking = rememberDatePickerState(
        initialSelectedDateMillis = pickerDay(day),
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis <= today

            override fun isSelectableYear(year: Int) = year <= Calendar.getInstance().get(Calendar.YEAR)
        },
    )
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                enabled = picking.selectedDateMillis != null,
                onClick = { picking.selectedDateMillis?.let { onDay(hereDay(it)) } },
                modifier = Modifier.testTag("export-day-ok"),
            ) { Text(t("OK")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    ) {
        DatePicker(
            state = picking,
            // Which end of the period it is for, where Material would only say "Select date".
            title = { Text(label, modifier = Modifier.padding(start = Space.xl, end = Space.m, top = Space.l)) },
            modifier = Modifier.testTag("export-day-picker"),
        )
    }
}

/**
 * How far an export has come: a bar with how much of the way back is behind it (a bar that
 * only moves where that is not known), and in words, how many events and back to which day.
 */
@Composable
private fun Progress(progress: ExportProgress) {
    val done = progress.done
    Row(
        Modifier.fillMaxWidth().padding(top = Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        val bar = Modifier.weight(1f).semantics { contentDescription = t("Export conversation") }.testTag("export-progress")
        if (done != null) {
            LinearProgressIndicator(progress = { done.toFloat() }, modifier = bar)
            // Rounded down: never 100% before it is done. (The bar itself tells a screen reader
            // how far, so this is not said twice.)
            Text(
                "${(done * 100).toInt()}%",
                // (Figures of one width: the bar beside it keeps its length as it counts up.)
                style = MaterialTheme.typography.labelLarge.tabular(),
                modifier = Modifier.semantics { hideFromAccessibility() }.testTag("export-percent"),
            )
        } else {
            LinearProgressIndicator(modifier = bar)
        }
    }
    val reached = progress.reached
    Text(
        if (reached != null) {
            t("Gathered {n} events, back to {date}…", "n" to progress.gathered, "date" to dayName(reached.toLong()))
        } else {
            t("Gathered {n} events…", "n" to progress.gathered)
        },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("export-gathered"),
    )
}
