package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.UiDevice
import java.io.File
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Drafts
import net.oele.smaltino.ui.Here
import net.oele.smaltino.ui.LaidReady
import net.oele.smaltino.ui.Whereabouts
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

/**
 * The attach panel (AttachPanel.kt; .lab/attach/spec.md): what the plus in the composer opens.
 * Round buttons that do what the + menu's items did, under the photos at its top: those are
 * each build's own (RecentPhotosTest, PlayPhotosTest). The system's own screens (its pickers,
 * the camera) are stood in for, as in FilesTest.
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class AttachPanelTest : PanelTest() {
    /** Each round button does what its menu item did, and puts the panel away. */
    @Test
    fun dEachButtonDoesWhatItsMenuItemDid() {
        noPhotoQuestion()
        grant(Manifest.permission.CAMERA)
        inARoom("Kiln")

        // In the order of the spec, four to a row.
        openPanel()
        val order = listOf("gallery", "photo", "video", "files", "poll", "location", "formatting")
        val names = listOf("Gallery", "Camera", "Video", "File", "Poll", "Location", "Formatting").map { t(it) }
        val places = order.mapIndexed { at, tag ->
            val node = app.onNodeWithTag("attach-$tag")
            node.assert(hasText(names[at]))
            node.fetchSemanticsNode().boundsInWindow
        }
        for (row in places.chunked(4)) {
            assertTrue("one row: $row", row.all { abs(it.top - row[0].top) < 1f })
            assertTrue("left to right: $row", row.zipWithNext().all { (a, b) -> a.left < b.left })
        }
        assertTrue("the second row under the first", places[4].top > places[0].bottom - 1f)
        inASheet("the panel", hasTestTag("attach-panel"))

        // Gallery: the system's picker of photos and videos.
        intending(hasAction(MediaStore.ACTION_PICK_IMAGES))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(atHand("gallery-$run.png", picture(90, 160, 60)))))
        app.onNodeWithTag("attach-gallery").performClick()
        panelGone("after Gallery")
        waitFor("what the gallery gave, ready to go", hasText("gallery-$run.png", substring = true))

        // Camera: a photo taken by the camera app, where the app asked.
        intending(hasAction(MediaStore.ACTION_IMAGE_CAPTURE)).respondWithFunction { asked ->
            @Suppress("DEPRECATION")
            val out = asked.getParcelableExtra<Uri>(MediaStore.EXTRA_OUTPUT)!!
            context.contentResolver.openOutputStream(out)!!.use { it.write(picture(220, 220, 220)) }
            Instrumentation.ActivityResult(Activity.RESULT_OK, null)
        }
        openPanel()
        app.onNodeWithTag("attach-photo").performClick()
        panelGone("after Camera")
        waitFor("the photo, ready to go", hasText("photo-", substring = true))

        // Video: one recorded by the camera app.
        val clip = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        intending(hasAction(MediaStore.ACTION_VIDEO_CAPTURE)).respondWithFunction { asked ->
            @Suppress("DEPRECATION")
            val out = asked.getParcelableExtra<Uri>(MediaStore.EXTRA_OUTPUT)!!
            context.contentResolver.openOutputStream(out)!!.use { it.write(clip) }
            Instrumentation.ActivityResult(Activity.RESULT_OK, null)
        }
        openPanel()
        app.onNodeWithTag("attach-video").performClick()
        panelGone("after Video")
        waitFor("the video, ready to go", hasText("video-", substring = true))

        // File: the system's picker of files.
        intending(hasAction(Intent.ACTION_GET_CONTENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(atHand("notes-$run.txt", "cone 10".toByteArray()))))
        openPanel()
        app.onNodeWithTag("attach-files").performClick()
        panelGone("after File")
        waitFor("the file, ready to go", hasText("notes-$run.txt", substring = true))

        // Poll: its form.
        openPanel()
        app.onNodeWithTag("attach-poll").performClick()
        panelGone("after Poll")
        waitFor("the poll's form", hasTestTag("poll-question"))
        back()
        waitUntil("the poll's form gone") { app.onAllNodes(hasTestTag("poll-question")).fetchSemanticsNodes().isEmpty() }

        // Location: the map, where the device is.
        Whereabouts.forTests = Here(52.3702, 4.8952, 12.0)
        openPanel()
        app.onNodeWithTag("attach-location").performClick()
        panelGone("after Location")
        waitFor("the map", hasTestTag("map"))
        back()
        waitUntil("the map gone") { app.onAllNodes(hasTestTag("map")).fetchSemanticsNodes().isEmpty() }

        // Formatting: the bar over the box; the button then says it is on, and puts it away.
        openPanel()
        app.onNodeWithTag("attach-formatting").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, false))
        app.onNodeWithTag("attach-formatting").performClick()
        panelGone("after Formatting")
        waitFor("the bar", hasTestTag("format-bar"))
        openPanel()
        app.onNodeWithTag("attach-formatting").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, true))
        app.onNodeWithTag("attach-formatting").performClick()
        waitUntil("the bar gone") { app.onAllNodes(hasTestTag("format-bar")).fetchSemanticsNodes().isEmpty() }
    }

    private fun answer(words: String, who: String = "ben$run") {
        app.onNodeWithText(words).performTouchInput { longClick() }
        waitFor("what can be done with the message", hasText(t("Reply")))
        app.onNodeWithText(t("Reply")).performClick()
        waitFor("the answer's card", hasContentDescription(t("Replying to {who}: {text}", "who" to who, "text" to words)))
    }

    /** Read the original relation on the receiving device, after the encrypted event has synced. */
    private fun awaitContent(
        timeline: Timeline,
        seen: AtomicReference<List<TimelineItem>>,
        what: String,
        match: (EventBody) -> Boolean,
    ): JSONObject {
        fun find() = seen.get().filterIsInstance<TimelineItem.Event>().firstOrNull { it.eventId != null && match(it.body) }
        waitUntil(what) { find() != null }
        val source = runBlocking { timeline.eventSource(find()!!.id) }
        assertEquals("m.room.encrypted", JSONObject(source.original).getString("type"))
        return JSONObject(source.decrypted!!)
    }

    @Test
    fun dbAnAnswerCanAttachFilesPollsAndPlacesInItsRoomOrThread() {
        noPhotoQuestion()
        grant(Manifest.permission.ACCESS_FINE_LOCATION)
        val ben = register("ben$run", "ben-secret-1")
        val room = inARoom("Kiln", listOf(ben))
        val peer = peer("ben$run", "ben-secret-1")
        runBlocking { peer.joinRoom(room) }
        fun observer(seen: AtomicReference<List<TimelineItem>>) = object : TimelineListener {
            override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
        }
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val timeline = runBlocking { peer.openTimeline(room, observer(seen)) }.kept()
        val words = "Was the cone down?"
        runBlocking { timeline.sendText(words) }
        waitFor("the question", hasText(words))
        val root = awaitContent(timeline, seen, "the question reached the server") { (it as? EventBody.Text)?.text == words }.getString("event_id")
        answer(words)
        openPanel()
        for (tag in listOf("gallery", "photo", "video", "files", "poll", "location", "formatting")) {
            app.onNodeWithTag("attach-$tag").assertExists()
        }
        app.onNodeWithTag("recent-camera").assertExists()
        app.onNodeWithTag("attach-formatting").performClick()
        waitFor("formatting in the reply", hasTestTag("format-bar"))

        intending(hasAction(Intent.ACTION_GET_CONTENT)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
        openPanel()
        app.onNodeWithTag("attach-files").performClick()
        panelGone("after cancelling the file picker")
        app.onNodeWithTag("draft-card", useUnmergedTree = true).assertExists()
        intending(hasAction(Intent.ACTION_GET_CONTENT)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK,
            Intent().setData(Uri.fromFile(File(context.cacheDir, "missing-$run")))))
        openPanel()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("an unreadable attachment", hasText(t("A file could not be read.")))
        app.onNodeWithTag("draft-card", useUnmergedTree = true).assertExists()

        val photo = "cone-$run.png"
        intending(hasAction(MediaStore.ACTION_PICK_IMAGES)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK,
            Intent().setData(atHand(photo, picture(90, 160, 60)))))
        openPanel()
        app.onNodeWithTag("attach-gallery").performClick()
        waitFor("the reply photo", hasTestTag("picked-picture"))
        val file = "notes-$run.txt"
        intending(hasAction(Intent.ACTION_GET_CONTENT)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK,
            Intent().setData(atHand(file, "cone 10".toByteArray()))))
        openPanel()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the second attachment", hasText(file, substring = true))
        val caption = "The cone after firing"
        app.onNodeWithTag("composer").performTextReplacement(caption)
        send()
        val media = awaitContent(timeline, seen, "the captioned reply photo") { (it as? EventBody.Media)?.filename == photo }.getJSONObject("content")
        assertEquals(caption, media.getString("body"))
        fun replyTarget(content: JSONObject) = content.getJSONObject("m.relates_to").getJSONObject("m.in_reply_to").getString("event_id")
        assertEquals(root, replyTarget(media))
        val document = awaitContent(timeline, seen, "the second file also answers the question") { (it as? EventBody.Media)?.filename == file }.getJSONObject("content")
        assertEquals(file, document.getString("body"))
        assertEquals(root, replyTarget(document))
        waitUntil("reply cleared after queuing") { app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty() }

        val pollQuestion = "Try another cone?"
        val pollTarget = "What should we do?"
        runBlocking { timeline.sendText(pollTarget) }
        waitFor("the poll's original", hasText(pollTarget))
        answer(pollTarget)
        openPanel()
        app.onNodeWithTag("attach-poll").performClick()
        // (The question's field ready to type in, untouched, as the dialog opens.)
        typeAtOnce("poll-question", pollQuestion)
        app.onNodeWithTag("poll-answer-0").performTextReplacement("Yes")
        app.onNodeWithTag("poll-answer-1").performTextReplacement("No")
        app.onNodeWithTag("poll-ask").performClick()
        val poll = awaitContent(timeline, seen, "the reply poll") { (it as? EventBody.Poll)?.question == pollQuestion }
        val target = seen.get().filterIsInstance<TimelineItem.Event>().first { (it.body as? EventBody.Text)?.text == pollTarget }
        assertEquals(target.eventId, replyTarget(poll.getJSONObject("content")))

        val placeTarget = "Where was it fired?"
        runBlocking { timeline.sendText(placeTarget) }
        waitFor("the location's original", hasText(placeTarget))
        answer(placeTarget)
        Whereabouts.forTests = Here(52.3702, 4.8952, 12.0)
        openPanel()
        app.onNodeWithTag("attach-location").performClick()
        waitFor("the reply map", hasTestTag("map"))
        app.onNodeWithTag("share-live").assertDoesNotExist()
        app.onNodeWithTag("send-place").performClick()
        val place = awaitContent(timeline, seen, "the static location reply") { it is EventBody.Location }
        val original = seen.get().filterIsInstance<TimelineItem.Event>().first { (it.body as? EventBody.Text)?.text == placeTarget }
        assertEquals(original.eventId, replyTarget(place.getJSONObject("content")))

        val threadQuestion = "Firing temperatures"
        runBlocking { timeline.sendText(threadQuestion) }
        waitFor("the thread's root", hasText(threadQuestion))
        val threadRoot = awaitContent(timeline, seen, "the new root reached the server") { (it as? EventBody.Text)?.text == threadQuestion }
            .getString("event_id")
        app.onNodeWithText(threadQuestion).performTouchInput { longClick() }
        waitFor("the thread action", hasText(t("Reply in thread")))
        expandSheet()
        app.onNodeWithText(t("Reply in thread")).performClick()
        waitFor("the thread opened", hasContentDescription(t("Back to the conversation")))
        val threadSeen = AtomicReference<List<TimelineItem>>(emptyList())
        val thread = runBlocking { peer.openThread(room, threadRoot, observer(threadSeen)) }.kept()
        val followUp = "And the blue glaze?"
        runBlocking { thread.sendText(followUp) }
        waitFor("the message inside the thread", hasText(followUp))
        answer(followUp)
        openPanel()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the file in the thread composer", hasText(file, substring = true))
        send()
        val inThread = awaitContent(thread, threadSeen, "the reply attachment in the thread") { (it as? EventBody.Media)?.filename == file }.getJSONObject("content")
        val relation = inThread.getJSONObject("m.relates_to")
        assertEquals("m.thread", relation.getString("rel_type"))
        assertEquals(threadRoot, relation.getString("event_id"))
        val answered = threadSeen.get().filterIsInstance<TimelineItem.Event>().first { (it.body as? EventBody.Text)?.text == followUp }
        assertEquals(answered.eventId, replyTarget(inThread))
        assertTrue("explicit reply inside thread", !relation.optBoolean("is_falling_back"))
        thread.close()
        timeline.close()
    }

    @Test
    fun dcEditingOffersFormattingAlone() {
        inARoom("Kiln")
        val words = "the glaze held"
        app.onNodeWithTag("composer").performTextReplacement(words)
        send()
        waitFor("the message", hasText(words))
        app.onNodeWithText(words).performTouchInput { longClick() }
        waitFor("editing the message", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the edit card", hasContentDescription(t("Editing your message")))
        openPanel()
        app.onNodeWithTag("attach-formatting").assertExists()
        for (tag in listOf("attach-gallery", "attach-files", "attach-poll", "attach-location", "recent-camera")) {
            app.onNodeWithTag(tag).assertDoesNotExist()
        }
    }

    /** An unusable saved file fails before it reaches the send queue. The earlier file stays sent. */
    @Test
    fun ddAPartlyQueuedReplyKeepsItsTargetAndOnlyTheRemainingFile() {
        val room = inARoom("Kiln")
        val original = "Which firing?"
        app.onNodeWithTag("composer").performTextReplacement(original)
        send()
        waitFor("the original", hasText(original))
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        waitFor("the room list", hasText("Kiln"))
        val ready = Attachment("temperature.txt", "text/plain", "1230".toByteArray(), null, null, null, null, null, null)
        val invalid = ready.copy(filename = "invalid.bin", mime = "broken mime")
        Drafts(context, account.everyone().single().userId()).keep(room, LaidReady(listOf(ready, invalid)))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the saved files in the composer", hasText("invalid.bin", substring = true))
        answer(original, "ana$run")
        val caption = "Monday's firing"
        app.onNodeWithTag("composer").performTextReplacement(caption)
        send()
        waitFor("the second file was refused before queuing", hasText("broken mime", substring = true))
        app.onNode(hasContentDescription(t("Replying to {who}: {text}", "who" to "ana$run", "text" to original))).assertExists()
        assertEquals("only the unqueued file is left to retry", 1, app.onAllNodes(hasContentDescription(t("Remove"))).fetchSemanticsNodes().size)
        waitFor("the first file with its caption in the conversation", hasText(caption))
        app.onNode(hasContentDescription(t("Remove"))).performClick()
        app.onNodeWithTag("composer").performTextReplacement("I left the other file out")
        send()
        waitFor("the follow-up reply", hasText("I left the other file out"))
        waitUntil("reply cleared after success") { app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty() }
    }

    /** The panel goes with the back key, a swipe down, and a touch beside it. */
    @Test
    fun eThePanelGoesWithBackASwipeOrATouchBesideIt() {
        noPhotoQuestion()
        inARoom("Kiln")
        openPanel()
        back()
        panelGone("by the back key")

        openPanel()
        app.onNodeWithTag("attach-panel").performTouchInput { swipeDown(startY = top + 10f, endY = bottom) }
        panelGone("by a swipe down")

        openPanel()
        val device = UiDevice.getInstance(instrumentation)
        device.click(device.displayWidth / 2, device.displayHeight / 8)
        panelGone("by a touch beside it")
        // What is written stays.
        app.onNodeWithTag("composer").assertExists()
    }

    /**
     * The panel leaves no sliver of a button to touch at the bottom edge of the screen, as it
     * opens and drawn up, at the usual size of text and at twice it, where its round buttons
     * stand two to a line (SheetEdgeTest has the other sheets that open halfway).
     */
    @Test
    fun fThePanelLeavesNoSliverToTouchAtTheEdge() {
        noPhotoQuestion()
        inARoom("Kiln")
        val shown = { app.onAllNodes(hasTestTag("attach-panel")).fetchSemanticsNodes().isNotEmpty() }
        try {
            for ((scale, size) in listOf(1f to "usual", 2f to "large")) {
                if (scale != 1f) {
                    fontScale(scale)
                    startAgain()
                    // (The conversation opens again as the app starts.)
                    waitFor("the conversation, at twice the size", hasTestTag("composer"))
                }
                openPanel()
                app.waitForIdle()
                noSliverToTouch("the panel as it opens, at the $size size", t("Attach"))
                shot("sliver-attach-$size")
                expandSheet()
                noSliverToTouch("the panel drawn up, at the $size size", t("Attach"))
                back()
                if (shown()) {
                    noSliverToTouch("the panel let down again, at the $size size", t("Attach"))
                    back()
                }
                panelGone("at the $size size")
            }
        } finally {
            usualFontScale()
        }
    }
}
