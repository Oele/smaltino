package net.oele.smaltino

import android.net.Uri
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Reporting someone's message, and ignoring them with it where that is chosen: two requests,
 * which the lab proxy counts and refuses (`scripts/test-android.sh` starts one and names it in
 * `smaltinoProxy`; without it this is left out).
 */
@RunWith(AndroidJUnit4::class)
class ReportMessageTest : AppTest() {
    @Test
    fun reportingAMessageCanAlsoIgnoreItsSender() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val ivy = register("rivy$run", "ivy-secret-1")
        val ben = register("rben$run", "ben-secret-1")
        val peer = peer("rben$run", "ben-secret-1")
        val room = runBlocking { peer.createRoom("Studio", listOf(ivy), false, null) }
        signIn("rivy$run", "ivy-secret-1", server = proxy!!)
        waitFor("the invitation", hasText("Studio"))
        app.onNodeWithText("Studio").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val client = account.everyone().single()
        val token = JSONObject(client.session()).getString("access_token")
        val report = "/rooms/[^/]+/report/"
        val ignore = "/account_data/m(?:[.]|%2[Ee])ignored_user_list"
        fun query(method: String, path: String) = JSONObject().put("token", token).put("method", method).put("path", path)
        fun requests(method: String, path: String) =
            JSONArray(send("POST", "/_proxy/log", query(method, path).put("bodies", true), null, to = proxy))
        fun counts(reports: Int, changes: Int) {
            assertEquals("reports", reports, requests("POST", report).length())
            assertEquals("changes of the ignored people", changes, requests("PUT", ignore).length())
        }
        fun refusing(method: String, path: String, check: () -> Unit) {
            val rule = query(method, path).put("action", "answer").put("status", 403)
                .put("json", JSONObject().put("errcode", "M_FORBIDDEN").put("error", "Refused in the lab"))
            val id = JSONObject(send("POST", "/_proxy/rules", rule, null, to = proxy)).getInt("id")
            try {
                check()
            } finally {
                send("DELETE", "/_proxy/rules/$id", "", null, to = proxy)
            }
        }
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val theirs = runBlocking {
            peer.openTimeline(room, object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
            })
        }.kept()
        fun sent(text: String) = seen.get().filterIsInstance<TimelineItem.Event>()
            .find { it.eventId != null && (it.body as? EventBody.Text)?.text == text }
        val check = hasTestTag("report-ignore") and hasText("Also ignore this person") and hasText(ben)
        val confirm = hasTestTag("report-confirm")
        val toast = hasTestTag("toast")
        fun ask(words: String, also: Boolean = true): TimelineItem.Event {
            waitUntil("the previous notice gone") { app.onAllNodes(toast).fetchSemanticsNodes().isEmpty() }
            runBlocking { theirs.sendText(words) }
            waitUntil("the server knows this message") { sent(words) != null }
            waitFor("Ben's message", hasText(words))
            app.onNodeWithText(words).performTouchInput { longClick() }
            waitFor("reporting offered", hasTestTag("report-message"))
            app.onNodeWithTag("report-message").performScrollTo().performClick()
            waitFor("the question", hasText("Report this message?"))
            val reason = app.onNodeWithTag("report-reason").fetchSemanticsNode()
            assertEquals("no reason yet", "", reason.config[SemanticsProperties.EditableText].text)
            waitFor("nobody ignored unasked, and whom it would be", check and isOff())
            val row = app.onNode(check).performScrollTo().fetchSemanticsNode()
            assertEquals("a box to tick, for TalkBack too", Role.Checkbox, row.config[SemanticsProperties.Role])
            if (also) {
                app.onNode(check).performClick()
                waitFor("the choice made", check and isOn())
            }
            return sent(words)!!
        }
        fun ignored() = runBlocking { client.ignoredPeople() }.map { it.userId }
        try {
            app.onNodeWithTag("composer").performTextReplacement("I wrote this")
            send()
            waitUntil("my message arrived") { sent("I wrote this") != null }
            app.onNodeWithText("I wrote this").performTouchInput { longClick() }
            waitFor("what can be done with my own", hasText("Delete"))
            app.onNodeWithTag("report-message").assertDoesNotExist()
            back()
            waitUntil("the sheet gone") { app.onAllNodes(hasText("Delete")).fetchSemanticsNodes().isEmpty() }

            ask("First message")
            app.onNodeWithTag("report-reason").performTextReplacement("private reason")
            app.onNodeWithText("Cancel").performClick()
            waitUntil("cancelled") { app.onAllNodes(confirm).fetchSemanticsNodes().isEmpty() }
            counts(0, 0)

            val only = ask("Report alone", also = false)
            app.onNodeWithTag("report-reason").performTextReplacement("  only this reason  ")
            app.onNode(confirm).performClick()
            waitFor("reported, nobody ignored", hasText("Reported.") and hasAnyAncestor(toast))
            counts(1, 0)
            val posted = requests("POST", report).getJSONObject(0)
            assertTrue("this room and this message", Uri.decode(posted.getString("path").substringBefore('?')).endsWith("/rooms/$room/report/${only.eventId}"))
            assertEquals("only this reason", JSONObject(posted.getString("body")).getString("reason"))
            assertTrue("nobody ignored", ignored().isEmpty())

            refusing("POST", report) {
                ask("Report refused")
                app.onNode(confirm).performClick()
                waitFor("that it did not work", toast)
                app.onNodeWithText("Reported.").assertDoesNotExist()
                counts(2, 0)
            }
            refusing("PUT", ignore) {
                ask("Ignore refused")
                app.onNode(confirm).performClick()
                waitFor("only ignoring failed", hasText("Reported, but this person could not be ignored.") and hasAnyAncestor(toast))
                counts(3, 1)
                assertTrue("still not ignored", ignored().isEmpty())
            }
            ask("Report and ignore")
            shotInEach("report-ignore")
            app.onNode(confirm).performClick()
            waitFor("both done", hasText("Reported.") and hasAnyAncestor(toast))
            counts(4, 2)
            assertEquals("only who wrote it", listOf(ben), ignored())
            waitUntil("Ben's messages gone from the open conversation") {
                app.onAllNodes(hasText("Report and ignore") or hasText("Report alone")).fetchSemanticsNodes().isEmpty()
            }
            waitFor("my own message still there", hasText("I wrote this"))
        } finally {
            theirs.close()
        }
    }
}
