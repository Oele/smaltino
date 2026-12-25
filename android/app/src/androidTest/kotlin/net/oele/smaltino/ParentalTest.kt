package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.Espresso.closeSoftKeyboard
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
    // The form is found by its tags, and everything else by the app's own words (`t`): both
    // tests here run in other languages too (SMALTINO_ANDROID_LANGUAGE).
    override val signedOutBy = hasTestTag("server")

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
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        }
        waitFor("both rooms joined", hasText("Elsewhere $run"))

        // The settings: the code in steps (two that differ lead back to the first), then on.
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        // Off, it says what it would do once it is on.
        val saidOff = t(
            "When parental control is on, only the rooms and the people allowed are shown on this device, and only they can call or send notifications. Invitations from anyone else are not shown then. New conversations, joining rooms, inviting and searching messages are switched off, and these settings ask for the code.",
        )
        waitFor("what it does, said for when it is on", hasText(saidOff))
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
        waitFor("back at the first step, told why", hasText(t("The two codes are not the same. Choose one again.")))
        type("parental-new-code", "24680")
        app.onNodeWithTag("parental-next").performClick()
        type("parental-new-code-again", "24680")
        app.onNodeWithTag("parental-set-code").performClick()
        waitFor("the code set, clearly", hasTestTag("parental-code-set"))
        shot("parental-code-set")
        app.onNodeWithTag("parental-done").performClick()
        val parental = hasText(t("Use parental control"))
        val off = hasTestTag("parental-on") and parental and isOff() and hasText(t("Everything is shown."))
        val on = hasTestTag("parental-off") and parental and isOn() and hasText(t("Only what is allowed is shown."))
        waitFor("the switch, off once there is a code", off)
        app.onNodeWithTag("parental-on").performScrollTo().performClick()
        waitFor("switched on", on)
        val saidOn = t(
            "Parental control is on: on this device, only the rooms and the people allowed here are shown, and only they can call or send notifications. Invitations from anyone else are not shown. New conversations, joining rooms, inviting and searching messages are switched off, and these settings ask for the code.",
        )
        waitFor("what it does, now that it is on", hasText(saidOn))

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
        overTheWholeScreen("what is allowed", hasTestTag("parental-allowed"))
        shot("parental-allowed")
        app.onNodeWithTag("parental-save").performClick()
        waitUntil("the dialog closed") { app.onAllNodes(hasTestTag("parental-allowed")).fetchSemanticsNodes().isEmpty() }
        waitFor("one room allowed", hasText(t("{rooms}, {people}", "rooms" to t("1 room"), "people" to t("{n} people", "n" to "0"))))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // On: only the class; no new chat, no search.
        waitUntil("only the class listed") {
            app.onAllNodes(hasText("Elsewhere $run")).fetchSemanticsNodes().isEmpty() &&
                app.onAllNodes(hasText("Class $run")).fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue("no new chat", app.onAllNodes(hasContentDescription(t("New chat, room or space"))).fetchSemanticsNodes().isEmpty())
        // (Invitations are not shown, and so there is no filter for them.)
        val filters = hasAnyAncestor(hasTestTag("conversation-filter"))
        waitFor("the other filters", filters and hasText(t("Unread")))
        assertTrue("no filter for invitations", app.onAllNodes(filters and hasText(t("Invitations"))).fetchSemanticsNodes().isEmpty())
        // The search finds conversations by name, only those allowed; no messages tab.
        app.onNodeWithTag("search-open").performClick()
        waitFor("the search", hasTestTag("search"))
        waitFor("the hint names only conversations", hasTestTag("search") and hasContentDescription(t("Search conversations")))
        app.onNodeWithTag("search").performTextReplacement("$run")
        waitFor("the class by its name", hasTestTag("chat $school"))
        assertTrue("not the other room", app.onAllNodes(hasText("Elsewhere $run")).fetchSemanticsNodes().isEmpty())
        assertTrue("no messages tab", app.onAllNodes(hasTestTag("search-tab-messages")).fetchSemanticsNodes().isEmpty())
        closeSoftKeyboard()
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room list", hasTestTag("search-open"))
        // Nobody's address is shared from who they are, not one's own either.
        app.onNodeWithText("Class $run").performClick()
        waitFor("the class", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("its info", hasTestTag("people-row"))
        app.onNodeWithTag("people-row").performScrollTo().performClick()
        val me = hasTestTag("room-person") and hasText(kid)
        waitFor("me among its people", me)
        app.onNode(me).performClick()
        waitFor("who I am", hasTestTag("person-id"))
        for (way in listOf("person-share", "person-copy-link")) app.onNodeWithTag(way).assertDoesNotExist()
        app.onNodeWithTag("person-close").performScrollTo().performClick()
        waitUntil("closed") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
        repeat(3) {
            if (app.onAllNodes(hasTestTag("search-open")).fetchSemanticsNodes().isEmpty()) back()
            app.waitForIdle()
        }
        waitFor("the room list again", hasTestTag("search-open"))
        // An invitation from someone else does not show.
        runBlocking { odd.createRoom("Other $run", listOf(kid), false, null) }
        Thread.sleep(3000)
        assertTrue("no invitation", app.onAllNodes(hasText("Other $run")).fetchSemanticsNodes().isEmpty())

        // The account's screen asks for the code: a wrong one is refused, the right one opens it.
        app.onNodeWithContentDescription(t("Account")).performClick()
        waitFor("the code asked for", hasTestTag("parental-code"))
        app.onNodeWithTag("parental-code").performTextReplacement("11111")
        closeSoftKeyboard()
        app.onNodeWithTag("parental-open").performClick()
        waitFor("the wrong code refused", hasText(t("that is not the code")))
        app.onNodeWithTag("parental-code").performTextReplacement("24680")
        closeSoftKeyboard()
        app.onNodeWithTag("parental-open").performClick()
        accountTab("settings")
        // Off again: everything is back, the invitation too.
        app.onNodeWithTag("parental-off").performScrollTo().performClick()
        waitFor("switched off", off)
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("everything listed again", hasText("Elsewhere $run"))
        waitFor("the invitation shown", hasText("Other $run"))
        waitFor("new chat again", hasContentDescription(t("New chat, room or space")))
    }

    /**
     * The switch is named for what it does, not for one of its states: never "on" while it is
     * off. Off it says that everything is shown, on that only what is allowed is: in what
     * TalkBack reads (the row's words, merged, with no description of its own laid over them)
     * and in its state. In the language the app was started in, found by the app's own words
     * (`t`): English, and Dutch and Spanish with `-e smaltinoLanguage nl` or `es`
     * (scripts/test-android.sh with SMALTINO_ANDROID_LANGUAGE). As iOS's.
     */
    @Test
    fun theSwitchSaysWhatItDoesInEitherState() {
        register("kim$run", "kim-secret-1")
        app.onNodeWithTag("server").performTextReplacement(lab)
        app.onNodeWithTag("username").performTextReplacement("kim$run")
        app.onNodeWithTag("password").performTextReplacement("kim-secret-1")
        app.onNodeWithText(t("Sign in")).performClick()
        waitFor("the list", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        accountTab("settings")
        app.onNodeWithTag("parental-setup").performScrollTo().performClick()
        for ((tag, next) in listOf("parental-new-code" to "parental-next", "parental-new-code-again" to "parental-set-code")) {
            waitFor("the field $tag", hasTestTag(tag))
            app.onNodeWithTag(tag).performTextReplacement("24680")
            closeSoftKeyboard()
            Thread.sleep(500)
            app.onNodeWithTag(next).performClick()
        }
        waitFor("the code set", hasTestTag("parental-code-set"))
        app.onNodeWithTag("parental-done").performClick()

        val name = t("Use parental control")
        // (In the language it was started in: its words in that language, not English left over.)
        val language = InstrumentationRegistry.getArguments().getString("smaltinoLanguage") ?: "en"
        val expected = mapOf("en" to "Use parental control", "nl" to "Ouderlijk toezicht gebruiken", "es" to "Usar el control parental")
        assertEquals("the name in $language", expected[language], name)
        // (Its tag says what a touch does: "parental-on" while it is off.)
        fun state(on: Boolean): SemanticsMatcher =
            hasTestTag(if (on) "parental-off" else "parental-on") and (if (on) isOn() else isOff())
        fun said(on: Boolean, what: String) {
            waitFor(what, state(on))
            val config = app.onNode(state(on)).performScrollTo().fetchSemanticsNode().config
            val words = config.getOrNull(SemanticsProperties.Text)?.map { it.text }
            val means = t(if (on) "Only what is allowed is shown." else "Everything is shown.")
            assertEquals("$what: what TalkBack reads", listOf(name, means), words)
            assertEquals("$what: no description over the words", null, config.getOrNull(SemanticsProperties.ContentDescription))
            assertEquals("$what: its state", if (on) ToggleableState.On else ToggleableState.Off, config.getOrNull(SemanticsProperties.ToggleableState))
            assertFalse("$what: said to be on: $words", words.orEmpty().any { it.contains(t("Parental control on")) })
        }
        said(false, "off, once there is a code")
        shot("parental-switch-off")
        app.onNodeWithTag("parental-on").performScrollTo().performClick()
        said(true, "switched on")
        shot("parental-switch-on")
        app.onNodeWithTag("parental-off").performScrollTo().performClick()
        said(false, "switched off again")
    }
}
