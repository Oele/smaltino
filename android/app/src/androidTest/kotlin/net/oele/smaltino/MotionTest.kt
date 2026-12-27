package net.oele.smaltino

import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.longClick
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Motion
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What moves in a conversation moves to where it belongs: a message that comes in fades in
 * and rises into the place the newest message has, and stands there; a reaction that comes
 * grows in to its full size; a count that changes changes in place, the chip neither moving
 * nor growing. Watched frame by frame on the test's own clock, held still for it.
 */
@RunWith(AndroidJUnit4::class)
class MotionTest : AppTest() {
    @After
    fun clockGoesOn() {
        app.mainClock.autoAdvance = true
    }

    /** Where something stands on the screen this moment, drawn as it is drawn (moved, scaled). */
    private fun at(matcher: SemanticsMatcher, unmerged: Boolean = false): Rect =
        app.onNode(matcher, useUnmergedTree = unmerged).fetchSemanticsNode().boundsInWindow

    /** Where something stands once it has stood still for a second: nothing else is on its way. */
    private fun still(matcher: SemanticsMatcher, unmerged: Boolean = false): Rect {
        var last = at(matcher, unmerged)
        var since = System.currentTimeMillis()
        val until = since + 30_000
        while (System.currentTimeMillis() - since < 1_000) {
            assertTrue("$matcher still moving after 30 s", System.currentTimeMillis() < until)
            Thread.sleep(200)
            app.waitForIdle()
            val now = at(matcher, unmerged)
            if (now != last) {
                last = now
                since = System.currentTimeMillis()
            }
        }
        return last
    }

    /** With the clock held: frames, one at a time, until `matcher` finds something. */
    private fun framesUntil(what: String, matcher: SemanticsMatcher, unmerged: Boolean = false) {
        val until = System.currentTimeMillis() + TIMEOUT
        while (app.onAllNodes(matcher, useUnmergedTree = unmerged).fetchSemanticsNodes().isEmpty()) {
            assertTrue("timed out waiting for $what", System.currentTimeMillis() < until)
            app.mainClock.advanceTimeByFrame()
            Thread.sleep(20)
        }
    }

    /**
     * With the clock held: `ms` of frames, one by one, as a device steps through them. (The
     * screen itself is not drawn anew while the test holds the clock: a recording of it
     * shows the end of a motion, not the motion.)
     */
    private fun frames(ms: Long) {
        repeat((ms / FRAME_MS).toInt() + 1) {
            app.mainClock.advanceTimeByFrame()
            Thread.sleep(FRAME_MS)
        }
    }

    private fun near(a: Float, b: Float) = abs(a - b) <= 1f

    @Test
    fun whatComesInMovesToItsPlace() {
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { sem.createRoom("Kiln log", listOf(rik), false, null) }
        waitFor("the invitation in the list", hasText("Kiln log"))
        app.onNodeWithText("Kiln log").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val sems = runBlocking {
            sem.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun atSem(words: String) = seen.get().filterIsInstance<TimelineItem.Event>().firstOrNull { (it.body as? EventBody.Text)?.text == words }
        val dp = app.density.density

        // A first message, at the end of the conversation: where the newest stands.
        val first = "Loaded the kiln at six."
        runBlocking { sems.sendText(first) }
        waitFor("the first message", hasText(first))
        val newest = still(hasText(first), unmerged = true)

        // The next one, frame by frame: drawn first a little lower and faded, then risen into
        // the very place the first one had.
        val second = "Cone nine is down."
        app.mainClock.autoAdvance = false
        runBlocking { sems.sendText(second) }
        framesUntil("the second message", hasText(second), unmerged = true)
        val coming = at(hasText(second), unmerged = true)
        frames(Motion.medium + 100L)
        val come = at(hasText(second), unmerged = true)
        app.mainClock.autoAdvance = true
        val rose = coming.top - come.top
        assertTrue("the message rose by ${rose / dp} dp as it came in, not by up to 8", rose > 0.5f * dp && rose <= 8 * dp + 1f)
        assertTrue("the message stands at ${come.bottom}, where the newest stood (${newest.bottom})", near(come.bottom, newest.bottom))
        // And there it stays.
        val settled = still(hasText(second), unmerged = true)
        assertTrue("the message moved on to $settled from $come", near(settled.top, come.top) && near(settled.left, come.left))

        // A count that changes changes in place: the chip neither moves nor grows, while the
        // count changes or after.
        waitUntil("the second message at sem") { atSem(second) != null }
        runBlocking { sems.toggleReaction(atSem(second)!!.id, "👍") }
        waitFor("the reaction", hasText("👍 1"))
        val chip = still(hasText("👍 1"))
        app.mainClock.autoAdvance = false
        app.onNodeWithText("👍 1").performClick()
        framesUntil("the count of two", hasText("👍 2"))
        val changing = at(hasText("👍 2"))
        frames(Motion.medium + 100L)
        app.mainClock.autoAdvance = true
        val changed = still(hasText("👍 2"))
        for ((name, then) in listOf("as it changed" to changing, "once changed" to changed)) {
            assertTrue(
                "the reaction $name stood at $then, not where it was ($chip)",
                near(then.left, chip.left) && near(then.top, chip.top) && near(then.bottom, chip.bottom),
            )
        }
        assertEquals("one chip for the one reaction", 1, app.onAllNodes(hasTestTag("reaction")).fetchSemanticsNodes().size)

        // A further reaction grows in beside it, from a little smaller, to its full size.
        app.mainClock.autoAdvance = false
        runBlocking { sems.toggleReaction(atSem(second)!!.id, "🎉") }
        framesUntil("the further reaction", hasText("🎉 1"))
        val growing = at(hasText("🎉 1"))
        frames(Motion.medium + 100L)
        val grown = at(hasText("🎉 1"))
        app.mainClock.autoAdvance = true
        assertTrue(
            "the reaction was ${growing.width} wide as it came, of ${grown.width}",
            growing.width < grown.width * 0.95f && growing.width >= grown.width * 0.75f,
        )
        assertTrue("the first reaction moved, to ${at(hasText("👍 2"))} from $changed", near(at(hasText("👍 2")).left, changed.left))
        shot("motion")

        // A banner in the box's place opens out as it comes, as the bands over the conversation
        // do, rather than standing there at once (design step 7): here, messages being chosen.
        // (Choosing is for sending them on, so it is offered only with another room to send to.)
        runBlocking { account.everyone().single().createRoom("Notes", emptyList(), true, null) }
        app.onNode(hasText(second)).performTouchInput { longClick() }
        waitFor("the way to choose", hasText(t("Select")))
        expandSheet()
        app.mainClock.autoAdvance = false
        app.onNodeWithText(t("Select")).performClick()
        framesUntil("the bar", hasTestTag("choosing-bar"))
        // (A few frames in: at half its time, the standard easing has it near its full height.)
        frames(3 * FRAME_MS)
        val opening = at(hasTestTag("choosing-bar"))
        frames(Motion.medium + 100L)
        val open = at(hasTestTag("choosing-bar"))
        app.mainClock.autoAdvance = true
        assertTrue(
            "the bar was ${opening.height / dp} dp high as it came, of ${open.height / dp}",
            opening.height < open.height * 0.95f && open.height > 0f,
        )
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("the box again", hasTestTag("composer"))
    }
}

/** How long a frame is, on the test's clock and on the device's screen. */
private const val FRAME_MS = 16L
