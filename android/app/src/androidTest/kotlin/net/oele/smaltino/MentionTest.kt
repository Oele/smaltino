package net.oele.smaltino

import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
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
        }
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
