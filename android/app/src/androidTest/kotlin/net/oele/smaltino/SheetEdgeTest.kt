package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The sheets that open halfway, where what they hold is more than half the screen, leave no
 * sliver of what can be touched at the bottom edge of the screen (Sheets.kt, `keptFromEdge`):
 * who read a message, who reacted to it, what is pinned, the rooms left, and the emoji to react
 * with, each long enough to reach past the edge, at the usual size of text and at twice it,
 * halfway, drawn up and let down again by the back key ([walkedWithoutSlivers]). A room's own
 * sheet is RoomsTest's, the attach panel AttachPanelTest's.
 */
@RunWith(AndroidJUnit4::class)
class SheetEdgeTest : AppTest() {
    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** An account made on the lab server and signed in there, by REST alone: its token. */
    private fun someone(name: String): String {
        val body = JSONObject().put("username", name).put("password", "$name-secret-1")
            .put("auth", JSONObject().put("type", "m.login.dummy"))
        return JSONObject(post("/_matrix/client/v3/register", body)).getString("access_token")
    }

    /**
     * Whoever [token] is joins [room]. Synapse lets ten join one room at once, and then one a
     * second (its `rc_joins_per_room`): a join it holds back is asked again a moment later.
     */
    private fun joins(token: String, room: String) {
        for (attempt in 1..30) {
            try {
                send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), token)
                return
            } catch (e: IllegalStateException) {
                if (e.message?.contains(" 429") != true || attempt == 30) throw e
                Thread.sleep(1000)
            }
        }
    }

    private var said = 0

    /** Sends [body] of [type] to [room] as whoever [token] is: the event's ID. */
    private fun sent(token: String, room: String, type: String, body: JSONObject): String =
        JSONObject(send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/$type/edge-$run-${said++}", body, token)).getString("event_id")

    private fun says(token: String, room: String, text: String) = sent(token, room, "m.room.message", JSONObject().put("msgtype", "m.text").put("body", text))

    /** The account signed in through the form, in a new room of its own named [name]: its ID and the account's token. */
    private fun inARoom(name: String, public: Boolean = false): Pair<String, String> {
        register("una$run", "una-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val una = account.everyone().single()
        val room = runBlocking { una.createRoom(name, emptyList(), false, null, publicRoom = public) }
        return room to JSONObject(una.session()).getString("access_token")
    }

    /** The conversation in [name] open: from the list, unless the app opened it again as it started. */
    private fun openTheRoom(name: String) {
        val listed = hasText(name) and hasAnyAncestor(hasTestTag("conversation-list"))
        fun shown(what: SemanticsMatcher) = app.onAllNodes(what).fetchSemanticsNodes().isNotEmpty()
        waitUntil("the room in the list, or its conversation") { shown(hasTestTag("composer")) || shown(listed) }
        if (!shown(hasTestTag("composer"))) app.onNode(listed).performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    /**
     * In a room of its own, fourteen people react to a message, each with a thumb, and read the
     * one after it; once the conversation shows both: their names.
     */
    private fun fourteenReactAndRead(): List<String> {
        val (room, una) = inARoom("Glaze shelf", public = true)
        val names = listOf("ada", "bo", "cy", "dov", "eli", "fen", "gil", "hal", "ivo", "jop", "kas", "lot", "mo", "ned").map { "$it$run" }
        val tokens = names.map { someone(it) }
        for (token in tokens) joins(token, room)
        val asked = says(una, room, "Who fired the kiln?")
        for (token in tokens) {
            sent(token, room, "m.reaction", JSONObject().put("m.relates_to", JSONObject().put("rel_type", "m.annotation").put("event_id", asked).put("key", "👍")))
        }
        val last = says(una, room, "That is all for today.")
        for (token in tokens) send("POST", "/_matrix/client/v3/rooms/${path(room)}/receipt/m.read/${path(last)}", JSONObject(), token)
        inTheShelf(names)
        return names
    }

    /** The conversation of [fourteenReactAndRead] open, with the thumbs and who read it shown. */
    private fun inTheShelf(names: List<String>) {
        openTheRoom("Glaze shelf")
        waitFor("the thumbs", hasText("👍 14"))
        waitFor("read by all fourteen", hasContentDescription(t("Read by"), substring = true) and hasContentDescription(names.last(), substring = true))
    }

    /** Fourteen people read a message: who read it lists them, each to touch. */
    @Test
    fun whoReadAMessageLeavesNoSliverOfARowToTouch() {
        val names = fourteenReactAndRead()
        walkedWithoutSlivers(
            Sheet("who read it", t("Read by"), hasTestTag("readers-list")) { app.onNode(hasContentDescription(t("Read by"), substring = true)).performClick() },
        ) { inTheShelf(names) }
    }

    /** Fourteen people react with a thumb: who reacted lists them in "All" and in the thumb's own tab. */
    @Test
    fun whoReactedLeavesNoSliverOfARowToTouch() {
        val names = fourteenReactAndRead()
        val reacted = {
            app.onNode(hasText("👍 14")).performTouchInput { longClick() }
            waitFor("who reacted, in All", hasTestTag("reacted"))
        }
        val thumb = hasTestTag("reactions-tab") and hasContentDescription("👍 14")
        walkedWithoutSlivers(
            Sheet("who reacted", t("Reactions"), hasTestTag("reactions-list")) { reacted() },
            Sheet("who gave the thumb", t("Reactions"), hasTestTag("reactions-list")) {
                reacted()
                app.onNode(thumb).performClick()
                waitFor("who gave the thumb, in its tab", hasTestTag("reactor"))
            },
        ) { inTheShelf(names) }
    }

    /** Fourteen messages pinned, by who runs the room: each to go to, and to unpin. */
    @Test
    fun thePinnedMessagesLeaveNoSliverOfARowToTouch() {
        val (room, una) = inARoom("Rota board")
        val pinned = (1..14).map { says(una, room, "Rota $it: glazes on the left shelf, bisque on the right.") }
        send("PUT", "/_matrix/client/v3/rooms/${path(room)}/state/m.room.pinned_events", JSONObject().put("pinned", JSONArray(pinned)), una)
        val again = {
            openTheRoom("Rota board")
            waitFor("the pinned ones, in the bar", hasContentDescription(t("{n} pinned messages", "n" to 14)) or hasTestTag("room-more"))
        }
        again()
        walkedWithoutSlivers(
            Sheet("the pinned messages", t("Pinned messages"), hasTestTag("pinned-list")) {
                // (At twice the size of text, in the bar's menu.)
                if (app.onAllNodes(hasTestTag("room-more")).fetchSemanticsNodes().isNotEmpty()) {
                    app.onNodeWithTag("room-more").performClick()
                    waitFor("the bar's menu", hasTestTag("room-more-pins"))
                    app.onNodeWithTag("room-more-pins").performClick()
                } else {
                    app.onNode(hasContentDescription(t("{n} pinned messages", "n" to 14))).performClick()
                }
            },
            again = again,
        )
    }

    /** Ten rooms left: each to forget or to join again. */
    @Test
    fun theRoomsLeftLeaveNoSliverOfAButtonToTouch() {
        register("una$run", "una-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val una = account.everyone().single()
        runBlocking {
            for (n in 1..10) una.leaveRoom(una.createRoom("Shelf %02d".format(n), emptyList(), false, null))
        }
        val again = { waitFor("the way to the ten rooms left", hasTestTag("rooms-left") and hasText(t("Rooms you left ({n})", "n" to 10))) }
        again()
        walkedWithoutSlivers(
            Sheet("the rooms left", t("Rooms you left"), hasTestTag("left-rooms")) {
                app.onNodeWithTag("rooms-left").performClick()
                waitFor("the first of them", hasText("Shelf 01"))
            },
            again = again,
        )
    }

    /** Every emoji, to react with: each one to touch. */
    @Test
    fun theEmojiToReactWithLeaveNoSliverToTouch() {
        val (room, una) = inARoom("Tile rack")
        says(una, room, "The new tiles are in.")
        val again = {
            openTheRoom("Tile rack")
            waitFor("the message", hasText("The new tiles are in."))
        }
        again()
        val emoji = SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, t("Emoji"))
        walkedWithoutSlivers(
            Sheet("the emoji", t("Emoji"), emoji) {
                app.onNode(hasText("The new tiles are in.")).performTouchInput { longClick() }
                waitFor("the way to more reactions", hasTestTag("more-reactions"))
                app.onNodeWithTag("more-reactions").performClick()
            },
            again = again,
        )
    }
}
