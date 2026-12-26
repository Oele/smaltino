package net.oele.smaltino

import android.app.Activity
import android.app.UiAutomation
import android.os.ParcelFileDescriptor
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry
import androidx.test.runner.lifecycle.Stage as LifecycleStage
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.atomic.AtomicReference

/**
 * Someone named in a message is pointed at: their client is told (`m.mentions`) and the
 * message links to them, whether their name was chosen from those offered or typed out in
 * full, and also after the box was away and came back. Written as a keyboard hands over what is typed: a
 * word at a time, the last one still being composed when "Send" is touched.
 */
@RunWith(AndroidJUnit4::class)
class MentionTest : AppTest() {
    /** A name typed out in full and never chosen is a mention where it stands for one person. */
    @Test
    fun aNameTypedInFullIsAMention() {
        val cas = register("cas$run", "cas-secret-1")
        val deeId = register("dee$run", "dee-secret-1")
        val dee = peer("dee$run", "dee-secret-1")
        runBlocking { dee.setDisplayName("Kiln$run") }
        val (dees, atDee) = joinedTogether(dee, cas)

        app.onNodeWithTag("composer").performClick()
        app.waitForIdle()
        // "@", then the name as it is composed letter by letter, and the space after it that
        // ends the word, as Gboard does; the people offered are left be.
        keyboard {
            it.commitText("@", 1)
            it.setComposingText("K", 1)
            it.setComposingText("Kiln", 1)
            it.setComposingText("Kiln$run", 1)
        }
        waitFor("dee on offer", hasText("@dee$run:", substring = true))
        keyboard {
            it.finishComposingText()
            it.commitText(" ", 1)
            it.setComposingText("hello", 1)
        }
        waitFor("the words in the box", hasText("@Kiln$run hello"))
        send()
        waitUntil("the message at dee, pointing at dee") {
            atDee().any { said(it) == "@Kiln$run hello" && it.highlighted && linksTo(it, deeId) }
        }
        dees.close()
    }

    /**
     * A name typed out in full is a pill in the box as soon as it is done, from the first
     * time, the people offered left be. The app starts anew and opens the room with nothing named in it before;
     * the name is not the first part of the ID. The message points at that person.
     */
    @Test
    fun aNameTypedOutIsAPillAsSoonAsItIsDone() {
        val cas = register("cas$run", "cas-secret-1")
        val deeId = register("dee$run", "dee-secret-1")
        register("eve$run", "eve-secret-1")
        val dee = peer("dee$run", "dee-secret-1")
        val eve = peer("eve$run", "eve-secret-1")
        runBlocking { dee.setDisplayName("kiln$run") }
        val (dees, atDee) = joinedTogether(dee, cas, eve)
        val shouted = "KILN$run".uppercase()

        app.onNodeWithTag("composer").performClick()
        app.waitForIdle()
        // Still being written, the name is no pill: it might go on.
        keyboard {
            it.commitText("@", 1)
            it.setComposingText("kiln", 1)
            it.setComposingText("kiln$run", 1)
        }
        waitFor("the name in the box", hasText("@kiln$run"))
        assertFalse("no pill while the name is written", pillIn("@kiln$run"))
        // The space after it makes it one; so does a stop, and so does the name in other
        // capitals, where it still stands for one person. Nothing is chosen from those offered.
        keyboard {
            it.finishComposingText()
            it.commitText(" ", 1)
            it.commitText("and", 1)
            it.commitText(" ", 1)
            it.commitText("@", 1)
            it.setComposingText(shouted, 1)
        }
        waitFor("more in the box", hasText("@kiln$run and @$shouted"))
        waitUntil("the first name a pill") { pillIn("@kiln$run") }
        assertFalse("no pill while the second is written", pillIn("@$shouted"))
        keyboard {
            it.finishComposingText()
            it.commitText(",", 1)
            it.commitText(" ", 1)
            it.setComposingText("see", 1)
        }
        waitFor("the whole message in the box", hasText("@kiln$run and @$shouted, see"))
        waitUntil("the second name a pill") { pillIn("@$shouted") }
        send()
        waitUntil("the message at dee, pointing at dee") {
            atDee().any { said(it) == "@kiln$run and @$shouted, see" && it.highlighted && linksTo(it, deeId) }
        }
        dees.close()
    }

    /**
     * A name chosen from those offered stays a mention when the conversation is left with it
     * in the box and opened again: also one that two people go by, which only the choice
     * tells apart.
     */
    @Test
    fun aChosenNameStaysAMentionWhenTheBoxComesBack() {
        val cas = register("cas$run", "cas-secret-1")
        val deeId = register("dee$run", "dee-secret-1")
        val eveId = register("eve$run", "eve-secret-1")
        val dee = peer("dee$run", "dee-secret-1")
        val eve = peer("eve$run", "eve-secret-1")
        runBlocking {
            dee.setDisplayName("Twin$run")
            eve.setDisplayName("Twin$run")
        }
        val (dees, atDee) = joinedTogether(dee, cas, eve)

        app.onNodeWithTag("composer").performClick()
        app.waitForIdle()
        keyboard {
            it.commitText("@", 1)
            it.setComposingText("Twi", 1)
        }
        // An offer is a button: the room's beginning shows too, where the two alike-named
        // people are told apart by their addresses ("Twin (@dee…) created the room").
        fun offer(who: String) = hasText("@$who$run:", substring = true) and SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)
        waitFor("dee on offer", offer("dee"))
        waitFor("eve on offer", offer("eve"))
        app.onNode(offer("dee")).performClick()
        waitFor("dee named in the box", hasText("@Twin$run "))
        keyboard(fresh = true) {
            it.commitText("the", 1)
            it.commitText(" ", 1)
            it.setComposingText("kiln", 1)
        }
        waitFor("more words in the box", hasText("@Twin$run the kiln"))
        assertTrue("a pill in the box", pillIn("@Twin$run"))

        // Out of the conversation and in again: the words are there, and the name is still a pill.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasText("Plans"))
        app.onNodeWithText("Plans").performClick()
        waitFor("the words in the box again", hasText("@Twin$run the kiln"))
        waitUntil("the name a pill again") { pillIn("@Twin$run") }

        // On with it where it ends, as a keyboard goes on where the cursor is put.
        app.onNodeWithTag("composer").performClick()
        app.waitForIdle()
        keyboard(fresh = true) {
            val end = "@Twin$run the kiln".length
            it.setSelection(end, end)
            it.commitText(" is", 1)
            it.commitText(" ", 1)
            it.setComposingText("hot", 1)
        }
        waitFor("the whole message in the box", hasText("@Twin$run the kiln is hot"))
        send()
        waitUntil("the message at dee, pointing at dee and not at eve") {
            atDee().any { said(it) == "@Twin$run the kiln is hot" && it.highlighted && linksTo(it, deeId) && !linksTo(it, eveId) }
        }
        dees.close()
    }

    /**
     * While the people that fit a name being written are offered, the box keeps what is being
     * written in sight, also with an answer's card in it and the keyboard up: at least its line
     * with the cursor, and all its lines where the offers keep one and a half of theirs. The
     * offers give way first, scrolling; then the box's further lines; then the card, which goes
     * whole or not at all; never the line being written. (Five offers once took all the room
     * there was, and the box had none left for its words.) Upright, on a small screen (360 by
     * 640, as short as a device's window with the keyboard up: the emulator has keys, and
     * asked to show the keyboard on the screen all the same, Gboard shows only its bar),
     * turned on its side, and with the text twice its usual size. Once the name is chosen,
     * the offers go.
     */
    @Test
    fun theWordsStayInSightWhileNamesAreOffered() {
        val cas = register("cas$run", "cas-secret-1")
        // Five who all fit "@potter", as many as are offered.
        val potters = ('a'..'e').map { letter ->
            register("potter$letter$run", "potter-secret-1")
            peer("potter$letter$run", "potter-secret-1")
        }
        val (theirs, _) = joinedTogether(potters.first(), cas, *potters.drop(1).toTypedArray())
        val said = "The kiln cooled overnight"
        runBlocking { theirs.sendText(said) }
        waitFor("their message", hasText(said))
        // Three short lines and a fourth, longer one with the name being written, the cursor
        // at its end: where the fourth line shows, it shows past where the others end.
        val written = "So\nit\nis\n@potter"
        // (Pictures of each server's run apart: by its port.)
        val server = java.net.URL(lab).port
        val offer = hasText("@potter", substring = true) and hasClickAction() and
            hasAnyAncestor(SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, t("People to name")))

        /** Answers their message, with the box written in as above, the people offered. */
        fun answering() {
            waitFor("their message to answer", hasText(said))
            // (Not while the keyboard comes or goes, as it does after the box was emptied: their
            // message moves under the touch then, and a long touch on it opens nothing.)
            keyboardStill()
            app.onNode(hasText(said)).performTouchInput { longClick() }
            waitFor("what can be done with it", hasText(t("Reply")))
            app.onNodeWithText(t("Reply")).performClick()
            waitUntil("the card of the answer") {
                app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
            }
            app.onNodeWithTag("composer").performClick()
            waitUntil("the keyboard up for the box") { keyboardUp() }
            app.onNodeWithTag("composer").performTextReplacement(written)
            waitUntil("the five offered") { app.onAllNodes(offer).fetchSemanticsNodes().size == 5 }
        }

        keysOnScreen(true)
        try {
            answering()
            shotInEach("mention-offers-answer-$server")
            inSight("upright", offer, roomForAll = true)
            screen("945x1680")
            inSight("on a small screen", offer, "mention-offers-small-$server")
            screen(null)
            turn(UiAutomation.ROTATION_FREEZE_90)
            if (!keyboardUp()) app.onNodeWithTag("composer").performClick()
            waitUntil("the keyboard up, turned") { keyboardUp() }
            inSight("turned on its side", offer, "mention-offers-turned-$server")
            turn(UiAutomation.ROTATION_FREEZE_0)

            // A name chosen: the offers go, the box shows all it holds again. (Only once upright
            // again the keyboard, the box and the offers are at rest, and an offer has a height:
            // turned on its side the offers had none, and a touch before they are laid out anew
            // lands where that was and misses.)
            laidStill("upright again", offer)
            val laidOut = SemanticsMatcher("laid out, with a height") { it.layoutInfo.isPlaced && it.boundsInWindow.height > 0f }
            waitUntil("an offer to choose, upright again") { app.onAllNodes(offer and laidOut).fetchSemanticsNodes().isNotEmpty() }
            app.onAllNodes(offer and laidOut).onFirst().performClick()
            waitUntil("the offers gone") { app.onAllNodes(offer).fetchSemanticsNodes().isEmpty() }
            app.onNodeWithTag("composer").assert(hasText("@potter", substring = true))

            // Twice the usual size of text: the app as it starts again, in the conversation it
            // showed. (Nothing touched before the box is there: the room's name in its bar can
            // show before it, and a touch on that opens the room's info, where no box comes.)
            fontScale(2f)
            startAgain()
            waitFor("the conversation, at twice the size", hasTestTag("composer"))
            app.onNodeWithTag("composer").performTextReplacement("")
            answering()
            inSight("at twice the size of text", offer, "mention-offers-large-$server")
        } finally {
            keysOnScreen(false)
            usualFontScale()
            instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_FREEZE_0)
            instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_UNFREEZE)
            shell("wm size reset")
        }
    }

    /**
     * That the box shows what is written while people are offered ([offer]), as
     * [theWordsStayInSightWhileNamesAreOffered] has it: once the keyboard and the layout are
     * still, a picture of it taken first ([shot]) where [shown] names one. With [roomForAll],
     * where the screen has room for all of it: all the box's lines, and the card whole.
     *
     * What is measured is one state at rest: where the keyboard changed after it was still,
     * before all was measured, it is all measured again once it is still once more (up to
     * [tries] times). Turned on its side, Gboard can show its bar first and all its keys a
     * second or more later, and the layout follows it a moment after that.
     */
    private fun inSight(
        where: String, offer: SemanticsMatcher, shown: String? = null, roomForAll: Boolean = false, tries: Int = 3,
    ) {
        val still = laidStill(where, offer)
        shown?.let { shot(it) }
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val field = app.onNodeWithTag("composer").fetchSemanticsNode()
        val box = field.boundsInWindow
        val laid = mutableListOf<TextLayoutResult>()
        field.config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        val layout = laid.single()
        val last = layout.lineCount - 1
        // One line of the box: its line of words, 12 over and under it; at least 48, as the
        // buttons beside it. All of it: up to five lines, after which its words scroll.
        val line = layout.getLineBottom(0) - layout.getLineTop(0)
        val oneLine = maxOf(48 * dp, line + 24 * dp)
        val whole = maxOf(oneLine, layout.getLineBottom(minOf(last, 4)) + 24 * dp)
        val rows = app.onAllNodes(offer).fetchSemanticsNodes()
        val row = rows.maxOf { it.size.height }.toFloat()
        val offers = app.onNode(SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, t("People to name"))).fetchSemanticsNode()
        val offersShown = offers.boundsInWindow.height
        val offersLeast = minOf(rows.size.toFloat(), 1.5f) * row
        // (Only a card that is laid out where it is drawn: one the box has no room for is not
        // placed, and its node keeps the bounds it last had, which a look then took for a card
        // over the words.)
        val cards = app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes()
            .filter { it.layoutInfo.isPlaced }
        val card = cards.firstOrNull()?.boundsInWindow
        val cardWhole = cards.isNotEmpty() && card!!.height >= cards.first().size.height - 1
        // Where the messages begin, under the conversation's bar (none of them in sight where
        // the box takes all the room).
        val top = app.onNodeWithTag("messages").fetchSemanticsNode().positionInWindow.y
        val window = windowSize()
        // (The keyboard last: as it was when all the above was measured.)
        val ime = ViewCompat.getRootWindowInsets(shownActivity().window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0
        if (ime != still && tries > 1) return inSight(where, offer, shown, roomForAll, tries - 1)
        val foot = window.second - ime
        // The room there is for the box: from where the messages begin down to the keyboard,
        // less the 8 over and under the box. Turned on its side with all of Gboard's keys up,
        // 163 of the window's 1080 pixels, 5 short of a line and those 8s: the box then has all
        // there is, and no more is asked of it.
        val boxRoom = foot - top - 2 * 8 * dp
        val state = "$where: the box's words $box (${box.height / dp} dp, ${oneLine / dp} a line, ${whole / dp} all), " +
            "offers ${offersShown / dp} dp (rows of ${row / dp}, least ${offersLeast / dp}), card $card${if (cardWhole) " whole" else ""}, " +
            "keyboard from $foot, window ${window.first}x${window.second}, room for the box ${boxRoom / dp} dp"

        // The line being written, with the cursor, always: the box at least a line high, over
        // the keyboard, and in it the fourth line, which reaches past the end of the others.
        assertTrue("$state: the box less than a line high", box.height >= minOf(oneLine, boxRoom) - 2)
        assertTrue("$state: the box under the keyboard", box.bottom <= foot + 1)
        assertTrue("$state: the line with the cursor out of sight", fourthLineShows(layout, dp))
        // The offers keep their least (one and a half rows, or all where fewer) unless the box
        // is down to its own: one line, no card.
        if (offersShown < offersLeast - 2) {
            assertTrue("$state: the offers under their least while the box has more than a line", box.height <= oneLine + 2)
            assertTrue("$state: the offers under their least while the card shows", !cardWhole || card!!.height <= 0f)
        }
        // The box's lines give way only to the offers' least: the offers scroll first.
        if (box.height < whole - 2) {
            assertTrue("$state: lines of the box hidden while the offers have more than their least", offersShown <= offersLeast + 2)
        }
        // A card that shows, shows whole, over the words.
        if (card != null && card.height > 0f) {
            assertTrue("$state: the card cut off", cardWhole)
            assertTrue("$state: the card over the words", card.bottom <= box.top + 1)
        }
        if (roomForAll) {
            assertTrue("$state: not all of the box's lines", box.height >= whole - 2)
            assertTrue("$state: not all of the card", cardWhole)
            assertTrue("$state: fewer than one and a half of the offers", offersShown >= offersLeast - 2)
        }
    }

    /**
     * Whether the last of the box's lines shows: something drawn in it where only that line
     * reaches, past the end of every other line (they are shorter: see the test), on the ground
     * of the box, which is taken from the box's far end.
     */
    private fun fourthLineShows(layout: TextLayoutResult, dp: Float): Boolean {
        val last = layout.lineCount - 1
        val others = (0 until last).maxOf { layout.getLineRight(it) }
        val from = (others + 3 * dp).toInt()
        val to = (layout.getLineRight(last) - 2 * dp).toInt()
        check(to > from) { "the last line is not the longest: $others, ${layout.getLineRight(last)}" }
        val image = app.onNodeWithTag("composer").captureToImage().asAndroidBitmap()
        val ground = image.getPixel(image.width - 2, image.height / 2)
        fun far(pixel: Int) = abs(android.graphics.Color.red(pixel) - android.graphics.Color.red(ground)) +
            abs(android.graphics.Color.green(pixel) - android.graphics.Color.green(ground)) +
            abs(android.graphics.Color.blue(pixel) - android.graphics.Color.blue(ground)) > 120
        return (0 until image.height).any { y -> (from until minOf(to, image.width)).any { x -> far(image.getPixel(x, y)) } }
    }

    /** As [keyboardSettled], in the app's window shown now: also after [startAgain]. */
    private fun keyboardStill() {
        var last = -1
        var same = 0
        repeat(50) {
            val now = ViewCompat.getRootWindowInsets(shownActivity().window.decorView)
                ?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0
            same = if (now == last) same + 1 else 0
            last = now
            if (same >= 5) return
            Thread.sleep(100)
        }
    }

    /**
     * Waits until the keyboard ([keyboardStill]) and then all that [inSight] measures are at
     * rest: the window, the box, its card and the offers ([offer]) where they were at five
     * looks in a row, each once the app is idle and 100 ms on. The window's insets change at
     * once where the keyboard comes or the screen turns; what the app lays out follows over
     * some frames, as the keyboard's way up is animated. Measured in that time (after other
     * tests, on a busy machine), the box was once 27dp high, turned on its side, the offers
     * not there yet. Gives the keyboard's height (its inset) at rest, in pixels.
     */
    private fun laidStill(where: String, offer: SemanticsMatcher): Int {
        keyboardStill()
        fun bounds(matcher: SemanticsMatcher, unmerged: Boolean = false) =
            app.onAllNodes(matcher, useUnmergedTree = unmerged).fetchSemanticsNodes()
                .filter { it.layoutInfo.isPlaced }.map { it.boundsInWindow }
        fun looked(): List<Any> = listOf(
            windowSize(),
            ViewCompat.getRootWindowInsets(shownActivity().window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0,
            bounds(hasTestTag("composer")),
            bounds(SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, t("People to name"))),
            bounds(offer),
            bounds(hasTestTag("draft-card"), unmerged = true),
        )
        var last: List<Any>? = null
        var same = 0
        waitUntil("$where: the box and what is over it at rest") {
            app.waitForIdle()
            val now = looked()
            same = if (now == last) same + 1 else 0
            last = now
            (same >= 4).also { if (!it) Thread.sleep(100) }
        }
        return last!![1] as Int
    }

    /** How wide and how high the app's window shown now is, in pixels. */
    private fun windowSize(): Pair<Int, Int> {
        val view = shownActivity().window.decorView
        var size = 0 to 0
        instrumentation.runOnMainSync { size = view.width to view.height }
        return size
    }

    private fun keyboardUp() =
        ViewCompat.getRootWindowInsets(shownActivity().window.decorView)?.isVisible(WindowInsetsCompat.Type.ime()) == true

    /** The app's window on the screen now: also after [startAgain], which opens another. */
    private fun shownActivity(): Activity {
        var shown: Activity? = null
        instrumentation.runOnMainSync {
            shown = ActivityLifecycleMonitorRegistry.getInstance().getActivitiesInStage(LifecycleStage.RESUMED).firstOrNull()
        }
        return shown ?: error("no window of the app on the screen")
    }

    /**
     * Whether the keyboard comes on the screen for a field although the emulator has keys
     * (`show_ime_with_hard_keyboard`): the tests keep it off (scripts/test-android.sh), which is
     * put back after a step that needs it.
     */
    private fun keysOnScreen(shown: Boolean) {
        shell("settings put secure show_ime_with_hard_keyboard ${if (shown) 1 else 0}")
    }

    /** The screen as `size` pixels (the emulator's 420 dpi: 945x1680 is 360 by 640dp), or as it is again with null. */
    private fun screen(size: String?) {
        shell(if (size == null) "wm size reset" else "wm size $size")
        // (Until the app's window has it: upright, as wide as the screen is now.)
        val wide = (size ?: shell("wm size").substringAfter("Physical size:").trim().lines().first()).trim().substringBefore('x').toInt()
        waitUntil("the window ${size ?: "back to the screen's own size"}") { windowSize().first == wide }
        app.waitForIdle()
    }

    /** The screen turned, once the app's window has turned with it: wider than high on its side. */
    private fun turn(rotation: Int) {
        instrumentation.uiAutomation.setRotation(rotation)
        val sideways = rotation == UiAutomation.ROTATION_FREEZE_90 || rotation == UiAutomation.ROTATION_FREEZE_270
        waitUntil("the window turned") { windowSize().let { (wide, high) -> (wide > high) == sideways } }
        app.waitForIdle()
    }

    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
            .use { String(it.readBytes()).trim() }

    /**
     * `writer` makes a room "Plans" with the user and `others` in it; the user accepts in
     * the app, which then shows the conversation. Returns the writer's timeline of it and
     * what the writer sees there now.
     */
    private fun joinedTogether(writer: Client, user: String, vararg others: Client): Pair<Timeline, () -> List<TimelineItem.Event>> {
        signIn("cas$run", "cas-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { writer.createRoom("Plans", listOf(user) + others.map { it.userId() }, true, null) }
        for (other in others) {
            waitUntil("the invitation at ${other.userId()}") {
                runCatching { runBlocking { other.joinRoom(room) } }.isSuccess
            }
        }
        waitFor("the invitation in the list", hasText("Plans"))
        app.onNodeWithText("Plans").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val timeline = runBlocking {
            writer.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        return timeline to { seen.get().filterIsInstance<TimelineItem.Event>() }
    }

    private fun said(event: TimelineItem.Event) = (event.body as? EventBody.Text)?.text

    /** Whether the message's formatting has a link to `user`, as a mention is. */
    private fun linksTo(event: TimelineItem.Event, user: String) =
        (event.body as? EventBody.Text)?.html?.contains("https://matrix.to/#/$user") == true

    /** Whether `words` stand in the box in the colour of a pill. */
    private fun pillIn(words: String): Boolean {
        val laid = mutableListOf<TextLayoutResult>()
        app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        val inBox = laid.firstOrNull()?.layoutInput?.text ?: return false
        return inBox.spanStyles.any { it.item.color != Color.Unspecified && inBox.text.substring(it.start, it.end) == words }
    }

    /** The connection a keyboard has to the box, as long as it keeps it: one for many words. */
    private var connection: InputConnection? = null

    /**
     * Hands `typing` to the box as a keyboard does: through the connection the box gives a
     * keyboard, on the main thread, the same one for as long as the box has the keyboard
     * (`fresh` after the box went away and came back). What is composed stays composed until
     * it is committed.
     */
    private fun keyboard(fresh: Boolean = false, typing: (InputConnection) -> Unit) {
        instrumentation.runOnMainSync {
            val open = connection.takeUnless { fresh } ?: run {
                val view = app.activity.window.decorView.findFocus() ?: error("nothing has the keyboard")
                view.onCreateInputConnection(EditorInfo()) ?: error("the box does not speak to a keyboard")
            }
            connection = open
            typing(open)
        }
        app.waitForIdle()
    }
}
