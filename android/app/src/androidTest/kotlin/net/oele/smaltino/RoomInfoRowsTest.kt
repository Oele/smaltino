package net.oele.smaltino

import android.content.ClipboardManager
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.Joining
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.TimelineItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.atomic.AtomicReference

/**
 * The rows of a room's info that Element X has: its polls, on a page of their own; who asks
 * to join, for those who may let them in; the room's address and its ID, copied with a
 * touch; a long topic folded to its first lines; and marking the room as unread, which
 * leaves it for the list.
 */
@RunWith(AndroidJUnit4::class)
class RoomInfoRowsTest : AppTest() {
    /** What the device's clipboard holds, as words. */
    private fun copied(): String? {
        var text: String? = null
        instrumentation.runOnMainSync {
            text = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
                ?.primaryClip?.getItemAt(0)?.text?.toString()
        }
        return text
    }

    /**
     * The room's polls, from its info: the one still open under "Ongoing", the ended one
     * under "Ended", each with who asked it; a touch goes to it in the conversation.
     */
    @Test
    fun thePollsOfARoom() {
        val ann = register("ann$run", "ann-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { ben.createRoom("Kiln day", listOf(ann), true, null) }
        waitFor("the invitation in the list", hasText("Kiln day"))
        app.onNodeWithText("Kiln day").performClick()
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val bens = runBlocking {
            ben.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun poll(question: String) = seen.get().firstNotNullOfOrNull {
            (it as? TimelineItem.Event)?.takeIf { event -> (event.body as? EventBody.Poll)?.question == question && event.eventId != null }?.id
        }
        // One asked and ended, one asked and still open; then enough words to send both out of sight.
        runBlocking { bens.sendPoll("Which day?", listOf("Friday", "Saturday"), false, false) }
        waitUntil("ben's first poll, sent") { poll("Which day?") != null }
        runBlocking {
            bens.endPoll(poll("Which day?")!!)
            bens.sendPoll("Which glazes?", listOf("celadon", "shino"), true, false)
            for (n in 1..20) bens.sendText("a note on the kiln, $n")
        }
        waitFor("the last words", hasText("a note on the kiln, 20"))

        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        app.onNodeWithTag("polls-row").performScrollTo().performClick()
        waitFor("the open poll", hasTestTag("room-poll") and hasText("Which glazes?"))
        waitFor("the ended poll", hasTestTag("room-poll") and hasText("Which day?"))
        waitFor("the header over the open one", hasText("${t("Ongoing")} (1)"))
        waitFor("the header over the ended one", hasText("${t("Ended")} (1)"))
        val rows = app.onAllNodes(hasTestTag("room-poll")).fetchSemanticsNodes()
        assertTrue("two polls, the open one first", rows.size == 2 && rows[0].boundsInWindow.top < rows[1].boundsInWindow.top)
        assertTrue("no way further back at the room's beginning", app.onAllNodes(hasTestTag("polls-further")).fetchSemanticsNodes().isEmpty())
        shot("room-polls")
        // To the ended one, in the conversation.
        app.onNode(hasTestTag("room-poll") and hasText("Which day?")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("the ended poll in it", hasText(t("The poll has ended."), substring = true))
        bens.close()
    }

    /** A correction keeps the poll's event ID and leaves the composer's draft alone. */
    @Test
    fun editingAnUnansweredPollUpdatesTheOriginal() {
        val ann = register("pollann$run", "ann-secret-1")
        val benId = register("pollben$run", "ben-secret-1")
        val ben = peer("pollben$run", "ben-secret-1")
        val room = runBlocking { ben.createRoom("Studio", listOf(ann), true, null) }
        signIn("pollann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Studio"))
        app.onNodeWithText("Studio").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val bens = runBlocking {
            ben.openTimeline(room, object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
            })
        }.kept()
        fun polls() = seen.get().filterIsInstance<TimelineItem.Event>().filter { it.eventId != null && it.body is EventBody.Poll }
        fun field(tag: String) = app.onNodeWithTag(tag).fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        val several = hasText("Several answers may be chosen")
        val hidden = hasText("Results only when the poll has ended")
        val edit = hasTestTag("poll-edit") and hasText("Edit poll")
        val save = hasTestTag("poll-save") and hasText("Save")
        val draft = "Keep these words in the box"
        val gone = "This poll can no longer be changed. Nothing was saved."
        fun actions(question: String) {
            waitFor("the poll $question", hasText(question))
            app.onNodeWithText(question, useUnmergedTree = true).performTouchInput { longClick() }
            waitFor("actions for the poll", hasText("Copy link to message"))
            app.onNodeWithText("Edit").assertDoesNotExist()
        }
        fun editor(question: String) {
            actions(question)
            waitFor("a poll editor", edit)
            app.onNode(edit).performScrollTo().performClick()
            waitFor("the save button", save)
            app.onNodeWithTag("poll-ask").assertDoesNotExist()
            app.onNode(save).assertIsNotEnabled()
            assertEquals(question, field("poll-question"))
        }
        fun closed() {
            waitUntil("the editor dismissed") { app.onAllNodes(hasTestTag("poll-question")).fetchSemanticsNodes().isEmpty() }
            assertEquals("draft kept", draft, field("composer"))
        }
        fun noEdit(question: String) {
            actions(question)
            app.onNodeWithTag("poll-edit").assertDoesNotExist()
            back()
            waitUntil("sheet gone") { app.onAllNodes(hasText("Copy link to message")).fetchSemanticsNodes().isEmpty() }
        }
        try {
            val first = "Which day?"
            app.onNodeWithTag("composer").performTextReplacement("/poll $first | Friday | Sunday")
            send()
            waitUntil("Ben has the original poll") { polls().singleOrNull()?.sender == ann }
            val original = polls().single()
            app.onNodeWithTag("composer").performTextReplacement(draft)
            editor(first)
            assertEquals("Friday", field("poll-answer-0"))
            assertEquals("Sunday", field("poll-answer-1"))
            waitFor("one answer", several and isOff())
            waitFor("votes shown", hidden and isOff())
            app.onNodeWithTag("poll-question").performTextReplacement("Discard this")
            app.onNode(several).performScrollTo().performClick()
            app.onNodeWithText("Cancel").performClick()
            closed()
            assertEquals(original.body, polls().single().body)

            editor(first)
            waitFor("the cancelled change is gone", several and isOff())
            val revised = "Which days work?"
            app.onNodeWithTag("poll-question").performTextReplacement(revised)
            app.onNodeWithTag("poll-answer-1").performTextReplacement("")
            app.onNode(save).assertIsNotEnabled()
            app.onNodeWithTag("poll-answer-1").performTextReplacement("Saturday")
            app.onNodeWithTag("poll-answer-2").performTextReplacement("Sunday")
            app.onNode(several).performScrollTo().performClick()
            app.onNode(hidden).performScrollTo().performClick()
            waitFor("the form can save", save and isEnabled())
            app.onNode(save).performClick()
            closed()
            app.onNodeWithText(gone).assertDoesNotExist()
            waitUntil("only the original event, corrected at Ben") {
                val event = polls().singleOrNull()
                event != null && event.eventId == original.eventId && event.sender == ann &&
                    (event.body as EventBody.Poll).let {
                        it.question == revised && it.answers.map { answer -> answer.text } == listOf("Friday", "Saturday", "Sunday") &&
                            it.maxSelections == 3u && !it.showsVotes && !it.ended
                    }
            }
            // A hidden response changes editability even though Ann cannot see Ben's vote.
            editor(revised)
            assertEquals("Saturday", field("poll-answer-1"))
            assertEquals("Sunday", field("poll-answer-2"))
            waitFor("several answers restored", several and isOn())
            waitFor("hidden results restored", hidden and isOn())
            shot("poll-edit")
            app.onNodeWithTag("poll-question").performTextReplacement("Too late")
            waitFor("save before the vote", save and isEnabled())
            val changed = polls().single()
            val answer = (changed.body as EventBody.Poll).answers[1].id
            runBlocking { bens.vote(changed.id, listOf(answer)) }
            waitUntil("Ben sees his vote") { benId in (polls().single().body as EventBody.Poll).answers[1].voters }
            waitFor("why the form closed", hasText(gone))
            closed()
            noEdit(revised)
            assertEquals(revised, (polls().single().body as EventBody.Poll).question)

            app.onNodeWithText("End the poll").performClick()
            waitFor("the first poll ended", hasText("The poll has ended. 1 person voted."))
            app.onNodeWithTag("composer").performTextReplacement("/poll Finish now? | Yes | No")
            send()
            waitUntil("Ben has the second poll") { polls().any { (it.body as EventBody.Poll).question == "Finish now?" } }
            editor("Finish now?")
            app.onNodeWithText("Cancel").performClick()
            waitUntil("the second editor dismissed") { app.onAllNodes(hasTestTag("poll-question")).fetchSemanticsNodes().isEmpty() }
            app.onNodeWithText("End the poll").performClick()
            waitFor("ended without a vote", hasText("The poll has ended. No votes yet."))
            noEdit("Finish now?")
            runBlocking { bens.sendPoll("Ben asks", listOf("A", "B"), false, false) }
            noEdit("Ben asks")
        } finally {
            bens.close()
        }
    }

    /**
     * Who asks to join, from the room's info: the row is there where anyone may ask, its list
     * says when nobody does, and how many ask stands at its end; one is let in from there. The
     * address and the room's ID are copied with a touch; a long topic is folded, and unfolded
     * with "Show more"; marked as unread, the room is left for the list, with its dot.
     */
    @Test
    fun theRowsOfItsOwn() {
        val ann = register("ann$run", "ann-secret-1")
        val benId = register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val server = ann.substringAfter(':')
        val address = "#slip$run:$server"
        val topic = (1..8).joinToString("\n") { "Week $it: throwing, trimming and glazing." }
        val room = runBlocking {
            val client = account.everyone().single()
            client.createRoom("Slip course", emptyList(), false, null, false, "slip$run").also {
                client.setJoining(it, Joining.ASKING)
                client.setRoomTopic(it, topic)
            }
        }
        waitFor("her room", hasText("Slip course"))
        app.onNodeWithText("Slip course").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))

        // The topic: its first lines, and the way to the rest and back.
        waitFor("the way to the rest of the topic", hasTestTag("topic-fold") and hasText(t("Show more")))
        fun topicHigh() = app.onNodeWithTag("info-topic", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot.height
        val folded = topicHigh()
        shot("room-info-topic-folded")
        app.onNodeWithTag("topic-fold").performClick()
        waitFor("the way back", hasTestTag("topic-fold") and hasText(t("Show less")))
        waitUntil("all of the topic") { topicHigh() > folded * 2 }
        app.onNodeWithTag("topic-fold").performClick()
        waitFor("folded again", hasTestTag("topic-fold") and hasText(t("Show more")))

        // An address in it is a link, as in a message: a room's is followed here.
        val rules = runBlocking {
            val client = account.everyone().single()
            client.createRoom("Kiln rules", emptyList(), false, null).also { client.setRoomTopic(room, "https://matrix.to/#/$it") }
        }
        waitFor("the topic with a link", hasTestTag("info-topic") and hasText("https://matrix.to/#/$rules"))
        app.onNodeWithTag("info-topic").performClick()
        waitFor("the room it leads to", hasTestTag("room-title") and hasText("Kiln rules"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasText("Slip course"))
        app.onNodeWithText("Slip course").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info again", hasText(t("Room info")))

        // The address under the name, copied with a touch; the room's ID at the end the same way.
        waitFor("the address", hasTestTag("info-address") and hasText(address))
        app.onNodeWithTag("info-address").performClick()
        waitFor("word that it was copied", hasText(t("Address copied.")) and hasAnyAncestor(hasTestTag("toast")))
        assertEquals(address, copied())
        // (The word goes first: it lies over the foot of the page, where the ID comes to.)
        waitUntil("the word gone") { app.onAllNodes(hasTestTag("toast")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("room-id").performScrollTo()
        waitFor("the header over it", hasTestTag("advanced-head"))
        waitFor("the room's ID", hasTestTag("room-id") and hasText(room))
        app.onNodeWithTag("room-id").performClick()
        waitFor("word that the ID was copied", hasText(t("Room ID copied.")) and hasAnyAncestor(hasTestTag("toast")))
        assertEquals(room, copied())

        // Nobody asks yet: the row is there all the same, and its list says so.
        app.onNodeWithTag("join-requests-row").performScrollTo().performClick()
        waitFor("word that nobody asks", hasTestTag("join-requests-none"))
        back()
        waitUntil("the list gone") { app.onAllNodes(hasTestTag("join-requests-none")).fetchSemanticsNodes().isEmpty() }
        // Ben asks: one, at the row's end; let in from its list, which stays, saying nobody asks now.
        runBlocking { ben.knock(address, "may I?") }
        waitFor("one who asks, at the row's end", hasTestTag("join-requests-row") and hasText("1"))
        shot("room-info-join-requests")
        app.onNodeWithTag("join-requests-row").performScrollTo().performClick()
        waitFor("why he asks", hasText("“may I?”"))
        app.onNodeWithTag("let-in").performClick()
        waitFor("word that nobody asks now", hasTestTag("join-requests-none"))
        waitUntil("ben invited") { runCatching { runBlocking { ben.standing(room, benId) }.membership }.getOrNull() == Membership.INVITED }
        back()
        waitUntil("the list gone again") { app.onAllNodes(hasTestTag("join-requests-none")).fetchSemanticsNodes().isEmpty() }
        // (The word of the copied ID lies over the foot of the page, where the next row stands.)
        waitUntil("the word of the copied ID gone") { app.onAllNodes(hasTestTag("toast")).fetchSemanticsNodes().isEmpty() }

        // Marked as unread from the info: the room is left for the list, where it has its dot.
        waitFor("the way to mark it unread", hasTestTag("mark-unread") and hasText(t("Mark as unread")))
        app.onNodeWithTag("mark-unread").performScrollTo().performClick()
        waitFor("the list", hasContentDescription(t("New chat, room or space")))
        val its = hasText("Slip course") and hasClickAction()
        waitFor("the dot in its row", its and hasContentDescription(t("Marked as unread")))
        // Opened again, it is read, and the info offers to mark it unread again.
        app.onNode(its).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the info again", hasTestTag("mark-unread") and hasText(t("Mark as unread")))
        app.onNodeWithContentDescription(t("Back")).performClick()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitUntil("the dot gone") { app.onAllNodes(its and hasContentDescription(t("Marked as unread"))).fetchSemanticsNodes().isEmpty() }
    }
}
