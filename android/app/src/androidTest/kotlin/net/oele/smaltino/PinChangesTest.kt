package net.oele.smaltino

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isNotEnabled
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.URLEncoder
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Pins changed one at a time (ui/Pinning.kt), as on the web and iOS: each change writes the
 * room's whole list of pins, so a second one sent before the first is answered could write
 * it away. And a refused change is said in the app's words, not the server's.
 *
 * The app reaches its server through the lab proxy (`scripts/lab-proxy.py`), which holds its
 * writes (PUT) and reads (GET) of the room's pins, or answers for the server.
 * `scripts/test-android.sh` starts one and names it in `smaltinoProxy`; without it the tests
 * are skipped.
 */
@RunWith(AndroidJUnit4::class)
class PinChangesTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say); gives its number. */
    private fun rule(rule: JSONObject): Int = JSONObject(post("/_proxy/rules", rule)).getInt("id")

    /** Takes a rule of the proxy away again, and lets go of what it holds. */
    private fun noMore(rule: Int) {
        send("DELETE", "/_proxy/rules/$rule", "", null)
    }

    /** How many requests a rule holds now, and how many it was applied to. */
    private fun holding(rule: Int): Pair<Int, Int> {
        val rules = JSONArray(send("GET", "/_proxy/rules", "", null))
        val found = (0 until rules.length()).map { rules.getJSONObject(it) }.first { it.getInt("id") == rule }
        return found.optInt("holding") to found.optInt("hits")
    }

    /** The requests the proxy saw that `selection` selects, with their bodies. */
    private fun requests(selection: JSONObject) = JSONArray(post("/_proxy/log", selection.put("bodies", true)))

    @After
    fun noMoreRules() {
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
    }

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** `text` as it stands, in a regular expression of Python's (the proxy's). */
    private fun literally(text: String) = text.replace(Regex("""[.^$*+?()\[\]{}|\\]""")) { "\\" + it.value }

    /** A room of the user's own with "the blue pots" and "the green pots" pinned, and "the red pots" after them. */
    private class Shelf(val roomId: String, val token: String, val blue: String, val green: String, val red: String)

    private fun shelfOpen(name: String): Shelf {
        val user = "fenna$run"
        register(user, "fenna-secret-1")
        signIn(user, "fenna-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", user))
                    .put("password", "fenna-secret-1"),
            ),
        ).getString("access_token")
        val roomName = "$name $run"
        val roomId = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", roomName).put("preset", "private_chat").put("invite", JSONArray()), token),
        ).getString("room_id")
        var sent = 0
        fun say(text: String) = JSONObject(
            send("PUT", "/_matrix/client/v3/rooms/${path(roomId)}/send/m.room.message/pins$run-${sent++}", JSONObject().put("msgtype", "m.text").put("body", text), token),
        ).getString("event_id")
        val blue = say("the blue pots")
        val green = say("the green pots")
        val red = say("the red pots")
        send("PUT", "/_matrix/client/v3/rooms/${path(roomId)}/state/m.room.pinned_events/", JSONObject().put("pinned", JSONArray(listOf(blue, green))), token)
        waitFor("$roomName in the list", hasText(roomName) and hasClickAction())
        app.onAllNodes(hasText(roomName) and hasClickAction()).onFirst().performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the red pots", hasText("the red pots"))
        waitFor("both pins in the bar", hasContentDescription(t("{n} pinned messages", "n" to 2)))
        return Shelf(roomId, token, blue, green, red)
    }

    /** What the room keeps pinned, as the server says. */
    private fun pinnedNow(shelf: Shelf): List<String> {
        val pinned = JSONObject(send("GET", "/_matrix/client/v3/rooms/${path(shelf.roomId)}/state/m.room.pinned_events/", "", shelf.token)).getJSONArray("pinned")
        return (0 until pinned.length()).map { pinned.getString(it) }
    }

    /** The app's own requests for the room's pins, told apart from the test's by its token. */
    private fun appsPins(shelf: Shelf): JSONObject {
        val token = JSONObject(account.everyone().single().session()).getString("access_token")
        val room = literally(shelf.roomId)
        return JSONObject().put("token", token).put("path", "/rooms/$room/state/m\\.room\\.pinned_events/?(?:\\?.*)?$")
    }

    private val unpins = hasTestTag("pinned-unpin")
    private val pinAction = hasTestTag("action-pin")

    private fun openList(count: Int) {
        app.onNode(hasContentDescription(if (count == 1) t("1 pinned message") else t("{n} pinned messages", "n" to count))).performClick()
        waitUntil("$count ways to unpin, ready") { app.onAllNodes(unpins and isEnabled()).fetchSemanticsNodes().size == count }
    }

    private fun menuOf(text: String) {
        // (Not while something said covers the foot of the conversation, where the latest
        // message is: the toast would take the press.)
        waitUntil("nothing said over the conversation") { app.onAllNodes(hasTestTag("toast")).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText(text)).performTouchInput { longClick() }
        waitFor("what can be done with \"$text\"", pinAction)
        expandSheet()
        app.onNode(pinAction).performScrollTo()
    }

    @Test
    fun fastTouchesWhileAPinChangeIsOnItsWaySendNothingMoreAndEveryChangeHolds() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val shelf = shelfOpen("Glaze shelf")
        val mine = appsPins(shelf)
        openList(2)
        val rows = hasTestTag("pinned-message")
        // The one pinned last first.
        app.onAllNodes(rows)[0].assert(hasText("the green pots", substring = true))
        app.onAllNodes(rows)[1].assert(hasText("the blue pots", substring = true))

        // Green's Unpin, twice in a row: one write, held at the proxy before the server has it.
        val stall = rule(JSONObject(mine.toString()).put("action", "stall").put("method", "PUT").put("seconds", 60))
        app.onAllNodes(unpins).onFirst().performTouchInput { doubleClick() }
        waitUntil("the unpin of green held") { holding(stall) == (1 to 1) }
        val puts = requests(JSONObject(mine.toString()).put("method", "PUT"))
        assertEquals(1, puts.length())
        val written = JSONObject(puts.getJSONObject(0).getString("body")).getJSONArray("pinned")
        assertEquals("only green unpinned", listOf(shelf.blue), (0 until written.length()).map { written.getString(it) })
        waitUntil("both ways to unpin disabled") { app.onAllNodes(unpins and isNotEnabled()).fetchSemanticsNodes().size == 2 }
        app.onAllNodes(unpins)[1].performTouchInput { doubleClick() }
        assertEquals(2, app.onAllNodes(rows).fetchSemanticsNodes().size)

        // Pin among what can be done with another message waits too, and the sheet stays.
        back()
        waitUntil("the list put away") { app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() }
        menuOf("the red pots")
        app.onNode(pinAction).assertIsNotEnabled()
        waitFor("Pin, for the red pots", pinAction and hasText(t("Pin")))
        app.onNode(pinAction).performTouchInput { doubleClick() }
        app.onNode(pinAction).assertIsNotEnabled()
        shot("pin-taps-menu")
        assertEquals(1 to 1, holding(stall))
        assertEquals(listOf(shelf.blue, shelf.green), pinnedNow(shelf))

        // The write let through, the list it made read again: until that answer is in,
        // nothing more is offered.
        val reads = rule(JSONObject(mine.toString()).put("action", "hold").put("method", "GET").put("seconds", 60))
        noMore(stall)
        waitUntil("the list read again, held") { holding(reads).first > 0 }
        assertEquals(listOf(shelf.blue), pinnedNow(shelf))
        app.onNode(pinAction).assertIsNotEnabled()
        noMore(reads)
        waitFor("Pin offered again, in the same sheet", pinAction and isEnabled())
        app.onNode(pinAction).assertIsEnabled()
        app.onNode(pinAction).performClick()
        waitUntil("both changes kept at the server") { pinnedNow(shelf) == listOf(shelf.blue, shelf.red) }
        assertEquals(2, requests(JSONObject(mine.toString()).put("method", "PUT")).length())
        waitFor("two pins in the bar again", hasContentDescription(t("{n} pinned messages", "n" to 2)))
        openList(2)
        waitFor("red pinned", rows and hasText("the red pots", substring = true))
        waitFor("blue still pinned", rows and hasText("the blue pots", substring = true))
        assertTrue("green unpinned", app.onAllNodes(rows and hasText("the green pots", substring = true)).fetchSemanticsNodes().isEmpty())
    }

    @Test
    fun aRefusedPinOrUnpinIsSaidInTheAppsWordsAndCanBeTriedAgain() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val shelf = shelfOpen("Kiln shelf")
        val mine = appsPins(shelf)
        val reason = "The green pots must stay pinned."
        fun refuse() = rule(
            JSONObject(mine.toString()).put("action", "answer").put("method", "PUT").put("times", 1).put("status", 403)
                .put("json", JSONObject().put("errcode", "M_FORBIDDEN").put("error", reason)),
        )

        // From the list: said over it, and the pin stays, ready to try again.
        openList(2)
        refuse()
        app.onAllNodes(unpins).onFirst().performClick()
        val refusedUnpin = hasText(t("You do not have permission to unpin messages here.")) and hasAnyAncestor(hasTestTag("toast"))
        waitFor("the refusal, over the list", refusedUnpin)
        shot("pin-refused-list")
        assertTrue("not the server's words", app.onAllNodes(hasText(reason, substring = true)).fetchSemanticsNodes().isEmpty())
        waitUntil("both ways to unpin ready again") { app.onAllNodes(unpins and isEnabled()).fetchSemanticsNodes().size == 2 }
        assertEquals(listOf(shelf.blue, shelf.green), pinnedNow(shelf))
        // The refusal goes with the list.
        back()
        waitUntil("the list and its refusal put away") {
            app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() && app.onAllNodes(refusedUnpin).fetchSemanticsNodes().isEmpty()
        }

        // From a message's sheet: said over the conversation.
        refuse()
        menuOf("the red pots")
        app.onNode(pinAction and hasText(t("Pin"))).performClick()
        waitFor("the refusal, over the conversation", hasText(t("You do not have permission to pin messages here.")) and hasAnyAncestor(hasTestTag("toast")))
        shot("pin-refused-conversation")
        assertTrue("not the server's words", app.onAllNodes(hasText(reason, substring = true)).fetchSemanticsNodes().isEmpty())
        assertEquals(listOf(shelf.blue, shelf.green), pinnedNow(shelf))

        // Tried again, both are done.
        openList(2)
        app.onAllNodes(unpins).onFirst().performClick()
        waitUntil("green unpinned at the server") { pinnedNow(shelf) == listOf(shelf.blue) }
        waitUntil("one way to unpin left") { app.onAllNodes(unpins and isEnabled()).fetchSemanticsNodes().size == 1 }
        back()
        waitUntil("the list put away") { app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() }
        menuOf("the red pots")
        app.onNode(pinAction and hasText(t("Pin"))).performClick()
        waitUntil("red pinned at the server") { pinnedNow(shelf) == listOf(shelf.blue, shelf.red) }
        waitFor("two pins in the bar", hasContentDescription(t("{n} pinned messages", "n" to 2)))
    }
}
