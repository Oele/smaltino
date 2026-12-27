package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.net.Uri
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.Thumbnail
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Pictures
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * How a picture shows that it is on its way, has been sent, or cannot be had, and what can
 * be done about it, as on the web (web/e2e/chat.spec.ts, the tests of 2026-12-07): a picture
 * that is being sent says so and can be stopped; the latest message, a picture of one's own,
 * says "Sent" until someone has read it; a picture that is slow to come or could not be had
 * can be tried again by itself, its original looked at where only its small version failed;
 * a late, broken answer cannot undo a retry that worked; a wide, shallow picture keeps its
 * whole width and has its time under it; one of a few dots is no larger than it is, and small
 * beside what answers it.
 *
 * What goes wrong goes wrong at the lab proxy (`scripts/lab-proxy.py`), between the app and
 * its server: `scripts/test-android.sh` starts one and names it in `smaltinoProxy`. The app
 * signs in through it; the second party, the core, does not. Without it the tests that need
 * it are skipped.
 */
@RunWith(AndroidJUnit4::class)
class PictureFeedbackTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")

    /** The rules this test gave the proxy, taken out after it (and no other test's). */
    private val rules = mutableListOf<Int>()

    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() = Intents.release()

    @After
    fun noMoreRules() {
        for (rule in rules) runCatching { send("DELETE", "/_proxy/rules/$rule", "", null, to = proxy!!) }
    }

    /** Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say); gives its number. */
    private fun rule(rule: JSONObject): Int =
        JSONObject(send("POST", "/_proxy/rules", rule, null, to = proxy!!)).getInt("id").also { rules += it }

    /** Lets go of what a rule of the proxy holds; the rule stays. */
    private fun release(rule: Int) {
        send("POST", "/_proxy/release", JSONObject().put("rule", rule), null, to = proxy!!)
    }

    /** How many requests a rule of the proxy holds at the moment. */
    private fun holding(rule: Int): Int {
        val all = JSONArray(send("GET", "/_proxy/rules", "", null, to = proxy!!))
        return (0 until all.length()).map { all.getJSONObject(it) }.first { it.getInt("id") == rule }.getInt("holding")
    }

    /** The requests the proxy has seen whose path (with its query) has `path` in it. */
    private fun asked(path: String): Int = JSONArray(send("POST", "/_proxy/log", JSONObject().put("path", path), null, to = proxy!!)).length()

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private val cache get() = instrumentation.targetContext.cacheDir

    /** A picture as PNG, `width` by `height`, drawn by [draw] (plain blue if not). */
    private fun png(width: Int, height: Int, draw: (Canvas) -> Unit = { it.drawColor(Color.rgb(30, 80, 190)) }): ByteArray {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        draw(Canvas(bitmap))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /**
     * What the proxy finds in the upload of a PNG this many pixels wide, and in no other of
     * the test's: the width, as its header has it. (An upload says nothing else of which file
     * it is.)
     */
    private fun pngWide(width: Int) = "IHDR\u0000\u0000" + String(charArrayOf((width shr 8).toChar(), (width and 0xff).toChar()))

    /** The system's picker for files, asked by the app, hands over these, all at once. */
    private fun picked(vararg files: Pair<String, ByteArray>) {
        val uris = files.map { (name, bytes) -> Uri.fromFile(File(cache, name).apply { writeBytes(bytes) }) }
        val chosen = Intent().apply {
            clipData = ClipData.newRawUri(files.first().first, uris.first()).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
        }
        intending(hasAction(Intent.ACTION_GET_CONTENT)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, chosen))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        for ((name, _) in files) waitFor("$name, picked", hasText(name, substring = true))
    }

    /** The media ID in a source the core gave for a picture or its small version. */
    private fun mediaId(source: String) = JSONObject(source).getString("url").substringAfterLast('/')

    /** A conversation of `name`'s alone, made on another device of theirs: the core. */
    private fun ownRoom(name: String, password: String, title: String): Pair<net.oele.smaltino.Timeline, AtomicReference<List<TimelineItem>>> {
        val elsewhere = peer(name, password)
        val room = runBlocking { elsewhere.createRoom(title, emptyList(), false, null) }
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val timeline = runBlocking {
            elsewhere.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        return timeline to seen
    }

    /** The pictures in a timeline that have reached the server, oldest first, by their names. */
    private fun picturesIn(seen: AtomicReference<List<TimelineItem>>) = seen.get().filterIsInstance<TimelineItem.Event>()
        .filter { it.eventId != null && (it.body as? EventBody.Media)?.media == MediaKind.IMAGE }
        .map { (it.body as EventBody.Media).filename }

    /** The picture sent in a timeline under this name. */
    private fun mediaIn(seen: AtomicReference<List<TimelineItem>>, filename: String) = seen.get().filterIsInstance<TimelineItem.Event>()
        .firstNotNullOf { (it.body as? EventBody.Media)?.takeIf { media -> media.filename == filename && it.eventId != null } }

    private fun bounds(matcher: SemanticsMatcher) = app.onNode(matcher, useUnmergedTree = true).fetchSemanticsNode().boundsInWindow

    private fun inside(inner: Rect, outer: Rect) =
        inner.left >= outer.left - 1 && inner.right <= outer.right + 1 && inner.top >= outer.top - 1 && inner.bottom <= outer.bottom + 1

    private fun opened(title: String) {
        waitFor("the conversation in the list", hasText(title))
        app.onNodeWithText(title).performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    /**
     * The second of two pictures sent at once is held up on its way to the server: it says it
     * is being sent, then that it still is, and offers to stop it, asked first. Refused by the
     * server, it is sent again by itself and the first is not. The latest message, a picture of
     * one's own, says "Sent" until it has been read. A picture on its way that is stopped never
     * reaches the conversation, nor holds up what is sent after it.
     */
    @Test
    fun aPendingPictureIsStoppedAndARefusedOneSentAgainOnItsOwn() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1", server = proxy!!)
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Two attachments", listOf(kai), false, null) }
        waitFor("the invitation in the list", hasText("Two attachments"))
        app.onNodeWithText("Two attachments").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val leas = runBlocking {
            lea.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) = seen.set(items) })
        }.kept()
        // The second's upload (65 pixels wide) is held, and then refused; the third's (66) held,
        // and then cut off. The first goes through.
        val refused = rule(
            JSONObject().put("action", "answer").put("wait", true).put("method", "POST").put("path", "/upload")
                .put("body", pngWide(65)).put("status", 413)
                .put("json", JSONObject().put("errcode", "M_TOO_LARGE").put("error", "Attachment refused by the server"))
                .put("times", 1),
        )
        val cut = rule(
            JSONObject().put("action", "fail").put("wait", true).put("method", "POST").put("path", "/upload")
                .put("body", pngWide(66)).put("times", 1),
        )
        picked("first.png" to png(64, 48), "second.png" to png(65, 48))
        send()
        waitUntil("the first picture in the conversation") { picturesIn(seen) == listOf("first.png") }

        val pending = hasTestTag("pending-picture")
        waitFor("the second, said to be on its way", pending and hasAnyDescendant(hasText(t("Sending…"))))
        // After a while, that it still is.
        waitFor("the second, said to be still on its way", pending and hasAnyDescendant(hasText(t("Still sending. Check your connection."))))
        // Under the second picture, the latest.
        waitFor("the second picture, shown while it is on its way", hasContentDescription(t("Picture: {name}", "name" to "second.png")))
        val second = app.onNode(hasContentDescription(t("Picture: {name}", "name" to "second.png"))).fetchSemanticsNode().boundsInWindow
        assertTrue("the standing under the second picture", bounds(pending).top >= second.bottom - 1)
        shot("picture-pending")
        // Stopping it is asked first; not stopped, it goes on.
        app.onNodeWithTag("stop-sending").performClick()
        waitFor("the question", hasText(t("Stop sending this attachment?")))
        waitFor("what it means", hasText(t("If it was already sent, Smaltino will ask the server to remove it from the conversation.")))
        shot("picture-pending-stop-asked")
        app.onNode(hasText(t("Cancel")) and hasAnyAncestor(isDialog())).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasText(t("Stop sending this attachment?"))).fetchSemanticsNodes().isEmpty() }
        assertTrue("still on its way", app.onAllNodes(pending).fetchSemanticsNodes().isNotEmpty())

        // Refused: not sent, and sent again by itself.
        release(refused)
        waitFor("the second, not sent", hasTestTag("send-again"))
        app.onNodeWithTag("send-again").performClick()
        waitUntil("the second picture in the conversation, the first once") { picturesIn(seen) == listOf("first.png", "second.png") }
        val sent = hasTestTag("receipt") and hasText(t("Sent"))
        waitFor("the latest, a picture of kai's, said to be sent", sent)
        // (Its words are its own merged into it: as a screen reader has it. Both looked at once nothing moves.)
        val (said, pictured) = atRest("the second picture and what is said of it") {
            app.onNode(sent).fetchSemanticsNode().boundsInWindow to
                app.onNode(hasContentDescription(t("Picture: {name}", "name" to "second.png"))).fetchSemanticsNode().boundsInWindow
        }
        assertTrue("said under the second picture: $said, $pictured", said.top >= pictured.bottom - 1)
        shot("picture-sent")
        // Read by lea, it says who read it instead.
        runBlocking { leas.markAsRead() }
        waitFor("lea among those who read it", hasContentDescription(t("Read by {names}", "names" to "lea$run"), substring = true))
        waitUntil("no longer said to be sent") { app.onAllNodes(sent).fetchSemanticsNodes().isEmpty() }

        // A third, stopped on its way: never in the conversation, and what comes after it goes.
        picked("third.png" to png(66, 48))
        send()
        waitUntil("the third's upload held at the proxy") { holding(cut) == 1 }
        waitFor("the way to stop it", hasTestTag("stop-sending"))
        app.onNodeWithTag("stop-sending").performClick()
        waitFor("the question", hasTestTag("stop-sending-confirm"))
        app.onNodeWithTag("stop-sending-confirm").performClick()
        release(cut)
        waitUntil("the third gone from the conversation") {
            app.onAllNodes(hasContentDescription(t("Picture: {name}", "name" to "third.png"))).fetchSemanticsNodes().isEmpty() &&
                app.onAllNodes(pending).fetchSemanticsNodes().isEmpty()
        }
        app.onNodeWithTag("composer").performTextReplacement("after stopping the upload")
        send()
        waitUntil("the words at lea") {
            seen.get().filterIsInstance<TimelineItem.Event>().any { (it.body as? EventBody.Text)?.text == "after stopping the upload" }
        }
        assertEquals(listOf("first.png", "second.png"), picturesIn(seen))
        leas.close()
    }

    /**
     * The second of two pictures is slow to come: it says so, and can be tried again by itself.
     * Not found, it can be tried again; what comes is no picture, and the next try asks the
     * server and not what was kept of that. Then it is there, as it was sent; the first answer,
     * broken, comes after that and undoes nothing, neither on screen nor in what the device
     * keeps: shown anew, the picture comes from there, not from the server. Neither picture is
     * sent again. The latest message, a picture of one's own, says "Sent" all along.
     */
    @Test
    fun aSlowPictureIsTriedAgainAndALateBrokenAnswerUndoesNothing() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("kai$run", "kai-secret-1")
        val (timeline, seen) = ownRoom("kai$run", "kai-secret-1", "Two pictures")
        // A wide, shallow screenshot with a line drawn into it, 268 pixels long, near its foot.
        val screenshot = png(400, 44) { canvas ->
            canvas.drawColor(Color.WHITE)
            canvas.drawRect(0f, 38f, 268f, 42f, Paint().apply { color = Color.BLACK })
        }
        runBlocking {
            timeline.sendFile(Attachment("first.png", "image/png", png(64, 48), 64u, 48u, null, null, null, null))
            timeline.sendFile(Attachment("second.png", "image/png", screenshot, 400u, 44u, null, null, null, null))
        }
        waitUntil("both pictures sent") { picturesIn(seen) == listOf("first.png", "second.png") }
        val source = mediaIn(seen, "second.png").source
        val download = "/download/.*${mediaId(source)}"
        // Its first download is held, and then answered with what is no picture; the second is
        // not found; the third is no picture either. The fourth gets it.
        val late = rule(
            JSONObject().put("action", "answer").put("wait", true).put("path", download).put("json", "old, incomplete PNG").put("times", 1),
        )
        rule(
            JSONObject().put("action", "answer").put("path", download).put("status", 404)
                .put("json", JSONObject().put("errcode", "M_NOT_FOUND").put("error", "Picture unavailable")).put("times", 1),
        )
        rule(JSONObject().put("action", "answer").put("path", download).put("json", "damaged PNG").put("times", 1))

        signIn("kai$run", "kai-secret-1", server = proxy!!)
        confirmLater()
        opened("Two pictures")
        waitFor("the first picture", hasContentDescription(t("Picture: {name}", "name" to "first.png")))
        val sent = hasTestTag("receipt") and hasText(t("Sent"))
        waitFor("the latest, a picture of kai's, said to be sent", sent)
        waitFor("the second, said to be loading", hasText(t("Loading picture…")))
        waitFor("the second, said to be slow", hasText(t("This picture is taking longer to load.")))
        // What it says and its buttons stand inside its place.
        val place = bounds(hasTestTag("picture-problem"))
        for (part in listOf(hasText(t("This picture is taking longer to load.")), hasTestTag("picture-try-again"))) {
            assertTrue("$part inside the picture's place $place", inside(bounds(part), place))
        }
        assertTrue("no original to open: it is the original", app.onAllNodes(hasTestTag("picture-open-original")).fetchSemanticsNodes().isEmpty())
        shot("picture-slow")

        val again = hasTestTag("picture-try-again")
        val failed = hasText(t("This picture could not be loaded."))
        app.onNode(again).performClick()
        waitFor("not found", failed)
        shot("picture-failed")
        app.onNode(again).performClick()
        waitUntil("the third download") { asked(download) == 3 }
        waitFor("what came is no picture", failed and hasAnyAncestor(hasTestTag("picture-problem")))
        app.onNode(again).performClick()
        waitFor("the second picture, there", hasContentDescription(t("Picture: {name}", "name" to "second.png")))
        fun shownAsSent() {
            val shown = Pictures.mediaAtHand(source)!!.asAndroidBitmap()
            assertEquals(400, shown.width)
            for (x in listOf(0, 100, 267, 268, 399)) {
                for (y in listOf(0, 37, 38, 41, 42, 43)) {
                    val line = x < 268 && y in 38..41
                    assertEquals("the pixel at $x, $y", if (line) Color.BLACK else Color.WHITE, shown.getPixel(x, y))
                }
            }
        }
        shownAsSent()
        // The first answer comes now, broken: it undoes nothing.
        release(late)
        waitUntil("the first download let go of") { holding(late) == 0 }
        app.waitForIdle()
        waitFor("the second picture, still there", hasContentDescription(t("Picture: {name}", "name" to "second.png")))
        shownAsSent()
        assertTrue("nothing to try again", app.onAllNodes(again).fetchSemanticsNodes().isEmpty())
        waitFor("still said to be sent", sent)
        shot("picture-restored")
        // Shown anew, from what the device keeps, and not asked of the server again.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitUntil("the conversation left") { app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isEmpty() }
        Pictures.forget()
        opened("Two pictures")
        waitFor("the second picture, shown anew", hasContentDescription(t("Picture: {name}", "name" to "second.png")))
        shownAsSent()
        assertEquals("downloads of the second picture", 4, asked(download))
        assertEquals(listOf("first.png", "second.png"), picturesIn(seen))
        timeline.close()
    }

    /**
     * A picture whose small version cannot be had says so, and offers its original, which is
     * there; back from that, it still offers to try again.
     */
    @Test
    fun aMissingSmallVersionStillLetsTheOriginalBeOpened() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("kai$run", "kai-secret-1")
        val (timeline, seen) = ownRoom("kai$run", "kai-secret-1", "Missing thumbnail")
        runBlocking {
            timeline.sendFile(
                Attachment("drawing.png", "image/png", png(64, 48), 64u, 48u, null, null, Thumbnail("image/png", png(32, 24), 32u, 24u), null),
            )
        }
        waitUntil("the picture sent") { picturesIn(seen) == listOf("drawing.png") }
        val drawing = mediaIn(seen, "drawing.png")
        // Its small version is not found, however often it is asked for.
        rule(
            JSONObject().put("action", "answer").put("path", "/download/.*${mediaId(drawing.thumbnail!!)}").put("status", 404)
                .put("json", JSONObject().put("errcode", "M_NOT_FOUND").put("error", "Thumbnail unavailable")),
        )
        signIn("kai$run", "kai-secret-1", server = proxy!!)
        confirmLater()
        opened("Missing thumbnail")
        waitFor("said not to be had", hasText(t("This picture could not be loaded.")))
        waitFor("its original offered", hasTestTag("picture-open-original") and hasText(t("Open original")))
        shot("picture-thumbnail-failed")
        app.onNodeWithTag("picture-open-original").performClick()
        waitFor("the original by itself", hasContentDescription(t("{name}, full size", "name" to "drawing.png")))
        assertEquals(64, Pictures.mediaAtHand(drawing.source)!!.width)
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Missing thumbnail")).performClick()
        waitUntil("the picture by itself gone") { app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "drawing.png"))).fetchSemanticsNodes().isEmpty() }
        waitFor("still a way to try again", hasTestTag("picture-try-again"))
        assertEquals(listOf("drawing.png"), picturesIn(seen))
        timeline.close()
    }

    /**
     * A wide, shallow picture (3:1 or wider), such as a screenshot of a line of text, keeps its
     * whole width, both of its ends shown, and has its time under it rather than on it, where
     * it would cover the words along its edge; also one whose sender did not say how large it
     * is. A picture of a usual shape still has its time on it; with words, a wide one is on
     * the message's ground.
     */
    @Test
    fun aWideScreenshotHasItsTimeUnderIt() {
        register("kai$run", "kai-secret-1")
        val (timeline, seen) = ownRoom("kai$run", "kai-secret-1", "Wide screenshots")
        val edges = png(1600, 64) { canvas ->
            canvas.drawColor(Color.WHITE)
            canvas.drawRect(12f, 10f, 32f, 50f, Paint().apply { color = Color.RED })
            canvas.drawRect(1568f, 10f, 1588f, 50f, Paint().apply { color = Color.GREEN })
            val words = Paint().apply {
                color = Color.BLACK
                textSize = 44f
                typeface = Typeface.DEFAULT_BOLD
                isAntiAlias = true
            }
            canvas.drawText("BEGIN", 42f, 48f, words)
            words.textAlign = Paint.Align.RIGHT
            canvas.drawText("EINDE", 1558f, 48f, words)
        }
        signIn("kai$run", "kai-secret-1")
        confirmLater()
        opened("Wide screenshots")
        picked("edges.png" to edges, "normal.png" to png(640, 480))
        send()
        waitUntil("both pictures sent") { picturesIn(seen) == listOf("edges.png", "normal.png") }
        // Its sender need not say how large it is.
        runBlocking { timeline.sendFile(Attachment("unsized.png", "image/png", edges, null, null, null, null, null, null)) }
        waitUntil("the one without its size sent") { picturesIn(seen) == listOf("edges.png", "normal.png", "unsized.png") }
        val unsized = mediaIn(seen, "unsized.png")
        assertTrue("sent without its size", unsized.width == null && unsized.height == null)

        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val screen = app.onRoot().fetchSemanticsNode().boundsInWindow
        for (name in listOf("edges.png", "unsized.png")) {
            val tile = hasContentDescription(t("Picture: {name}", "name" to name))
            app.onNodeWithTag("messages").performScrollToNode(tile)
            waitFor("$name, shown", tile)
            app.waitForIdle()
            val place = app.onNode(tile).fetchSemanticsNode().boundsInWindow
            assertTrue("$name ${place.width} wide of ${screen.width}", abs(place.width - screen.width * 0.78f) < 3 * dp)
            // Both of its ends are there: the red mark at its start, the green one at its end.
            val drawn = app.onNode(tile).captureToImage().asAndroidBitmap()
            val left = drawn.getPixel((drawn.width * 22f / 1600).toInt(), drawn.height / 2)
            val right = drawn.getPixel((drawn.width * 1578f / 1600).toInt(), drawn.height / 2)
            assertTrue("red at the start of $name: ${Integer.toHexString(left)}", Color.red(left) > 180 && Color.green(left) < 75)
            assertTrue("green at the end of $name: ${Integer.toHexString(right)}", Color.green(right) > 180 && Color.red(right) < 75)
            // Its time, ground and all, under it; none on it.
            // (Looked at together, once nothing moves: a line that comes under the last message moves them all.)
            fun places(tag: String) = app.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().map { it.boundsInWindow }
            val (still, times, on) = atRest("$name and the times") {
                Triple(app.onNode(tile).fetchSemanticsNode().boundsInWindow, places("time-under-picture"), places("time-on-picture"))
            }
            assertTrue(
                "the time under $name at $still: $times",
                times.any { it.top >= still.bottom - 1 && it.top < still.bottom + 24 * dp && it.right <= still.right + 1 && it.left >= still.left - 1 },
            )
            assertTrue("no time on $name", on.none { still.contains(it.center) })
        }
        shot("picture-panoramic")
        // A picture of a usual shape has its time on it, as before.
        val normal = hasContentDescription(t("Picture: {name}", "name" to "normal.png"))
        app.onNodeWithTag("messages").performScrollToNode(normal)
        waitFor("the usual picture, shown", normal)
        val photo = app.onNode(normal).fetchSemanticsNode().boundsInWindow
        val on = app.onAllNodes(hasTestTag("time-on-picture"), useUnmergedTree = true).fetchSemanticsNodes().map { it.boundsInWindow }
        assertTrue("the time on the usual picture $photo: $on", on.any { inside(it, photo) })

        // With words under it, a wide one is on the ground, the words and the picture shown.
        val caption = "The words underneath the screenshot"
        picked("edges.png" to edges)
        app.onNodeWithTag("composer").performTextReplacement(caption)
        send()
        waitFor("the words", hasText(caption))
        waitFor("the picture with them", hasContentDescription(t("Picture: {name}", "name" to caption)))
        shot("picture-panoramic-caption")
        timeline.close()
    }

    /**
     * A picture is small beside what answers it and in the list of what is pinned, but only one
     * that is shown: in a room anyone may join others' pictures wait. One of a few dots is drawn
     * no larger than it is, with its time under it. Several files sent as one message (MSC4274)
     * show as each does alone; "@room" is a pill where the message names the room.
     */
    @Test
    fun aPictureIsSmallBesideItsAnswerAndFilesSentTogetherShow() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        val token = JSONObject(lea.session()).getString("access_token")
        // (No client of kai's own: one makes keys, and the app would ask which device this is.)
        val kais = token("kai$run", "kai-secret-1")
        val room = JSONObject(
            send(
                "POST", "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Small $run").put("preset", "public_chat").put("invite", JSONArray().put(kai)), token,
            ),
        ).getString("room_id")
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), kais)
        var sent = 0
        fun say(content: JSONObject): String =
            JSONObject(send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/small-${sent++}-$run", content, token)).getString("event_id")
        fun picture(kind: String, name: String, width: Int, height: Int): JSONObject {
            val bytes = png(width, height)
            return JSONObject().put(kind, "m.image").put("body", name).put("url", runBlocking { lea.uploadForPack("picture", bytes).url })
                .put("info", JSONObject().put("mimetype", "image/png").put("size", bytes.size).put("w", width).put("h", height))
        }
        val pot = say(picture("msgtype", "pot.png", 64, 48))
        say(
            JSONObject().put("msgtype", "m.text").put("body", "it came out well")
                .put("m.relates_to", JSONObject().put("m.in_reply_to", JSONObject().put("event_id", pot))),
        )
        send("PUT", "/_matrix/client/v3/rooms/${path(room)}/state/m.room.pinned_events/", JSONObject().put("pinned", JSONArray().put(pot)), token)
        signIn("kai$run", "kai-secret-1")
        opened("Small $run")
        waitFor("the answer", hasText("it came out well", substring = true))
        waitFor("the picture, waiting", hasTestTag("media-hidden") and hasText("pot.png", substring = true))
        val small = hasTestTag("small-picture")
        fun smalls() = app.onAllNodes(small, useUnmergedTree = true).fetchSemanticsNodes().size
        assertEquals("small pictures of one that waits", 0, smalls())

        app.onNode(hasTestTag("media-hidden")).performClick()
        val tile = hasContentDescription(t("Picture: {name}", "name" to "pot.png"))
        waitFor("the picture", tile)
        waitUntil("it small beside the answer") { smalls() == 1 }
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val drawn = app.onNode(tile).fetchSemanticsNode().boundsInWindow
        assertTrue("as large as it is: $drawn", abs(drawn.width - 64 * dp) < 2 * dp && abs(drawn.height - 48 * dp) < 2 * dp)
        assertTrue("its time under it", app.onAllNodes(hasTestTag("time-under-picture"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        shot("small-picture")
        app.onNode(hasContentDescription(t("1 pinned message"))).performClick()
        waitFor("the pinned message, listed", hasTestTag("pinned-message") and hasText("pot.png", substring = true))
        waitUntil("it small in the list") { app.onAllNodes(small and hasAnyAncestor(hasTestTag("pinned-list")), useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
        shot("small-picture-pinned")
        back()
        waitUntil("the list put away") { app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() }

        // A sender may say any size: such a picture is as large as others are at most, and one
        // that would be a hair wide can be seen and touched. (Compose refused such a size, and
        // the app was gone with each look at the conversation.)
        for ((name, width, height) in listOf(Triple("huge.png", 100_000L, 100_000L), Triple("endless.png", 4_294_967_295L, 1L), Triple("hair.png", 1L, 100_000L))) {
            say(picture("msgtype", name, 64, 48).also { it.getJSONObject("info").put("w", width).put("h", height) })
            waitFor("$name, waiting", hasTestTag("media-hidden") and hasText(name, substring = true))
            app.onNode(hasTestTag("media-hidden")).performClick()
            val shown = hasContentDescription(t("Picture: {name}", "name" to name))
            waitFor(name, shown)
            val place = app.onNode(shown).fetchSemanticsNode().size
            assertTrue("$name takes $place", place.height <= 361 * dp && place.width >= 47 * dp && place.height >= 47 * dp)
        }

        val pdf = runBlocking { lea.uploadForPack("picture", png(8, 8)).url }
        say(
            JSONObject().put("msgtype", "dm.filament.gallery").put("body", "the harbour, twice").put(
                "itemtypes",
                JSONArray().put(picture("itemtype", "morning.png", 640, 480)).put(picture("itemtype", "evening.png", 640, 480))
                    .put(JSONObject().put("itemtype", "m.file").put("body", "tides.pdf").put("url", pdf).put("info", JSONObject().put("size", 25_000))),
            ),
        )
        waitFor("what was said of them all", hasText("the harbour, twice", substring = true))
        waitUntil("both pictures, waiting") { app.onAllNodes(hasTestTag("media-hidden")).fetchSemanticsNodes().size == 2 }
        waitFor("the file among them", hasTestTag("file-row") and hasText("tides.pdf") and hasText("PDF · 25 kB"))
        shot("gallery")

        say(JSONObject().put("msgtype", "m.text").put("body", "@room the kiln opens at nine").put("m.mentions", JSONObject().put("room", true)))
        waitFor("the word to everyone", hasText("the kiln opens at nine", substring = true))
        waitUntil("@room as a pill") { app.onAllNodes(hasTestTag("room-pill"), useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
        shot("room-pill")
    }
}
