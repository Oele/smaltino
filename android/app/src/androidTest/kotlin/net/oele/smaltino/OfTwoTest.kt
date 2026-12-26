package net.oele.smaltino

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.TimelineItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * In a conversation of two nobody's name or picture stands at what they wrote, nor is room kept for
 * a picture; a quote names whom it quotes, and TalkBack is told who begins. Once a third one is
 * asked in the names and pictures are there, at what was written before as well (as on the web and
 * iOS).
 */
@RunWith(AndroidJUnit4::class)
class OfTwoTest : AppTest() {
    private val inTheList = hasAnyAncestor(hasTestTag("messages"))

    private fun left(words: String) =
        app.onNode(hasText(words), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow.left

    private fun none(what: String, matcher: SemanticsMatcher) =
        assertTrue(what, app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().isEmpty())

    @Test
    fun aConversationOfTwoHasNoNamesOrPicturesUntilAThirdComesIn() {
        val ida = register("ida$run", "ida-secret-1")
        register("jan$run", "jan-secret-1")
        val kim = register("kim$run", "kim-secret-1")
        val jan = peer("jan$run", "jan-secret-1")
        val talk = runBlocking { jan.startDirectChat(ida) }
        val jans = runBlocking {
            jan.openTimeline(talk, object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = Unit
            })
        }.kept()
        signIn("ida$run", "ida-secret-1")
        val invitation = hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true)
        waitFor("the invitation", invitation)
        app.onNode(invitation).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        runBlocking {
            jans.sendText("the clay is wedged")
            jans.sendText("and the wheel is free")
        }
        waitFor("his second message", hasText("and the wheel is free"))
        app.onNodeWithTag("composer").performTextReplacement("then I throw")
        send()
        waitFor("the own message", hasText("then I throw"))

        val picture = hasContentDescription(t("Picture of {sender}", "sender" to "jan$run"))
        none("his picture at what he wrote", picture)
        none("his name over what he wrote", hasText("jan$run") and inTheList)
        // TalkBack: who begins, once for the two in a row.
        assertEquals("said once for a run", 1, app.onAllNodes(hasTestTag("said-by") and hasContentDescription("jan$run"), useUnmergedTree = true).fetchSemanticsNodes().size)
        val alone = left("the clay is wedged")
        shot("two-no-names")

        // The same in a thread.
        app.onNode(hasText("the clay is wedged")).performTouchInput { longClick() }
        waitFor("the way into a thread", hasText(t("Reply in thread")))
        app.onNodeWithText(t("Reply in thread")).performClick()
        waitFor("the thread", hasText(t("Thread")))
        waitFor("its first message", hasText("the clay is wedged"))
        none("his picture in the thread", picture)
        shot("two-no-names-thread")
        back()
        waitFor("the conversation again", hasText("then I throw"))

        // A third one is asked in: names and pictures, at what was written before too.
        runBlocking { jan.invite(talk, kim) }
        waitUntil("his picture at what he wrote") { app.onAllNodes(picture).fetchSemanticsNodes().isNotEmpty() }
        waitFor("his name over it", hasText("jan$run") and inTheList)
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        waitUntil("room for the picture beside the words") { left("the clay is wedged") > alone + 8 * dp }
        assertTrue("nothing said twice", app.onAllNodesWithTag("said-by").fetchSemanticsNodes().isEmpty())
        shot("two-and-a-third")
    }
}
