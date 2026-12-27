package net.oele.smaltino

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.UUID
import kotlin.math.abs
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The room list at its top stays there (keepingItsTop in Moving.kt): with more conversations than
 * the screen holds, the one in which something was said last is seen at the top, as the list first
 * fills and later. A reader further down is left where they are. Where conversations are found by
 * name, the list begins at its top as what is looked for changes.
 */
@RunWith(AndroidJUnit4::class)
class RoomListTopTest : AppTest() {
    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** How far under the list's upper edge the row of `name` begins; null while it is not there. */
    private fun under(name: String): Float? {
        val list = app.onAllNodes(hasTestTag("conversation-list")).fetchSemanticsNodes().singleOrNull() ?: return null
        val row = app.onAllNodes(hasText(name)).fetchSemanticsNodes().singleOrNull() ?: return null
        return row.positionInRoot.y - list.positionInRoot.y
    }

    private fun atTheTop(name: String): Boolean = under(name)?.let { abs(it) < 2f } == true

    private lateinit var token: String
    private lateinit var rooms: List<String>

    /** More conversations than a screen holds, the newest last: "Shelf 1" to "Shelf 18". */
    private fun shelves() {
        register("ana$run", "ana-secret-1")
        token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "ana$run"))
                    .put("password", "ana-secret-1"),
            ),
        ).getString("access_token")
        rooms = (1..18).map { n ->
            JSONObject(
                send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Shelf $n").put("preset", "private_chat"), token),
            ).getString("room_id")
        }
    }

    private fun say(shelf: Int, words: String) = send(
        "PUT",
        "/_matrix/client/v3/rooms/${path(rooms[shelf - 1])}/send/m.room.message/${UUID.randomUUID()}",
        JSONObject().put("msgtype", "m.text").put("body", words),
        token,
    )

    @Test
    fun whatIsSaidLastIsSeenAtTheTop() {
        shelves()
        signIn("ana$run", "ana-secret-1")
        waitUntil("the newest room at the top of the list, untouched") { atTheTop("Shelf 18") }

        // From below the screen's edge to the top, in sight.
        say(1, "The kiln is hot")
        waitUntil("the room something was said in at the top") { atTheTop("Shelf 1") }
        say(3, "The glaze is dry")
        waitUntil("the next one above it") { atTheTop("Shelf 3") }
        shot("room-list-top")

        // Further down, the reader stays where they are.
        app.onNodeWithTag("conversation-list").performScrollToIndex(4)
        waitUntil("further down the list") { atTheTop("Shelf 16") }
        say(5, "The clay is gone")
        goOnFor(4_000)
        assertTrue("moved from under the reader: ${under("Shelf 16")}", atTheTop("Shelf 16"))
        waitUntil("the last one at the top") {
            app.onNodeWithTag("conversation-list").performScrollToIndex(0)
            atTheTop("Shelf 5")
        }
    }

    /** Of the conversations found by name, those that come in above as a letter is taken out. */
    @Test
    fun foundByFewerLettersTheListBeginsAtItsTop() {
        shelves()
        say(18, "The kiln is hot")
        signIn("ana$run", "ana-secret-1")
        waitUntil("the newest room at the top of the list") { atTheTop("Shelf 18") }

        fun whole(row: SemanticsMatcher) = app.onAllNodes(row).fetchSemanticsNodes().singleOrNull()
            ?.let { it.boundsInWindow.height >= it.size.height - 1f } == true
        app.onNodeWithTag("search-open").performClick()
        waitFor("the field", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("Shelf 3")
        app.onNodeWithTag("search-tab-chats").performClick()
        fun found(name: String) = hasText(name) and hasAnyAncestor(hasTestTag("chats"))
        waitUntil("the one of that name alone") { whole(found("Shelf 3")) && app.onAllNodes(found("Shelf 4")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("search").performTextReplacement("Shelf")
        waitUntil("the newest of all those found, in sight") { whole(found("Shelf 18")) }

        // (The first may only put the keyboard away.)
        waitUntil("the list again") {
            app.onAllNodes(hasTestTag("search-open")).fetchSemanticsNodes().isNotEmpty() || run { back(); false }
        }
        app.onNodeWithTag("conversation-list").performScrollToIndex(0)
        app.onNodeWithText("Shelf 18").performClick()
        waitFor("the message", hasText("The kiln is hot"))
        app.onNode(hasText("The kiln is hot")).performTouchInput { longClick() }
        waitFor("the way to send it on", hasText(t("Forward")))
        expandSheet()
        app.onNodeWithText(t("Forward")).performClick()
        waitFor("where to", hasTestTag("rooms-search"))
        val rows = hasTestTag("choose-room")
        app.onNodeWithTag("rooms-search").performTextReplacement("Shelf 3")
        waitUntil("the one of that name to send to") { whole(rows and hasText("Shelf 3")) && app.onAllNodes(rows).fetchSemanticsNodes().size == 1 }
        app.onNodeWithTag("rooms-search").performTextReplacement("")
        // (The conversation that the message is in is not among those to send it on to.)
        waitUntil("the newest of all to send to, in sight") { whole(rows and hasText("Shelf 17")) }
    }
}
