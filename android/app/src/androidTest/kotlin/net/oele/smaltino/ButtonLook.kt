package net.oele.smaltino

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PixelMap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteractionsProvider
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onFirst
import kotlin.math.abs
import org.junit.Assert.assertTrue

/**
 * How a button or a dialog looks, read off the screen as it is drawn (design step 6: one kind
 * of button for each kind of action, no filled red, a dialog's corners): the pixels inside
 * what a matcher finds, compared with the ground around them.
 *
 * A button's node takes a touch of 48 dp while it is drawn 40 high: its first dp from the top
 * is the ground it stands on, whatever its kind. A filled button is its colour 4 dp in from its
 * left edge, half way down (inside its round end); an outlined one has its line at its very
 * edge and the ground inside it; a text button is the ground throughout.
 */
class ButtonLook(private val app: SemanticsNodeInteractionsProvider, private val density: Float) {
    private fun pixels(matcher: SemanticsMatcher): PixelMap =
        app.onAllNodes(matcher).onFirst().captureToImage().toPixelMap()

    private fun PixelMap.at(xDp: Float, yDp: Float): Color =
        this[(xDp * density).toInt().coerceIn(0, width - 1), (yDp * density).toInt().coerceIn(0, height - 1)]

    private fun PixelMap.middle(xDp: Float): Color = this[(xDp * density).toInt().coerceIn(0, width - 1), height / 2]

    /** Whether two colours are the same to the eye (a little apart for the edges' smoothing). */
    private fun same(a: Color, b: Color): Boolean =
        abs(a.red - b.red) + abs(a.green - b.green) + abs(a.blue - b.blue) + abs(a.alpha - b.alpha) < 0.12f

    /** Whether the button `matcher` finds is filled: a ground of its own. */
    fun filled(matcher: SemanticsMatcher): Boolean {
        val shown = pixels(matcher)
        return !same(shown.middle(4f), shown.at(1f, 1f))
    }

    /** Whether the button `matcher` finds is outlined: a line at its edge, the ground inside. */
    fun outlined(matcher: SemanticsMatcher): Boolean {
        val shown = pixels(matcher)
        val ground = shown.at(1f, 1f)
        return !same(shown.middle(0.5f), ground) && same(shown.middle(4f), ground)
    }

    /** That the button `matcher` finds is a text button: neither filled nor outlined. */
    fun assertText(what: String, matcher: SemanticsMatcher) {
        assertTrue("$what is a filled button", !filled(matcher))
        assertTrue("$what is an outlined button", !outlined(matcher))
    }

    /** That the button `matcher` finds is outlined. */
    fun assertOutlined(what: String, matcher: SemanticsMatcher) {
        assertTrue("$what is not an outlined button", outlined(matcher))
    }

    /** That the button `matcher` finds is filled. */
    fun assertFilled(what: String, matcher: SemanticsMatcher) {
        assertTrue("$what is not a filled button", filled(matcher))
    }

    /**
     * That the corners of what `matcher` finds (a dialog's card) are round as a dialog's are, 28
     * dp: 7 dp in from its corner, on the diagonal, lies outside such a corner (a corner of 16 still
     * covers it), and is not the card's colour, which it is 7 dp under the middle of its top.
     */
    fun assertDialogCorners(what: String, matcher: SemanticsMatcher) {
        val shown = pixels(matcher)
        val card = shown[shown.width / 2, (7f * density).toInt()]
        assertTrue("$what: its corners are not round as a dialog's (28 dp)", !same(shown.at(7f, 7f), card))
    }

    private fun bounds(matcher: SemanticsMatcher) = app.onAllNodes(matcher, useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow

    /** Where what `matcher` finds ends, in dp from the window's edge. */
    fun end(matcher: SemanticsMatcher): Float = bounds(matcher).right / density

    /** Where what `matcher` finds begins, in dp from the window's edge. */
    fun start(matcher: SemanticsMatcher): Float = bounds(matcher).left / density

    /** How wide and how high what `matcher` finds is, in dp. */
    fun size(matcher: SemanticsMatcher): Pair<Float, Float> = bounds(matcher).let { it.width / density to it.height / density }

    /**
     * That answers on one line are in their order, the way out first and the main answer last,
     * the last at `end` dp (the end of the line they are on), as a dialog's are.
     */
    fun assertAnswers(what: String, wayOut: SemanticsMatcher, answer: SemanticsMatcher, end: Float) {
        val out = end(wayOut)
        val then = start(answer)
        assertTrue("$what: the way out ends at $out dp, after the answer begins at $then", out <= then + 0.5f)
        val last = end(answer)
        assertTrue("$what: the answer ends at $last dp, not at the line's end, $end", abs(last - end) < 1f)
    }
}
