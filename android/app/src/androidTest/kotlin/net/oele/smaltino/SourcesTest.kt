package net.oele.smaltino

import android.content.ClipboardManager
import androidx.compose.ui.test.ComposeTimeoutException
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
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.Developer
import net.oele.smaltino.ui.SettingsPage
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Developer mode, switched on in the settings (off until then): "View source" among what can
 * be done with a message shows the event as the server sent it (encrypted) and decrypted,
 * each to copy; "Developer tools" behind a room's info shows its ID, version and creator, its
 * state by kind and state key, and the account data, each opening its JSON. As the web's
 * "developer mode shows what a message and a room are made of" and iOS's SourcesTests.
 */
@RunWith(AndroidJUnit4::class)
class SourcesTest : AppTest() {
    @After
    fun developerOff() = instrumentation.runOnMainSync { Developer.choose(instrumentation.targetContext, false) }

    /** What a node shows, as one string. */
    private fun textOf(tag: String): String =
        app.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
            .getOrElseNullable(androidx.compose.ui.semantics.SemanticsProperties.Text) { null }
            ?.joinToString("") { it.text }
            .orEmpty()

    /** Touches the cross of the dialog that fills the screen known as [tag], and waits until it is gone. */
    private fun closeDialog(tag: String) {
        app.onNode(hasContentDescription(t("Close")) and hasAnyAncestor(hasTestTag(tag))).performClick()
        waitUntil("$tag closed") { app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty() }
    }

    /**
     * Opens the source of the message that says [words], from what can be done with it. Once
     * more if the touch on "View source" was lost: a touch while the sheet still moves can land
     * beside it, which puts the sheet away (seen once in three runs).
     */
    private fun openSource(words: String) {
        repeat(3) {
            if (app.onAllNodes(hasTestTag("view-source")).fetchSemanticsNodes().isEmpty()) {
                app.onNode(hasText(words)).performTouchInput { longClick() }
                waitFor("the way to its source", hasTestTag("view-source"))
            }
            app.waitForIdle()
            expandSheet()
            app.onNodeWithTag("view-source").performScrollTo().performClick()
            try {
                app.waitUntil(8_000) { app.onAllNodes(hasTestTag("event-source")).fetchSemanticsNodes().isNotEmpty() }
                return
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor("the source", hasTestTag("event-source"))
        overTheWholeScreen("the source", hasTestTag("event-source"))
    }

    private fun copied(): String {
        var text: String? = null
        instrumentation.runOnMainSync {
            text = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
                ?.primaryClip?.getItemAt(0)?.text?.toString()
        }
        return text.orEmpty()
    }

    @Test
    fun developerModeShowsWhatAMessageAndARoomAreMadeOf() {
        val ivy = register("ivy$run", "ivy-secret-1")
        val jonId = register("jon$run", "jon-secret-1")
        // Account data of ivy's that the server keeps before she signs in here: her first sync
        // brings it.
        val login = JSONObject()
            .put("type", "m.login.password")
            .put("identifier", JSONObject().put("type", "m.id.user").put("user", "ivy$run"))
            .put("password", "ivy-secret-1")
        val token = JSONObject(post("/_matrix/client/v3/login", login)).getString("access_token")
        send(
            "PUT",
            "/_matrix/client/v3/user/${URLEncoder.encode(ivy, "UTF-8")}/account_data/net.oele.test.android",
            JSONObject().put("set", "before"),
            token,
        )
        val jon = peer("jon$run", "jon-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { jon.createRoom("Sources", listOf(ivy), true, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "jon$run")))
        app.onNodeWithText("Sources").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val words = "made of json"
        runBlocking {
            val jons = jon.openTimeline(room, object : TimelineListener {
                override fun onUpdate(items: List<net.oele.smaltino.core.TimelineItem>) {}
            }).kept()
            jons.sendText(words)
        }
        waitFor("jon's message", hasText(words))

        // Not offered until developer mode is on.
        app.onNode(hasText(words)).performTouchInput { longClick() }
        waitFor("what can be done with the message", hasText(t("Copy link to message")))
        assertEquals("no View source yet", 0, app.onAllNodes(hasText(t("View source"))).fetchSemanticsNodes().size)
        back()
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        assertEquals("no Developer tools yet", 0, app.onAllNodes(hasTestTag("developer-row")).fetchSemanticsNodes().size)
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasTestTag("me"))
        openSettings(SettingsPage.ABOUT)
        waitFor("the switch", hasTestTag("developer-mode-on"))
        app.onNodeWithTag("developer-mode-on").performScrollTo()
        themedShots("devtools-setting")
        app.onNodeWithTag("developer-mode-on").performClick()
        waitFor("switched on", hasTestTag("developer-mode-off"))
        leaveSettings()
        waitFor("the list", hasText("Sources"))
        app.onNodeWithText("Sources").performClick()
        waitFor("the message", hasText(words))

        // The message's source: its IDs, then as the server sent it and decrypted.
        openSource(words)
        waitFor("the source", hasTestTag("source-decrypted-json"))
        waitFor("its sender", hasText(jonId))
        waitFor("its room", hasText(room))
        val original = textOf("source-original-json")
        assertTrue("encrypted as sent: $original", "\"type\": \"m.room.encrypted\"" in original && "\"ciphertext\"" in original && words !in original)
        val decrypted = textOf("source-decrypted-json")
        assertTrue("decrypted: $decrypted", "\"type\": \"m.room.message\"" in decrypted && "\"body\": \"$words\"" in decrypted)
        val eventId = JSONObject(decrypted).getString("event_id")
        waitFor("its event ID", hasText(eventId))
        // (The pictures before anything is copied: Android shows what was copied over the
        // screen for a while.)
        shotInEach("devtools-source")
        closeDialog("event-source")
        waitFor("the conversation again", hasTestTag("composer"))

        // The room's developer tools.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("developer-row"))
        app.onNodeWithTag("developer-row").performScrollTo().performClick()
        waitFor("the room's state", hasTestTag("state-m.room.encryption"))
        waitFor("its creator", hasText(jonId))
        waitFor("its ID", hasText(room))
        waitFor("two members", hasTestTag("state-m.room.member") and hasText(t("{n} events", "n" to 2)))
        for (kind in listOf("m.room.create", "m.room.name", "m.room.power_levels")) waitFor(kind, hasTestTag("state-$kind"))
        shotInEach("devtools-room")
        // A kind of one event opens its JSON at once; one of several, their state keys first.
        app.onNodeWithTag("state-m.room.encryption").performClick()
        waitFor("its JSON", hasTestTag("source-json-json"))
        assertTrue("the encryption's JSON", "\"algorithm\": \"m.megolm.v1.aes-sha2\"" in textOf("source-json-json"))
        closeDialog("source-opened")
        waitFor("the state again", hasTestTag("state-m.room.member"))
        app.onNodeWithTag("state-m.room.member").performClick()
        waitFor("the members' state keys", hasTestTag("state-keys"))
        app.onNode(hasTestTag("state-key") and hasText(ivy)).performClick()
        waitFor("ivy's membership", hasTestTag("source-key") and hasText(ivy))
        assertTrue("her membership", "\"membership\": \"join\"" in textOf("source-json-json"))
        shotInEach("devtools-json")
        closeDialog("source-opened")
        waitFor("the state keys again", hasTestTag("state-keys"))
        app.onNodeWithText(t("Close")).performClick()
        // The account data: what the server had before, as sync brought it.
        app.onNodeWithTag("developer-tools").performScrollToNode(hasTestTag("account-data-net.oele.test.android"))
        app.onNodeWithTag("account-data-net.oele.test.android").performClick()
        waitFor("its JSON", hasTestTag("source-json-json"))
        assertTrue("as set before", "\"set\": \"before\"" in textOf("source-json-json"))
        closeDialog("source-opened")

        // Each copies what it shows: the decrypted event, and a piece of state. (In that order:
        // what Android shows of what was copied stands at the foot of the screen, over where
        // the message is.)
        back()
        waitFor("the room's info", hasTestTag("developer-row"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        openSource(words)
        waitFor("the source", hasTestTag("source-decrypted-copy"))
        app.onNodeWithTag("source-decrypted-copy").performScrollTo().performClick()
        waitFor("word that it was copied", hasText(t("Copied")))
        waitUntil("the decrypted event copied") { runCatching { JSONObject(copied()).getJSONObject("content").getString("body") == words }.getOrDefault(false) }
        closeDialog("event-source")
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("developer-row"))
        app.onNodeWithTag("developer-row").performScrollTo().performClick()
        waitFor("the room's state", hasTestTag("state-m.room.encryption"))
        app.onNodeWithTag("state-m.room.encryption").performClick()
        waitFor("its JSON", hasTestTag("source-json-copy"))
        app.onNodeWithTag("source-json-copy").performClick()
        waitFor("word that it was copied", hasText(t("Copied")))
        waitUntil("the state event copied") { runCatching { JSONObject(copied()).getString("type") == "m.room.encryption" }.getOrDefault(false) }
        closeDialog("source-opened")
    }
}
