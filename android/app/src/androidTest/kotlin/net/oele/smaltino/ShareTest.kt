package net.oele.smaltino

import android.content.Intent
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Semantics still give the full message when the row actually ends in an ellipsis. */
internal fun AppTest.assertShareFailureShown(text: String, room: String? = null) {
    val row = hasTestTag("sent-to-room")
    val target = if (room == null) row else row and hasAnyDescendant(hasText(room))
    val message = app.onNode(hasText(text) and hasAnyAncestor(target), useUnmergedTree = true)
    val laid = mutableListOf<TextLayoutResult>()
    message.assertIsDisplayed().fetchSemanticsNode()
        .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
    val layout = laid.single()
    // (Not `hasVisualOverflow`: see TabsTest.)
    assertTrue("the reason fits in ${room ?: "the remaining room"}", !layout.didOverflowHeight)
    assertEquals("the whole reason is visible", text.length, layout.getLineEnd(layout.lineCount - 1, visibleEnd = true))
}

/** Sharing several files from a different Android app, with its own private provider. */
@RunWith(AndroidJUnit4::class)
class ShareTest : AppTest() {
    // Deliberately not alphabetical. OtherFiles makes the middle one readable on retry.
    private val names = listOf("winter.txt", "retry-$run.txt", "ash.txt")
    private val words = "plans for Friday"

    private fun share(clipOnly: Boolean) {
        instrumentation.targetContext.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, instrumentation.targetContext.packageName)
                .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                .putExtra(OtherApp.FILES, names.toTypedArray())
                .putExtra(OtherApp.CLIP_ONLY, clipOnly)
                .putExtra(Intent.EXTRA_TEXT, words)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
        waitFor("the three files, counted once", hasTestTag("share-files") and hasText(t("{n} files", "n" to 3)))
        waitFor("the kiln to share to", hasTestTag("choose-room") and hasText("Kiln"))
        app.onNode(hasTestTag("choose-room") and hasText("Kiln")).performClick()
        waitFor("one chosen", hasTestTag("send-to") and hasText(t("Open in conversation")))
    }

    /** The files as the other person sees them, including their actual contents. */
    private inner class Received(private val reader: Client, room: String) : TimelineListener {
        @Volatile
        var files: List<EventBody.Media> = emptyList()
            private set
        val timeline = runBlocking { reader.openTimeline(room, this@Received) }.kept()

        override fun onUpdate(items: List<TimelineItem>) {
            files = items.filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }
        }

        fun checkFiles(expected: List<String>, caption: String) {
            waitUntil("the files at the other end, $expected") { files.size >= expected.size }
            val got = files
            assertEquals("in order, once each", expected, got.map { it.filename })
            assertEquals("the first file's caption", caption, got.first().text)
            assertTrue("no repeated caption", got.drop(1).all { it.text.isEmpty() })
            for (file in got) {
                val bytes = runBlocking { reader.media(file.source) }
                assertEquals("the file ${file.filename} of the other app\n", bytes.decodeToString())
            }
        }
    }

    private fun withRooms(check: (Received, Received) -> Unit) {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val herself = peer("ida$run", "ida-secret-1")
        fun joined(name: String, encrypted: Boolean): Received {
            val room = runBlocking { jon.createRoom(name, listOf(ida), encrypted, null) }
            runBlocking { herself.joinRoom(room) }
            return Received(jon, room)
        }
        val kiln = joined("Kiln", false)
        val shed = joined("Shed", true)
        try {
            signInAnotherDevice("ida$run", "ida-secret-1")
            waitFor("the kiln", hasText("Kiln"))
            waitFor("the shed", hasText("Shed"))
            check(kiln, shed)
        } finally {
            kiln.timeline.close()
            shed.timeline.close()
        }
    }

    @Test
    fun severalFilesWaitInOneConversation() {
        withRooms { kiln, shed ->
            share(clipOnly = false)
            app.onNodeWithText(t("Cancel")).performClick()
            waitUntil("the chooser gone") { app.onAllNodes(hasTestTag("choose-rooms")).fetchSemanticsNodes().isEmpty() }
            app.onNodeWithTag("composer").assertDoesNotExist()

            // Cancel did not even read the files. The middle one's first read fails now.
            share(clipOnly = false)
            app.onNodeWithTag("send-to").performClick()
            waitFor("the caption laid ready", hasTestTag("composer") and hasText(words))
            waitFor("the unreadable file explained", hasText(t("What was shared could not be read.")))
            val ready = listOf(names.first(), names.last())
            for (name in ready) waitFor("the neighbour $name kept", hasText(name, substring = true))
            app.onNode(hasText(names[1], substring = true)).assertDoesNotExist()
            fun top(name: String) = app.onNode(hasText(name, substring = true)).fetchSemanticsNode().boundsInWindow.top
            assertTrue("in the order shared", top(ready.first()) < top(ready.last()))
            app.onNodeWithTag("composer").performTextReplacement("for Saturday instead")
            keyboardSettled()
            shotInEach("share-several-ready")
            assertTrue("nothing sent before Send", kiln.files.isEmpty())
            send()
            kiln.checkFiles(ready, "for Saturday instead")
            assertTrue("nothing in the other room", shed.files.isEmpty())
        }
    }

    @Test
    fun retryingAShareContinuesAtTheUnreadableFile() {
        withRooms { kiln, shed ->
            share(clipOnly = true)
            app.onNode(hasTestTag("choose-room") and hasText("Shed")).performClick()
            waitFor("two chosen", hasTestTag("send-to") and hasText(t("Send to {n} conversations", "n" to 2)))
            shotInEach("share-several-picker")
            app.onNodeWithTag("send-to").performClick()
            waitFor("the batch stopped in both rooms", hasText(t("Not sent to {n} of {total} conversations", "n" to 2, "total" to 2)))
            val progress = t("{sent} of {total} files sent", "sent" to 1, "total" to 3)
            val reason = t("What was shared could not be read.")
            val partial = hasTestTag("sent-to-room") and hasText(progress, substring = true) and hasText(reason, substring = true)
            waitUntil("each room says how far it got and why") { app.onAllNodes(partial).fetchSemanticsNodes().size == 2 }
            for (room in listOf("Kiln", "Shed")) assertShareFailureShown("$progress\n$reason", room)
            for (room in listOf(kiln, shed)) room.checkFiles(names.take(1), words)
            shotInEach("share-several-retry")
            app.onAllNodes(hasTestTag("send-again")).onFirst().performClick()
            waitFor("just one left to finish", hasText(t("Not sent to {n} of {total} conversations", "n" to 1, "total" to 2)))
            assertShareFailureShown("$progress\n$reason")
            app.onNodeWithTag("send-again").performClick()
            waitFor("both rooms done", hasText(t("Sent to {n} conversations", "n" to 2)))
            for (room in listOf(kiln, shed)) room.checkFiles(names, words)
        }
    }
}
