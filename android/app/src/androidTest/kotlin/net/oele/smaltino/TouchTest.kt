package net.oele.smaltino

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A touch near something small that can be touched reaches it, as Compose has it (within
 * 48 dp of it, where nothing else is touched): in a message too, whose rounded corners once
 * kept such a touch from what lies at its edge.
 */
@RunWith(AndroidJUnit4::class)
class TouchTest : AppTest() {
    @Test
    fun aTouchJustBelowTheThreadUnderAMessageOpensIt() {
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

        // A message of sem's, and an answer to it in a thread under it.
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val sems = runBlocking {
            sem.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        val asked = "Is the glaze test at four?"
        runBlocking { sems.sendText(asked) }
        waitUntil("the message, sent") {
            seen.get().filterIsInstance<TimelineItem.Event>().any { (it.body as? EventBody.Text)?.text == asked && it.eventId != null }
        }
        val root = seen.get().filterIsInstance<TimelineItem.Event>().first { (it.body as? EventBody.Text)?.text == asked }.eventId!!
        val thread = runBlocking {
            sem.openThread(
                room,
                root,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        // (A short answer: the thread under the message is then short enough to have the
        // message's time beside it, and so is the last thing in the message.)
        runBlocking { thread.sendText("At five.") }
        waitFor("the thread under the message", hasTestTag("thread-under"))
        waitFor("how many answers it has", hasText(t("1 reply")))

        // Touched 4 dp below the thread's edge, past the message's own edge, on its ground:
        // the thread opens.
        app.onNodeWithTag("thread-under").performTouchInput { click(Offset(centerX, height + 4.dp.toPx())) }
        waitFor("the thread", hasContentDescription(t("Back to the conversation")))
        waitFor("its answer", hasText("At five."))
        shot("touch-thread")
    }
}
