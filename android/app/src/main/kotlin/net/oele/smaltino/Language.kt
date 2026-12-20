package net.oele.smaltino

import android.content.Context
import android.content.Intent
import java.util.Locale
import org.json.JSONObject

/**
 * The app in the user's language. Every text is written in English where it is used and
 * looked up here by that wording: `t("Leave")`, or with what varies in braces,
 * `t("{n} replies", "n" to n)`. A language that has no word for a text shows the English.
 *
 * The tables are the web client's (web/src/i18n, taken among the assets by
 * build.gradle.kts), and scripts/check-i18n.py fails the check when a text that is used
 * has no translation.
 */
object Language {
    /** The languages there are, each by its own name. */
    val ALL = listOf("en" to "English", "nl" to "Nederlands", "es" to "Español")

    private const val KEY = "language"

    /** The language the app speaks now: decided when it starts. */
    var current: String = "en"
        private set

    private var table: Map<String, String> = emptyMap()

    /**
     * The language the app speaks as a locale, for a date written in it: the device's own
     * where that speaks the same language (so a country's way of writing dates stays), else
     * the language's.
     */
    val locale: Locale
        get() = Locale.getDefault().takeIf { it.language == current } ?: Locale.forLanguageTag(current)

    private fun settings(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

    /** The language the user chose here, if they chose one. */
    fun chosen(context: Context): String? = settings(context).getString(KEY, null)?.takeIf { code -> ALL.any { it.first == code } }

    /** The language to speak: the one chosen, else the phone's if the app has it, else English. */
    private fun wanted(context: Context): String =
        chosen(context) ?: Locale.getDefault().language.takeIf { code -> ALL.any { it.first == code } } ?: "en"

    /**
     * Reads the table of the language to speak, and gives it to the core, which says some
     * things itself (why something could not be done) and looks them up in it
     * (crates/smaltino-core/src/words.rs). Called once, before anything is shown.
     */
    fun start(context: Context) {
        current = wanted(context)
        table = if (current == "en") emptyMap() else read(context, current)
        useWords(table)
    }

    private fun read(context: Context, code: String): Map<String, String> = try {
        val words = JSONObject(context.assets.open("$code.json").bufferedReader().use { it.readText() })
        words.keys().asSequence().associateWith(words::getString)
    } catch (e: Exception) {
        // Without its table the app speaks English, which is better than not starting.
        emptyMap()
    }

    /** Whether the app speaks another language than it should by now: the phone's was changed. */
    fun stale(context: Context): Boolean = wanted(context) != current

    /** Chooses a language, or with null goes back to the phone's, and starts the app again in it. */
    fun choose(context: Context, code: String?) {
        // Written before the app is stopped, so not left to be written later.
        settings(context).edit().apply { if (code == null) remove(KEY) else putString(KEY, code) }.commit()
        restart(context)
    }

    /**
     * Starts the app again from nothing: texts are put into words once, many of them when
     * the app starts, so another language needs another start.
     */
    fun restart(context: Context) {
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component ?: return
        context.startActivity(Intent.makeRestartActivityTask(launch))
        Runtime.getRuntime().exit(0)
    }

    internal fun word(text: String): String = table[text] ?: text
}

/**
 * A text in the user's language, with `{name}` in it replaced by the value given for `name`:
 * all of them at once, so that a value that holds `{room}` (a name can) stays as it is. A
 * value that could turn the writing around is set apart from the words around it ([inSentence]).
 */
fun t(text: String, vararg values: Pair<String, Any?>): String {
    val said = Language.word(text)
    if (values.isEmpty()) return said
    val given = values.toMap()
    return PLACE.replace(said) { place ->
        val name = place.groupValues[1]
        if (name in given) inSentence(given[name]) else place.value
    }
}

/** Where a value goes in a text: `{name}`. */
private val PLACE = Regex("""\{(\w+)\}""")

/**
 * A value as it goes into a sentence. Words (a name of a person, a room, a file) with a
 * letter written from right to left in them, or a mark that sets the direction of writing,
 * are put between U+2068 and U+2069 (an isolate, in Unicode's terms): what is in them then
 * turns nothing of the sentence around (after a file's name with a right-to-left override,
 * U+202E, in it, the app's own words read backwards), and the sentence keeps its own
 * direction where a name in Hebrew begins it.
 * Anything else is left as it is, numbers too: the app's languages are all written from
 * left to right, and there such words change nothing. The web's and iOS's `t` do the same.
 */
internal fun inSentence(value: Any?): String {
    val words = value.toString()
    return if (value is CharSequence && words.codePoints().anyMatch { turnsWriting(it) }) "\u2068$words\u2069" else words
}

/** Whether a character is a letter written from right to left, or a mark that sets the direction of writing. */
private fun turnsWriting(c: Int): Boolean =
    c in 0x0590..0x08FF || c in 0xFB1D..0xFDFF || c in 0xFE70..0xFEFF || c in 0x10800..0x10FFF || c in 0x1E800..0x1EFFF ||
        c == 0x061C || c == 0x200E || c == 0x200F || c in 0x202A..0x202E || c in 0x2066..0x2069
