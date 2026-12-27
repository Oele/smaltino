package net.oele.smaltino

import android.content.ClipboardManager
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextRange
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Something hidden (a spoiler) that is written here: `||` around words, from the formatting bar
 * or typed, or `/spoiler` for all of a message. Its words are not in the plain text, which other
 * apps show; it is covered in the conversation; and it is corrected and copied with its marks.
 * As the web's and iOS's tests have it.
 */
@RunWith(AndroidJUnit4::class)
class SpoilerWrittenTest : AppTest() {
    private fun typed() = app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.EditableText].text

    private fun write(words: String, start: Int, end: Int) {
        app.onNodeWithTag("composer").performTextReplacement(words)
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(start, end))
    }

    /** The message with `some` in its words, as it is read out and touched. */
    private fun message(some: String): SemanticsMatcher =
        hasText(some, substring = true) and SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)

    /** Its words by themselves, without the time and whose it is. */
    private fun words(some: String): String =
        app.onNode(hasText(some, substring = true) and hasAnyAncestor(hasTestTag("messages")), useUnmergedTree = true)
            .fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("")

    @Test
    fun whatIsHiddenAsItIsWrittenIsHiddenOnceItIsSent() {
        register("ada$run", "ada-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val other = peer("ben$run", "ben-secret-1")
        signIn("ada$run", "ada-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val room = runBlocking { client.createRoom("Twists", listOf(ben), true, null) }
        // What the other gets.
        waitUntil("the other in the room") { runBlocking { runCatching { other.joinRoom(room) }.isSuccess } }
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val watching = runBlocking {
            other.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }
        fun got(what: String, text: String, html: String) = waitUntil(what) {
            seen.get().filterIsInstance<TimelineItem.Event>().any { one ->
                (one.body as? EventBody.Text)?.let { it.text == text && it.html == html } == true
            }
        }
        waitFor("the room", hasText("Twists"))
        app.onNodeWithText("Twists").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-formatting").performClick()
        waitFor("the bar", hasTestTag("format-bar"))
        val bar = app.onNodeWithTag("format-spoiler")
        // A space at the end of what is selected stays outside: it is none of the hidden words.
        write("the red pot survives", 4, 12)
        bar.performScrollTo().performClick()
        waitUntil("hidden") { typed() == "the ||red pot|| survives" }
        app.onNodeWithTag("format-close").assertIsDisplayed()
        shot("spoiler-bar")
        bar.performScrollTo().performClick()
        waitUntil("hidden no more") { typed() == "the red pot survives" }
        assertEquals(TextRange(4, 11), app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange])
        // Whole lines, a list here: marks on lines of their own, which leave the list one.
        write("- ash\n- bone", 0, 12)
        bar.performScrollTo().performClick()
        waitUntil("both lines hidden") { typed() == "||\n- ash\n- bone\n||" }
        bar.performScrollTo().performClick()
        waitUntil("the list as it was") { typed() == "- ash\n- bone" }
        // With the marks among what is selected they are taken away as well; and what `||` cannot
        // hide, in a table here, is hidden too. (An emoji before it counts for two.)
        write("😀 ||red pot||", 3, 14)
        bar.performScrollTo().performClick()
        waitUntil("hidden no more, marks and all") { typed() == "😀 red pot" }
        write("| a |\n|---|\n| red |", 14, 17)
        bar.performScrollTo().performClick()
        waitUntil("the cell hidden") { typed() == "| a |\n|---|\n| <span data-mx-spoiler>red</span> |" }
        app.onNodeWithTag("format-close").performClick()

        app.onNodeWithTag("composer").performTextReplacement("it ends well: ||the **red pot** survives|| at last")
        send()
        got("the words in the formatting alone", "it ends well: [Spoiler] at last", "it ends well: <span data-mx-spoiler=\"\">the <strong>red pot</strong> survives</span> at last")
        waitFor("it here", message("it ends well"))
        assertEquals("covered here too", "it ends well: ${t("hidden text")} at last", words("it ends well"))
        shot("spoiler-sent")

        // Copied and corrected with its marks, and hidden again.
        app.onNode(message("it ends well")).performTouchInput { longClick() }
        waitFor("the way to copy it", hasText(t("Copy text")))
        app.onNodeWithText(t("Copy text")).performClick()
        waitUntil("the actions closed") { app.onAllNodes(hasText(t("Copy text"))).fetchSemanticsNodes().isEmpty() }
        var copied: String? = null
        instrumentation.runOnMainSync {
            copied = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)?.primaryClip?.getItemAt(0)?.text?.toString()
        }
        assertEquals("copied", "it ends well: ||the **red pot** survives|| at last", copied)
        app.onNode(message("it ends well")).performTouchInput { longClick() }
        waitFor("the way to correct it", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitUntil("its words with the marks") { typed() == "it ends well: ||the **red pot** survives|| at last" }
        app.onNodeWithTag("composer").performTextReplacement("it ends well: ||the **blue pot** survives|| at last")
        app.onNodeWithContentDescription(t("Save")).performClick()
        got("corrected, and hidden still", "it ends well: [Spoiler] at last", "it ends well: <span data-mx-spoiler=\"\">the <strong>blue pot</strong> survives</span> at last")

        // The command, for all of a message.
        app.onNodeWithTag("composer").performTextReplacement("/spoiler if a || b, it breaks")
        send()
        got("all of it hidden", "[Spoiler]", "<span data-mx-spoiler=\"\">if a || b, it breaks</span>")
        watching.hashCode()
    }
}
