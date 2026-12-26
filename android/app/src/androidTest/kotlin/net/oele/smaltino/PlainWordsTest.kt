package net.oele.smaltino

import android.content.ClipboardManager
import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Where a message or a picture's caption is shown or named without its formatting, it is by
 * the words the core gives for it: neither the Markdown it was typed in, nor what a spoiler
 * hides. Over the box as it is answered, as the mark that chooses it, and as what a picture is
 * called: while it waits, in the conversation, by itself, and as the viewer moves on to it.
 * Copying and correcting take what makes the same message again. As the web's and iOS's tests
 * have it.
 */
@RunWith(AndroidJUnit4::class)
class PlainWordsTest : AppTest() {
    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private fun picture(): ByteArray {
        val bitmap = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(170, 40, 30)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    private fun content(kind: String, text: String, html: String?) = JSONObject().put("msgtype", kind).put("body", text).apply {
        if (html != null) put("format", "org.matrix.custom.html").put("formatted_body", html)
    }

    /**
     * What every node that `matcher` finds says of itself, read out or shown, from the top of the
     * screen down (the conversation has its latest message first).
     */
    private fun said(matcher: SemanticsMatcher): List<String> = app.onAllNodes(matcher).fetchSemanticsNodes().sortedBy { it.positionInRoot.y }.flatMap { node ->
        node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
            node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text }
    }

    @Test
    fun neitherMarkdownNorWhatASpoilerHidesStandsForAMessage() {
        val jopName = "jop$run"
        register("ivo$run", "ivo-secret-1")
        register(jopName, "jop-secret-1")
        val ivo = peer("ivo$run", "ivo-secret-1")
        val jop = peer(jopName, "jop-secret-1")
        val (mine, token) = listOf(ivo, jop).map { JSONObject(it.session()).getString("access_token") }
        // (A public room: others' pictures wait there until they are asked for, by their name.)
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Ending $run").put("preset", "public_chat"), token),
        ).getString("room_id")
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), mine)
        // (Somewhere to send a message on to: choosing is offered with that.)
        runBlocking { ivo.createRoom("Notes $run", emptyList(), true, null) }
        var sent = 0
        fun say(content: JSONObject, by: String = token) {
            send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/plain-${sent++}-$run", content, by)
        }
        val bytes = picture()
        fun sayPicture(filename: String, caption: String, html: String?) {
            val url = runBlocking { jop.uploadForPack("picture", bytes).url }
            val info = JSONObject().put("mimetype", "image/png").put("size", bytes.size).put("w", 64).put("h", 48)
            say(content("m.image", caption, html).put("filename", filename).put("url", url).put("info", info))
        }
        say(content("m.text", "run `kiln --cone 6`, **then** wait", "run <code>kiln --cone 6</code>, <strong>then</strong> wait"))
        say(content("m.text", "it ends well: the red pot survives", "it ends well: <span data-mx-spoiler>the red pot survives</span>"))
        sayPicture("shelf.png", "the **top** shelf", "the <strong>top</strong> shelf")
        sayPicture("pot.png", "look: the pot is red", "look: <span data-mx-spoiler=\"colour\">the pot is red</span>")
        val typed = "mine: **the lid** cracked"
        say(content("m.text", typed, "mine: <span data-mx-spoiler><strong>the lid</strong> cracked</span>"), by = mine)

        signInAnotherDevice("ivo$run", "ivo-secret-1")
        waitFor("the room", hasText("Ending $run"))
        app.onNodeWithText("Ending $run").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the last message", hasText("mine:", substring = true))

        // Every fault there is, not only the first.
        val wrong = mutableListOf<String>()
        fun named(where: String, expected: List<String>, found: List<String>) {
            if (found != expected) wrong += "$where: $found, not $expected"
        }
        val messages = app.onNodeWithTag("messages")
        val hidden = t("Message with a spoiler")
        // (With why it is hidden, where its writer says so.)
        val coloured = "$hidden (colour)"

        // The pictures by what they are called: as they wait, and asked for.
        val waiting = hasTestTag("media-hidden")
        waitUntil("both pictures waiting") { app.onAllNodes(waiting).fetchSemanticsNodes().size == 2 }
        named("as they wait", listOf("the top shelf", coloured), said(waiting).filter { it != t("Show the picture") })
        repeat(2) { shown ->
            waitUntil("${2 - shown} waiting") { app.onAllNodes(waiting).fetchSemanticsNodes().size == 2 - shown }
            app.onAllNodes(waiting)[0].performSemanticsAction(SemanticsActions.OnClick)
        }
        val (before, after) = t("Picture: {name}").split("{name}")
        val tile = SemanticsMatcher("a picture") { node ->
            node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty().any { it.startsWith(before) && it.endsWith(after) }
        }
        waitUntil("both pictures shown") { app.onAllNodes(tile).fetchSemanticsNodes().size == 2 }
        named("in the conversation", listOf(t("Picture: {name}", "name" to "the top shelf"), t("Picture: {name}", "name" to coloured)), said(tile))
        shot("plain-words-pictures")

        // By itself, and moved on to.
        // (By its name: the latest message is the first in the tree, and nothing comes after that one.)
        app.onNode(hasContentDescription(t("Picture: {name}", "name" to "the top shelf"))).performSemanticsAction(SemanticsActions.OnClick)
        val large = SemanticsMatcher("a picture by itself") { node ->
            node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty().any { it.endsWith(t("{name}, full size").removePrefix("{name}")) }
        }
        waitFor("a picture by itself", large)
        named("by itself", listOf(t("{name}, full size", "name" to "the top shelf")), said(large))
        app.onNodeWithContentDescription(t("Next picture or video")).assertIsEnabled().performClick()
        waitUntil("the next one") { said(large).let { it.size == 1 && "shelf" !in it.single() } }
        named("the next one", listOf(t("{name}, full size", "name" to coloured)), said(large))
        val move = hasContentDescription(coloured) or hasContentDescription("look: the pot is red")
        waitUntil("the move said") { said(move).isNotEmpty() }
        named("as the move is said", listOf(coloured), said(move))
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Ending $run")).performClick()
        waitUntil("the viewer closed") { app.onAllNodes(large).fetchSemanticsNodes().isEmpty() }

        // Over the box, as each is answered.
        val anyMessage = SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)
        fun answering(some: String, words: String) {
            val message = hasText(some, substring = true) and anyMessage
            messages.performScrollToNode(message)
            app.onNode(message).performTouchInput { longClick() }
            waitFor("what can be done with $some", hasText(t("Reply")))
            app.onNodeWithText(t("Reply")).performClick()
            waitFor("the card", hasTestTag("draft-card"))
            named("over the box", listOf(t("Replying to {who}: {text}", "who" to jopName, "text" to words)), said(hasTestTag("draft-card")))
            app.onNode(hasContentDescription(t("Cancel")) and hasAnyAncestor(hasTestTag("composer-box"))).performClick()
            waitUntil("no longer answering") { app.onAllNodes(hasTestTag("draft-card")).fetchSemanticsNodes().isEmpty() }
        }
        answering("kiln --cone 6", "run kiln --cone 6, then wait")
        answering("it ends well", hidden)
        answering("top shelf", "the top shelf")
        answering("look:", coloured)
        shot("plain-words-answering")

        // The marks that choose them, as they are read out.
        app.onNode(hasText("it ends well", substring = true) and anyMessage).performTouchInput { longClick() }
        waitFor("the way to choose", hasText(t("Select")))
        expandSheet()
        app.onNodeWithText(t("Select")).performClick()
        waitFor("the bar", hasTestTag("choosing-bar"))
        named(
            "the marks",
            listOf("run kiln --cone 6, then wait", hidden, "the top shelf", coloured, hidden).map { t("Choose: {words}", "words" to it) },
            said(hasTestTag("choose")),
        )
        back()
        waitFor("the box again", hasTestTag("composer"))

        // One's own is copied and corrected with the marks that say what is hidden, also where
        // the app that sent it had it in the plain text as any other words.
        val marked = "mine: ||**the lid** cracked||"
        val own = hasText("mine:", substring = true) and anyMessage
        app.onNode(own).performTouchInput { longClick() }
        waitFor("the way to copy it", hasText(t("Copy text")))
        app.onNodeWithText(t("Copy text")).performClick()
        waitUntil("the actions closed") { app.onAllNodes(hasText(t("Copy text"))).fetchSemanticsNodes().isEmpty() }
        var copied: String? = null
        instrumentation.runOnMainSync {
            copied = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)?.primaryClip?.getItemAt(0)?.text?.toString()
        }
        named("copied", listOf(marked), listOfNotNull(copied))
        app.onNode(own).performTouchInput { longClick() }
        waitFor("the way to correct it", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the card of what is corrected", hasContentDescription(t("Editing your message")))
        val box = app.onNodeWithTag("composer").fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text
        named("corrected", listOf(marked), listOfNotNull(box))

        assertEquals("what stood where the core's words should", emptyList<String>(), wrong)
    }
}
