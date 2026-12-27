package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Words of the user's own with a forward (SendTo.kt): written in a box under the conversations
 * to choose from, in sight however many those are, and sent as a message of their own before
 * what is forwarded, in each conversation. The card of the message's link goes along. Blank ones
 * are not sent. As the web's "words of one's own go before a message that is forwarded, and its
 * link's card goes along" and iOS's ForwardWordsTests.
 */
@RunWith(AndroidJUnit4::class)
class ForwardWordsTest : AppTest() {
    @Test
    fun wordsOfOnesOwnGoBeforeWhatIsForwardedWithItsCard() {
        register("ana$run", "ana-secret-1")
        val token = token("ana$run", "ana-secret-1")
        fun room(name: String) = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", name).put("preset", "private_chat"), token),
        ).getString("room_id")
        // More conversations than the list has room for.
        for (n in 1..12) room("Shelf $n")
        val notes = room("Notes")
        val kiln = room("Kiln")
        val page = "https://glass.example.org/recipe$run"
        val glaze = "the glaze: $page"
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(kiln)}/send/m.room.message/${UUID.randomUUID()}",
            JSONObject().put("msgtype", "m.text").put("body", glaze).put(
                "m.url_previews",
                JSONArray().put(
                    JSONObject().put("matrix:matched_url", page).put("og:title", "Deep blue").put("og:description", "Four parts ash"),
                ),
            ),
            token,
        )
        signIn("ana$run", "ana-secret-1")
        listed("Kiln")
        // One that is encrypted among them.
        runBlocking { account.everyone().single().createRoom("Shed", emptyList(), true, null) }
        listed("Shed")
        listed("Kiln")
        app.onNodeWithText("Kiln").performClick()
        waitFor("the message", hasText(glaze))

        fun choose() {
            app.onNode(hasText(glaze)).performTouchInput { longClick() }
            waitFor("the way to send it on", hasText(t("Forward")))
            expandSheet()
            app.onNodeWithText(t("Forward")).performClick()
            waitFor("where to", hasText(t("Forward to")))
        }
        fun tick(name: String) {
            app.onNodeWithTag("rooms-search").performTextReplacement(name)
            val row = hasTestTag("choose-room") and hasText(name)
            waitFor("$name, sought", row)
            app.onNode(row).performClick()
            app.onNodeWithTag("rooms-search").performTextReplacement("")
        }
        /** The box and the button that sends, whole on the screen; how high the box is. */
        fun inSight(whenever: String): Int {
            for (tag in listOf("forward-words", "send-to")) {
                val node = app.onNodeWithTag(tag).fetchSemanticsNode()
                assertEquals("$tag, whole in sight $whenever", node.size.height.toFloat(), node.boundsInWindow.height, 1f)
            }
            return app.onNodeWithTag("forward-words").fetchSemanticsNode().size.height
        }
        choose()
        val density = instrumentation.targetContext.resources.displayMetrics.density
        val low = inSight("at once")
        assertTrue("as high as a field is: $low", low >= 56 * density - 1)
        val label = app.onNodeWithTag("forward-words").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text).orEmpty()
        assertTrue("its label: $label", label.any { it.text == t("Add a message (optional)") })
        // It grows with what is written, to four lines, and stays in sight.
        app.onNodeWithTag("forward-words").performTextInput("for **Bo**\nand me\nand you\nand all")
        app.waitForIdle()
        val four = inSight("with four lines")
        assertTrue("grown: from $low to $four", four > low + 40 * density)
        app.onNodeWithTag("forward-words").performTextInput("\nand more")
        app.waitForIdle()
        assertEquals("no higher than four lines", four.toFloat(), inSight("with five lines").toFloat(), 1f)
        app.onNodeWithTag("forward-words").performTextReplacement("for **Bo**\nand me")
        tick("Notes")
        tick("Shed")
        waitFor("how many, on the way", hasTestTag("send-to") and hasText(t("Forward to {n} conversations", "n" to 2)))
        shotInEach("forward-words")
        app.onNodeWithTag("send-to").performClick()
        waitFor("both have it", hasText(t("Sent to {n} conversations", "n" to 2)))

        // In the one that is not encrypted, as everyone reads it: the words, then the message, with its card.
        fun there(): List<JSONObject> {
            val chunk = JSONObject(send("GET", "/_matrix/client/v3/rooms/${path(notes)}/messages?dir=b&limit=30", "", token)).getJSONArray("chunk")
            return (0 until chunk.length()).map { chunk.getJSONObject(it) }.filter { it.getString("type") == "m.room.message" }
                .map { it.getJSONObject("content") }.reversed()
        }
        val sent = there()
        assertEquals("the words first: $sent", listOf("for **Bo**\nand me", glaze), sent.map { it.getString("body") })
        assertTrue("as written in a box: ${sent[0]}", "<strong>Bo</strong>" in sent[0].getString("formatted_body"))
        assertFalse("not forwarded from anywhere: ${sent[0]}", sent[0].has("com.famedly.app.forwarded"))
        assertTrue("the forward says where from: ${sent[1]}", sent[1].has("com.famedly.app.forwarded"))
        val card = sent[1].getJSONArray("m.url_previews").getJSONObject(0)
        assertEquals("the card of its link", listOf(page, "Deep blue"), listOf(card.getString("matrix:matched_url"), card.getString("og:title")))

        // And in the encrypted one, opened from how it went: the same, in that order.
        app.onNode(hasText("Shed") and hasAnyAncestor(hasTestTag("sent-to"))).performClick()
        waitFor("the message there", hasText(glaze))
        waitFor("the words there", hasText("for Bo", substring = true))
        waitFor("its card", hasText("Deep blue"))
        val words = app.onNode(hasText("for Bo", substring = true)).fetchSemanticsNode().boundsInWindow.top
        val message = app.onNode(hasText(glaze)).fetchSemanticsNode().boundsInWindow.top
        assertTrue("the words ($words) above the message ($message)", words < message)

        // Only blanks: the message goes alone.
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        listed("Kiln")
        app.onNodeWithText("Kiln").performClick()
        waitFor("the message again", hasText(glaze))
        choose()
        app.onNodeWithTag("forward-words").performTextInput("  \n ")
        tick("Notes")
        waitFor("one chosen", hasTestTag("send-to") and isEnabled())
        app.onNodeWithTag("send-to").performClick()
        waitFor("said so", hasText(t("Forwarded to {room}.", "room" to "Notes")))
        assertEquals(listOf("for **Bo**\nand me", glaze, glaze), there().map { it.getString("body") })
    }

    /**
     * Waits for a conversation among the newest ones, at the top of the list: of more than fill
     * the screen some can come in above those that were there first, out of sight, as the list
     * keeps the row that was at its top in view.
     */
    private fun listed(name: String) {
        waitFor("the list of rooms", hasTestTag("conversation-list"))
        waitUntil("$name in the list") {
            app.onNodeWithTag("conversation-list").performScrollToIndex(0)
            app.onAllNodes(hasText(name)).fetchSemanticsNodes().isNotEmpty()
        }
    }

    /** An access token for `name`, from a sign-in over the API: another device of theirs. */
    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")
}
