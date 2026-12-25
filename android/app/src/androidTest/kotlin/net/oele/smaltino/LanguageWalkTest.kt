package net.oele.smaltino

import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.GifSearch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Every control that switches between things, pressed in another language than the
 * tests are written in: what it switches to must not hang on what it is called. (The
 * picker once told its tabs apart by the English name of one, and in Dutch had no way
 * back from the stickers to the GIFs.) Run by itself, with the app started in that
 * language: `-e smaltinoLanguage nl` (scripts/test-android.sh does). Everything is found by
 * what it is, and by the app's own words where it has to be by words.
 */
@RunWith(AndroidJUnit4::class)
class LanguageWalkTest : AppTest() {
    private val language = InstrumentationRegistry.getArguments().getString("smaltinoLanguage")

    // The form is found by its tags here, not by the English on its button.
    override val signedOutBy = hasTestTag("server")

    @After
    fun giphyAsBuilt() {
        GifSearch.key = BuildConfig.GIPHY
        GifSearch.asks = true
    }

    /** Presses each of a set of tabs in turn and back again: after each press that one, and only that one, is chosen. */
    private fun walk(tabs: List<String>) {
        for (pressed in tabs + tabs.dropLast(1).reversed()) {
            app.onNodeWithTag(pressed).performClick()
            for (tab in tabs) {
                if (tab == pressed) app.onNodeWithTag(tab).assertIsSelected() else app.onNodeWithTag(tab).assertIsNotSelected()
            }
        }
    }

    @Test
    fun everyTabSwitchesThereAndBack() {
        assumeTrue("the app runs in the language of the tests", language != null)
        assertEquals("the app speaks the language it was started in", language, Language.current)
        register("ann$run", "ann-secret-1")
        app.onNodeWithTag("server").performTextReplacement(lab)
        app.onNodeWithTag("username").performTextReplacement("ann$run")
        app.onNodeWithTag("password").performTextReplacement("ann-secret-1")
        app.onNodeWithText(t("Sign in")).performClick()
        waitFor("the empty list, in its language", hasText(t("No conversations yet.")))

        // What the "+" starts, in its language; a room, to have a conversation to write in.
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        for (what in listOf("Chat with someone", "New room", "New space", "Join a room", "Invite people to Smaltino")) {
            waitFor(what, hasText(t(what)))
        }
        app.onNodeWithText(t("New room")).performClick()
        app.onNodeWithText(t("Room name")).performTextReplacement("Oven")
        app.onNodeWithText(t("Create room")).performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Emoji, GIFs and stickers: from one to the other and back. (Shown without asking Giphy.)
        GifSearch.key = "a key for the test"
        GifSearch.asks = false
        app.onNodeWithContentDescription(t("Emoji")).performClick()
        waitFor("the picker's tabs", hasTestTag("tab-GIFs"))
        walk(listOf("tab-Emoji", "tab-GIFs", "tab-Stickers"))
        app.onNodeWithTag("tab-Stickers").performClick()
        waitUntil("the stickers' side of the picker") { app.onAllNodes(hasText(t("Search Giphy"))).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("tab-GIFs").performClick()
        waitFor("the GIFs' side again", hasText(t("Search Giphy")))
        back()

        // The account: its four tabs.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        waitFor("the account's tabs", hasTestTag("tab-devices"))
        walk(listOf("tab-profile", "tab-settings", "tab-security", "tab-devices"))
        // And where the language is chosen, the one it runs in is the one marked.
        app.onNodeWithTag("tab-settings").performClick()
        waitFor("the choice of language", hasTestTag("language"))
    }

    /**
     * What the core says itself is in the app's language too (crates/smaltino-core/src/words.rs):
     * what a place shared as it changes is in the list of rooms, and why a command cannot be
     * done. As on the web and iOS.
     */
    @Test
    fun theCoresOwnWordsAreInTheLanguageOfTheApp() {
        assumeTrue("the app runs in the language of the tests", language != null)
        val ann = register("ann$run", "ann-secret-1")
        register("ben$run", "ben-secret-1")
        // Ben's room with Ann in it, where he shares where he is, as it changes.
        val bens = peer("ben$run", "ben-secret-1")
        val walk = runBlocking { bens.createRoom("Walk", listOf(ann), false, null) }
        runBlocking { peer("ann$run", "ann-secret-1").joinRoom(walk) }
        runBlocking { bens.startSharingLocation(walk, 15u) }
        app.onNodeWithTag("server").performTextReplacement(lab)
        app.onNodeWithTag("username").performTextReplacement("ann$run")
        app.onNodeWithTag("password").performTextReplacement("ann-secret-1")
        app.onNodeWithText(t("Sign in")).performClick()
        confirmLater()

        // In the list: what the latest in Walk is, in the app's language.
        val shared = "[${t("Live location")}]"
        assertTrue("$language has its own words for it", shared != "[Live location]")
        waitFor("the share in the list, in its language", hasText(shared, substring = true))
        app.onNodeWithText("Walk").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // A command that is not known: why it is not sent, in the app's language.
        app.onNodeWithTag("composer").performTextReplacement("/frobnicate de oven")
        app.onNodeWithContentDescription(t("Send")).performClick()
        val refused = t("/{command} is not a command here. To send it as a message, start it with two slashes: //{command}", "command" to "frobnicate")
        assertTrue("$language has its own words for it", !refused.startsWith("/frobnicate is not a command"))
        waitFor("why it was not sent, in its language", hasText(refused))
    }
}
