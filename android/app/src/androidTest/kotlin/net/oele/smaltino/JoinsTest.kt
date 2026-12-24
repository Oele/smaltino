package net.oele.smaltino

import android.content.Intent
import android.net.Uri
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Joining a room that the server takes long over, as it does over a large room on another
 * server: said after a few seconds; what asked for it can be closed, the join goes on, and the
 * room comes into the list by itself, or it is said why not. As the web's joins.spec.ts and
 * iOS's JoinTests.
 *
 * Run through the lab proxy (`scripts/lab-proxy.py`), named in `smaltinoProxy` by
 * `scripts/test-android.sh`, which keeps the request to join waiting; without it the test is
 * skipped.
 */
@RunWith(AndroidJUnit4::class)
class JoinsTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** Keeps the app's requests to join waiting at the proxy, before the server hears of them; gives the rule's number. */
    private fun joinsWait(): Int {
        val token = JSONObject(account.everyone().single().session()).getString("access_token")
        val rule = JSONObject().put("action", "stall").put("method", "POST").put("path", "/v3/join/").put("token", token)
        return JSONObject(post("/_proxy/rules", rule)).getInt("id")
    }

    /** Whether the rule keeps a request waiting now. */
    private fun waiting(rule: Int): Boolean {
        val rules = JSONArray(send("GET", "/_proxy/rules", "", null))
        return (0 until rules.length()).map(rules::getJSONObject).any { it.getInt("id") == rule && it.getInt("holding") > 0 }
    }

    private fun goOn(rule: Int) = send("DELETE", "/_proxy/rules/$rule", "", null)

    @After
    fun noMoreRules() {
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
    }

    @Test
    fun aJoinThatTakesLongGoesOnWhenItsScreenIsClosed() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val server = register("una$run", "una-secret-1").substringAfter(":")
        register("tor$run", "tor-secret-1")
        val tor = peer("tor$run", "tor-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val (slow, shut) = "slow-$run" to "shut-$run"
        val shutRoom = runBlocking {
            tor.createRoom("Slow shelf", emptyList(), false, null, publicRoom = true, address = slow)
            tor.createRoom("Shut shelf", emptyList(), false, null, publicRoom = true, address = shut)
        }

        // "Join a room": waited for, then what it can take and that it may be closed.
        var stall = joinsWait()
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-join"))
        app.onNodeWithTag("start-join").performClick()
        typeAtOnce("join-sought", "#$slow:$server")
        waitFor("the way to join it", hasTestTag("join-address"))
        app.onNodeWithTag("join-address").performClick()
        waitUntil("the join waiting at the proxy") { waiting(stall) }
        waitFor("that this can take long", hasTestTag("joining-long"))
        shot("joining-long")
        // Closed: the join goes on, and the room comes into the list, without being gone to.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasText(t("No conversations yet.")))
        assertTrue("the join still waiting, not hung up", waiting(stall))
        goOn(stall)
        waitFor("the room in the list", hasText("Slow shelf"))
        assertTrue("the room not gone to", app.onAllNodes(hasTestTag("room-title")).fetchSemanticsNodes().isEmpty())

        // A link to a room, closed on the way; and refused in the end, which is said.
        stall = joinsWait()
        val context = instrumentation.targetContext
        context.startActivity(
            Intent(Intent.ACTION_VIEW, Uri.parse("https://matrix.to/#/%23$shut:$server"))
                .addCategory(Intent.CATEGORY_BROWSABLE)
                .setPackage(context.packageName)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        val inDialog = hasAnyAncestor(isDialog())
        waitFor("the question before joining", hasText(t("Join this room?")))
        app.onNode(hasText(t("Join")) and inDialog).performClick()
        waitFor("that this can take long", hasTestTag("joining-long") and inDialog)
        shot("joining-long-link")
        app.onNode(hasText(t("Close")) and inDialog).performClick()
        waitUntil("the question gone") { app.onAllNodes(isDialog()).fetchSemanticsNodes().isEmpty() }
        assertTrue("the join still waiting, not hung up", waiting(stall))
        val torsToken = JSONObject(tor.session()).getString("access_token")
        send("PUT", "/_matrix/client/v3/rooms/$shutRoom/state/m.room.join_rules/", JSONObject().put("join_rule", "invite"), torsToken)
        goOn(stall)
        val problem = t("Your server refused this. It said: {words}", "words" to "")
        waitFor("why it failed", hasText(t("Could not join {room}: {problem}", "room" to "#$shut:$server", "problem" to problem), substring = true))
        shot("join-failed-later")
        assertTrue("not in the list", app.onAllNodes(hasContentDescription("Shut shelf")).fetchSemanticsNodes().isEmpty())
    }
}
