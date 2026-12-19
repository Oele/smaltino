package net.oele.smaltino

import java.text.DateFormat
import java.text.ParseException
import java.text.SimpleDateFormat
import java.util.Locale
import org.json.JSONObject

/**
 * What changed in the versions after the one installed, up to the one offered: what
 * `version.json` says under `changes` (scripts/changes.py writes it there from docs/changes),
 * each change with the version it first came in, that version's day, and its words in each
 * of the app's languages. A version.json from before has none, and a version of the app from
 * before reads none of it. Shown by the banner of a new version (NewVersion.kt) as "What's
 * new", where there is anything to show.
 */
object WhatsNew {
    /** One change: the version it first came in ([build]), that version's [day] (YYYY-MM-DD), its words by language. */
    data class Change(val build: Int, val day: String, val words: Map<String, String>)

    /** A version and what changed in it, in one language: its number, its day, a line for each change. */
    data class Version(val build: Int, val day: String, val changes: List<String>)

    /**
     * The changes in [said], version.json as the site sends it. None where it has none; a
     * change that cannot be read (no version, no English) is passed over, the others stay.
     */
    fun read(said: JSONObject): List<Change> {
        val list = said.optJSONArray("changes") ?: return emptyList()
        return (0 until list.length()).mapNotNull { n ->
            val item = list.optJSONObject(n) ?: return@mapNotNull null
            val build = item.optInt("build", 0).takeIf { it > 0 } ?: return@mapNotNull null
            val words = Language.ALL.mapNotNull { (code, _) -> item.optString(code).takeIf { it.isNotBlank() }?.let { code to it.trim() } }.toMap()
            if ("en" in words) Change(build, item.optString("date"), words) else null
        }
    }

    /**
     * What changed after [installed] up to [offered]: a version for each, newest first, its
     * changes in the order the site gives them, in [language], or in English where a change
     * has no words in it. Several versions where some were skipped; none where nothing is said.
     */
    fun since(changes: List<Change>, installed: Int, offered: Int, language: String): List<Version> =
        changes.filter { it.build in (installed + 1)..offered }
            .groupBy { it.build }
            .toSortedMap(reverseOrder())
            .map { (build, those) -> Version(build, those.first().day, those.map { it.words[language] ?: it.words.getValue("en") }) }

    /** A version's [day] as the app's language writes a day in full ("19 December 2026"), or as it is where it is no day. */
    fun dayInFull(day: String): String = try {
        val read = SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).apply { isLenient = false }
        DateFormat.getDateInstance(DateFormat.LONG, Language.locale).format(read.parse(day)!!)
    } catch (e: ParseException) {
        day
    }
}
