package net.oele.smaltino.ui

import android.graphics.Bitmap
import android.graphics.Canvas
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import java.io.ByteArrayOutputStream
import kotlin.math.roundToInt
import net.oele.smaltino.core.Thumbnail

/**
 * SVG drawings, shown as pictures made of dots. Android draws no SVG itself: AndroidSVG
 * (Apache-2.0) draws them here, onto a bitmap, and what is shown is that bitmap.
 *
 * A drawing is a document that can hold scripts and name files elsewhere to be fetched.
 * AndroidSVG runs no scripts and fetches nothing: what a drawing names elsewhere (a picture, a
 * style sheet, a font) it asks of a resolver the app would register, and the app registers
 * none, so all of that is left out (a picture written into the drawing itself, as a `data:`
 * address, is drawn). Its DOCTYPE's entities are not expanded either: a drawing that declares
 * any is read without them.
 *
 * A drawing sent from here goes with a PNG of it as its small version ([readPicked]): servers
 * make none of SVG (Synapse and Asaroton refuse to), and other apps show that one. One that
 * came without (from another app, or from before) is drawn here when it is shown ([Pictures]).
 *
 * Its size is read from its first element as on the web (svg.ts) and iOS (Svg.swift): the
 * width and height it gives in pixels or in lengths that are pixels (pt, pc, in, cm, mm); one
 * of them with its viewBox's shape; neither, its viewBox's shape at [UNSIZED_SIDE] on its
 * longer side; no viewBox either, a square of [UNSIZED_SIDE].
 */
object Svg {
    const val MIME = "image/svg+xml"

    /** The longer side, in pixels, of a drawing that does not say how large it is. */
    private const val UNSIZED_SIDE = 512

    /** Drawings larger than this many bytes are not drawn here. */
    private const val MOST_DRAWN = 10 * 1024 * 1024

    /** The longer side, in pixels, of a drawing as the conversation shows it: as a small version is. */
    const val SMALL_SIDE = 800

    /** The longer side, in pixels, of a drawing looked at by itself: as large as a picture is sent. */
    const val WHOLE_SIDE = 2048

    init {
        SVG.setInternalEntitiesEnabled(false)
    }

    fun isSvg(mime: String?): Boolean = mime?.substringBefore(';')?.trim()?.lowercase() == MIME

    /** A drawing's size in pixels. */
    data class Size(val width: Int, val height: Int)

    /** How large a drawing is, as it says (see above); null for what is no drawing. */
    fun size(bytes: ByteArray): Size? = root(bytes.decodeToString())?.let(::sizeOf)

    /** A drawing as a PNG `side` pixels on its longer side, to go with it as its small version; null where it cannot be drawn. */
    fun png(bytes: ByteArray, side: Int): Thumbnail? {
        val drawn = bitmap(bytes, side) ?: return null
        val out = ByteArrayOutputStream()
        drawn.compress(Bitmap.CompressFormat.PNG, 100, out)
        return Thumbnail("image/png", out.toByteArray(), drawn.width.toUInt(), drawn.height.toUInt())
    }

    /**
     * A drawing drawn `side` pixels on its longer side, larger or smaller than it says it is;
     * null where it cannot be (no drawing, too large, or one AndroidSVG cannot read).
     */
    fun bitmap(bytes: ByteArray, side: Int): Bitmap? {
        if (bytes.size > MOST_DRAWN) return null
        val text = bytes.decodeToString()
        val at = root(text) ?: return null
        val size = sizeOf(at)
        val scale = side.toFloat() / maxOf(size.width, size.height)
        val width = (size.width * scale).roundToInt().coerceAtLeast(1)
        val height = (size.height * scale).roundToInt().coerceAtLeast(1)
        return try {
            val svg = SVG.getFromString(text)
            // Drawn at that size, of all of it: its viewBox, or the size it gave where it has
            // none (as on the web, where one is written into it).
            svg.setDocumentWidth(width.toFloat())
            svg.setDocumentHeight(height.toFloat())
            val options = RenderOptions.create().viewPort(0f, 0f, width.toFloat(), height.toFloat())
            if (viewBox(at.attributes["viewBox"]) == null) options.viewBox(0f, 0f, size.width.toFloat(), size.height.toFloat())
            Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { svg.renderToCanvas(Canvas(it), options) }
        } catch (_: Exception) {
            null
        } catch (_: StackOverflowError) {
            // A drawing that uses itself, over and over.
            null
        } catch (_: OutOfMemoryError) {
            null
        }
    }

    /** Pixels in one of each unit a drawing may give its size in. */
    private val UNITS = mapOf("" to 1.0, "px" to 1.0, "pt" to 4.0 / 3, "pc" to 16.0, "in" to 96.0, "cm" to 96 / 2.54, "mm" to 96 / 25.4)
    private val LENGTH = Regex("""^\+?(\d+(?:\.\d*)?|\.\d+)([eE][+-]?\d+)?(px|pt|pc|in|cm|mm)?$""", RegexOption.IGNORE_CASE)

    /** A length in pixels; null for one in a unit that is no length by itself (%, em) or none above 0. */
    private fun length(value: String?): Double? {
        val found = value?.trim()?.let(LENGTH::matchEntire) ?: return null
        val number = (found.groupValues[1] + found.groupValues[2]).toDoubleOrNull() ?: return null
        val pixels = number * UNITS.getValue(found.groupValues[3].lowercase())
        return pixels.takeIf { it.isFinite() && it > 0 }
    }

    /** The width and height of a viewBox, if it is one. */
    private fun viewBox(value: String?): Pair<Double, Double>? {
        val numbers = value?.trim()?.split(Regex("[\\s,]+"))?.map { it.toDoubleOrNull() } ?: return null
        if (numbers.size != 4 || numbers.any { it == null || !it.isFinite() }) return null
        val width = numbers[2]!!
        val height = numbers[3]!!
        return if (width > 0 && height > 0) width to height else null
    }

    /** A drawing's first element: its attributes as it gives them. */
    private class Root(val attributes: Map<String, String>)

    /**
     * The first element of `text`, past what may come before it (the XML declaration,
     * comments, a DOCTYPE with declarations of its own), if it is an `svg`.
     */
    private fun root(text: String): Root? {
        var at = 0
        while (true) {
            at = text.indexOf('<', at)
            if (at < 0) return null
            when {
                text.startsWith("<!--", at) -> at = text.indexOf("-->", at + 4).takeIf { it >= 0 }?.plus(3) ?: return null
                text.startsWith("<?", at) -> at = text.indexOf("?>", at + 2).takeIf { it >= 0 }?.plus(2) ?: return null
                text.startsWith("<!", at) -> {
                    // A DOCTYPE: to its `>`, past what is quoted and the declarations between [ and ].
                    var quote: Char? = null
                    var inside = false
                    var i = at + 2
                    while (i < text.length) {
                        val c = text[i]
                        if (quote != null) {
                            if (c == quote) quote = null
                        } else if (c == '"' || c == '\'') {
                            quote = c
                        } else if (c == '[') {
                            inside = true
                        } else if (c == ']') {
                            inside = false
                        } else if (c == '>' && !inside) {
                            break
                        }
                        i++
                    }
                    if (i >= text.length) return null
                    at = i + 1
                }
                else -> break
            }
        }
        var i = at + 1
        while (i < text.length && !text[i].isWhitespace() && text[i] != '/' && text[i] != '>') i++
        val name = text.substring(at + 1, i)
        if (name.isEmpty() || name.substringAfter(':') != "svg") return null
        val attributes = mutableMapOf<String, String>()
        while (true) {
            while (i < text.length && text[i].isWhitespace()) i++
            if (i >= text.length) return null
            if (text[i] == '>' || text.startsWith("/>", i)) return Root(attributes)
            val from = i
            while (i < text.length && !text[i].isWhitespace() && text[i] != '=' && text[i] != '/' && text[i] != '>') i++
            if (i == from) return null
            val attribute = text.substring(from, i)
            while (i < text.length && text[i].isWhitespace()) i++
            if (i >= text.length || text[i] != '=') return null
            i++
            while (i < text.length && text[i].isWhitespace()) i++
            val quote = text.getOrNull(i)?.takeIf { it == '"' || it == '\'' } ?: return null
            val close = text.indexOf(quote, i + 1)
            if (close < 0) return null
            attributes.putIfAbsent(attribute, text.substring(i + 1, close))
            i = close + 1
        }
    }

    /** The size a drawing's first element gives it, in pixels, read as said above. */
    private fun sizeOf(at: Root): Size {
        val box = viewBox(at.attributes["viewBox"])
        val wide = length(at.attributes["width"])
        val high = length(at.attributes["height"])
        val (width, height) = when {
            wide != null && high != null -> wide to high
            wide != null -> wide to (if (box != null) wide * box.second / box.first else wide)
            high != null -> (if (box != null) high * box.first / box.second else high) to high
            else -> {
                val (boxWide, boxHigh) = box ?: (1.0 to 1.0)
                val scale = UNSIZED_SIDE / maxOf(boxWide, boxHigh)
                boxWide * scale to boxHigh * scale
            }
        }
        return Size(width.roundToInt().coerceAtLeast(1), height.roundToInt().coerceAtLeast(1))
    }
}
