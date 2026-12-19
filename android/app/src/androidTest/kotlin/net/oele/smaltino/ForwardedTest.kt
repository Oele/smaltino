package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.Calendar
import java.util.UUID
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A message forwarded to another room says over what it says who first wrote it and when
 * (MSC2723), and stays the message of who forwarded it. For a reader who is in the room it
 * was written in, a touch leads there, to the original, marked as a linked message is. One
 * that another app forwarded, from a room the reader is not in, is read the same way, and
 * only says so. As the web's "a forwarded message says who wrote it and when, and leads to
 * the original" and iOS's testAForwardedMessageSaysWhoWroteItAndLeadsToTheOriginal.
 */
@RunWith(AndroidJUnit4::class)
class ForwardedTest : AppTest() {
    private val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))

    @Test
    fun aForwardedMessageSaysWhoWroteItAndLeadsToTheOriginal() {
        val ada = register("ada$run", "ada-secret-1")
        val bob = register("bob$run", "bob-secret-1")
        val cleo = register("cleo$run", "cleo-secret-1")
        val adaToken = token("ada$run", "ada-secret-1")
        val bobToken = token("bob$run", "bob-secret-1")
        val cleoToken = token("cleo$run", "cleo-secret-1")
        send(
            "PUT",
            "/_matrix/client/v3/profile/${path(ada)}/displayname",
            JSONObject().put("displayname", "Ada $run"),
            adaToken,
        )
        fun room(name: String, by: String, invited: List<String>): String {
            val made = JSONObject(
                send(
                    "POST",
                    "/_matrix/client/v3/createRoom",
                    JSONObject().put("name", name).put("preset", "private_chat").put("invite", JSONArray(invited)),
                    by,
                ),
            ).getString("room_id")
            return made
        }
        fun join(room: String, token: String) = send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), token)
        // Ada writes in the kiln, where Bob and Cleo are too; Bob and Cleo share the shed.
        val kiln = room("Kiln $run", adaToken, listOf(bob, cleo))
        join(kiln, bobToken)
        join(kiln, cleoToken)
        val shed = room("Shed $run", bobToken, listOf(cleo))
        join(shed, cleoToken)
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(kiln)}/send/m.room.message/${UUID.randomUUID()}",
            JSONObject().put("msgtype", "m.text").put("body", "the glaze is ready"),
            adaToken,
        )

        // Bob, on a device of his, forwards it to the shed.
        val bobs = peer("bob$run", "bob-secret-1")
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val listener = object : TimelineListener {
            override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
        }
        // (Once his first sync has brought the room: until then the device knows of no kiln.)
        var opened: Timeline? = null
        waitUntil("the kiln on bob's device") {
            opened = opened ?: try {
                runBlocking { bobs.openTimeline(kiln, listener) }
            } catch (_: ClientException) {
                null
            }
            opened != null
        }
        val kilnAtBob = opened!!
        fun glaze(): String? = seen.get().filterIsInstance<TimelineItem.Event>()
            .firstOrNull { (it.body as? EventBody.Text)?.text == "the glaze is ready" && it.actionable }?.id
        waitUntil("ada's message at bob's") { glaze() != null }
        runBlocking { kilnAtBob.forward(glaze()!!, shed) }

        // Cleo has it in the shed as Bob's message, from Ada, with the day and time Ada wrote it.
        signIn("cleo$run", "cleo-secret-1")
        waitFor("the shed in the list", hasText("Shed $run"))
        app.onNodeWithText("Shed $run").performClick()
        waitFor("the forward", hasText("the glaze is ready"))
        val year = Calendar.getInstance().get(Calendar.YEAR).toString()
        val from = hasTestTag("forwarded")
        waitFor("where it was first written", from)
        val said = app.onNode(from, useUnmergedTree = true).fetchSemanticsNode().config[SemanticsProperties.ContentDescription].single()
        assertTrue("from Ada: $said", said.startsWith(t("Forwarded from {name}, {date}", "name" to "Ada $run", "date" to "")))
        assertTrue("with the year: $said", year in said)
        assertTrue("a button", app.onNode(from, useUnmergedTree = true).fetchSemanticsNode().config.contains(SemanticsProperties.Role))
        waitFor("under Bob's name", hasText("bob$run"))
        themedShots("forwarded")

        // A touch: the kiln, at Ada's message there, marked.
        app.onNode(from, useUnmergedTree = true).performClick()
        waitFor("the kiln, at the original", linked)
        waitFor("the kiln's name over it", hasText("Kiln $run"))
        assertEquals("the original marked", 1, app.onAllNodes(linked).fetchSemanticsNodes().size)
        assertTrue(
            "the original is no forward",
            app.onAllNodes(hasTestTag("forwarded"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty(),
        )

        // Forwarded by another app, from a room Cleo is not in: who wrote it (by Matrix ID,
        // the forward giving no name) and when, and nothing to touch.
        val server = ada.substringAfter(":")
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(kiln)}/send/m.room.message/${UUID.randomUUID()}",
            JSONObject().put("msgtype", "m.text").put("body", "passed on from elsewhere").put(
                "com.famedly.app.forwarded",
                JSONObject()
                    .put("event_id", "\$elsewhere$run:$server")
                    .put("room_id", "!elsewhere$run:$server")
                    .put("sender", "@dora$run:$server")
                    .put("origin_server_ts", 1_750_000_000_000L),
            ),
            adaToken,
        )
        waitFor("the other app's forward", hasText("passed on from elsewhere"))
        val elsewhere = hasContentDescription(t("Forwarded from {name}, {date}", "name" to "@dora$run:$server", "date" to ""), substring = true)
        waitFor("where that one was first written", elsewhere)
        val node = app.onNode(elsewhere, useUnmergedTree = true).fetchSemanticsNode()
        assertTrue("its year", "2025" in node.config[SemanticsProperties.ContentDescription].single())
        assertTrue("nothing to touch", !node.config.contains(SemanticsProperties.Role))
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
