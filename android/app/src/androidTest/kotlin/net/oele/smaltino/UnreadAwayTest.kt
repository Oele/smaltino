package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.Lifecycle
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.URLEncoder
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Unread counts and scroll position after returning to the app. As iOS's UnreadAwayTests and the web's "the way to what is new leads to where
 * an open conversation was left".
 */
@RunWith(AndroidJUnit4::class)
class UnreadAwayTest : AppTest() {
    /**
     * The conversation stays open while the app is out of sight: that is leaving it as far as
     * reading goes. Back, the button leads up to where she stopped reading before she put the
     * app away, not to where she had left the conversation the time before.
     */
    @Test
    fun comingBackToAConversationLeftOpenLeadsToWhereItWasLeft() {
        register("uma$run", "uma-secret-1")
        val bas = register("bas$run", "bas-secret-1")
        val umaToken = token("uma$run", "uma-secret-1")
        val basToken = token("bas$run", "bas-secret-1")
        signIn("uma$run", "uma-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val client = account.everyone().single()
        val room = runBlocking { client.createRoom("Night watch", listOf(bas), false, null) }
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), basToken)
        fun says(text: String): String = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                basToken,
            ),
        ).getString("event_id")

        // She reads the first message and goes back to the list; thirty come; she opens the
        // conversation again and reads them, and one more that comes while she looks.
        says("good evening")
        waitFor("the room", hasText("Night watch"))
        app.onNodeWithText("Night watch").performClick()
        waitFor("the first message", hasText("good evening"))
        back()
        waitFor("the list", hasText("Night watch"))
        for (n in 1..30) says("in the evening $n")
        waitFor("what came, in the list", hasText("in the evening 30", substring = true))
        app.onNodeWithText("Night watch").performClick()
        waitFor("the latest of the evening", hasText("in the evening 30"))
        val read = says("read before the night")
        waitFor("the last message of the evening", hasText("read before the night"))

        // The app out of sight with the conversation open: eighty come.
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        waitUntil("where she stopped, at the server") { leftAt(umaToken, room) == read }
        for (n in 1..80) says("in the night $n")
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("what came in the night", hasText("in the night 80"))

        // The button leads up to the line under what she read last, with the first that came
        // in the night under it.
        waitFor("the way to what is new", hasTestTag("jump-unread"))
        app.onNodeWithTag("jump-unread").performClick()
        waitUntil("where she stopped, the line and what came next, in sight") {
            inSight("read before the night") && inSight("New") && inSight("in the night 1")
        }
        shot("left-open-led-to")
        val readAt = top("read before the night")
        val lineAt = top("New")
        val nextAt = top("in the night 1")
        assertTrue("the line under what she read last: $readAt, $lineAt", readAt < lineAt)
        assertTrue("and over what is new: $lineAt, $nextAt", lineAt < nextAt)
    }

    /**
     * What she writes herself is never new to her: two tall pictures, the first with a
     * caption, and a message right after them, sent with the conversation open, come under no
     * line, and no button leads up to them; the server has her read up to the last of them,
     * and the list counts nothing.
     */
    @Test
    fun noButtonLeadsToOnesOwnMessages() {
        register("ria$run", "ria-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val riaToken = token("ria$run", "ria-secret-1")
        val benToken = token("ben$run", "ben-secret-1")
        signIn("ria$run", "ria-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val client = account.everyone().single()
        val room = runBlocking { client.createRoom("Wall pictures", listOf(ben), false, null) }
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), benToken)
        val asked = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", "send the pictures"),
                benToken,
            ),
        ).getString("event_id")

        // She reads it and goes back to the list: she left the conversation there.
        waitFor("the room", hasText("Wall pictures"))
        app.onNodeWithText("Wall pictures").performClick()
        waitFor("his message", hasText("send the pictures"))
        back()
        waitFor("the list", hasText("Wall pictures"))
        waitUntil("where she left, at the server") { leftAt(riaToken, room) == asked }

        // Back in it: two tall pictures, the first with a caption, and a message right after.
        app.onNodeWithText("Wall pictures").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        Intents.init()
        try {
            val picked = ClipData.newRawUri("pictures", atHand("before.png", tall()))
            picked.addItem(ClipData.Item(atHand("after.png", tall())))
            intending(hasAction(Intent.ACTION_GET_CONTENT))
                .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().apply { clipData = picked }))
            app.onNode(hasContentDescription("Attach")).performClick()
            app.onNodeWithTag("attach-files").performClick()
            waitFor("both pictures, ready to go", hasText("after.png", substring = true))
        } finally {
            Intents.release()
        }
        app.onNodeWithTag("composer").performTextReplacement("the wall, before")
        send()
        app.onNodeWithTag("composer").performTextReplacement("and after")
        send()
        val sent = listOf("the wall, before", "after.png", "and after")
        waitUntil("all three at the server") { recent(riaToken, room).map { it.first }.containsAll(sent) }
        // (The latest of them: the server's order, which need not be the order of sending.)
        val last = recent(riaToken, room).first().second
        waitUntil("read up to the last of them, at the server") { leftAt(riaToken, room) == last }
        waitFor("the message, sent", hasText("and after"))
        // (A moment for whatever would come of it.)
        Thread.sleep(3_000)
        shot("own-sent")
        assertTrue("no way up to her own messages", app.onAllNodes(hasTestTag("jump-unread")).fetchSemanticsNodes().isEmpty())
        assertTrue("no line over them", app.onAllNodes(hasText("New")).fetchSemanticsNodes().isEmpty())

        // In the list: nothing unread. (Back by the bar's button: the key would first put the
        // keyboard away, and the bar says the room's name too.)
        app.onNodeWithContentDescription("Back to rooms").performClick()
        waitFor("the list", hasTestTag("me"))
        Thread.sleep(2_000)
        assertTrue(
            "nothing unread in the list",
            app.onAllNodes(hasContentDescription("unread", substring = true)).fetchSemanticsNodes().isEmpty(),
        )
        // Opened again: still no line, and no way up.
        app.onNodeWithText("Wall pictures").performClick()
        waitFor("her message, again", hasText("and after"))
        Thread.sleep(3_000)
        assertTrue("no way up, opened again", app.onAllNodes(hasTestTag("jump-unread")).fetchSemanticsNodes().isEmpty())
        assertTrue("no line, opened again", app.onAllNodes(hasText("New")).fetchSemanticsNodes().isEmpty())
    }

    /** A file among the app's own, which it can read by its address. */
    private fun atHand(name: String, bytes: ByteArray): Uri {
        val file = File(instrumentation.targetContext.cacheDir, name)
        file.writeBytes(bytes)
        return Uri.fromFile(file)
    }

    /** A picture higher than wide, which stands as high as a picture may in the conversation. */
    private fun tall(): ByteArray {
        val bitmap = Bitmap.createBitmap(600, 900, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.rgb(190, 120, 60))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /**
     * The words of the room's latest messages, newest first, a caption's or a file's name for a
     * picture, each with its event ID.
     */
    private fun recent(token: String, room: String): List<Pair<String, String>> = runCatching {
        val chunk = JSONObject(
            send("GET", "/_matrix/client/v3/rooms/${path(room)}/messages?dir=b&limit=10", "", token),
        ).getJSONArray("chunk")
        (0 until chunk.length()).map { chunk.getJSONObject(it) }
            .filter { it.getString("type") == "m.room.message" }
            .map { it.getJSONObject("content").getString("body") to it.getString("event_id") }
    }.getOrDefault(emptyList())

    /** An access token for `name`, from a sign-in over the API: another device of theirs. */
    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    /** Up to where the account has read the room when it last left it, as the server keeps it. */
    private fun leftAt(token: String, room: String): String? {
        val me = JSONObject(send("GET", "/_matrix/client/v3/account/whoami", "", token)).getString("user_id")
        return runCatching {
            JSONObject(send("GET", "/_matrix/client/v3/user/${path(me)}/rooms/${path(room)}/account_data/m.fully_read", "", token))
                .getString("event_id")
        }.getOrNull()
    }

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** Whether a node with exactly `text` is on the screen. */
    private fun inSight(text: String): Boolean {
        val screen = app.onRoot().fetchSemanticsNode().boundsInRoot
        return app.onAllNodes(hasText(text)).fetchSemanticsNodes().any {
            it.boundsInRoot.height > 0 && it.boundsInRoot.top >= screen.top && it.boundsInRoot.bottom <= screen.bottom
        }
    }

    private fun top(text: String): Float =
        app.onAllNodes(hasText(text)).fetchSemanticsNodes().first { it.boundsInRoot.height > 0 }.boundsInRoot.top
}
