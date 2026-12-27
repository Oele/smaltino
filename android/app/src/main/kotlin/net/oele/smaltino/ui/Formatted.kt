package net.oele.smaltino.ui

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.DividerDefaults
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.CollectionItemInfo
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.collectionItemInfo
import androidx.compose.ui.text.style.TextAlign
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Paint
import android.os.Build
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.getTextLayoutResult
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.unit.Constraints
import net.oele.smaltino.t
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.text.style.TextIndent
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.TextUnit
import androidx.compose.runtime.setValue
import android.net.Uri
import android.text.Html
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.material3.ripple
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.ParagraphStyle
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.fromHtml
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import net.oele.smaltino.Client
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MessageLink
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.em
import java.util.Locale

/**
 * An address in running text: with `http://` or `https://`, or written from `www.` on with a
 * dot after that (followed as `https://`, [withScheme]). What ends a sentence after it is not
 * part of it, nor is a space that keeps words together (no-break): JavaScript's `\s` is one
 * that counts that as a space, and Java's is not. As on the web (MessageText.tsx) and on iOS
 * (Links.swift).
 */
internal val ADDRESS = Regex("""https?://[^\s\u00A0<>"']+|(?<![\w.@/:-])www\.[^\s\u00A0<>"'.]+\.[^\s\u00A0<>"']+""")

/** Where an address leads: one written from `www.` on, to `https://` and it. */
internal fun withScheme(address: String): String = if (address.startsWith("www.")) "https://$address" else address
private val AFTER_AN_ADDRESS = charArrayOf('.', ',', ';', ':', '!', '?', ')', ']', '…')

/**
 * Follows a link into Matrix (to a room or a message) inside the app, given its address.
 * None where links are just links.
 */
val LocalMatrixLinks = compositionLocalOf<((String) -> Unit)?> { null }

/** The beginnings of links into Matrix rather than to a page: matrix.to's, the project's own (the same), `matrix:`. */
private val INTO_MATRIX = listOf("https://matrix.to/#/", "https://links.smaltino.org/#/", "https://links.smaltino.org#/", "matrix:")

/** Whether a link leads into Matrix rather than to a page. */
private fun intoMatrix(address: String) = INTO_MATRIX.any { address.startsWith(it) }

/** A link in a message: one into Matrix is followed here, any other is the system's to open. */
private fun linkTo(address: String, links: TextLinkStyles, follow: ((String) -> Unit)?): LinkAnnotation =
    if (follow != null && intoMatrix(address)) {
        LinkAnnotation.Clickable("matrix", links) { follow(address) }
    } else {
        LinkAnnotation.Url(address, links)
    }

/** A link that names someone rather than leading somewhere: a mention. */
private const val MENTION = "https://matrix.to/#/@"
private const val MENTION_BEFORE_ID = "https://matrix.to/#/"

/**
 * Who a mention's address names: what follows "#/", up to anything after the ID. (Split before
 * it is decoded: an escaped slash is part of the ID.)
 */
internal fun personIn(address: String): String =
    Uri.decode(address.removePrefix(MENTION_BEFORE_ID).substringBefore('?').substringBefore('/'))

/** The link to someone: their ID as one part of it, with a slash or a percent sign in it escaped. */
internal fun personLink(userId: String): String = MENTION_BEFORE_ID + buildString {
    for (byte in userId.encodeToByteArray()) {
        val c = (byte.toInt() and 0xFF).toChar()
        if (c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c in "-._~@:") append(c) else append("%%%02X".format(Locale.ROOT, c.code))
    }
}

/** A mention in the formatting, with its words: whatever they are, the person's name goes there. */
private val MENTION_LINK = Regex("""<a\b([^>]*?)\bhref="(https://matrix\.to/#/@[^"]*)"([^>]*)>(.*?)</a>""", RegexOption.DOT_MATCHES_ALL)

/** Someone as a mention shows them: the name they go by in the room now, and their picture. */
data class Named(val name: String, val avatarUrl: String?)

/**
 * The people of the room the messages are in, for the mentions in them. [lookup] finds no one
 * until [want] was called and the room's members have come; someone not in the room is never
 * found.
 */
class People(val client: Client, val me: String, val lookup: (String) -> Named?, val want: () -> Unit)

/** The people of the room being shown; none outside one. */
val LocalPeople = compositionLocalOf<People?> { null }

/**
 * Says something that was done, for a moment, on the conversation's [Toast] ("Code
 * copied."); nothing is said outside a conversation.
 */
val LocalSaid = compositionLocalOf<(String) -> Unit> { {} }

/** Where a mention of someone in the room is drawn as a pill: over its words, whose it is. */
private const val PILL = "pill"

/** Whose pill it is where the message names everyone in the room: no one's ID looks like this. */
private const val ROOM = "@room"

/** Where an emoji of the sender's own is drawn as its picture: over its name, its address. */
private const val EMOJI = "emoji"

/** The made-up address of a link that stands for such an emoji while the formatting is read. */
private const val EMOJI_LINK = "smaltino-emoji:"

/** An emoji of the sender's own as the core hands it on: its address and its name. */
private val EMOJI_PICTURE = Regex("""<img\b[^>]*\bdata-mxc="([^"]*)"[^>]*\balt="([^"]*)"[^>]*>""")

/**
 * The parts of a message its writer hid that its reader has opened, by number
 * (`MessageLink.hidden`): none as it comes, nor once it was corrected.
 */
@Composable
fun rememberOpened(body: EventBody): MutableState<Set<Int>> = remember(wordsOf(body).second) { mutableStateOf(emptySet()) }

/**
 * The links of a message that its reader can see, each once: of one that hides a part of
 * itself, not those in a part that is not among [opened]. Null where it hides nothing (the
 * core then names none). A link that is not in sight is not named anywhere: not in the
 * message's menu, not by a preview of its page, and nobody is asked for one. As on the web and
 * iOS.
 */
fun linksInSight(links: List<MessageLink>?, opened: Set<Int>): List<String>? =
    links?.filter { link -> link.hidden.let { it == null || it.toInt() in opened } }?.map { it.url }?.distinct()

/** What a message says, and its formatting where it has any. */
private fun wordsOf(body: EventBody): Pair<String, String?> = when (body) {
    is EventBody.Text -> body.text to body.html
    is EventBody.Notice -> body.text to body.html
    is EventBody.Emote -> body.text to body.html
    // The words under a file are drawn as a message's are: a name in them is a pill.
    is EventBody.Media -> body.text to body.html
    is EventBody.Gallery -> body.text to body.html
    else -> messageText(body).first to null
}

/**
 * The words of a message as they are to be shown: with the sender's formatting, if there
 * is any, and with addresses that can be followed. The core has cleaned the formatting of
 * anything that does more than format. [opened] is what of it was hidden and is not any more.
 * Where the message is for everyone in the room (the core says so, [namesRoom]), "@room" in it
 * is a mention, as a person's name is.
 */
@Composable
fun formatted(body: EventBody, opened: MutableState<Set<Int>>, namesRoom: Boolean, onPerson: (String) -> Unit): AnnotatedString {
    val (text, html) = wordsOf(body)
    val links = TextLinkStyles(
        SpanStyle(color = MaterialTheme.colorScheme.primary, textDecoration = TextDecoration.Underline),
    )
    val toPerson by rememberUpdatedState(onPerson)
    // A touch on code among words copies it, as the button of a block of code copies that.
    val context = LocalContext.current
    val say = LocalSaid.current
    val toCode by rememberUpdatedState<(String) -> Unit> { code -> copyCode(context, say, code) }
    val follow = LocalMatrixLinks.current
    // The room's members are asked for once a message names someone.
    val people = LocalPeople.current
    if (html?.contains(MENTION) == true) LaunchedEffect(people) { people?.want() }
    // What its writer hid stays hidden until it is touched: which of them have been. It is
    // covered by a block of the words' own colour, as on the web.
    var shown by opened
    val cover = MaterialTheme.colorScheme.onBackground
    val dress = Dress(lettersOf(LocalTextStyle.current), quoteStep(LocalDensity.current), MaterialTheme.colorScheme.onSurfaceVariant)
    return remember(text, html, links, shown, follow, people, cover, dress, namesRoom) {
        val words = if (html == null) {
            AnnotatedString(text)
        } else {
            fromFormatted(html, links, cover, shown, follow, people, dress, onShow = { shown = shown + it }, onCode = { toCode(it) }) { toPerson(it) }
        }
        // Formatting that came to nothing leaves the plain words.
        withAddresses(if (words.text.isBlank()) AnnotatedString(text) else words, links, follow) { toPerson(it) }
            .let { if (namesRoom) withRoom(it) else it }
    }
}

/**
 * Words that are no message (what a room is about), with the addresses in them as links, made and
 * followed as those in a message are. Someone's Matrix ID is followed as a link to them.
 */
@Composable
fun linked(text: String): AnnotatedString {
    val links = TextLinkStyles(
        SpanStyle(color = MaterialTheme.colorScheme.primary, textDecoration = TextDecoration.Underline),
    )
    val follow = LocalMatrixLinks.current
    return remember(text, links, follow) { withAddresses(AnnotatedString(text), links, follow) { follow?.invoke(personLink(it)) } }
}

/** What Android makes of the formatting, with the gaps filled that matter in a chat. */
private fun fromFormatted(
    html: String,
    links: TextLinkStyles,
    cover: Color,
    shown: Set<Int>,
    follow: ((String) -> Unit)?,
    people: People?,
    dress: Dress,
    onShow: (Int) -> Unit,
    onCode: (String) -> Unit,
    onPerson: (String) -> Unit,
): AnnotatedString {
    // The words of each block of code, by its number, as they are copied ([CopyCode]); and
    // of each piece of code among words ([INLINE]).
    val codes = mutableListOf<String>()
    val inline = mutableListOf<String>()
    val prepared = html
        // (The marks of where room is left are the app's alone: see [spaced]. And so are
        // the markup of what is drawn on, see [DRESS], and the marks of a table's cells.)
        .filterNot { it in MARKS || it in TABLE_MARKS }
        .replace(Regex("</?annotation\\b[^>]*>"), "")
        // A mention of someone in the room names them as they go by there now, as in
        // Element, whatever words the writer's app put in it (Element X puts the ID).
        .let { formatting ->
            if (people == null) return@let formatting
            formatting.replace(MENTION_LINK) { link ->
                val (before, address, after) = link.destructured
                val person = people.lookup(personIn(address)) ?: return@replace link.value
                "<a${before}href=\"$address\"$after>${Html.escapeHtml(person.name)}</a>"
            }
        }
        .let { withCovers(it, shown) }
        // Code is shown in a typewriter's letters, a little smaller, on a ground of its own
        // (drawn by [Words]), as on the web. A block of it keeps its lines and the spaces
        // that set them in, with room around them on its ground; code in a line of words
        // has a little room either side, a space that does not break (and that a screen
        // reader passes over), on the ground with it.
        .replace(PRE) { block ->
            val inner = block.groupValues[1].replace(Regex("</?code[^>]*>"), "")
            codes += codeOf(inner)
            val lines = keptSpaces(inner.trim('\n'))
            "<p>$ABOVE<annotation $DRESS=\"$BLOCK${codes.lastIndex}\"><tt>${lines.replace("\n", "<br>")}</tt></annotation>$BELOW</p>"
        }
        .replace(Regex("<code[^>]*>(.*?)</code>", RegexOption.DOT_MATCHES_ALL)) { code ->
            inline += inlineCodeOf(code.groupValues[1])
            codeInALine(code.groupValues[1], inline.lastIndex)
        }
        .let(::withTables)
        .let(::withLists)
        .let(::withQuotes)
        // A line across, with room above and under it; a heading, with room above it.
        .replace(Regex("<hr[^>]*>"), "<p>$AROUND———$AROUND</p>")
        .replace(Regex("(<h[1-6]\\b[^>]*>)"), "$1$AROUND")
        .replace(Regex("(</h[1-6]>)"), "$UNDER$1")
        // What stands by itself (a paragraph, a list, a quote, a block of code, a table: all
        // of them paragraphs by now) leaves room under it.
        .replace("</p>", "$UNDER</p>")
        // An emoji of the sender's own: its name, in a link that marks where its picture goes.
        .replace(EMOJI_PICTURE) { picture ->
            val (address, name) = picture.destructured
            "<a href=\"$EMOJI_LINK$address\">${name.ifEmpty { "□" }}</a>"
        }
    val shown = spaced(withoutEmptyEnd(AnnotatedString.fromHtml(prepared, links)), dress.letters.value / 2)
    // A mention is a name, not somewhere to go: a touch shows who it is.
    val named = buildAnnotatedString {
        // The words, each mention of someone in the room in a place of its own, where a pill
        // is drawn (see [Words]) with the same words for what is read out: nothing moves.
        // And each emoji of the sender's own in a place of its own, where its picture goes.
        val pills = shown.getLinkAnnotations(0, shown.length)
            .filter { link ->
                val to = (link.item as? LinkAnnotation.Url)?.url
                to != null && link.end > link.start &&
                    (to.startsWith(EMOJI_LINK) || to.startsWith(MENTION) && people?.lookup(personIn(to)) != null)
            }
            .sortedBy { it.start }
        var at = 0
        for (pill in pills) {
            if (pill.start < at) continue
            append(shown.text.substring(at, pill.start))
            val to = (pill.item as LinkAnnotation.Url).url
            val words = shown.text.substring(pill.start, pill.end)
            if (to.startsWith(EMOJI_LINK)) {
                val address = to.removePrefix(EMOJI_LINK)
                appendInlineContent("$EMOJI:$address", words)
                addStringAnnotation(EMOJI, address, pill.start, pill.end)
            } else {
                val who = personIn(to)
                appendInlineContent("$PILL:$who", words)
                addStringAnnotation(PILL, who, pill.start, pill.end)
            }
            at = pill.end
        }
        append(shown.text.substring(at))
        for (span in shown.spanStyles) addStyle(span.item, span.start, span.end)
        // What is drawn on, and how its words stand: code a little smaller, quotes in a
        // quieter colour, and each set in as far as its bar or ground asks (see [Words]).
        val dressed = shown.getStringAnnotations(DRESS, 0, shown.length)
        for (part in dressed) addStringAnnotation(DRESS, part.item, part.start, part.end)
        // Each block of code that stands as one (not one in a list or a table, which is code
        // on each of its lines) with its words as they are copied, once.
        val copied = mutableSetOf<Int>()
        for (part in dressed) {
            val number = part.item.takeIf { it.startsWith(BLOCK) }?.removePrefix(BLOCK)?.toIntOrNull() ?: continue
            if (copied.add(number)) codes.getOrNull(number)?.let { addStringAnnotation(COPY, it, part.start, part.end) }
        }
        // Each piece of code among words, but one in a link (that stays a link), copies its
        // words when touched, and is marked with them for what is read out ([INLINE]). (An
        // address in it is no link then, as on the web and iOS.)
        val linked = shown.getLinkAnnotations(0, shown.length)
        for (piece in shown.getStringAnnotations(INLINE, 0, shown.length)) {
            val words = piece.item.toIntOrNull()?.let(inline::getOrNull) ?: continue
            if (piece.end <= piece.start || linked.any { it.start < piece.end && piece.start < it.end }) continue
            // (With a style of its own that keeps its look: one without is drawn as a link,
            // underlined, which code is not, on the web and iOS either.)
            addLink(LinkAnnotation.Clickable(INLINE, CODE_LOOKS) { onCode(words) }, piece.start, piece.end)
            addStringAnnotation(COPY_INLINE, words, piece.start, piece.end)
        }
        val quotes = quotesIn(shown)
        for (quote in quotes) addStyle(SpanStyle(color = dress.muted), quote.start, quote.end)
        for (code in dressed.filter { it.item == CODE || it.item.startsWith(BLOCK) }) addStyle(SpanStyle(fontSize = CODE_SIZE.em), code.start, code.end)
        val step = dress.step.value
        val pad = dress.letters.value * BLOCK_ACROSS
        val paragraphs = shown.paragraphStyles.map { it.item to (it.start until it.end) } +
            quotes.map { quote ->
                val indent = (quote.depth * step).sp
                ParagraphStyle(textIndent = TextIndent(indent, indent)) to (quote.start until quote.end)
            } +
            blocksIn(shown, quotes).map { block ->
                val indent = (block.depth * step + pad).sp
                ParagraphStyle(textIndent = TextIndent(indent, indent)) to (block.start until block.end)
            }
        for ((paragraph, range) in nested(paragraphs)) addStyle(paragraph, range.first, range.last + 1)
        for (link in shown.getLinkAnnotations(0, shown.length)) {
            val to = (link.item as? LinkAnnotation.Url)?.url
            if (to != null && to.startsWith(EMOJI_LINK)) {
                continue
            } else if (to != null && to.startsWith(HIDDEN)) {
                val number = to.removePrefix(HIDDEN).toIntOrNull() ?: continue
                val plain = TextLinkStyles(SpanStyle(color = cover, background = cover, textDecoration = TextDecoration.None))
                addLink(LinkAnnotation.Clickable(COVERED, plain) { onShow(number) }, link.start, link.end)
            } else if (to != null && to.startsWith(MENTION)) {
                val who = personIn(to)
                val named = TextLinkStyles(links.style?.copy(textDecoration = TextDecoration.None))
                addLink(LinkAnnotation.Clickable("person", named) { onPerson(who) }, link.start, link.end)
            } else if (to != null && follow != null && intoMatrix(to)) {
                addLink(LinkAnnotation.Clickable("matrix", links) { follow(to) }, link.start, link.end)
            } else {
                addLink(link.item as? LinkAnnotation.Url ?: continue, link.start, link.end)
            }
        }
    }
    return named
}

/**
 * Paragraphs end in empty lines, which a single message has no use for: the words without
 * them (and without other space at the end, but for the room after code in a line).
 */
private fun withoutEmptyEnd(words: AnnotatedString): AnnotatedString {
    val code = words.getStringAnnotations(DRESS, 0, words.length).filter { it.item == CODE }.maxOfOrNull { it.end } ?: 0
    var end = words.length
    while (end > code && words.text[end - 1].isWhitespace()) end--
    return if (end == words.length) words else words.subSequence(0, end)
}

/**
 * The paragraph styles of a message as Compose takes them: one inside another (a quote and
 * a paragraph in it), but none partly over another. Outer ones first where two begin at
 * the same place, as Compose asks; one that would lie partly over another is left out
 * rather than have the message not shown at all.
 */
private fun nested(paragraphs: List<Pair<ParagraphStyle, IntRange>>): List<Pair<ParagraphStyle, IntRange>> {
    val open = mutableListOf<Int>()
    return paragraphs
        .filter { (_, range) -> !range.isEmpty() }
        .sortedWith(compareBy<Pair<ParagraphStyle, IntRange>> { it.second.first }.thenByDescending { it.second.last })
        .filter { (_, range) ->
            while (open.isNotEmpty() && range.first > open.last()) open.removeAt(open.lastIndex)
            if (open.isNotEmpty() && range.last > open.last()) return@filter false
            open.add(range.last)
            true
        }
}

/**
 * The marks put into the formatting where room is to be left between the things that stand
 * by themselves, as the web leaves it (styles.css, `.formatted`) and iOS (Formatted.swift):
 * 16 under a paragraph, a list, a quote, a block of code or a table, 4 between the things of
 * a list, 24 above a heading and around a line across. Characters that Unicode keeps for a
 * program's own use, never written in a message; any that came in one are taken out first.
 */
private const val UNDER = '﷐'
private const val BETWEEN = '﷑'
private const val AROUND = '﷒'

/**
 * The marks above and under a block of code, inside its paragraph: the room on its ground
 * there, half a line's letters high (as the web's `padding: 0.5em`), comes on top of
 * whatever room is left between it and what is next to it, also at the start and the end
 * of a message.
 */
private const val ABOVE = '﷓'
private const val BELOW = '﷔'
private const val MARKS = "$UNDER$BETWEEN$AROUND$ABOVE$BELOW"

/** The room a mark asks for, in sp: it grows with the size of text the device is set to. */
private fun roomOf(mark: Char): Float = when (mark) {
    UNDER -> 16f
    BETWEEN -> 4f
    AROUND -> 24f
    else -> 0f
}

/** What stands beside a mark and goes with it: the formatting's line breaks and spaces. */
private const val BESIDE_A_MARK = " \t\n"

/** Lines exactly as high as said, whatever the theme's text style sets. */
private val ROOM_LINES = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)

/**
 * The words with the room that the marks ask for (see [UNDER]), in place of the marks and
 * the line breaks beside them; none above the first thing and none under the last. Where
 * several ask for room at one place, the most is left, as margins in a browser do.
 *
 * The room is a line break of its own: to Compose a paragraph of a single "\n", in letters
 * too small to count, laid out as two lines (the one it ends and the empty one after it),
 * each half the room high. Words in one `Text` have no other way to stand apart; and a line
 * break beside such a paragraph would be an empty line more, so there is none. The words
 * read as they did, each thing on a line of its own.
 *
 * The room on a block of code's ground above and under it ([ABOVE], [BELOW]: `pad` sp each)
 * is added to that, and is there at the start and the end of the words too.
 */
private fun spaced(words: AnnotatedString, pad: Float): AnnotatedString {
    val text = words.text
    if (text.none { it in MARKS }) return words
    return buildAnnotatedString {
        var copied = 0
        var at = 0
        while (at < text.length) {
            if (text[at] !in MARKS) {
                at++
                continue
            }
            var start = at
            while (start > copied && text[start - 1] in BESIDE_A_MARK) start--
            var end = at
            var room = 0f
            var pads = 0
            while (end < text.length && (text[end] in MARKS || text[end] in BESIDE_A_MARK)) {
                room = maxOf(room, roomOf(text[end]))
                if (text[end] == ABOVE || text[end] == BELOW) pads++
                end++
            }
            append(words.subSequence(copied, start))
            val between = if (length > 0 && end < text.length) room else 0f
            if (between > 0f || pads > 0) {
                withStyle(ParagraphStyle(lineHeight = ((between + pads * pad) / 2).sp, lineHeightStyle = ROOM_LINES)) {
                    withStyle(SpanStyle(fontSize = 1.sp)) { append('\n') }
                }
            }
            copied = end
            at = end
        }
        append(words.subSequence(copied, text.length))
    }
}

/** Where a span begins or ends in the formatting: one that hides what is in it has [SPOILER]. */
private val SPAN = Regex("</?span\\b[^>]*>")
private const val SPOILER = " data-mx-spoiler"

/** The made-up address that stands for something hidden, before its number in the message. */
private const val HIDDEN = "smaltino-hidden:"

/**
 * What the writer hid (a spoiler) is a link of this name for as long as it is covered: its
 * words are drawn in the colour of the block over them, as long as they are, and a touch shows
 * them. Those who hear the screen read are told only that something is hidden ([heard]), and
 * have an action to show it ([wordActions]). As on the web (MessageText.tsx, `COVERED`) and iOS
 * (Formatted.swift, `CoveredKey`).
 */
private const val COVERED = "hidden"

/**
 * What the writer hid, covered ([COVERED]) unless its number, the first in the message 0, is
 * among [shown]: in a link by that number, without its formatting. All that is in it, also
 * where it holds spans of its own (words in a colour, or something hidden again, which is one
 * with it).
 */
private fun withCovers(html: String, shown: Set<Int>): String {
    if (SPOILER !in html) return html
    return buildString {
        var written = 0
        var number = 0
        var from = 0
        // How many spans deep in what is hidden: 0 outside it.
        var deep = 0
        fun covered(until: Int) {
            val words = html.substring(from, until)
            if (number in shown) {
                append(words)
            } else {
                // (An emoji of the sender's own by its name: there is always something to touch.)
                val plain = words.replace(EMOJI_PICTURE) { it.groupValues[2].ifEmpty { "□" } }.replace(Regex("<[^>]+>"), "")
                append("<a href=\"$HIDDEN$number\">$plain</a>")
            }
            number++
        }
        for (span in SPAN.findAll(html)) {
            val begins = !span.value.startsWith("</")
            if (deep > 0) {
                deep += if (begins) 1 else -1
                if (deep == 0) {
                    covered(span.range.first)
                    written = span.range.last + 1
                }
            } else if (begins && SPOILER in span.value) {
                append(html, written, span.range.first)
                from = span.range.last + 1
                deep = 1
            }
        }
        // (The core closes every span. One that is not hides all that follows.)
        if (deep > 0) covered(html.length) else append(html, written, html.length)
    }
}

private val LIST = Regex("<(ul|ol)([^>]*)>((?:(?!<[uo]l[ >]).)*?)</\\1>", RegexOption.DOT_MATCHES_ALL)
private val ITEM = Regex("<li[^>]*>(.*?)(?:</li>|(?=<li[ >])|$)", RegexOption.DOT_MATCHES_ALL)
private val STARTS_AT = Regex("""start="?(\d+)""")

/** How far a list's lines stand in: once for each list they are in. */
private const val IN = "\u2003"

/**
 * Lists written out as lines that begin with a dot or their number: Android's own reading
 * of formatting counts nothing. The innermost lists are done first; a list inside an item
 * follows it, one step further in.
 */
private fun withLists(html: String): String {
    var now = html
    repeat(6) {
        val next = LIST.replace(now) { list ->
            var number = STARTS_AT.find(list.groupValues[2])?.groupValues?.get(1)?.toIntOrNull() ?: 1
            val numbered = list.groupValues[1] == "ol"
            val items = ITEM.findAll(list.groupValues[3]).map { item ->
                val mark = if (numbered) "${number++}." else "•"
                val said = item.groupValues[1].trim()
                // A thing written in paragraphs (in markdown: with empty lines between the
                // things) stands as far from the next as a paragraph does, and its paragraphs
                // from each other; as on the web.
                val loose = said.startsWith("<p>")
                val written = said
                    .replace(Regex("(?:<p>|<br>)$IN"), "<br>$IN$IN")
                    .replace(Regex("</p>\\s*<p>"), "$UNDER<br>$IN$IN")
                    .replace("<p>", "")
                    .replace("</p>", "")
                    .trim()
                    .let(::linesOfCodeInAThing)
                "$IN$mark $written" to loose
            }.toList()
            // Each thing leaves a little room under it before the next (see [spaced]); a list
            // in a thing of another is part of that thing, and leaves none of its own after it.
            "<p>" + items.mapIndexed { n, (line, loose) ->
                if (n == items.lastIndex) line else line + (if (loose) UNDER else BETWEEN) + "<br>"
            }.joinToString("") + "</p>"
        }
        if (next == now) return now
        now = next
    }
    return now
}

private val TABLE = Regex("<table[^>]*>(.*?)</table>", RegexOption.DOT_MATCHES_ALL)
private val ROW = Regex("<tr[^>]*>(.*?)</tr>", RegexOption.DOT_MATCHES_ALL)
private val CELL = Regex("<(t[hd])([^>]*)>(.*?)</t[hd]>", RegexOption.DOT_MATCHES_ALL)
private val TABLE_HEAD = Regex("<thead[^>]*>.*?</thead>", RegexOption.DOT_MATCHES_ALL)
private val CAPTION = Regex("<caption[^>]*>(.*?)</caption>", RegexOption.DOT_MATCHES_ALL)

/** How a cell's words stand, as the core hands it on (`align`), or as a style says it. */
private val ALIGNED = Regex("""(?:\balign="|text-align:\s*)(left|center|right)""")

/**
 * The marks put into the formatting around a table, which [Words] draws as a grid: where it
 * begins (in a [DRESS] mark of [TABLE_LOOKS] that says how its cells stand), where each of its
 * cells and rows ends, and where it ends. Characters that Unicode keeps for a program's own
 * use, as [UNDER] is. They stay in the words, never drawn: [Words] finds the table and its
 * cells by them ([tablesIn]), and an address written in a cell ends at one.
 */
private const val TABLE_BEGINS = '﷕'
private const val CELL_ENDS = '﷖'
private const val ROW_ENDS = '﷗'
private const val TABLE_ENDS = '﷘'
internal const val TABLE_MARKS = "$TABLE_BEGINS$CELL_ENDS$ROW_ENDS$TABLE_ENDS"

/**
 * A table, marked to be drawn as a grid (see [TABLE_BEGINS]): each row's cells, with their
 * words and formatting, between the marks. How each stands is said at its start, two
 * letters for each cell, the rows apart by "/": `h` for a heading (bold, as on the web) or
 * `d`, then `l`, `c` or `r` as its writer aligned it, or `s` (at the start) where they did
 * not; a heading without stands in the middle, as a browser has it. What is above the rows
 * (a caption) is a line of words over the table. A block of code in a cell is code in each
 * of its lines; its paragraphs and line breaks are lines in it.
 */
private fun withTables(html: String): String =
    html.replace(TABLE) { table ->
        val inner = table.groupValues[1]
        val head = TABLE_HEAD.find(inner)?.range
        val rows = ROW.findAll(inner).map { row ->
            CELL.findAll(row.groupValues[1]).map { cell ->
                val heading = cell.groupValues[1] == "th" || head != null && row.range.first in head
                val aligned = ALIGNED.find(cell.groupValues[2])?.groupValues?.get(1)?.first() ?: if (heading) 'c' else 's'
                val words = linesOfCode(cell.groupValues[3], "<br>")
                    .replace(Regex("</p>\\s*<p[^>]*>"), "<br>")
                    .replace(Regex("</?p[^>]*>"), "")
                    .trim()
                Triple(heading, aligned, if (heading && words.isNotEmpty()) "<b>$words</b>" else words)
            }.toList()
        }.filter { it.isNotEmpty() }.toList()
        val caption = CAPTION.find(inner)?.groupValues?.get(1)?.trim()?.takeIf(String::isNotEmpty)?.let { "<p>$it</p>" }.orEmpty()
        if (rows.isEmpty()) return@replace caption
        val looks = rows.joinToString("/") { row -> row.joinToString("") { (heading, aligned) -> "${if (heading) 'h' else 'd'}$aligned" } }
        "$caption<p><annotation $DRESS=\"$TABLE_LOOKS$looks\">$TABLE_BEGINS</annotation>" +
            rows.joinToString("$ROW_ENDS") { row -> row.joinToString("$CELL_ENDS") { it.third } } + "$TABLE_ENDS</p>"
    }

/**
 * What someone else said, set apart as on the web: behind a bar (drawn by [Words]), in a
 * quieter colour, its paragraphs apart. Each quote is marked as one, with a number of its
 * own: [spaced] cuts the mark into pieces where it leaves room between its paragraphs. A
 * quote in a quote is done first, and stands behind a bar more.
 */
private fun withQuotes(html: String): String {
    var now = html
    var number = 0
    repeat(8) {
        val next = QUOTE_MARKUP.replace(now) { quote ->
            val mark = "<annotation $DRESS=\"$QUOTE${number++}\">"
            // (Compose ends every mark that is open where one ends, not only the last that
            // began: so the quote's begins again after each that is in it, code or a quote.)
            val said = quote.groupValues[1].trim()
                .replace(Regex("</p>\\s*<p>"), "$UNDER<br>")
                .removePrefix("<p>").removeSuffix("</p>")
                .replace("</annotation>", "</annotation>$mark")
            "<p>$mark$said</annotation></p>"
        }
        if (next == now) return now
        now = next
    }
    return now
}

/** A quote with none in it. */
private val QUOTE_MARKUP = Regex("<blockquote[^>]*>((?:(?!<blockquote[\\s>]).)*?)</blockquote>", RegexOption.DOT_MATCHES_ALL)

/**
 * What is drawn on in a message, as the web draws it (styles.css, `.formatted code`, `pre`,
 * `blockquote`): code on a ground of the theme's outline-variant, rounded; a quote behind a
 * bar of that colour. Marked in the formatting with Android's own `<annotation>` (which
 * Compose makes a string annotation of, by this name) around what it covers: [CODE] around
 * code in a line and the room either side of it, [BLOCK] around the lines of a block of
 * code, [QUOTE] and its number around a quote, or a piece of it: a quote's mark ends where
 * one in it ends, and where [spaced] leaves room between its paragraphs, and its pieces are
 * one quote again by their number ([quotesIn]).
 *
 * The words stay one text, as every message's are: read out as one, the code and the quotes
 * in it where they stand. [Words] draws the grounds and the bars behind it, where the text
 * says its lines are. A block's mark has its number after [BLOCK] (the first in a message
 * is 0), by which [COPY] marks it with its words as they are copied.
 */
private const val DRESS = "smaltino"
private const val CODE = "code"
private const val BLOCK = "block:"
private const val QUOTE = "quote:"

/**
 * A table, drawn as a grid rather than as words ([Words]): its mark is around the mark that
 * begins it ([TABLE_BEGINS]), with how its cells stand after [TABLE_LOOKS], as [withTables] says.
 */
private const val TABLE_LOOKS = "table:"

/** Marks a block of code with its words as they are copied, by the button in its corner ([CopyCode]). */
private const val COPY = "smaltino-copy"

/**
 * Code among words copies itself: a button beside each piece would
 * not fit in a sentence. A touch on a piece copies its words, as they were written, and says
 * so as the button of a block of code does ([copyCode]); a long press is the message's, as
 * anywhere on it. One in a link stays a link. As on the web (MessageText.tsx,
 * `INLINE_CODE`) and iOS (Formatted.swift, `codeScheme`).
 *
 * In the formatting, the mark of a piece of code among words ([codeInALine]) also has its
 * number by this name, the first in a message 0: by it [fromFormatted] makes the piece a
 * link that copies it, and marks it by [COPY_INLINE] with its words. To those who hear the
 * screen read, the message has an action for each: "Copy code" ([Words]).
 */
private const val INLINE = "smaltino-inline"

/** How a piece of code among words that copies itself looks as a link: as it did, not underlined. */
private val CODE_LOOKS = TextLinkStyles(SpanStyle(textDecoration = TextDecoration.None))
private const val COPY_INLINE = "smaltino-copy-inline"

/** A block of code in the formatting: what it holds is the first group. */
private val PRE = Regex("<pre[^>]*>(.*?)</pre>", RegexOption.DOT_MATCHES_ALL)

/** The size of code's letters, to the words' (the web's `font-size: 0.9em`). */
private const val CODE_SIZE = 0.9f

/** The room inside a block's ground at either side, in the words' letters (`0.7em`). */
private const val BLOCK_ACROSS = 0.7f

/** How much of its letters' size a ground of code in a line reaches over and under them (`0.05em`). */
private const val CODE_OVER = 0.05f

/**
 * A quote's bar, and the room between it and its words: the web's `3px` and `var(--space-m)`,
 * the room in sp, as it grows with the words.
 */
private val BAR = 3.dp
private val AFTER_BAR = 12.sp

/** What is needed to set code and quotes: the size of the words' letters, a quote's step in, its words' colour. */
private data class Dress(val letters: TextUnit, val step: TextUnit, val muted: Color)

/** The size of the letters in a style, in sp. */
private fun lettersOf(style: TextStyle): TextUnit = if (style.fontSize.isSp) style.fontSize else 16.sp

/** How far a quote's words stand in from where its bar begins, in sp: the bar and the room after it. */
private fun quoteStep(density: Density): TextUnit = with(density) { (BAR.toSp().value + AFTER_BAR.value).sp }

/**
 * Code in a line of words, and the room either side of it, marked to be drawn on; a piece of
 * code among words also with its number ([INLINE]), a line of a block of code (in a list or
 * a table) without.
 */
private fun codeInALine(code: String, inline: Int? = null) =
    "<annotation $DRESS=\"$CODE\"${inline?.let { " $INLINE=\"$it\"" }.orEmpty()}>&nbsp;<tt>$code</tt>&nbsp;</annotation>"

/** The words of a piece of code among words (what its `<code>` holds, as HTML), as they are copied: as its writer wrote them. */
private fun inlineCodeOf(html: String): String = entitiesRead(html.replace(Regex("<br\\s*/?>"), "\n").replace(Regex("<[^>]*>"), ""))

/** A block of code as it is marked here (see [fromFormatted]): its lines are the first group. */
private val BLOCK_MARKUP = Regex("$ABOVE<annotation $DRESS=\"$BLOCK\\d+\"><tt>(.*?)</tt></annotation>$BELOW", RegexOption.DOT_MATCHES_ALL)

/**
 * The words of a block of code (what its `<pre>` holds, as HTML), to be copied: as its writer
 * wrote them, without the markup, and without the line breaks before and after them (markdown
 * ends every block of code in one). As on the web (MessageText.tsx, `codeOf`) and iOS
 * (Formatted.swift, `codeText`).
 */
private fun codeOf(html: String): String =
    entitiesRead(html.replace(Regex("<br\\s*/?>"), "\n").replace(Regex("<[^>]*>"), "")).trim('\n')

/** The blocks of code in a message's formatting, each as [codeOf] has it; none without formatting. */
fun codeBlocksOf(body: EventBody): List<String> {
    val html = when (body) {
        is EventBody.Text -> body.html
        is EventBody.Notice -> body.html
        is EventBody.Emote -> body.html
        is EventBody.Media -> body.html
        is EventBody.Gallery -> body.html
        else -> null
    } ?: return emptyList()
    return PRE.findAll(html).map { codeOf(it.groupValues[1]) }.toList()
}

/** HTML's character references, written out (as iOS's `entitiesRead`); one not known stays as it is. */
private fun entitiesRead(text: String): String =
    if ('&' !in text) {
        text
    } else {
        ENTITY.replace(text) { reference ->
            val name = reference.groupValues[1]
            val number = when {
                name.startsWith("#x") || name.startsWith("#X") -> name.drop(2).toIntOrNull(16)
                name.startsWith("#") -> name.drop(1).toIntOrNull()
                else -> null
            }
            if (number != null) {
                runCatching { String(Character.toChars(number)) }.getOrDefault(reference.value)
            } else {
                NAMED_ENTITIES[name] ?: reference.value
            }
        }
    }

private val ENTITY = Regex("&(#[xX][0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);")
private val NAMED_ENTITIES = mapOf("amp" to "&", "lt" to "<", "gt" to ">", "quot" to "\"", "apos" to "'", "nbsp" to "\u00A0")

/**
 * Where there are only lines (a cell of a table), a block of code is shown as code in each
 * of its lines, those set apart by `between`.
 */
private fun linesOfCode(html: String, between: String): String =
    html.replace(BLOCK_MARKUP) { block -> block.groupValues[1].split("<br>").joinToString(between) { codeInALine(it) } }

/**
 * A block of code in a thing of a list (its words as [withLists] has written them out): as
 * code in each of its lines, each line set in as far as the thing's paragraphs, and the
 * first on a line of its own.
 */
private fun linesOfCodeInAThing(written: String): String =
    written.replace(BLOCK_MARKUP) { block ->
        val lines = block.groupValues[1].split("<br>").joinToString("<br>$IN$IN") { codeInALine(it) }
        // (An em space sets a line in, and is not taken off.)
        val before = written.substring(0, block.range.first).trimEnd(' ', '\t', '\n')
        if (before.isEmpty() || before.endsWith(IN)) lines else "<br>$IN$IN$lines"
    }

/**
 * The lines of a block of code with the spaces that set them in, and that stand together
 * in them, kept: Android's reading of the formatting makes one space of several. A tab goes
 * on to the next of every eighth place, as in a browser. One space of several is left as a
 * space, where a line that is too long can be broken (it is broken, not scrolled: see [Words]).
 */
private fun keptSpaces(code: String): String =
    code.split('\n').joinToString("\n") { line ->
        val spaced = if ('\t' !in line) {
            line
        } else {
            buildString {
                for (c in line) if (c == '\t') repeat(8 - length % 8) { append(' ') } else append(c)
            }
        }
        spaced
            .replace(Regex("^ +")) { "&nbsp;".repeat(it.value.length) }
            .replace(Regex(" {2,}")) { "&nbsp;".repeat(it.value.length - 1) + " " }
    }

/** A quote, or a block of code, from its first character to its last; and how many quotes deep it is. */
private class Part(val start: Int, val end: Int, val depth: Int)

/**
 * The quotes in words: each from its first word to its last, whatever room is between its
 * paragraphs, and how many deep (1 for one in no other).
 */
private fun quotesIn(words: AnnotatedString): List<Part> {
    val quotes = words.getStringAnnotations(DRESS, 0, words.length)
        .filter { it.item.startsWith(QUOTE) }
        .groupBy { it.item.removePrefix(QUOTE).toIntOrNull() ?: 0 }
        .map { (number, pieces) -> Triple(number, pieces.minOf { it.start }, pieces.maxOf { it.end }) }
        .filter { (_, start, end) -> end > start }
    // (A quote in another is numbered before it: so where two cover the same words, the
    // later is the one around.)
    return quotes.map { (number, start, end) ->
        val around = quotes.count { (other, from, to) ->
            other != number && from <= start && end <= to && (from < start || end < to || other > number)
        }
        Part(start, end, 1 + around)
    }
}

/** The blocks of code in words, and how many quotes deep each is. */
private fun blocksIn(words: AnnotatedString, quotes: List<Part>): List<Part> =
    words.getStringAnnotations(DRESS, 0, words.length)
        .filter { it.item.startsWith(BLOCK) && it.end > it.start }
        .map { block -> Part(block.start, block.end, quotes.count { it.start <= block.start && block.end <= it.end }) }

/**
 * Whether words end in a block of code. Its ground then reaches across the message under its
 * last line, and nothing (the message's time) is put beside that line. Nor beside a table
 * they end in: its last row is no line of words (see [Words]).
 */
fun endsInBlock(words: AnnotatedString): Boolean {
    if (words.text.trimEnd().lastOrNull() == TABLE_ENDS) return true
    val end = words.getStringAnnotations(DRESS, 0, words.length).filter { it.item.startsWith(BLOCK) }.maxOfOrNull { it.end } ?: return false
    return words.text.substring(end).isBlank()
}

/** What [Words] draws on, found once for each message. */
private class Grounds(val code: List<IntRange>, val blocks: List<Part>, val quotes: List<Part>)

private fun groundsOf(words: AnnotatedString): Grounds? {
    val code = words.getStringAnnotations(DRESS, 0, words.length).filter { it.item == CODE && it.end > it.start }
    val quotes = quotesIn(words)
    val blocks = blocksIn(words, quotes)
    if (code.isEmpty() && quotes.isEmpty() && blocks.isEmpty()) return null
    return Grounds(code.map { it.start until it.end }, blocks, quotes)
}

/**
 * Draws the grounds of code and the bars of quotes behind laid-out words, where the text
 * says the lines of each are, in `colour`. A block's ground reaches from where its quotes
 * set it in to the right edge of what is drawn on (the words, and the room kept for it at
 * their end): as wide as the message. `letters` is the size of the words' letters, in px.
 */
private fun DrawScope.drawGrounds(laid: TextLayoutResult, grounds: Grounds, colour: Color, letters: Float, code: Paint.FontMetrics) {
    val step = BAR.toPx() + AFTER_BAR.toPx()
    val pad = letters / 2
    // Each block's ground: from half a line's letters over its first line to as much under
    // its last (the room [spaced] left there).
    val blocks = grounds.blocks.map { block ->
        val top = laid.getLineTop(laid.getLineForOffset(block.start)) - pad
        val bottom = laid.getLineBottom(laid.getLineForOffset(block.end - 1)) + pad
        Triple(block, top, bottom)
    }
    for ((block, top, bottom) in blocks) {
        val left = block.depth * step
        // (Code's corner, of a block as of code in a line: Radius.xs, as on the web and iOS.)
        drawRoundRect(colour, Offset(left, top), Size(size.width - left, bottom - top), CornerRadius(Radius.xs.toPx()))
    }
    // Code in a line: on each line it is on, from the room before it to the room after it,
    // as high as the code's letters reach and a little more.
    val over = letters * CODE_SIZE * CODE_OVER
    for (range in grounds.code) {
        val last = laid.getLineForOffset(range.last)
        for (line in laid.getLineForOffset(range.first)..last) {
            val from = maxOf(range.first, laid.getLineStart(line))
            val to = minOf(range.last, laid.getLineEnd(line) - 1)
            if (from > to) continue
            val first = laid.getBoundingBox(from)
            val end = laid.getBoundingBox(to)
            val left = minOf(first.left, end.left)
            val right = maxOf(first.right, end.right)
            val baseline = laid.getLineBaseline(line)
            val top = baseline + code.ascent - over
            drawRoundRect(colour, Offset(left, top), Size(right - left, code.descent - code.ascent + 2 * over), CornerRadius(Radius.xs.toPx()))
        }
    }
    // A quote's bar: from the top of its first line to the bottom of its last, or of the
    // ground of a block that begins or ends it.
    for (quote in grounds.quotes) {
        var top = laid.getLineTop(laid.getLineForOffset(quote.start))
        var bottom = laid.getLineBottom(laid.getLineForOffset(quote.end - 1))
        for ((block, from, to) in blocks) {
            if (block.start >= quote.start && block.end <= quote.end) {
                top = minOf(top, from)
                bottom = maxOf(bottom, to)
            }
        }
        drawRect(colour, Offset((quote.depth - 1) * step, top), Size(BAR.toPx(), bottom - top))
    }
}

/**
 * The words of a message (from [formatted]), with each mention of someone in the room drawn
 * as Element draws it: a pill with their picture and the name they go by, in a colour of its
 * own when it names the reader. A touch on it shows who it is.
 */
@Composable
fun Words(
    words: AnnotatedString,
    onPerson: (String) -> Unit,
    color: Color,
    fontStyle: FontStyle,
    /** Nothing but emoji (the core says so, `emojiOnly`): shown larger than words are. */
    large: Boolean = false,
    /** Told how the words were laid out: where their last line ends, for the time beside it. */
    onTextLayout: (TextLayoutResult) -> Unit = {},
    /**
     * Whether these words offer what can be done with what is among them to those who hear the
     * screen read ([wordActions]): not where they are a part of words that offer it.
     */
    actions: Boolean = true,
) {
    if (large) {
        // Three times the size of words, as Element shows a message of emoji, however many
        // they are; an emoji of the sender's own grows along, sized in the letters' measure.
        val style = LocalTextStyle.current
        val letters = if (style.fontSize.isSp) style.fontSize else 16.sp
        CompositionLocalProvider(LocalTextStyle provides style.copy(fontSize = letters * 3, lineHeight = letters * 3.6f)) {
            Words(words, onPerson, color, fontStyle, large = false, onTextLayout = onTextLayout, actions = actions)
        }
        return
    }
    // A table is drawn as a grid between the words before and after it, each in a Text of
    // its own, with the room between them that the formatting left (see [spaced]).
    val tables = remember(words) { tablesIn(words) }
    if (tables.isNotEmpty()) {
        val pieces = remember(words) {
            buildList {
                var at = 0
                for (table in tables) {
                    if (table.start > at) add(words.subSequence(at, table.start) to null)
                    add(words to table)
                    at = table.end
                }
                if (at < words.length) add(words.subSequence(at, words.length) to null)
            }
        }
        Column(wordActions(words, actions)) {
            for ((index, piece) in pieces.withIndex()) {
                val (said, table) = piece
                if (table != null) {
                    TableGrid(said, table, onPerson, color, fontStyle)
                } else {
                    // (The time goes beside the last line of words only where they end the message.)
                    Words(said, onPerson, color, fontStyle, onTextLayout = if (index == pieces.lastIndex) onTextLayout else ({}), actions = false)
                }
            }
        }
        return
    }
    // Code and quotes are drawn on behind the words (see [DRESS]), where they were laid out.
    // A message with a block of code is as wide as it may be, as on the web, with room at
    // the end of its lines for the block's ground to reach past them, where the button that
    // copies a block stands in its corner ([CopyCode]): its lines end before that.
    val grounds = remember(words) { groundsOf(words) }
    // (Of these words: never another message's, laid out before them in the same place.)
    var laid by remember(words) { mutableStateOf<TextLayoutResult?>(null) }
    val onLaid: (TextLayoutResult) -> Unit = if (grounds == null) {
        onTextLayout
    } else {
        { laid = it; onTextLayout(it) }
    }
    val drawn = if (grounds == null) {
        Modifier
    } else {
        val colour = MaterialTheme.colorScheme.outlineVariant
        val letters = lettersOf(LocalTextStyle.current)
        val code = remember { Paint().apply { typeface = android.graphics.Typeface.MONOSPACE } }
        val across = if (grounds.blocks.isEmpty()) Modifier else Modifier.fillMaxWidth()
        val room = if (grounds.blocks.isEmpty()) Modifier else Modifier.padding(end = COPY_ROOM)
        across
            .drawBehind {
                val shown = laid ?: return@drawBehind
                // (The size and measures of code's letters as Android draws them: the ground
                // of code in a line reaches over and under them as far as a browser's does.)
                code.textSize = letters.toPx() * CODE_SIZE
                drawGrounds(shown, grounds, colour, letters.toPx(), code.fontMetrics)
            }
            .then(room)
    }
    val people = LocalPeople.current
    val pills = remember(words) { words.getStringAnnotations(PILL, 0, words.length) }
    val emoji = remember(words) { words.getStringAnnotations(EMOJI, 0, words.length) }
    val copies = remember(words) { words.getStringAnnotations(COPY, 0, words.length) }
    val pad = with(LocalDensity.current) { lettersOf(LocalTextStyle.current).toPx() / 2 }
    val reading = wordActions(words, actions).then(heard(words))
    if (people == null || pills.isEmpty() && emoji.isEmpty()) {
        WithCopying(copies, drawn, { laid }, pad) { inside ->
            Text(words, inside.then(reading), color = color, fontStyle = fontStyle, onTextLayout = onLaid)
        }
        return
    }
    val toPerson by rememberUpdatedState(onPerson)
    val base = LocalTextStyle.current
    val style = base.merge(TextStyle(fontWeight = FontWeight.SemiBold, fontStyle = fontStyle))
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val inline = remember(words, people, style, density) {
        with(density) {
            val letters = (if (style.fontSize.isSp) style.fontSize else 16.sp).toPx()
            val picture = letters * 1.2f
            // (As the pill lays itself out: see Pill.)
            val (start, gap, end, around) = listOf(Space.xxs, Space.xs, Space.s, Space.xxs).map { it.toPx() }
            pills.associate { pill ->
                val who = pill.item
                val name = words.substring(pill.start, pill.end)
                val written = measurer.measure(name, style, maxLines = 1, softWrap = false).size.width
                val wide = ((if (who == ROOM) end else start + picture + gap) + written + end).toSp()
                val high = (picture + 2 * around).toSp()
                "$PILL:$who" to InlineTextContent(Placeholder(wide, high, PlaceholderVerticalAlign.TextCenter)) {
                    if (who == ROOM) RoomPill(style) else Pill(people, who, name, style, picture.toDp()) { toPerson(who) }
                }
            } + emoji.associate { one ->
                // As high as a line, and as wide: an emoji's own shape fits inside.
                "$EMOJI:${one.item}" to InlineTextContent(Placeholder(1.4.em, 1.4.em, PlaceholderVerticalAlign.TextCenter)) {
                    // The surrounding text already gives the emoji's name to TalkBack.
                    PackArtwork(people.client, one.item, null, Modifier.fillMaxSize(), "emoji-picture")
                }
            }
        }
    }
    WithCopying(copies, drawn, { laid }, pad) { inside ->
        Text(words, inside.then(reading), color = color, fontStyle = fontStyle, inlineContent = inline, onTextLayout = onLaid)
    }
}

/** What is still covered among `words` ([COVERED]), in order. */
private fun coveredIn(words: AnnotatedString): List<AnnotatedString.Range<LinkAnnotation>> =
    words.getLinkAnnotations(0, words.length).filter { (it.item as? LinkAnnotation.Clickable)?.tag == COVERED && it.end > it.start }.sortedBy { it.start }

/**
 * How `words` are read out while something among them is covered: with "hidden text" in its
 * place, a link as it is one to a touch; not its words, which are only drawn in the colour of
 * their cover. (Where which letter is drawn is not told then: that would be of the words as
 * they are drawn.) Nothing is changed where nothing is covered.
 */
@Composable
private fun heard(words: AnnotatedString): Modifier {
    val hidden = t("hidden text")
    val said = remember(words, hidden) {
        val covered = coveredIn(words)
        if (covered.isEmpty()) return@remember null
        buildAnnotatedString {
            var at = 0
            for (part in covered) {
                append(words.subSequence(at, part.start))
                withLink(part.item) { append(hidden) }
                at = part.end
            }
            append(words.subSequence(at, words.length))
        }
    }
    if (said == null) return Modifier
    return Modifier.semantics {
        text = said
        getTextLayoutResult { false }
    }
}

/**
 * What those who hear the screen read can do with what is among `words`, among the message's
 * actions, as a touch on it does: an action that copies each piece of code ([INLINE]), named
 * "Copy code" where there is one; of several, or beside a block of code (whose button, and
 * the message's actions, say "Copy code" too), each also by its words, which tell them
 * apart. And one that shows each thing that is covered ([COVERED]), "Show hidden text", with
 * which it is where there are several. None where `offered` is false (see [Words]).
 */
@Composable
private fun wordActions(words: AnnotatedString, offered: Boolean): Modifier {
    val pieces = remember(words) { words.getStringAnnotations(COPY_INLINE, 0, words.length).map { it.item } }
    val covered = remember(words) { coveredIn(words).map { it.item } }
    if (!offered || pieces.isEmpty() && covered.isEmpty()) return Modifier
    val named = pieces.size > 1 || words.getStringAnnotations(DRESS, 0, words.length).any { it.item.startsWith(BLOCK) }
    val context = LocalContext.current
    val say = LocalSaid.current
    return Modifier.semantics {
        customActions = covered.mapIndexed { index, one ->
            val label = if (covered.size > 1) t("Show hidden text, {n} of {total}", "n" to index + 1, "total" to covered.size) else t("Show hidden text")
            CustomAccessibilityAction(label) {
                one.linkInteractionListener?.onClick(one)
                true
            }
        } + pieces.map { piece ->
            val label = if (named) t("Copy code: {code}", "code" to piece) else t("Copy code")
            CustomAccessibilityAction(label) {
                copyCode(context, say, piece)
                true
            }
        }
    }
}

/** A cell of a table: where its words are among the message's, whether it is a heading, how its words stand. */
private class TableCell(val start: Int, val end: Int, val heading: Boolean, val align: TextAlign)

/** A table among the words of a message: from its first mark to its last (see [TABLE_BEGINS]), and its rows of cells. */
private class Table(val start: Int, val end: Int, val rows: List<List<TableCell>>) {
    val columns = rows.maxOf { it.size }
}

/** The tables among words, in order, as [withTables] marked them. */
private fun tablesIn(words: AnnotatedString): List<Table> {
    val text = words.text
    if (TABLE_BEGINS !in text) return emptyList()
    return words.getStringAnnotations(DRESS, 0, words.length)
        .filter { it.item.startsWith(TABLE_LOOKS) && text.getOrNull(it.start) == TABLE_BEGINS }
        .sortedBy { it.start }
        .mapNotNull { mark ->
            val end = text.indexOf(TABLE_ENDS, mark.start).takeIf { it > 0 } ?: return@mapNotNull null
            val looks = mark.item.removePrefix(TABLE_LOOKS).split('/')
            var from = mark.start + 1
            val rows = mutableListOf(mutableListOf<TableCell>())
            for (at in mark.start + 1..end) {
                val ends = text[at]
                if (ends != CELL_ENDS && ends != ROW_ENDS && ends != TABLE_ENDS) continue
                val row = rows.last()
                val look = looks.getOrNull(rows.lastIndex)?.drop(row.size * 2)?.take(2).orEmpty()
                val align = when (look.getOrNull(1)) {
                    'l' -> TextAlign.Left
                    'c' -> TextAlign.Center
                    'r' -> TextAlign.Right
                    else -> TextAlign.Start
                }
                // (Without the room around a cell's words that the formatting left.)
                var start = from
                var stop = at
                while (start < stop && text[start].isWhitespace()) start++
                while (stop > start && text[stop - 1].isWhitespace()) stop--
                row += TableCell(start, stop, look.firstOrNull() == 'h', align)
                if (ends == ROW_ENDS) rows += mutableListOf<TableCell>()
                from = at + 1
            }
            Table(mark.start, end + 1, rows.filter { it.isNotEmpty() })
        }
        .filter { it.rows.isNotEmpty() }
}

/**
 * A table among the words of a message, drawn as the web draws it (styles.css,
 * `.formatted table`): a grid of its cells, each column as wide as its widest cell, with a
 * thin line of the theme's outline-variant around each cell, as Material's dividers have,
 * and room in it of [Space.xxs] over and under its words and [Space.s] either side of them.
 * A heading's words are bold, and stand in the middle unless their writer aligned them, as
 * in a browser; the words of a cell stand as their writer aligned them, in the middle of
 * their row's height. The words in a cell keep their formatting: code, links, mentions.
 *
 * A table wider than the message is not squeezed into it: it scrolls sideways inside it.
 * No cell is wider than the message, so that each line of one is seen whole: its words
 * break where they reach that width.
 */
@Composable
private fun TableGrid(words: AnnotatedString, table: Table, onPerson: (String) -> Unit, color: Color, fontStyle: FontStyle) {
    val line = MaterialTheme.colorScheme.outlineVariant
    val style = LocalTextStyle.current
    // How wide the message lets the table be: what a cell may be wide at most.
    var room by remember { mutableIntStateOf(Constraints.Infinity) }
    val rule = with(LocalDensity.current) { DividerDefaults.Thickness.roundToPx().coerceAtLeast(1) }
    val policy = remember(table, rule) { TableMeasure(table, rule) { room } }
    Layout(
        content = {
            for ((r, row) in table.rows.withIndex()) {
                for ((c, cell) in row.withIndex()) {
                    val said = remember(words, cell) { words.subSequence(cell.start, cell.end) }
                    CompositionLocalProvider(LocalTextStyle provides style.copy(textAlign = cell.align)) {
                        Box(
                            Modifier
                                // The lines around it, in the room left between the cells: the
                                // same line of two cells is drawn by both, in the same place.
                                .drawBehind {
                                    val (w, h, t) = Triple(size.width, size.height, rule.toFloat())
                                    drawRect(line, Offset(-t, -t), Size(w + 2 * t, t))
                                    drawRect(line, Offset(-t, h), Size(w + 2 * t, t))
                                    drawRect(line, Offset(-t, 0f), Size(t, h))
                                    drawRect(line, Offset(w, 0f), Size(t, h))
                                }
                                .semantics { collectionItemInfo = CollectionItemInfo(r, 1, c, 1) }
                                .testTag(if (cell.heading) "table-heading" else "table-cell")
                                .padding(horizontal = Space.s, vertical = Space.xxs),
                            contentAlignment = when (cell.align) {
                                TextAlign.Center -> Alignment.Center
                                TextAlign.Left -> AbsoluteAlignment.CenterLeft
                                TextAlign.Right -> AbsoluteAlignment.CenterRight
                                else -> Alignment.CenterStart
                            },
                        ) {
                            Words(said, onPerson, color, fontStyle, actions = false)
                        }
                    }
                }
            }
        },
        modifier = Modifier
            .layout { measurable, constraints ->
                // (Not in a measure of how wide the table would be by itself.)
                if (constraints.hasBoundedWidth) room = constraints.maxWidth
                val placed = measurable.measure(constraints)
                layout(placed.width, placed.height) { placed.place(0, 0) }
            }
            .horizontalScroll(rememberScrollState())
            .semantics { collectionInfo = CollectionInfo(table.rows.size, table.columns) }
            .testTag("message-table"),
        measurePolicy = policy,
    )
}

/**
 * How a table's cells are laid out (see [TableGrid]): row by row, in their columns, `rule`
 * apart and inside it at the edges, where the lines are drawn. A column is as wide as the
 * widest of its cells' words, or as `room` lets a cell be; a row as high as its highest
 * cell at its column's width. Each cell is laid out once, as large as its place.
 */
private class TableMeasure(private val table: Table, private val rule: Int, private val room: () -> Int) : MeasurePolicy {
    private fun widths(cells: List<IntrinsicMeasurable>, most: Int): IntArray {
        val widths = IntArray(table.columns)
        var n = 0
        for (row in table.rows) {
            for (c in row.indices) widths[c] = maxOf(widths[c], minOf(cells[n++].maxIntrinsicWidth(Constraints.Infinity), most))
        }
        return widths
    }

    private fun heights(cells: List<IntrinsicMeasurable>, widths: IntArray): IntArray {
        var n = 0
        return IntArray(table.rows.size) { r -> table.rows[r].indices.maxOf { c -> cells[n++].maxIntrinsicHeight(widths[c]) } }
    }

    /** The widest a cell may be in `width`: all of it, less the lines at its edges. */
    private fun most(width: Int) = if (width == Constraints.Infinity) width else (width - 2 * rule).coerceAtLeast(1)

    private fun across(widths: IntArray) = widths.sum() + (widths.size + 1) * rule

    private fun down(heights: IntArray) = heights.sum() + (heights.size + 1) * rule

    override fun MeasureScope.measure(measurables: List<Measurable>, constraints: Constraints): MeasureResult {
        val widths = widths(measurables, most(room()))
        val heights = heights(measurables, widths)
        var n = 0
        val placed = table.rows.mapIndexed { r, row -> row.indices.map { c -> measurables[n++].measure(Constraints.fixed(widths[c], heights[r])) } }
        return layout(across(widths), down(heights)) {
            var y = rule
            for ((r, row) in placed.withIndex()) {
                var x = rule
                for ((c, cell) in row.withIndex()) {
                    cell.placeRelative(x, y)
                    x += widths[c] + rule
                }
                y += heights[r] + rule
            }
        }
    }

    // As wide as all its columns, whatever room there is: it scrolls where there is less.
    override fun IntrinsicMeasureScope.maxIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int) =
        across(widths(measurables, Constraints.Infinity))

    override fun IntrinsicMeasureScope.minIntrinsicWidth(measurables: List<IntrinsicMeasurable>, height: Int) =
        across(widths(measurables, Constraints.Infinity))

    override fun IntrinsicMeasureScope.maxIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int) =
        down(heights(measurables, widths(measurables, most(width))))

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<IntrinsicMeasurable>, width: Int) =
        down(heights(measurables, widths(measurables, most(width))))
}

// The button that copies a block of code: in the block's top right
// corner, 2 in from it, drawn 32 and touched over 48, in room kept for it at the end of the
// words' lines (40), so that it covers none of them; as on the web (MessageText.tsx,
// `CopyCode`) and iOS (MessageWords.swift, `CopyCode`). It copies the block's words alone, not
// the message's. A long press on it is the message's, as anywhere on it (Room.kt,
// `longPressAnywhere`, which sees it first).

/** The room kept at the end of a message's lines where it holds a block of code: the button, and 6 between it and them. */
private val COPY_ROOM = Space.xxl + Space.s
private val COPY_DRAWN = Space.xxl
private val COPY_INSET = Space.xxs
private val COPY_TOUCH = Space.xxxl

/**
 * Words, drawn by [text] in `modifier`, with the button that copies each block of code among
 * them ([copies]) laid over the block's top right corner: where [laid] says the block's
 * first line is, and half a line's letters ([pad], in px) over it, as its ground begins
 * ([drawGrounds]). It takes no room, and moves nothing.
 */
@Composable
private fun WithCopying(
    copies: List<AnnotatedString.Range<String>>,
    modifier: Modifier,
    laid: () -> TextLayoutResult?,
    pad: Float,
    text: @Composable (Modifier) -> Unit,
) {
    if (copies.isEmpty()) {
        text(modifier)
        return
    }
    Box(modifier) {
        text(Modifier.fillMaxWidth())
        for (copy in copies) {
            CopyCode(
                copy.item,
                Modifier.layout { measurable, constraints ->
                    val button = measurable.measure(Constraints())
                    layout(0, 0) place@{
                        val shown = laid() ?: return@place
                        // (From the end of the lines, which is where the room kept for it begins.)
                        val middleX = constraints.maxWidth + (COPY_ROOM - COPY_INSET - COPY_DRAWN / 2).toPx()
                        val top = shown.getLineTop(shown.getLineForOffset(copy.start)) - pad
                        val middleY = top + (COPY_INSET + COPY_DRAWN / 2).toPx()
                        button.place((middleX - button.width / 2f).toInt(), (middleY - button.height / 2f).toInt())
                    }
                },
            )
        }
    }
}

/** The button in a block of code's corner, which copies [code] (see above). */
@Composable
private fun CopyCode(code: String, modifier: Modifier) {
    val context = LocalContext.current
    val say = LocalSaid.current
    val label = t("Copy code")
    // Lit in its round drawing as it is touched, over the whole of its touch.
    val pressed = remember { MutableInteractionSource() }
    Box(
        modifier
            .size(COPY_TOUCH)
            .clickable(interactionSource = pressed, indication = null, role = Role.Button) { copyCode(context, say, code) }
            .semantics { contentDescription = label }
            .testTag("copy-code"),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(COPY_DRAWN).clip(CircleShape).indication(pressed, ripple()),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Drawing.Copy.image, contentDescription = null, modifier = Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/**
 * Copies code (a block's, or a piece among words) and says so. From Android 13 on, Android
 * says itself what was copied: the app does not say it again over that (Android's own
 * advice). Before, the toast says it.
 */
private fun copyCode(context: Context, say: (String) -> Unit, code: String) {
    context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(t("Code"), code))
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) say(t("Code copied."))
}

/** One mention as a pill: the person's picture, then their name. What is read out is the text's. */
@Composable
private fun Pill(people: People, who: String, name: String, style: TextStyle, picture: Dp, onTouch: () -> Unit) {
    val mine = who == people.me
    // In the theme's own colour at full strength: a pale tint of it was hardly to be told from
    // the grey of a message. As in the browser.
    val ground = if (mine) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
    val ink = if (mine) MaterialTheme.colorScheme.onError else MaterialTheme.colorScheme.onPrimary
    // Lit while it is touched, in its own shape, as a button is.
    val pressed = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxSize()
            .clip(CircleShape)
            .background(ground)
            .indication(pressed, ripple(color = ink))
            .clearAndSetSemantics {}
            .pointerInput(who) {
                detectTapGestures(
                    onPress = { at ->
                        val press = PressInteraction.Press(at)
                        pressed.emit(press)
                        pressed.emit(if (tryAwaitRelease()) PressInteraction.Release(press) else PressInteraction.Cancel(press))
                    },
                ) { onTouch() }
            }
            .padding(start = Space.xxs, end = Space.s),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(people.client, who, people.lookup(who)?.avatarUrl, name, picture)
        Spacer(Modifier.width(Space.xs))
        Text(name, style = style, color = ink, maxLines = 1, softWrap = false)
    }
}

/** "@room" as a pill, where it names everyone: as someone's, without a picture or a touch. */
@Composable
private fun RoomPill(style: TextStyle) {
    Box(
        Modifier.testTag("room-pill").clearAndSetSemantics {}.fillMaxSize().clip(CircleShape).background(MaterialTheme.colorScheme.primary),
        contentAlignment = Alignment.Center,
    ) { Text(ROOM, style = style, color = MaterialTheme.colorScheme.onPrimary, maxLines = 1, softWrap = false) }
}

/**
 * "@room" by itself among words, as the core knows a name written there (`stands_alone`,
 * timeline.rs), also at the marks of what is drawn on ([MARKS], [TABLE_MARKS]).
 */
private val ROOM_AMONG_WORDS = "\\s\u00A0$MARKS$TABLE_MARKS".let { space ->
    Regex("""(?<![^$space(\[{"'“‘«¿])@room(?=[,.;:!?)\]}"'’”»…]*(?:[$space]|$))""")
}

/** What Compose finds a place for something drawn among words by. */
private val INLINE_PLACE = buildAnnotatedString { appendInlineContent("a", "b") }.getStringAnnotations(0, 1).first().tag

/** `words` with "@room" in them as the mention it is, drawn as a pill ([Words]); not in a link or in code. */
private fun withRoom(words: AnnotatedString): AnnotatedString {
    val code = words.getStringAnnotations(DRESS, 0, words.length).filter { it.item == CODE || it.item.startsWith(BLOCK) }
    val named = ROOM_AMONG_WORDS.findAll(words.text).map { it.range }.filter { at ->
        words.getLinkAnnotations(at.first, at.last + 1).isEmpty() && code.none { it.start <= at.last && at.first < it.end }
    }.toList()
    if (named.isEmpty()) return words
    return buildAnnotatedString {
        append(words)
        for (at in named) {
            addStringAnnotation(INLINE_PLACE, "$PILL:$ROOM", at.first, at.last + 1)
            addStringAnnotation(PILL, ROOM, at.first, at.last + 1)
        }
    }
}

/** [ADDRESS], ending also where a table's cell does (at a mark of [TABLE_MARKS]). */
private val ADDRESS_AMONG_MARKS = Regex(ADDRESS.pattern.replace("\\u00A0", "\\u00A0$TABLE_MARKS"))

/**
 * `words` with every address in them made into a link, unless it is one already: of a page, and
 * of a person or a room ([typedIds]), which stays as it was written, but in code.
 */
private fun withAddresses(
    words: AnnotatedString,
    links: TextLinkStyles,
    follow: ((String) -> Unit)?,
    onPerson: (String) -> Unit,
): AnnotatedString {
    val found = ADDRESS_AMONG_MARKS.findAll(words.text).toList()
    val code = words.getStringAnnotations(DRESS, 0, words.length).filter { it.item == CODE || it.item.startsWith(BLOCK) }
    val ids = typedIds(words.text).filter { id ->
        words.getLinkAnnotations(id.first, id.last + 1).isEmpty() && code.none { it.start <= id.last && id.first < it.end }
    }
    if (found.isEmpty() && ids.isEmpty()) return words
    return buildAnnotatedString {
        append(words)
        for (match in found) {
            val address = match.value.trimEnd(*AFTER_AN_ADDRESS)
            val start = match.range.first
            val end = start + address.length
            if (words.getLinkAnnotations(start, end).isEmpty()) {
                when (val link = linkTo(withScheme(address), links, follow)) {
                    is LinkAnnotation.Clickable -> addLink(link, start, end)
                    is LinkAnnotation.Url -> addLink(link, start, end)
                }
            }
        }
        for (range in ids) {
            val id = words.text.substring(range)
            val link = if (id.startsWith('@')) {
                LinkAnnotation.Clickable("person", links) { onPerson(id) }
            } else {
                linkTo(MENTION_BEFORE_ID + Uri.encode(id, ":"), links, follow)
            }
            when (link) {
                is LinkAnnotation.Clickable -> addLink(link, range.first, range.last + 1)
                is LinkAnnotation.Url -> addLink(link, range.first, range.last + 1)
            }
        }
    }
}
