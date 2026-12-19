package net.oele.smaltino

import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A change of the user's rooms asked for on a screen is carried through to its end when the
 * screen goes before it is done ([carriedThrough]): here a room joined again from the rooms
 * left, whose sheet is sent away while the join waits at the lab proxy. Before 2026-12-12 the
 * call to the core went with the sheet: the join reached the server, but the app had hung up
 * on it, and what the core does after a join was never done (for an invitation, which gives way
 * to the conversation by itself: a conversation of two not listed as one, history shared with
 * the user not taken in; RoomHeadTest).
 *
 * Run through the lab proxy (`scripts/lab-proxy.py`), named in `smaltinoProxy` by
 * `scripts/test-android.sh`; without it the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class CarriedThroughTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say); gives its number. */
    private fun rule(rule: JSONObject): Int = JSONObject(post("/_proxy/rules", rule)).getInt("id")

    /** Whether the rule keeps a request waiting now. */
    private fun holding(rule: Int): Boolean {
        val rules = JSONArray(send("GET", "/_proxy/rules", "", null))
        return (0 until rules.length()).map(rules::getJSONObject).any { it.getInt("id") == rule && it.getInt("holding") > 0 }
    }

    /** The proxy's entries for this account's requests whose path matches [path], oldest first. */
    private fun asked(path: String): List<JSONObject> {
        val log = JSONArray(post("/_proxy/log", JSONObject().put("method", "POST").put("path", path).put("token", token())))
        return (0 until log.length()).map(log::getJSONObject)
    }

    private fun token(): String = JSONObject(account.everyone().single().session()).getString("access_token")

    @After
    fun noMoreRules() {
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
    }

    @Test
    fun aRoomLeftIsJoinedAgainEvenAsItsSheetGoes() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("una$run", "una-secret-1")
        register("tor$run", "tor-secret-1")
        val tor = peer("tor$run", "tor-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))

        // A public room, joined and left again.
        val room = runBlocking { tor.createRoom("Drying shelf", emptyList(), false, null, publicRoom = true) }
        val una = account.everyone().single()
        runBlocking { una.join(room) }
        waitFor("the room in the list", hasText("Drying shelf"))
        runBlocking { una.leaveRoom(room) }
        waitUntil("the room gone from the list") { app.onAllNodes(hasText("Drying shelf")).fetchSemanticsNodes().isEmpty() }

        // Among the rooms left, joined again; the join waits at the proxy, before the server hears of it.
        waitFor("the rooms left", hasTestTag("rooms-left"))
        app.onNodeWithTag("rooms-left").performClick()
        waitFor("the room among them", hasTestTag("left-rooms") and hasAnyDescendant(hasText("Drying shelf")))
        val stall = rule(JSONObject().put("action", "stall").put("method", "POST").put("path", "/join$").put("token", token()))
        app.onNode(hasContentDescription(t("Join again: {name}", "name" to "Drying shelf"))).performClick()
        waitUntil("the join waiting at the proxy") { holding(stall) }
        // Meanwhile the sheet is sent away, and then the join goes on to the server.
        back()
        waitUntil("the sheet gone") { app.onAllNodes(hasTestTag("left-rooms")).fetchSemanticsNodes().isEmpty() }
        send("DELETE", "/_proxy/rules/$stall", "", null)

        // The room is back, and the app heard the server's answer: it had not hung up.
        waitFor("the room in the list again", hasText("Drying shelf"))
        waitUntil("the join answered") { asked("/join$").lastOrNull()?.getString("state").let { it == "done" || it == "gone" } }
        val join = asked("/join$").last()
        assertEquals("what became of the join at the proxy: $join", "done", join.getString("state"))
        assertEquals("what the app was answered: $join", 200, join.getInt("status"))
        runBlocking { tor.leaveRoom(room) }
    }
}
