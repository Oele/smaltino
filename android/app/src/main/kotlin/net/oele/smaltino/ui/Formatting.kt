package net.oele.smaltino.ui

// The formatting bar over the box: Markdown marks put around what is selected (or at the
// cursor), which the core makes into formatting when the message goes. A mark already
// around the selection is taken away again. As on the web (formatting.ts), mark for mark.
// Markdown has none for underlining: that is the element Matrix has for it, which the core
// leaves out of the message's plain text (underline.rs). Nor for hiding something (a spoiler):
// the core reads `||` for that, and leaves what is hidden out of the plain text (spoilers.rs).

/** What the bar offers. */
enum class Mark { BOLD, ITALIC, UNDERLINE, STRIKE, SPOILER, CODE, LINK, QUOTE, BULLETS, NUMBERS }

/** The words of the box after a mark, and what is selected then. */
data class Marked(val text: String, val start: Int, val end: Int)

/** The marks put around words. */
private val AROUND = mapOf(
    Mark.BOLD to ("**" to "**"),
    Mark.ITALIC to ("_" to "_"),
    Mark.UNDERLINE to ("<u>" to "</u>"),
    Mark.STRIKE to ("~~" to "~~"),
    Mark.SPOILER to ("||" to "||"),
    Mark.CODE to ("`" to "`"),
)

/** `text` with `mark` applied to what lies between `from` and `until`. */
fun marked(text: String, from: Int, until: Int, mark: Mark): Marked {
    var start = from
    var end = until
    val around = AROUND[mark]
    if (around != null) {
        // (Marks with a space inside them hide nothing.)
        if (mark == Mark.SPOILER) {
            while (start < end && text[start].isWhitespace()) start++
            while (start < end && text[end - 1].isWhitespace()) end--
        }
        // Code over several lines is a block of its own; whole lines are hidden, a list or a
        // block of code too, by marks on lines of their own.
        val lines = '\n' in text.substring(start, end)
        val whole = (start == 0 || text[start - 1] == '\n') && (end == text.length || text[end] == '\n')
        val fence = if (lines && mark == Mark.CODE) "```" else if (lines && whole && mark == Mark.SPOILER) "||" else null
        val open = fence?.plus("\n") ?: around.first
        val close = fence?.let { "\n$it" } ?: around.second
        val opened = start >= open.length && text.substring(start - open.length, start) == open
        val closed = end + close.length <= text.length && text.substring(end, end + close.length) == close
        if (opened && closed) {
            return Marked(text.substring(0, start - open.length) + text.substring(start, end) + text.substring(end + close.length), start - open.length, end - open.length)
        }
        return Marked(text.substring(0, start) + open + text.substring(start, end) + close + text.substring(end), start + open.length, end + open.length)
    }
    if (mark == Mark.LINK) {
        // The words as the link's, and the address to be typed: selected, to type over.
        val before = text.substring(0, start) + "[" + text.substring(start, end) + "]("
        val address = "https://"
        return Marked(before + address + ")" + text.substring(end), before.length, before.length + address.length)
    }
    val before: (Int) -> String = when (mark) {
        Mark.QUOTE -> { _ -> "> " }
        Mark.BULLETS -> { _ -> "- " }
        else -> { n -> "${n + 1}. " }
    }
    val first = text.lastIndexOf('\n', start - 1) + 1
    val toBreak = text.indexOf('\n', end)
    val to = if (toBreak < 0) text.length else toBreak
    val lines = text.substring(first, to).split('\n')
    val pattern = if (mark == Mark.NUMBERS) Regex("^\\d+\\. ") else Regex("^" + Regex.escape(before(0)))
    val all = lines.all { pattern.containsMatchIn(it) }
    val changed = lines.mapIndexed { n, line -> if (all) pattern.replaceFirst(line, "") else before(n) + line }.joinToString("\n")
    return Marked(text.substring(0, first) + changed + text.substring(to), first, first + changed.length)
}
