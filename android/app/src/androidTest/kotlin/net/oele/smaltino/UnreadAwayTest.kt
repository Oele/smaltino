package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onParent
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.lifecycle.Lifecycle
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.URLEncoder
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Unread counts and scroll position after returning to the app. As iOS's UnreadAwayTests and the web's "the way to what is new leads to where
 * an open conversation was left". And the button that leads up to what is new, with the day under it.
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
        waitFor("an empty room list", hasText(t("No conversations yet.")))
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
            inSight("read before the night") && inSight(t("New")) && inSight("in the night 1")
        }
        shot("left-open-led-to")
        val readAt = top("read before the night")
        val lineAt = top(t("New"))
        val nextAt = top("in the night 1")
        assertTrue("the line under what she read last: $readAt, $lineAt", readAt < lineAt)
        assertTrue("and over what is new: $lineAt, $nextAt", lineAt < nextAt)
    }

    /**
     * That she left is told once the server has it, and on a slow connection that is after she
     * is back: by then she has seen the line above what is new, and it has gone up out of sight
     * under what came since. No button offers it as new once more then; what comes while she is
     * away the next time is offered. The lab proxy keeps from the server where she left. (As the
     * web's "what was seen after coming back is not offered as new once the server has heard":
     * there it was offered, until 26 December 2026.)
     */
    @Test
    fun whatWasSeenAfterComingBackIsNotOfferedOnceTheServerHasHeard() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("through the lab proxy, named in smaltinoProxy", proxy != null)
        val umb = register("umb$run", "umb-secret-1")
        register("bos$run", "bos-secret-1")
        val umbToken = token("umb$run", "umb-secret-1")
        val bosToken = token("bos$run", "bos-secret-1")
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Slow road").put("preset", "private_chat").put("invite", JSONArray().put(umb)),
                bosToken,
            ),
        ).getString("room_id")
        fun says(text: String): String = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                bosToken,
            ),
        ).getString("event_id")
        says("the glaze is mixed")
        signIn("umb$run", "umb-secret-1", server = proxy!!)
        waitFor("the invitation", hasText("Slow road"))

        // Up to where she has read waits at the proxy, this device's alone.
        val here = JSONObject(account.everyone().single().session()).getString("access_token")
        val rule = JSONObject(
            send(
                "POST",
                "/_proxy/rules",
                JSONObject().put("action", "stall").put("path", "/receipt/m[.]fully_read/").put("token", here),
                null,
                to = proxy,
            ),
        ).getInt("id")
        fun waiting(): Int {
            val rules = JSONArray(send("GET", "/_proxy/rules", "", null, to = proxy))
            return (0 until rules.length()).map { rules.getJSONObject(it) }.first { it.getInt("id") == rule }.getInt("holding")
        }
        val jump = hasTestTag("jump-unread")
        fun offered() = app.onAllNodes(jump).fetchSemanticsNodes().isNotEmpty()
        try {
            app.onNodeWithText("Slow road").performClick()
            waitFor("the offer to join", hasTestTag("accept"))
            app.onNodeWithTag("accept").performClick()
            waitFor("the first message", hasText("the glaze is mixed"))
            // (Come in before her eyes: nothing here is new to her as she leaves.)
            // (The app has a moment to say that she looks: what is there by then did not come in
            // before her eyes.)
            Thread.sleep(2_000)
            says("before the break")
            waitFor("what came before her eyes", hasText("before the break"))
            waitUntil("that she saw it, on its way") { waiting() > 0 }
            // (That she left there is the same place: it may go in a request of its own, or wait
            // for the one that is under way.)
            app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
            for (n in 1..3) says("during $n of three")
            // (What came before she looks again is told from what comes after it by their times: the
            // server's and this device's, and an emulator's clock was half a second behind.)
            Thread.sleep(2_000)
            app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)

            // Back, she sees the line with the three under it; then forty more come before her
            // eyes, and the line goes up out of sight. No button leads to it.
            waitFor("what came meanwhile", hasText("during 3 of three"))
            waitUntil("the line, in sight over the three") {
                inSight(t("New")) && inSight("during 1 of three") && top(t("New")) < top("during 1 of three")
            }
            for (n in 1..40) says("after $n of forty")
            waitUntil("the last of the forty, in sight") { inSight("after 40 of forty") }
            waitUntil("the line, out of sight") { !inSight(t("New")) }
            assertTrue("nothing offered of what she saw", !offered())
            assertTrue("where she left, still on its way", waiting() > 0)
        } finally {
            send("DELETE", "/_proxy/rules/$rule", "", null, to = proxy)
        }
        // Nor once the server has it: that, and up to where she has read since, right after it.
        // (What comes after that has the conversation look anew.)
        waitUntil("where she left, at the server") { leftAt(umbToken, room) != null }
        val last = says("and one more")
        waitUntil("one more, in sight") { inSight("and one more") }
        Thread.sleep(2_000)
        shot("seen-not-offered")
        assertTrue("nothing offered of what she saw, once the server knows where she left", !offered())

        // Left again: what comes meanwhile is new, and offered.
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        waitUntil("where she left the second time, at the server") { leftAt(umbToken, room) == last }
        for (n in 1..40) says("later $n of forty")
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("what came the second time", hasText("later 40 of forty"))
        waitFor("the way to what is new", jump)
        app.onNodeWithTag("jump-unread").performClick()
        waitUntil("the line and what came under it, in sight") { inSight(t("New")) && inSight("later 1 of forty") }
        waitUntil("the way up, gone") { !offered() }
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
        waitFor("an empty room list", hasText(t("No conversations yet.")))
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
            app.onNode(hasContentDescription(t("Attach"))).performClick()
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
        assertTrue("no line over them", app.onAllNodes(hasText(t("New"))).fetchSemanticsNodes().isEmpty())

        // In the list: nothing unread. (Back by the bar's button: the key would first put the
        // keyboard away, and the bar says the room's name too.)
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasTestTag("me"))
        Thread.sleep(2_000)
        assertTrue(
            "nothing unread in the list",
            app.onAllNodes(hasContentDescription(t("{unread} unread", "unread" to "").trim(), substring = true)).fetchSemanticsNodes().isEmpty(),
        )
        // Opened again: still no line, and no way up.
        app.onNodeWithText("Wall pictures").performClick()
        waitFor("her message, again", hasText("and after"))
        Thread.sleep(3_000)
        assertTrue("no way up, opened again", app.onAllNodes(hasTestTag("jump-unread")).fetchSemanticsNodes().isEmpty())
        assertTrue("no line, opened again", app.onAllNodes(hasText(t("New"))).fetchSemanticsNodes().isEmpty())

        // What he says while she looks at the end she sees come in: no line comes over it.
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
            JSONObject().put("msgtype", "m.text").put("body", "lovely"),
            benToken,
        )
        waitFor("his answer", hasText("lovely"))
        Thread.sleep(3_000)
        shot("seen-come-in")
        assertTrue("no line over what she saw come in", app.onAllNodes(hasText(t("New"))).fetchSemanticsNodes().isEmpty())
    }

    /**
     * The way up to what is new is a whole button, at the usual size of text and at twice it
     * (a font scale of 2, Android 14's largest): at least 40 high, as Material's buttons are,
     * with its arrow and its words on it, over the messages. Going back through them, the day
     * shows under it, 8 under it at the least, however tall its words make it: the day stood
     * at a fixed 56 from the top, under a button of 40, and larger text makes the button
     * taller than that. As the web's "the way up to what is new is a whole button, with the
     * day clear under it". One room for each size, each with sixty messages she has not read;
     * the device's font scale is put back after the test.
     */
    @Test
    fun theWayUpToWhatIsNewIsAWholeButtonWithTheDayClearUnderIt() {
        register("ivy$run", "ivy-secret-1")
        val ole = register("ole$run", "ole-secret-1")
        val ivyToken = token("ivy$run", "ivy-secret-1")
        val oleToken = token("ole$run", "ole-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        fun says(room: String, text: String): String = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                oleToken,
            ),
        ).getString("event_id")
        val usualRoom = "Dusk $run"
        val largeRoom = "Dawn $run"

        // In each room she reads the first message and goes back to the list; sixty come.
        val rooms = listOf(usualRoom, largeRoom).map { name ->
            runBlocking { client.createRoom(name, listOf(ole), false, null) }.also { room ->
                send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), oleToken)
            }
        }
        for ((name, room) in listOf(usualRoom, largeRoom).zip(rooms)) {
            val read = says(room, "first light")
            waitFor("$name in the list", hasText(name))
            app.onNodeWithText(name).performClick()
            waitFor("the first message in $name", hasText("first light"))
            back()
            waitFor("the list", hasText(name))
            waitUntil("where she left $name, at the server") { leftAt(ivyToken, room) == read }
        }
        for (room in rooms) for (n in 1..60) says(room, "word $n of sixty")
        waitUntil("what came, in the list, in both") {
            app.onAllNodes(hasText("word 60 of sixty", substring = true)).fetchSemanticsNodes().size >= 2
        }

        val dp = instrumentation.targetContext.resources.displayMetrics.density
        fun within(inner: Rect, outer: Rect) = inner.top >= outer.top - dp / 2 && inner.bottom <= outer.bottom + dp / 2 &&
            inner.left >= outer.left - dp / 2 && inner.right <= outer.right + dp / 2
        // Where something stands from the top of the messages, from its top to its foot.
        fun high(box: Rect): String {
            val top = app.onNodeWithTag("messages").fetchSemanticsNode().boundsInWindow.top
            return "${(box.top - top) / dp}..${(box.bottom - top) / dp} dp from the top"
        }

        // As high as Material's button at the least, with its arrow and its words on it, over
        // the messages (as it is drawn: the 48 a touch on it takes are not counted).
        fun whole(what: String): Rect {
            val pill = app.onNode(hasTestTag("jump-unread")).fetchSemanticsNode().boundsInWindow
            val arrow = app.onNode(hasTestTag("jump-unread-drawing"), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
            val words = app.onNode(hasText(t("Jump to first unread")), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
            val messages = app.onNodeWithTag("messages").fetchSemanticsNode().boundsInWindow
            val seen = "$what: the way up $pill (${pill.height / dp} dp high), its arrow $arrow, its words $words, the messages $messages"
            assertTrue("$seen: as high as a button", pill.height >= 40 * dp - dp / 2)
            assertTrue("$seen: its arrow on it", within(arrow, pill))
            assertTrue("$seen: its words on it", within(words, pill))
            assertTrue("$seen: over the messages", within(pill, messages))
            return pill
        }

        // Going back, by a slow pull down of a quarter of the screen (as ChatTest's
        // `goingBackShowsTheDay`): the day shows, its chip clear under the way up, which is
        // still there; and goes again. (Where it is not, that is said at the end, with how it
        // stands at the other size too.)
        val day = hasTestTag("day-chip")
        val over = mutableListOf<String>()
        fun dayUnder(what: String) {
            app.onNodeWithTag("messages").performTouchInput {
                swipe(Offset(centerX, height * 0.4f), Offset(centerX, height * 0.65f), durationMillis = 600)
            }
            waitFor("the day, $what", day)
            val chip = app.onNode(day, useUnmergedTree = true)
            val dayWords = chip.fetchSemanticsNode().boundsInWindow
            // (The chip's ground: the words stand in the middle of it.)
            val ground = chip.onParent().fetchSemanticsNode().boundsInWindow
            val pill = whole(what)
            shotNow("way-up-day-${what.replace(' ', '-')}")
            val seen = "$what: the day's chip at ${high(ground)}, the way up at ${high(pill)}, ${(ground.top - pill.bottom) / dp} dp between them"
            android.util.Log.i("smaltino-test", seen)
            assertTrue("$seen: the day's chip at least 32 high, its words on it", ground.height >= 32 * dp - dp / 2 && within(dayWords, ground))
            if (ground.top < pill.bottom + 8 * dp - dp / 2) over += "$seen: the day not 8 under the way up"
            waitUntil("the day gone again, $what") { app.onAllNodes(day).fetchSemanticsNodes().isEmpty() }
        }

        // At the usual size.
        app.onNodeWithText(usualRoom).performClick()
        waitFor("the latest in $usualRoom", hasText("word 60 of sixty"))
        waitFor("the way to what is new", hasTestTag("jump-unread"))
        val usual = whole("at the usual size")
        dayUnder("going back at the usual size")

        // At twice the size: the app started again at it, and the other room opened from the list.
        back()
        waitFor("the list", hasText(largeRoom))
        try {
            fontScale(2f)
            startAgain()
            val row = hasText(largeRoom) and hasClickAction()
            waitFor("the list at twice the size", row)
            app.onAllNodes(row).onFirst().performClick()
            waitFor("the latest in $largeRoom, at twice the size", hasText("word 60 of sixty"))
            waitFor("the way to what is new, at twice the size", hasTestTag("jump-unread"))
            val large = whole("at twice the size")
            assertTrue(
                "taller with its words at twice the size: ${large.height / dp} dp, ${usual.height / dp} at the usual size",
                large.height > usual.height + dp / 2,
            )
            dayUnder("going back at twice the size")
        } finally {
            usualFontScale()
        }
        assertTrue(over.joinToString("; "), over.isEmpty())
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
        // (The tallest: a button's name, shown beside it, is a root of its own.)
        val screen = app.onAllNodes(isRoot()).fetchSemanticsNodes().map { it.boundsInRoot }.maxBy { it.height }
        return app.onAllNodes(hasText(text)).fetchSemanticsNodes().any {
            it.boundsInRoot.height > 0 && it.boundsInRoot.top >= screen.top && it.boundsInRoot.bottom <= screen.bottom
        }
    }

    private fun top(text: String): Float =
        app.onAllNodes(hasText(text)).fetchSemanticsNodes().first { it.boundsInRoot.height > 0 }.boundsInRoot.top
}
