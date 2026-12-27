package net.oele.smaltino

import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollToIndex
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
 * fills and later. A reader further down is left where they are.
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

    @Test
    fun whatIsSaidLastIsSeenAtTheTop() {
        register("ana$run", "ana-secret-1")
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "ana$run"))
                    .put("password", "ana-secret-1"),
            ),
        ).getString("access_token")
        val rooms = (1..18).map { n ->
            JSONObject(
                send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Shelf $n").put("preset", "private_chat"), token),
            ).getString("room_id")
        }
        fun say(shelf: Int, words: String) = send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(rooms[shelf - 1])}/send/m.room.message/${UUID.randomUUID()}",
            JSONObject().put("msgtype", "m.text").put("body", words),
            token,
        )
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
}
