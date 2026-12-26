package net.oele.smaltino

import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.SyncState
import net.oele.smaltino.core.TimelineItem
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Coming back to a conversation after a while (as iOS's CatchingUpTests): the line over it
 * says "Offline. Reconnecting…" while the server cannot be reached, and "Catching up…" once
 * catching up with it has gone on for a second; what the device kept shows at once, and what
 * came meanwhile is added below it.
 *
 * The test reaches its server through the lab proxy (`scripts/lab-proxy.py`), which cuts the
 * app off, is slow to answer its sync, or says that it forgot where the sync stood, as a
 * server restarted overnight does. `scripts/test-android.sh` starts one and names it in
 * `smaltinoProxy`; without it the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class CatchingUpTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say); gives its number. */
    private fun rule(rule: JSONObject): Int = JSONObject(post("/_proxy/rules", rule)).getInt("id")

    /** Takes a rule of the proxy away again, and lets go of what it holds. */
    private fun noMore(rule: Int) {
        send("DELETE", "/_proxy/rules/$rule", "", null)
    }

    /** The app's window after the first one was closed. */
    private var window: ActivityScenario<MainActivity>? = null

    @After
    fun noMoreRules() {
        window?.close()
        Resting.after = 30_000
        // (Before the peers sign out, through the proxy: a subclass's run first.)
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
    }

    private fun catchingUpShown() = app.onAllNodes(hasTestTag("catching-up")).fetchSemanticsNodes().isNotEmpty()

    private fun shown(words: String) = app.onAllNodes(hasText(words)).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun offlineAndCatchingUpAreSaidOverTheConversationAndWhatWasKeptShowsAtOnce() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val ivo = register("ivo$run", "ivo-secret-1")
        register("pim$run", "pim-secret-1")
        val pim = peer("pim$run", "pim-secret-1")
        signIn("ivo$run", "ivo-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = "Quay $run"
        val roomId = runBlocking { pim.createRoom(room, listOf(ivo), false, null) }
        val pims = runBlocking {
            pim.openTimeline(
                roomId,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        for (line in 1..3) runBlocking { pims.sendText("line $line of the log") }
        waitFor("the invitation in the list", hasText(room))
        app.onNodeWithText(room).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("pim's log", hasText("line 3 of the log"))
        // Ivo's requests, told apart from Pim's by the token.
        val token = JSONObject(account.everyone().single().session()).getString("access_token")
        fun ivosSync() = JSONObject().put("token", token).put("path", "/sync")

        // Cut off: neither Ivo's requests nor the question whether the server is there get
        // through. Said over the conversation.
        val cut = listOf(
            rule(JSONObject().put("action", "fail").put("token", token)),
            rule(JSONObject().put("action", "fail").put("path", "/_matrix/client/versions")),
        )
        waitFor("offline, said over the conversation", hasText(t("Offline. Reconnecting…")))
        shot("catching-up-offline")
        shotInEach("banner-offline")
        for (line in 1..2) runBlocking { pims.sendText("while away $line") }

        // Back, with a server that is slow to answer the sync: catching up is said, once it has
        // gone on for a second; then what came meanwhile is there, and it is said no more.
        rule(ivosSync().put("action", "delay").put("seconds", 5).put("times", 6))
        cut.forEach(::noMore)
        waitFor("catching up, said over the conversation", hasTestTag("catching-up"))
        assertTrue("what came meanwhile, before the server said so", !shown("while away 2"))
        shot("catching-up")
        shotInEach("banner-catching-up")
        waitFor("what came while ivo was cut off", hasText("while away 2"))
        waitFor("what was there", hasText("line 3 of the log"))
        waitUntil("caught up") { !catchingUpShown() }

        // Away for a while: the app's window gone, its syncing at rest, and Pim writes.
        // (The window closed rather than stopped: closing a stopped one took ActivityScenario
        // 45 seconds, spent waiting for a window of its own in front.)
        Resting.after = 1_000
        app.activityRule.scenario.close()
        val resting = System.currentTimeMillis() + TIMEOUT
        while (account.sync.value.let { it !is SyncState.Stopped && it !is SyncState.Idle }) {
            check(System.currentTimeMillis() < resting) { "timed out waiting for syncing at rest" }
            Thread.sleep(100)
        }
        for (line in 1..2) runBlocking { pims.sendText("back on the quay $line") }
        // The server forgot where Ivo's sync of the rooms stood, as one restarted overnight
        // does; and it takes fifteen seconds over every answer of the sync.
        rule(
            ivosSync().put("body", "\"conn_id\":\"room-list\"").put("action", "answer").put("status", 400).put("times", 1)
                .put("json", JSONObject().put("errcode", "M_UNKNOWN_POS").put("error", "Unknown or expired sliding sync position.")),
        )
        rule(ivosSync().put("action", "delay").put("seconds", 15).put("times", 1000))

        // A new window (the old one went while out of sight): the conversation shows what the
        // device kept before any answer could have come, and says that it catches up.
        val opened = System.currentTimeMillis()
        window = ActivityScenario.launch(MainActivity::class.java)
        waitFor("what was kept", hasText("while away 2") and hasAnyAncestor(hasTestTag("messages")))
        val shownAfter = System.currentTimeMillis() - opened
        waitFor("catching up, said over the conversation", hasTestTag("catching-up"))
        shot("catching-up-kept")
        android.util.Log.i("smaltino-test", "kept shown $shownAfter ms after the new window")
        assertTrue("what was kept, shown $shownAfter ms after the new window", shownAfter < 14_000)
        assertTrue("what came meanwhile, before the server said so", !shown("back on the quay 2"))

        // The server quick again: what came meanwhile, below what was there; and caught up.
        send("DELETE", "/_proxy/rules", "", null)
        waitFor("what came while away", hasText("back on the quay 2"))
        assertTrue("what was there, still there", shown("while away 2"))
        waitUntil("caught up") { !catchingUpShown() }
        runBlocking { pims.sendText("and more") }
        waitFor("what pim writes next", hasText("and more"))
    }
}
