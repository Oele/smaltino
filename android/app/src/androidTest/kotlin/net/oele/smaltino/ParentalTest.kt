package net.oele.smaltino

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.Espresso.closeSoftKeyboard
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Parental control: set up in the settings with a code and the rooms it allows; on, the
 * list holds only those, an invitation from anyone else does not show, the ways to new
 * conversations and searching are gone, and the account's screen asks for the code. The
 * right code opens it, where parental control is switched off again.
 */
@RunWith(AndroidJUnit4::class)
class ParentalTest : AppTest() {
    @Test
    fun parentalControlShowsOnlyWhatItAllows() {
        val kid = register("kid$run", "kid-secret-1")
        register("odd$run", "odd-secret-1")
        val odd = peer("odd$run", "odd-secret-1")
        val school = runBlocking { odd.createRoom("Class $run", listOf(kid), false, null) }
        runBlocking { odd.createRoom("Elsewhere $run", listOf(kid), false, null) }
        signIn("kid$run", "kid-secret-1")
        for (name in listOf("Class $run", "Elsewhere $run")) {
            waitFor("the invitation to $name", hasText(name))
            app.onNodeWithText(name).performClick()
            waitFor("the offer to join $name", hasTestTag("accept"))
            app.onNodeWithTag("accept").performClick()
            waitFor("in $name", hasTestTag("composer"))
            app.onNodeWithContentDescription("Back to rooms").performClick()
        }
        waitFor("both rooms joined", hasText("Elsewhere $run"))

        // The settings: the code in steps (two that differ lead back to the first), then on.
        app.onNodeWithContentDescription("Account").performClick()
        accountTab("settings")
        // Off, it says what it would do once it is on.
        waitFor("what it does, said for when it is on", hasText("When parental control is on", substring = true))
        app.onNodeWithTag("parental-setup").performScrollTo().performClick()
        fun type(tag: String, code: String) {
            waitFor("the field $tag", hasTestTag(tag))
            app.onNodeWithTag(tag).performTextReplacement(code)
            // (The keyboard away again before the next touch: while it moves, the screen
            // under the dialog is measured as it shrinks, and its tabs are found too small.)
            closeSoftKeyboard()
            Thread.sleep(500)
        }
        type("parental-new-code", "24680")
        app.onNodeWithTag("parental-next").performClick()
        type("parental-new-code-again", "13579")
        app.onNodeWithTag("parental-set-code").performClick()
        waitFor("back at the first step, told why", hasText("The two codes are not the same. Choose one again."))
        type("parental-new-code", "24680")
        app.onNodeWithTag("parental-next").performClick()
        type("parental-new-code-again", "24680")
        app.onNodeWithTag("parental-set-code").performClick()
        waitFor("the code set, clearly", hasTestTag("parental-code-set"))
        shot("parental-code-set")
        app.onNodeWithTag("parental-done").performClick()
        waitFor("the switch, once there is a code", hasTestTag("parental-on"))
        app.onNodeWithTag("parental-on").performScrollTo().performClick()
        waitFor("switched on", hasTestTag("parental-off"))
        waitFor("what it does, now that it is on", hasText("Parental control is on:", substring = true))

        // What is allowed, on a screen of its own: found by name, ordered with what is
        // allowed first, and kept when saved.
        app.onNodeWithTag("parental-choose").performScrollTo().performClick()
        waitFor("the class and the other room listed", hasTestTag("allow $school"))
        assertTrue("both rooms listed", app.onAllNodes(hasText("Elsewhere $run")).fetchSemanticsNodes().isNotEmpty())
        type("parental-find", "class")
        waitUntil("only the class found") { app.onAllNodes(hasText("Elsewhere $run")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("allow $school").performClick()
        waitFor("the class ticked", hasTestTag("allow $school") and isOn())
        type("parental-find", "")
        waitFor("everything listed again", hasText("Elsewhere $run"))
        app.onNodeWithTag("parental-order").performClick()
        app.onNodeWithTag("parental-order-allowed_first").performClick()
        waitUntil("what is allowed first") {
            val allowed = app.onNodeWithTag("allow $school").fetchSemanticsNode().boundsInRoot.top
            val other = app.onNode(hasText("Elsewhere $run")).fetchSemanticsNode().boundsInRoot.top
            allowed < other
        }
        shot("parental-allowed")
        app.onNodeWithTag("parental-save").performClick()
        waitUntil("the dialog closed") { app.onAllNodes(hasTestTag("parental-allowed")).fetchSemanticsNodes().isEmpty() }
        waitFor("one room allowed", hasText("1 room, 0 people"))
        app.onNodeWithContentDescription("Back to rooms").performClick()

        // On: only the class; no new chat, no search.
        waitUntil("only the class listed") {
            app.onAllNodes(hasText("Elsewhere $run")).fetchSemanticsNodes().isEmpty() &&
                app.onAllNodes(hasText("Class $run")).fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue("no new chat", app.onAllNodes(hasContentDescription("New chat, room or space")).fetchSemanticsNodes().isEmpty())
        // The search finds conversations by name, only those allowed; no messages tab.
        app.onNodeWithTag("search-open").performClick()
        waitFor("the search", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("$run")
        waitFor("the class by its name", hasTestTag("chat $school"))
        assertTrue("not the other room", app.onAllNodes(hasText("Elsewhere $run")).fetchSemanticsNodes().isEmpty())
        assertTrue("no messages tab", app.onAllNodes(hasTestTag("search-tab-messages")).fetchSemanticsNodes().isEmpty())
        closeSoftKeyboard()
        app.onNodeWithContentDescription("Back").performClick()
        waitFor("the room list", hasTestTag("search-open"))
        // An invitation from someone else does not show.
        runBlocking { odd.createRoom("Other $run", listOf(kid), false, null) }
        Thread.sleep(3000)
        assertTrue("no invitation", app.onAllNodes(hasText("Other $run")).fetchSemanticsNodes().isEmpty())

        // The account's screen asks for the code: a wrong one is refused, the right one opens it.
        app.onNodeWithContentDescription("Account").performClick()
        waitFor("the code asked for", hasTestTag("parental-code"))
        app.onNodeWithTag("parental-code").performTextReplacement("11111")
        closeSoftKeyboard()
        app.onNodeWithTag("parental-open").performClick()
        waitFor("the wrong code refused", hasText("that is not the code"))
        app.onNodeWithTag("parental-code").performTextReplacement("24680")
        closeSoftKeyboard()
        app.onNodeWithTag("parental-open").performClick()
        accountTab("settings")
        // Off again: everything is back, the invitation too.
        app.onNodeWithTag("parental-off").performScrollTo().performClick()
        waitFor("switched off", hasTestTag("parental-on"))
        app.onNodeWithContentDescription("Back to rooms").performClick()
        waitFor("everything listed again", hasText("Elsewhere $run"))
        waitFor("the invitation shown", hasText("Other $run"))
        waitFor("new chat again", hasContentDescription("New chat, room or space"))
    }
}
