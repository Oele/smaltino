package net.oele.smaltino

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.geometry.Rect
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The conversation stands still while things come and go at its foot: the line that says
 * who is typing has a place of its own, and what was done is said for a moment over the
 * messages, not between them and the box. Also the pictures of a conversation with all of
 * that in it, light and dark (with `-e smaltinoShots 1`).
 *
 * The preview of a link needs the lab proxy (`smaltinoProxy`, as in LinkTest); without it
 * the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class SteadyTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** The proxy's answer for this test's page, taken out after it (and no other test's). */
    private var rule: Int? = null

    /** What the proxy tells the app of previews (see [previewsSaid]), taken out after the test. */
    private var said: Int? = null

    @After
    fun asItWas() {
        app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
        rule?.let { send("DELETE", "/_proxy/rules/$it", "", null) }
        said?.let { send("DELETE", "/_proxy/rules/$it", "", null) }
    }

    /** Where some words stand on the screen. */
    private fun at(words: String): Rect = at(hasText(words))

    /** Where the one thing that [what] finds stands on the screen. */
    private fun at(what: SemanticsMatcher): Rect =
        app.onNode(what, useUnmergedTree = true).fetchSemanticsNode().boundsInWindow

    /** Where some words stand once they have stood still for two seconds: nothing else is on its way. */
    private fun still(words: String): Rect = still(hasText(words))

    /** Where the one thing that [what] finds stands once it has stood still for two seconds. */
    private fun still(what: SemanticsMatcher): Rect {
        var last = at(what)
        var since = System.currentTimeMillis()
        val until = since + 30_000
        while (System.currentTimeMillis() - since < 2_000) {
            assertTrue("${what.description} still moving after 30 s", System.currentTimeMillis() < until)
            Thread.sleep(250)
            app.waitForIdle()
            val now = at(what)
            if (now != last) {
                last = now
                since = System.currentTimeMillis()
            }
        }
        return last
    }

    /** What else stands in the conversation, and where: for a message when something moved. */
    private fun around(): String =
        app.onAllNodes(hasContentDescription(t("Read by"), substring = true) or hasContentDescription(t("Sent")) or hasTestTag("reaction") or hasTestTag("link-card"))
            .fetchSemanticsNodes()
            .joinToString("; ") { node ->
                val said = node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString() ?: node.config.getOrNull(SemanticsProperties.TestTag)
                "$said at ${node.boundsInWindow.top}-${node.boundsInWindow.bottom}"
            } + "; messages at ${app.onNodeWithTag("messages").fetchSemanticsNode().boundsInWindow}" +
            "; keyboard ${ViewCompat.getRootWindowInsets(app.activity.window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom}"

    private fun same(a: Rect, b: Rect) = abs(a.top - b.top) <= 1f && abs(a.bottom - b.bottom) <= 1f && abs(a.left - b.left) <= 1f

    /** A small picture to stand for the page's own: a square of cobalt blue. */
    private fun cobalt(): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(0, 71, 171)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    @Test
    fun theConversationStandsStillWhileSomeoneTypesAndSomethingIsSaid() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        val picture = runBlocking { sem.uploadForPack("picture", cobalt()).url }
        // The preview of this test's page alone: of two rules that match, the proxy applies
        // the one added first, and LinkTest and ConversationLookTest answer for pages of
        // their own, which may be asked for through the same proxy at the same time.
        rule = JSONObject(
            post(
                "/_proxy/rules",
                JSONObject()
                    .put("action", "answer")
                    .put("path", "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])second-batch(&|$)")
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
        // A second room, to send a message on to: that is said for a moment.
        runBlocking { account.everyone().single().createRoom("Notes", emptyList(), true, null) }
        val room = runBlocking { sem.createRoom("Glaze notes", listOf(rik), false, null) }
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
        fun atSem(words: String) = seen.get().filterIsInstance<TimelineItem.Event>().firstOrNull { (it.body as? EventBody.Text)?.text == words }

        val first = "Fired the second batch this morning."
        val asked = "How did the cobalt come out?"
        val linked = "Deep blue, see https://glass.example.org/second-batch"
        runBlocking { sems.sendText(first) }
        waitFor("sem's message", hasText(first))
        // Rik's question goes from rik's own account through the core, not the box: with the
        // box in focus, the keyboard's room comes and goes as the sheet of what can be done
        // with a message takes the focus and gives it back, and the conversation moves with
        // that (a part of the screen the keyboard takes, not something said in it).
        val riks = runBlocking { account.everyone().single().openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }.kept()
        runBlocking { riks.sendText(asked) }
        waitFor("rik's question", hasText(asked))
        runBlocking { sems.sendText(linked) }
        waitFor("the preview of the page", hasTestTag("link-card"))
        waitFor("the page's title", hasText("Smaltino, the pigment"))
        waitUntil("rik's question at sem") { atSem(asked) != null }
        waitUntil("sem's link at sem") { atSem(linked) != null }
        runBlocking {
            sems.toggleReaction(atSem(asked)!!.id, "👍")
            sems.toggleReaction(atSem(linked)!!.id, "🎉")
        }
        waitUntil("both reactions") { app.onAllNodes(hasTestTag("reaction")).fetchSemanticsNodes().size == 2 }
        // Sem has read it all: who has read up to where is settled before anything is measured
        // (its row moves the conversation as it goes from one message to the next, as it should).
        runBlocking { sems.markAsRead() }

        // Something done, said for a moment: here a message sent on to the other room.
        fun forward(words: String) {
            app.onNode(hasText(words)).performTouchInput { longClick() }
            waitFor("the way to send it on", hasText(t("Forward")))
            expandSheet()
            app.onNodeWithText(t("Forward")).performClick()
            waitFor("where to", hasText(t("Forward to")))
            app.onNodeWithText("Notes").performClick()
            app.onNodeWithTag("send-to").performClick()
            waitFor("said so", hasText(t("Forwarded to {room}.", "room" to "Notes")))
            app.waitForIdle()
        }

        // In light and in dark: someone types, and something is said; the question stays
        // where it was through both. (What moved is told at the end, after the pictures.)
        val moved = mutableListOf<String>()
        for ((brightness, name) in listOf(Brightness.LIGHT to "light", Brightness.DARK to "dark")) {
            app.runOnUiThread { Appearance.choose(app.activity, brightness) }
            keyboardSettled()
            val before = still(asked)
            val was = around()
            runBlocking { sem.setTyping(room, true) }
            waitFor("sem typing", hasText(t("{name} is typing…", "name" to "sem$run")))
            app.waitForIdle()
            at(asked).let { if (!same(before, it)) moved += "$name: as sem began to type, from $before to $it (before: $was; now: ${around()})" }
            forward(first)
            keyboardSettled()
            at(asked).let { if (!same(before, it)) moved += "$name: as it was said, from $before to $it (before: $was; now: ${around()})" }
            // Over the conversation's foot, not under it.
            runCatching {
                val toast = app.onNodeWithTag("toast").fetchSemanticsNode().boundsInWindow
                val messages = app.onNodeWithTag("messages").fetchSemanticsNode().boundsInWindow
                if (toast.top < messages.top || toast.bottom > messages.bottom) moved += "$name: the toast $toast is not over the conversation $messages"
            }.onFailure { moved += "$name: no toast ($it)" }
            shotNow("steady-$name")
            runBlocking { sem.setTyping(room, false) }
            waitUntil("sem's typing gone") { app.onAllNodes(hasText(t("{name} is typing…", "name" to "sem$run"))).fetchSemanticsNodes().isEmpty() }
            waitUntil("the toast gone") { app.onAllNodes(hasText(t("Forwarded to {room}.", "room" to "Notes"))).fetchSemanticsNodes().isEmpty() }
            app.waitForIdle()
            at(asked).let { if (!same(before, it)) moved += "$name: once both had gone, from $before to $it (before: $was; now: ${around()})" }
        }

        // On the room's info too, what was done is said in a toast over the page's foot, and
        // nothing on the page moves for it (design step 7): here, the link copied.
        app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("copy-link"))
        fun rows(): Rect = app.onNodeWithTag("people-row").fetchSemanticsNode().boundsInWindow
        // (The page settled first: its rows stand still. Copy link is a drawn button in the bar
        // now, named for a screen reader, with no words on the screen to wait for.)
        still(hasTestTag("people-row"))
        val page = rows()
        app.onNodeWithTag("copy-link").performClick()
        waitFor("word that it was copied", hasText(t("Link copied.")) and hasAnyAncestor(hasTestTag("toast")))
        app.waitForIdle()
        rows().let { if (!same(page, it)) moved += "room info: as the link was copied, its rows from $page to $it" }
        waitUntil("that toast gone") { app.onAllNodes(hasText(t("Link copied."))).fetchSemanticsNodes().isEmpty() }
        app.waitForIdle()
        rows().let { if (!same(page, it)) moved += "room info: once the toast had gone, its rows from $page to $it" }
        assertTrue("the conversation moved:\n" + moved.joinToString("\n"), moved.isEmpty())
    }
}
