package net.oele.smaltino.ui

// The formatting bar over the box: Markdown marks put around what is selected (or at the
// cursor), which the core makes into formatting when the message goes. A mark already
// around the selection is taken away again. As on the web (formatting.ts), mark for mark.
// Markdown has none for underlining: that is the element Matrix has for it, which the core
// leaves out of the message's plain text (underline.rs). Nor for hiding something (a spoiler):
// how that is written the core says (hide_selected.rs), which can tell whether it is hidden.

import net.oele.smaltino.hideSelected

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
    Mark.CODE to ("`" to "`"),
)

/** `text` with `mark` applied to what lies between `start` and `end`. */
fun marked(text: String, start: Int, end: Int, mark: Mark): Marked {
    if (mark == Mark.SPOILER) {
        val done = hideSelected(text, start.toUInt(), end.toUInt())
        return Marked(done.text, done.start.toInt(), done.end.toInt())
    }
    val around = AROUND[mark]
    if (around != null) {
        // Code over several lines is a block of its own.
        val fence = mark == Mark.CODE && '\n' in text.substring(start, end)
        val open = if (fence) "```\n" else around.first
        val close = if (fence) "\n```" else around.second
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
