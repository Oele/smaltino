package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import android.util.Log
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import net.oele.smaltino.ui.Here
import net.oele.smaltino.ui.Whereabouts
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The conversation keeps the measures the three apps share (design step 10, the sweep's
 * section 0): reactions 8 apart, a thread under a message 8 in and 4 down, a link card's
 * picture 8 from its words, a line of narration's picture 4 from its words, a poll's answer
 * 12 in and 8 down, a video's length 8 in from its corner on a pill 8 at the sides, a
 * pinned message 8 down in the pinned list, the typing line 20 in; and in the location
 * dialog the map's buttons 8 from its edge, the column's parts 8 apart. Measured from where
 * things stand, each against what holds it; all of them told at the end, after the
 * pictures. With `-e smaltinoShots 1` each surface is kept as a picture in light, dark and
 * black (`look-…`).
 *
 * The preview of a link needs the lab proxy (`smaltinoProxy`, as in LinkTest); without it
 * the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class ConversationLookTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** The proxy's answer for this test's page, taken out after it (and no other test's). */
    private var rule: Int? = null

    /** What the proxy tells the app of previews (see [previewsSaid]), taken out after the test. */
    private var said: Int? = null

    @After
    fun asItWas() {
        Whereabouts.forTests = null
        app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
        rule?.let { send("DELETE", "/_proxy/rules/$it", "", null) }
        said?.let { send("DELETE", "/_proxy/rules/$it", "", null) }
    }

    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /** What was measured and is not as wanted: told at the end. */
    private val wrong = mutableListOf<String>()

    /** A distance in px, measured as `what`, against the dp it is to be. */
    private fun measure(what: String, px: Float, wanted: Float) {
        val found = px / dp
        Log.i("smaltino-look", "$what: $found dp, wanted $wanted")
        if (abs(found - wanted) >= 1f) wrong += "$what: $found dp, not $wanted"
    }

    /** Measures something; where it cannot be (not found, not in sight), that is told at the end too. */
    private fun measuring(what: String, how: () -> Unit) {
        runCatching(how).onFailure { wrong += "$what: not measured ($it)" }
    }

    /** Where the first node `matcher` finds stands, in the tree as it is laid out. */
    private fun at(matcher: SemanticsMatcher): Rect =
        app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().first().boundsInWindow

    private fun all(matcher: SemanticsMatcher): List<Rect> =
        app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().map { it.boundsInWindow }

    private fun waitForInside(what: String, matcher: SemanticsMatcher) =
        waitUntil(what) { app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }

    /** Pictures of the screen once it has come to rest, in light, dark and black. */
    private fun still(name: String) {
        app.waitForIdle()
        Thread.sleep(800)
        shotInEach("look-$name")
    }

    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** A small picture to stand for a page's own: a square of cobalt blue. */
    private fun cobalt(): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(0, 71, 171)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** A second of a low tone, as a WAV file (as FilesTest's). */
    private fun tone(): ByteArray {
        val rate = 8000
        val out = java.nio.ByteBuffer.allocate(44 + rate * 2).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        out.put("RIFF".toByteArray()).putInt(36 + rate * 2).put("WAVE".toByteArray())
        out.put("fmt ".toByteArray()).putInt(16).putShort(1).putShort(1).putInt(rate).putInt(rate * 2).putShort(2).putShort(16)
        out.put("data".toByteArray()).putInt(rate * 2)
        for (n in 0 until rate) out.putShort((kotlin.math.sin(n * 2 * Math.PI * 220 / rate) * 8000).toInt().toShort())
        return out.array()
    }

    @Test
    fun theConversationKeepsTheMeasuresTheAppsShare() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val readers = listOf("ada", "bo", "cy")
        val others = readers.map { register("$it$run", "$it-secret-1") }
        val sem = peer("sem$run", "sem-secret-1")
        val picture = runBlocking { sem.uploadForPack("picture", cobalt()).url }
        // The preview of this test's page alone: of two rules that match, the proxy applies
        // the one added first, and LinkTest and SteadyTest answer for pages of their own,
        // which may be asked for through the same proxy at the same time.
        rule = JSONObject(
            post(
                "/_proxy/rules",
                JSONObject()
                    .put("action", "answer")
                    .put("path", "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])deep-blue(&|$)")
                    .put(
                        "json",
                        JSONObject()
                            .put("og:title", "Smaltino, the pigment")
                            .put("og:description", "Potash glass coloured with cobalt oxide, ground to a blue powder.")
                            .put("og:site_name", "Glass Notes")
                            .put("og:image", picture),
                    ),
            ),
        ).getInt("id")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        said = previewsSaid(null)
        val room = runBlocking { sem.createRoom("Glaze notes", listOf(rik) + others, false, null) }
        val semToken = token("sem$run", "sem-secret-1")
        val tokens = readers.map { token("$it$run", "$it-secret-1") }
        for (each in tokens) send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), each)
        waitFor("the invitation in the list", hasText("Glaze notes"))
        app.onNodeWithText("Glaze notes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val sems = runBlocking {
            sem.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun atSem(words: String) = seen.get().filterIsInstance<TimelineItem.Event>()
            .firstOrNull { (it.body as? EventBody.Text)?.text == words && it.eventId != null }
        fun semSays(words: String, html: String? = null): String {
            val content = JSONObject().put("msgtype", "m.text").put("body", words)
            if (html != null) content.put("format", "org.matrix.custom.html").put("formatted_body", html)
            val sent = send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/look-${System.nanoTime()}", content, semToken)
            return JSONObject(sent).getString("event_id")
        }

        // A run of sem's, one of rik's, a link with its preview, code, a quote and a name.
        val first = "Fired the second batch this morning."
        val asked = "How did the cobalt come out?"
        val linked = "Deep blue, see https://glass.example.org/deep-blue"
        runBlocking { sems.sendText(first) }
        semSays(
            "Ask rik$run about cone 6:\n> slow cool, then open",
            "<p>Ask <a href=\"https://matrix.to/#/$rik\">rik$run</a> about <code>cone 6</code>:</p>\n" +
                "<blockquote>\n<p>slow cool, then open</p>\n</blockquote>\n",
        )
        waitFor("sem's messages", hasText("slow cool, then open", substring = true))
        val riks = runBlocking { account.everyone().single().openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }.kept()
        runBlocking { riks.sendText(asked) }
        waitFor("rik's question", hasText(asked))
        runBlocking { sems.sendText(linked) }
        waitFor("the preview of the page", hasTestTag("link-card"))
        waitFor("the page's title", hasText("Smaltino, the pigment"))
        waitUntil("the messages at sem") { atSem(first) != null && atSem(asked) != null }
        // Two reactions on rik's question; a thread under sem's first; that one pinned.
        runBlocking {
            sems.toggleReaction(atSem(asked)!!.id, "👍")
            sems.toggleReaction(atSem(asked)!!.id, "🔥")
        }
        val root = atSem(first)!!.eventId!!
        val thread = runBlocking { sem.openThread(room, root, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) = Unit }) }.kept()
        runBlocking { thread.sendText("At five.") }
        runBlocking { sem.setPinned(room, root, true) }
        // Read by four: three pictures and "+1".
        val last = semSays("That is all for today.")
        for (each in tokens + semToken) {
            send("POST", "/_matrix/client/v3/rooms/${path(room)}/receipt/m.read/${path(last)}", JSONObject(), each)
        }
        waitFor("the reactions", hasText("🔥 1"))
        waitFor("the thread under the message", hasTestTag("thread-under"))
        waitFor("read by four", hasContentDescription(t("Read by"), substring = true) and hasContentDescription("cy$run", substring = true))
        waitFor("the pinned one in the bar", hasContentDescription(t("1 pinned message")))
        still("conversation")

        // Reactions 8 apart.
        measuring("reactions") {
            val chips = all(hasTestTag("reaction")).sortedBy { it.left }
            measure("between two reactions", chips[1].left - chips[0].right, 8f)
        }
        // The thread under a message: its words 8 in and 4 down from its edge.
        measuring("the thread under a message") {
            val under = app.onNodeWithTag("thread-under").fetchSemanticsNode().boundsInWindow
            val replies = at(hasText(t("1 reply")) and hasAnyAncestor(hasTestTag("thread-under")))
            measure("the thread's words in from its edge", replies.left - under.left, 8f)
            measure("the thread's words down from its edge", replies.top - under.top, 4f)
        }
        // A link card's picture 8 from its words.
        measuring("a link card") {
            val page = at(hasTestTag("link-picture"))
            val site = at(hasText("Glass Notes", substring = true) and hasAnyAncestor(hasTestTag("link-card")))
            measure("a link card's picture to its words", site.left - page.right, 8f)
        }

        // Up to the beginning: the day, and the lines of who joined.
        repeat(6) {
            if (app.onAllNodes(hasText(t("This is the beginning of the conversation."))).fetchSemanticsNodes().isEmpty()) {
                app.onNodeWithTag("messages").performTouchInput { swipeDown() }
                app.waitForIdle()
            }
        }
        waitFor("the beginning", hasText(t("This is the beginning of the conversation.")))
        revealRoomChange(hasText(t("{who} joined", "who" to "").trim(), substring = true))
        // A line of narration: its picture (14) 4 from its words, 4 in its edge.
        measuring("a line of narration") {
            waitForInside("a line of who joined", hasText(t("{who} joined", "who" to "").trim(), substring = true))
            val line = app.onAllNodes(hasText(t("{who} joined", "who" to "").trim(), substring = true), useUnmergedTree = true).fetchSemanticsNodes()
                .first { it.config.contains(SemanticsProperties.Text) }
            val words = line.config[SemanticsProperties.Text].joinToString("")
            val row = at(hasContentDescription(words) and hasClickAction())
            measure("a line of narration's picture to its words", line.boundsInWindow.left - row.left - 4 * dp - 14 * dp, 4f)
        }
        still("conversation-top")

        // Further up: someone types, and says more; the button down counts it.
        runBlocking { sem.setTyping(room, true) }
        waitFor("sem typing", hasText(t("{name} is typing…", "name" to "sem$run")))
        // (Measured at once: the line goes as what sem says comes in, or as its time runs out.)
        measuring("the typing line") { measure("the typing line in from the side", at(hasTestTag("typing")).left, 20f) }
        // (More than the few from the end that need no way down.)
        runBlocking { for (words in listOf("One more thing.", "And one beside it.", "Still not all.", "And another.")) sems.sendText(words) }
        waitFor("the way down, with what came", hasTestTag("jump-latest-count") and hasText("4"))
        still("typing-and-jumps")
        runBlocking { sem.setTyping(room, false) }
        app.onNodeWithTag("jump-latest").performClick()
        waitUntil("the way down gone") { app.onAllNodes(hasTestTag("jump-latest")).fetchSemanticsNodes().isEmpty() }

        // What is pinned, listed: each 8 down in its row.
        app.onNode(hasContentDescription(t("1 pinned message"))).performClick()
        waitFor("the pinned message, listed", hasTestTag("pinned-message"))
        measuring("a pinned message") {
            val pinned = app.onNodeWithTag("pinned-message").fetchSemanticsNode().boundsInWindow
            measure("a pinned message's words down in its row", at(hasText("sem$run") and hasAnyAncestor(hasTestTag("pinned-message"))).top - pinned.top, 8f)
        }
        still("pinned")
        // In a sheet, as the other lists are; its words in line with its title, 16 in.
        inASheet("the pinned messages", hasTestTag("pinned-list"))
        measuring("a pinned message's words in from the side") {
            measure("a pinned message's words in from the side", at(hasText("sem$run") and hasAnyAncestor(hasTestTag("pinned-message"))).left, 16f)
        }
        back()
        waitUntil("the pinned list gone") { app.onAllNodes(hasTestTag("pinned-message")).fetchSemanticsNodes().isEmpty() }

        // Reporting a message: its dialog.
        app.onNode(hasText("And another.")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Report")))
        expandSheet()
        app.onNodeWithText(t("Report")).performClick()
        waitFor("the dialog", hasText(t("Report this message?")))
        still("report")
        back()
        waitUntil("the dialog gone") { app.onAllNodes(hasText(t("Report this message?"))).fetchSemanticsNodes().isEmpty() }

        // The commands, listed.
        app.onNodeWithTag("composer").performTextReplacement("/help")
        send()
        waitFor("the list of commands", hasText("/me words"))
        still("commands")
        inASheet("the commands", hasTestTag("commands"))
        back()
        waitUntil("the list of commands gone") { app.onAllNodes(hasText("/me words")).fetchSemanticsNodes().isEmpty() }

        // A poll: its answers 12 in and 8 down. Then a place.
        runBlocking { sems.sendPoll("Which glaze?", listOf("celadon", "tenmoku"), false, false) }
        waitForInside("the poll", hasTestTag("poll"))
        waitForInside("its answers", hasText("celadon"))
        app.waitForIdle()
        measuring("a poll's answer") {
            val answer = app.onAllNodes(hasText("celadon", substring = true) and hasClickAction()).fetchSemanticsNodes().first().boundsInWindow
            val celadon = at(hasText("celadon"))
            measure("a poll's answer in from its edge", celadon.left - answer.left, 12f)
            measure("a poll's answer down from its edge", celadon.top - answer.top, 8f)
        }
        runBlocking { sems.sendLocation(52.3702, 4.8952, 12.0, "The kiln", false) }
        waitForInside("the place", hasTestTag("place"))
        still("poll-place")

        // A voice message and a video: the video's length 8 in from its corner, 8 at its sides.
        runBlocking {
            sems.sendFile(Attachment("voice.wav", "audio/wav", tone(), null, null, 1000uL, null, null, listOf(0.2f, 0.8f, 0.4f)))
        }
        waitFor("the voice message", hasContentDescription(t("Voice message") + ", 0:01"))
        val film = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        runBlocking { sems.sendFile(Attachment("second.mp4", "video/mp4", film, 64u, 48u, 1000uL, null, null, null)) }
        waitFor("the video, shown", hasContentDescription(t("Play video: {name}", "name" to "second.mp4") + ", 0:01"))
        app.waitForIdle()
        measuring("a video's length") {
            val video = at(hasTestTag("video"))
            val length = at(hasText("0:01") and hasAnyAncestor(hasTestTag("video")))
            // (Its pill reaches 2 over and under its words, and 8 either side.)
            measure("a video's length up from its corner", video.bottom - length.bottom, 8f + 2f)
            measure("a video's length in from its side", minOf(length.left - video.left, video.right - length.right), 8f + 8f)
        }
        still("voice-video")

        // The location dialog: the map's buttons 8 from its edge, the parts under it 8 apart.
        Whereabouts.forTests = Here(52.3702, 4.8952, 12.0)
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-location").performClick()
        waitFor("the map, where the device is", hasTestTag("map") and hasContentDescription(t("Map: the pin in its middle is the place that is sent"), substring = true))
        waitFor("its buttons", hasTestTag("map-zoom-in"))
        app.waitForIdle()
        measuring("the location dialog") {
            val map = at(hasTestTag("map") and hasAnyAncestor(hasTestTag("location")))
            val zoom = at(hasTestTag("map-zoom-in"))
            // (From the middle of the button, 40 across.)
            measure("the map's buttons from its top", zoom.center.y - map.top - 20 * dp, 8f)
            measure("the map's buttons from its side", map.right - zoom.center.x - 20 * dp, 8f)
            val about = at(hasText(t("The map comes from OpenStreetMap, which sees the part of it you look at."), substring = true))
            measure("the map to what is under it", about.top - map.bottom, 8f)
        }
        still("location")
        back()
        waitUntil("the location dialog gone") { app.onAllNodes(hasTestTag("location")).fetchSemanticsNodes().isEmpty() }

        // The box with an answer's card, for something sem asks last.
        runBlocking { sems.sendText("Shall we fire again on Monday?") }
        waitFor("sem's question", hasText("Shall we fire again on Monday?"))
        app.onNode(hasText("Shall we fire again on Monday?")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Reply")))
        app.onNodeWithText(t("Reply")).performClick()
        waitForInside("the card that says what is answered", hasTestTag("draft-card"))
        still("box")
        app.onNodeWithTag("composer").performTextReplacement("Lovely.")
        send()
        waitFor("the answer", hasText("Lovely."))

        assertTrue("measured otherwise:\n" + wrong.joinToString("\n"), wrong.isEmpty())
    }

    /**
     * The messages end just above the box: at the end of the conversation, 24 from the latest
     * to the box's edge (the line of who is typing, one line of 16, and the 8 over the box's
     * row), with no band between the two; the line of who is typing comes in that place,
     * moving nothing; scrolled up, the messages run on down to the box's row. With
     * `-e smaltinoShots 1`, pictures at the end and scrolled up (`composer-gap-…`).
     */
    @Test
    fun theMessagesEndJustAboveTheBox() {
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { sem.createRoom("Kiln log", listOf(rik), false, null) }
        waitFor("the invitation in the list", hasText("Kiln log"))
        app.onNodeWithText("Kiln log").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val sems = runBlocking { sem.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }.kept()
        // More than a screen of it, the latest a long one.
        val latest = "Notes from the pottery workshop. Today we fired the new bowls alongside the glazed tiles from last week. " +
            "The second shelf was the warmest, and the blue glaze on the rims turned out particularly well. " +
            "The pieces can cool overnight before we open the kiln."
        runBlocking {
            for (n in 1..12) sems.sendText("Firing $n went to cone 6.")
            sems.sendText(latest)
        }
        waitFor("the latest", hasText(latest))
        app.waitForIdle()
        Thread.sleep(800)
        app.waitForIdle()

        fun box() = app.onNodeWithTag("composer-box").fetchSemanticsNode().boundsInWindow
        fun list() = app.onNodeWithTag("messages").fetchSemanticsNode().boundsInWindow
        // The lowest thing in the list: the latest message, or the row of who has read it.
        fun lowest() = all(hasAnyAncestor(hasTestTag("messages"))).maxOf { it.bottom }
        fun latestAt() = at(hasText(latest))

        val gap = (box().top - lowest()) / dp
        Log.i("smaltino-look", "the latest to the box: $gap dp")
        shotNow("composer-gap-end")
        assertTrue("from the latest to the box $gap dp, more than 24 (a band between them)", gap <= 24f + 1f)

        // Someone types: the line comes between the latest and the box, over neither, and
        // the latest stays where it was.
        val before = latestAt()
        val lowestBefore = lowest()
        runBlocking { sem.setTyping(room, true) }
        waitFor("sem typing", hasText(t("{name} is typing…", "name" to "sem$run")))
        app.waitForIdle()
        Thread.sleep(800)
        val typing = at(hasTestTag("typing"))
        shotNow("composer-gap-typing")
        assertTrue("the typing line $typing under the latest, which ends at $lowestBefore", typing.top >= lowestBefore - 1)
        assertTrue("the typing line $typing over the box's row, which begins 8 over ${box()}", typing.bottom <= box().top - 8 * dp + 1)
        val now = latestAt()
        assertTrue("the latest moved as sem began to type: from $before to $now", abs(now.top - before.top) <= 1f && abs(now.bottom - before.bottom) <= 1f)
        runBlocking { sem.setTyping(room, false) }
        waitUntil("sem's typing gone") { app.onAllNodes(hasText(t("{name} is typing…", "name" to "sem$run"))).fetchSemanticsNodes().isEmpty() }

        // Scrolled up: the list reaches down to the box's row, with no band of its own over it.
        app.onNodeWithTag("messages").performTouchInput { swipeDown(startY = centerY, endY = centerY + height / 6f) }
        app.waitForIdle()
        Thread.sleep(800)
        shotNow("composer-gap-scrolled")
        val band = (box().top - list().bottom) / dp
        assertTrue("between the list and the box $band dp, more than the box row's 8", band <= 8f + 1f)
    }
}
