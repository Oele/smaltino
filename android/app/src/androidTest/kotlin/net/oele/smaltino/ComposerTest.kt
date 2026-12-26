package net.oele.smaltino

import android.content.Context
import android.content.res.Configuration
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeDown
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.UUID
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The row a message is written in (ui/ComposerRow.kt), as WhatsApp has it: one box from the row's start to the filled button, which only grows taller as
 * lines are added; the plus and the emoji inside it at its foot, at its start and its end, the
 * words between them; the filled button (the microphone while nothing is written, else
 * "Send") outside it, right of it. Nothing moves sideways between one line and more. The box
 * is a filled field, with no edge; the card of an answer stands across its top. With
 * `-e smaltinoShots 1`, one line, four lines and an answer in light, dark and black
 * (`composer-one-line-…`, `composer-four-lines-…`, `composer-reply-…`).
 */
@RunWith(AndroidJUnit4::class)
class ComposerTest : AppTest() {
    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /** Where the first node `matcher` finds stands (a button as a whole, its drawing merged into it). */
    private fun at(matcher: SemanticsMatcher, unmerged: Boolean = false): Rect =
        app.onAllNodes(matcher, useUnmergedTree = unmerged).fetchSemanticsNodes().first().boundsInWindow

    /** Where the box, its words, its plus and emoji, and the filled button beside it stand. */
    private data class Parts(val box: Rect, val words: Rect, val plus: Rect, val emoji: Rect, val main: Rect) {
        val all get() = listOf("box" to box, "words" to words, "plus" to plus, "emoji" to emoji, "filled button" to main)
    }

    private fun parts() = Parts(
        box = at(hasTestTag("composer-box")),
        words = at(hasTestTag("composer")),
        plus = at(hasContentDescription(t("Attach"))),
        emoji = at(hasContentDescription("Emoji")),
        // The filled button at the end: the microphone with nothing written, else "Send".
        main = at(hasContentDescription(t("Send")) or hasContentDescription(t("Record a voice message"))),
    )

    /** The parts once they stand still. */
    private fun settled(): Parts = atRest("the box and its buttons at rest") { parts() }

    /**
     * The plus and the emoji inside the box at its foot, at its start and its end, the words
     * between them; the filled button outside it, right of it, at its foot. (A button is found
     * where its circle of 40 is drawn, in the middle of its 48: 4 in from the box's edge and 4
     * up from its foot, as on the web.)
     */
    private fun inPlace(what: String): Parts {
        val now = settled()
        val (box, words, plus, emoji, main) = now
        assertTrue("$what: the plus $plus at the box's start $box", abs(plus.left - box.left - 4 * dp) <= 1)
        assertTrue("$what: the emoji $emoji at the box's end $box", abs(box.right - emoji.right - 4 * dp) <= 1)
        for ((name, button) in listOf("plus" to plus, "emoji" to emoji, "filled button" to main)) {
            assertTrue("$what: the $name $button at the box's foot $box", abs(box.bottom - button.bottom - 4 * dp) <= 1)
        }
        assertTrue("$what: the words $words after the plus $plus", words.left >= plus.right - 1)
        assertTrue("$what: the words $words before the emoji $emoji", words.right <= emoji.left + 1)
        assertTrue("$what: the filled button $main outside the box $box, right of it", main.left >= box.right - 1)
        return now
    }

    /** Nothing has moved sideways, and the box's foot stands where it stood. */
    private fun sideways(what: String, now: Parts, was: Parts) {
        for ((pair, before) in now.all.zip(was.all)) {
            val (name, rect) = pair
            assertTrue("$what: the $name $rect where it stood, ${before.second}", abs(rect.left - before.second.left) <= 1 && abs(rect.right - before.second.right) <= 1)
        }
        assertTrue("$what: the box's foot ${now.box} where it stood, ${was.box}", abs(now.box.bottom - was.box.bottom) <= 1)
    }

    /** The colour of the box's ground: in its middle, 4 under its top, over the words' line. */
    private fun ground(): Int {
        val image = app.onNodeWithTag("composer-box").captureToImage().asAndroidBitmap()
        return image.getPixel(image.width / 2, (4 * dp).toInt())
    }

    @Test
    fun theBoxOnlyGrowsTallerItsPlusAndEmojiInsideItAtItsFoot() {
        register("lou$run", "lou-secret-1")
        signIn("lou$run", "lou-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val name = "Long letters $run"
        runBlocking { account.everyone().single().createRoom(name, emptyList(), false, null) }
        waitFor("the room in the list", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Empty: one line high (48), from the row's start (12 in) to the microphone. A filled
        // field, no edge: the conversation's surfaceContainerHigh, as InChatColours gives it.
        val empty = inPlace("empty")
        assertTrue("the box ${empty.box} from the row's start", abs(empty.box.left - 12 * dp) <= 1)
        assertTrue("the box ${empty.box} 48 high", abs(empty.box.height - 48 * dp) <= 1)
        assertTrue(
            "the microphone in the filled button's place",
            app.onAllNodes(hasContentDescription(t("Record a voice message"))).fetchSemanticsNodes().isNotEmpty(),
        )
        val night = app.activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK ==
            Configuration.UI_MODE_NIGHT_YES
        val filled = (if (night) Color(0xFF242424) else Color(0xFFECECEC)).toArgb()
        assertEquals("the box's ground", filled, ground())

        app.onNodeWithTag("composer").performClick()
        keyboardSettled()
        app.onNodeWithTag("composer").performTextReplacement("the kiln is at 800 degrees")
        send()
        waitFor("the message", hasText("the kiln is at 800 degrees"))
        app.onNodeWithTag("composer").performTextReplacement("A line that fits.")
        val one = inPlace("one line")
        assertTrue("\"Send\" at the end", app.onAllNodes(hasContentDescription(t("Send"))).fetchSemanticsNodes().isNotEmpty())
        assertEquals("the box's ground, written in", filled, ground())
        shotInEach("composer-one-line")

        // Four lines: the box only taller, upwards, by three lines; the buttons at its foot.
        app.onNodeWithTag("composer").performTextReplacement("Four lines:\nthe kiln,\nthe cobalt,\nthe shelf.")
        val four = inPlace("four lines")
        sideways("four lines", four, one)
        assertTrue("four lines ${four.box} taller than one ${one.box}", four.box.height >= one.box.height + 3 * 20 * dp)
        shotInEach("composer-four-lines")

        // A long message that wraps: the same.
        app.onNodeWithTag("composer").performTextReplacement(
            "The kiln went up to cone 6 overnight and the cobalt came out a deep even blue, " +
                "with none of the crawling we had on the last batch; the shelf on the left " +
                "still runs a little cooler than the rest.",
        )
        sideways("a long message", inPlace("a long message"), one)

        // Longer than the box holds: as high as five lines, no higher (the words scroll in it),
        // and the buttons at its foot.
        app.onNodeWithTag("composer").performTextReplacement((1..12).joinToString("\n") { "line $it" })
        val most = inPlace("twelve lines")
        sideways("twelve lines", most, one)
        val line = (four.box.height - one.box.height) / 3
        assertTrue("twelve lines ${most.box}: one line more than four, ${four.box}", abs(most.box.height - four.box.height - line) <= 2)

        // Cleared: one line again, the microphone in the filled button's place.
        app.onNodeWithTag("composer").performTextReplacement("")
        val cleared = inPlace("cleared")
        // (Against one line, both with the box in use: the keyboard's room under the row has
        // moved it up since it stood empty.)
        sideways("cleared", cleared, one)
        assertTrue("one line high again: ${cleared.box}", abs(cleared.box.height - 48 * dp) <= 1)
        assertTrue(
            "the microphone in the filled button's place",
            app.onAllNodes(hasContentDescription(t("Record a voice message"))).fetchSemanticsNodes().isNotEmpty(),
        )

        // An answer: its card at the top of the box, across it, 8 in from its edge; the plus,
        // the words and the emoji under it, where they were.
        app.onNode(hasText("the kiln is at 800 degrees")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Reply")))
        app.onNodeWithText(t("Reply")).performClick()
        waitUntil("the card of the answer") {
            app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        app.onNodeWithTag("composer").performTextReplacement("A line that fits.")
        val answering = inPlace("answering")
        sideways("answering", answering, one)
        val card = at(hasTestTag("draft-card"), unmerged = true)
        assertTrue("the card $card in the box ${answering.box}", card.top >= answering.box.top + 8 * dp - 1 && card.left >= answering.box.left + 8 * dp - 1)
        for ((what, part) in listOf("words" to answering.words, "plus" to answering.plus, "emoji" to answering.emoji)) {
            assertTrue("the $what $part under the card $card", part.top >= card.bottom - 1)
        }
        shotInEach("composer-reply")
    }

    /** How high the picker under the box stands, once it stands still. */
    private fun pickerHeight(): Float = atRest("the picker at rest") {
        app.onAllNodes(hasTestTag("picker")).fetchSemanticsNodes().firstOrNull()?.boundsInWindow?.height
    } ?: throw AssertionError("the picker gone")

    /**
     * The picker under the box (Stickers.kt, PickerSize.kt) opens tall: as tall as the
     * keyboard was, and at least 45% of the window, as the keyboard's own GIF panel is. The handle on its top edge drags it taller, the box staying in sight
     * and a strip of the conversation; let go, it rests there, and the next picker opens as
     * tall. Its actions for a screen reader make it smaller and larger again. With
     * `-e smaltinoShots 1`, as it opens and dragged taller, in light, dark and black
     * (`picker-open-…`, `picker-high-…`).
     */
    @Test
    fun thePickerOpensTallAndKeepsTheHeightItIsDraggedTo() {
        register("pia$run", "pia-secret-1")
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val name = "Tall picker $run"
        runBlocking { account.everyone().single().createRoom(name, emptyList(), false, null) }
        waitFor("the room in the list", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("composer").performClick()
        keyboardSettled()
        app.onNodeWithTag("composer").performTextReplacement("the glaze is ready")
        send()
        waitFor("the message", hasText("the glaze is ready"))
        // How high the keyboard stands over the navigation bar, where one comes up here (not
        // where the device has keys of its own): kept by the app once it has stood still for a
        // moment, and waited for here, not slept for.
        val keyboard = atRest("the keyboard at rest") {
            val insets = ViewCompat.getRootWindowInsets(app.activity.window.decorView)
            ((insets?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0) -
                (insets?.getInsets(WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0)).toFloat()
        }
        if (keyboard >= 160 * dp) {
            val kept = instrumentation.targetContext.getSharedPreferences("picker", Context.MODE_PRIVATE)
            waitUntil("the keyboard's height kept, $keyboard") { abs(kept.getFloat("keyboard", 0f) * dp - keyboard) <= 2 }
        }
        val window = app.activity.window.decorView.height.toFloat()

        touchUntil("the picker", hasContentDescription("Emoji"), hasTestTag("picker-handle"))
        // The picker takes the keyboard's place: measured once the keyboard has gone.
        waitUntil("the keyboard gone for the picker") { imeBottom() == 0 }
        val opened = pickerHeight()
        assertTrue("it opens $opened high, at least 45% of the window, $window", opened >= 0.45f * window - 2)
        if (keyboard >= 160 * dp) assertTrue("it opens $opened high, as the keyboard, $keyboard", opened >= keyboard - 2)
        // The conversation from under the room's bar to the picker's foot: a quarter of it in sight.
        val list = at(hasTestTag("messages"))
        val whole = at(hasTestTag("picker")).bottom - list.top
        assertTrue("a quarter of the conversation, $whole high, in sight: $list", list.height >= 0.25f * whole - 2)
        // (A change of look can put the picker away a moment later, the box taking the
        // keyboard: once all is still, the keyboard too, opened again, as tall as it was.)
        val shown = {
            repeat(3) {
                val there = atRest("all at rest after the change of look") {
                    app.onAllNodes(hasTestTag("picker-handle")).fetchSemanticsNodes().isNotEmpty()
                }
                if (!there) touchUntil("the picker again", hasContentDescription("Emoji"), hasTestTag("picker-handle"))
            }
            pickerHeight()
            Unit
        }
        shotInEach("picker-open", shown)
        assertEquals("as tall after the looks", opened, pickerHeight(), 2f)

        // Dragged up by its handle: taller, the box and a strip of the conversation in sight.
        app.onNodeWithTag("picker-handle").performTouchInput {
            swipe(center, center - Offset(0f, 0.3f * window), durationMillis = 600)
        }
        val high = pickerHeight()
        assertTrue("dragged up, $high taller than $opened", high > opened + 0.1f * window)
        val box = at(hasTestTag("composer-box"))
        val picker = at(hasTestTag("picker"))
        assertTrue("the box $box over the picker $picker", box.bottom <= picker.top + 1)
        assertTrue("a strip of the conversation ${at(hasTestTag("messages"))} in sight", at(hasTestTag("messages")).height >= 40 * dp)
        shotInEach("picker-high", shown)
        assertEquals("as tall after the looks", high, pickerHeight(), 2f)

        // Put away with "back", and opened again: as tall as it was left.
        back()
        waitUntil("the picker gone") { app.onAllNodes(hasTestTag("picker")).fetchSemanticsNodes().isEmpty() }
        touchUntil("the picker again", hasContentDescription("Emoji"), hasTestTag("picker-handle"))
        assertEquals("opened again as tall", high, pickerHeight(), 2f)

        // For whoever cannot drag: smaller, back to as it opens, and larger again.
        val handle = app.onNodeWithTag("picker-handle").fetchSemanticsNode()
        assertEquals("the handle's name", listOf(t("Resize")), handle.config[SemanticsProperties.ContentDescription])
        fun act(label: String) {
            val actions = app.onNodeWithTag("picker-handle").fetchSemanticsNode().config[SemanticsActions.CustomActions]
            val action = actions.firstOrNull { it.label == t(label) } ?: throw AssertionError("no “$label” among ${actions.map { it.label }}")
            app.runOnUiThread { action.action() }
        }
        act("Smaller")
        assertEquals("smaller: as it opens", opened, pickerHeight(), 2f)
        act("Smaller")
        val low = pickerHeight()
        assertTrue("smaller again: $low lower than $opened, at least 30% of the window", low < opened - 1 && low >= 0.3f * window - 2)
        act("Larger")
        assertEquals("larger: as it opens", opened, pickerHeight(), 2f)

        // The keyboard is not there to take anything away: a key in the picker does, an emoji
        // of several characters whole.
        app.onNodeWithTag("composer").performTextReplacement("cone 10 👩🏽‍🎨")
        touchUntil("the picker's own key", hasContentDescription("Emoji"), hasTestTag("erase"))
        app.onNodeWithTag("erase").performClick()
        waitFor("the emoji gone, and nothing else", hasTestTag("composer") and hasText("cone 10 "))
        app.onNodeWithTag("erase").performClick()
        app.onNodeWithTag("erase").performClick()
        waitFor("a character at a time", hasTestTag("composer") and hasText("cone 1"))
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

    /** Up to where the account has read the room when it last left it, as the server keeps it. */
    private fun leftAt(token: String, room: String): String? {
        val me = JSONObject(send("GET", "/_matrix/client/v3/account/whoami", "", token)).getString("user_id")
        return runCatching {
            JSONObject(send("GET", "/_matrix/client/v3/user/${path(me)}/rooms/${path(room)}/account_data/m.fully_read", "", token))
                .getString("event_id")
        }.getOrNull()
    }

    /**
     * The words a message is corrected to, where that cannot be done after all (it was deleted
     * meanwhile, on another device): neither they nor what was being written before are lost.
     */
    @Test
    fun aCorrectionThatCannotBeSentIsThereToSendAgain() {
        register("cleo$run", "cleo-secret-1")
        val token = token("cleo$run", "cleo-secret-1")
        signIn("cleo$run", "cleo-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val name = "Firing log $run"
        val room = runBlocking { account.everyone().single().createRoom(name, emptyList(), false, null) }
        val first = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", "fire at 1180"),
                token,
            ),
        ).getString("event_id")
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the message", hasText("fire at 1180"))
        app.onNodeWithTag("composer").performTextReplacement("a line half written")
        val editing = hasContentDescription(t("Editing your message"))
        app.onNode(hasText("fire at 1180")).performTouchInput { longClick() }
        waitFor("what can be done with one's own message", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the card that says what is corrected", editing)
        waitFor("its words in the box", hasTestTag("composer") and hasText("fire at 1180"))
        app.onNodeWithTag("composer").performTextReplacement("fire at 1220")
        send("PUT", "/_matrix/client/v3/rooms/${path(room)}/redact/${path(first)}/${UUID.randomUUID()}", JSONObject(), token)
        waitUntil("the message deleted here too") { app.onAllNodes(hasText("fire at 1180")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Save")).performClick()
        // The message is corrected again, with the new words.
        waitFor("the new words, back", hasTestTag("composer") and hasText("fire at 1220"))
        waitFor("corrected again", editing)
        shot("correction-back")
        // Given up, what was written before is back.
        app.onNode(hasContentDescription(t("Cancel"))).performClick()
        waitFor("what was being written", hasTestTag("composer") and hasText("a line half written"))
        assertTrue("nothing corrected any more", app.onAllNodes(editing).fetchSemanticsNodes().isEmpty())
    }

    /**
     * Even at the highest stop of the picker under the box, a strip of the messages stays in
     * sight below the way up to what is new, which floats over their top, with room for the
     * latest message and the line under it of who has read it (as on the web and iOS: before,
     * the strip was measured from under the room's bar, and the way up covered all of it);
     * dragged up from where it opens, the picker keeps the latest in sight above the box; put
     * away, the latest is back where it was.
     */
    @Test
    fun theTallestPickerLeavesTheLatestMessageInSightBelowTheWayUp() {
        register("lio$run", "lio-secret-1")
        val tes = register("tes$run", "tes-secret-1")
        val lioToken = token("lio$run", "lio-secret-1")
        val tesToken = token("tes$run", "tes-secret-1")
        signIn("lio$run", "lio-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val name = "Tiles $run"
        val room = runBlocking { account.everyone().single().createRoom(name, listOf(tes), false, null) }
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), tesToken)
        fun says(text: String): String = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                tesToken,
            ),
        ).getString("event_id")

        // She reads the first message and goes back to the list; forty come; she opens the
        // conversation again, at the latest, with the way up to what is new over it.
        val read = says("The first tiles")
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the first message", hasText("The first tiles"))
        back()
        waitFor("the list", hasText(name))
        waitUntil("where she left, at the server") { leftAt(lioToken, room) == read }
        for (n in 1..40) says("Tile $n is blue")
        waitFor("what came, in the list", hasText("Tile 40 is blue", substring = true))
        app.onNodeWithText(name).performClick()
        waitFor("the latest", hasText("Tile 40 is blue"))
        waitFor("the way to what is new", hasTestTag("jump-unread"))

        // Where they all stand: the way up, the latest message, the box, the picker.
        data class Edges(val jump: Rect?, val latest: Rect?, val box: Rect?, val messages: Rect?, val picker: Rect?)
        fun edges(): Edges {
            fun one(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().firstOrNull()?.boundsInWindow
            return Edges(one(hasTestTag("jump-unread")), one(hasText("Tile 40 is blue")), one(hasTestTag("composer-box")), one(hasTestTag("messages")), one(hasTestTag("picker")))
        }
        fun resting(): Edges = atRest("all at rest") { edges() }
        // The latest wholly in sight: under the way up (and the 48dp a touch on it takes),
        // over the box, within the messages.
        fun inSight(what: String, at: Edges): Float {
            val jump = at.jump ?: throw AssertionError("$what: the way up gone, $at")
            val latest = at.latest ?: throw AssertionError("$what: no latest message, $at")
            val box = at.box ?: throw AssertionError("$what: no box, $at")
            val messages = at.messages ?: throw AssertionError("$what: no messages, $at")
            val edge = jump.bottom + maxOf(0f, 48 * dp - jump.height) / 2
            assertTrue("$what: the latest under the way up, $at", latest.top >= edge - 1)
            assertTrue("$what: the latest over the box, $at", latest.bottom <= box.top + 1)
            assertTrue("$what: the latest within the messages, $at", latest.bottom <= messages.bottom + 1)
            return edge
        }
        val before = resting()
        inSight("before the picker", before)

        touchUntil("the picker", hasContentDescription("Emoji"), hasTestTag("picker-handle"))
        waitUntil("the keyboard gone for the picker") { imeBottom() == 0 }
        val opened = resting()
        inSight("as it opens", opened)
        // Dragged up by its handle, in steps, to its highest stop: the latest in sight at every step.
        val window = app.activity.window.decorView.height.toFloat()
        app.onNodeWithTag("picker-handle").performTouchInput { down(center) }
        for (step in 1..12) {
            app.onNodeWithTag("picker-handle").performTouchInput { moveBy(Offset(0f, -0.4f * window / 12)) }
            app.waitForIdle()
            inSight("dragged, step $step", edges())
        }
        // Let go after a pause in the gesture's own time, not a flick.
        app.onNodeWithTag("picker-handle").performTouchInput {
            moveBy(Offset.Zero, delayMillis = 300)
            up()
        }
        val high = resting()
        assertTrue("dragged up from where it opened to the highest stop: $opened, $high", opened.picker!!.top - high.picker!!.top > 0.1f * window)
        val edge = inSight("at the highest", high)
        // A strip for the messages under the way up: as much as the picker keeps at its
        // highest (48dp), with the line under the latest of who has read it (24dp) besides.
        assertTrue("a strip for the messages: $high", high.box!!.top - edge >= (48 + 24) * dp - 1)

        // Put away: the latest back where it was, the box too.
        back()
        waitUntil("the picker gone") { app.onAllNodes(hasTestTag("picker")).fetchSemanticsNodes().isEmpty() }
        val after = resting()
        inSight("put away", after)
        assertEquals("the latest back where it was: $before, $after", before.latest!!.top, after.latest!!.top, 1.5f * dp)
        assertEquals("the box back where it was", before.box!!.top, after.box!!.top, 1f)
    }

    /**
     * At the end of a conversation the latest message stays whole above the box while the box
     * grows, a line at a time and with an answer's card over the words, and shrinks again: as
     * far above the box as before, the conversation at its end. A message of several lines,
     * sent, ends whole above the box, which is one line high again. Scrolled up, the box
     * growing does not take the reader to the end, and what is read stays where it is (it once
     * moved up with the box, the list keeping its foot). As the web's test of the same, where
     * typed lines once hid the latest messages behind the box (a report from the owner,
     * December 2026).
     */
    @Test
    fun theLatestMessageStaysAboveTheBoxAsItGrowsAndShrinks() {
        register("lea$run", "lea-secret-1")
        val tem = register("tem$run", "tem-secret-1")
        val temToken = token("tem$run", "tem-secret-1")
        signIn("lea$run", "lea-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val name = "Glaze book $run"
        val room = runBlocking { account.everyone().single().createRoom(name, listOf(tem), false, null) }
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), temToken)
        fun says(text: String) {
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                temToken,
            )
        }
        for (n in 1..30) says("Glaze test $n: the cobalt held at cone 6.")
        val latestWords = "The last tiles came out of the kiln this morning. The cobalt on the rims ran a little, " +
            "but the shelf held, and the new clay took the glaze evenly."
        says(latestWords)
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the latest", hasText(latestWords))
        waitFor("the one before it", hasText("Glaze test 30: the cobalt held at cone 6."))

        // Where the latest message, the box and the messages stand.
        data class Edges(val latest: Rect?, val box: Rect?, val messages: Rect?)
        fun one(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().firstOrNull()?.boundsInWindow
        fun resting(latest: SemanticsMatcher = hasText(latestWords)): Edges =
            atRest("all at rest") { Edges(one(latest), one(hasTestTag("composer-box")), one(hasTestTag("messages"))) }
        // The latest whole over the box, within the messages; how far over the box it stands.
        fun over(what: String, at: Edges): Float {
            val latest = at.latest ?: throw AssertionError("$what: the latest not in sight, $at")
            val box = at.box ?: throw AssertionError("$what: no box, $at")
            val messages = at.messages ?: throw AssertionError("$what: no messages, $at")
            assertTrue("$what: the latest over the box, $at", latest.bottom <= box.top + 1)
            assertTrue("$what: the latest within the messages, $at", latest.top >= messages.top - 1 && latest.bottom <= messages.bottom + 1)
            return box.top - latest.bottom
        }

        // A line at a time, the box taller with each (up to the most it grows to), then more
        // words on the last line: the latest as far over the box as with one line.
        app.onNodeWithTag("composer").performClick()
        keyboardSettled()
        val lines = mutableListOf("Firing notes, line 1")
        app.onNodeWithTag("composer").performTextReplacement(lines.joinToString("\n"))
        val oneLine = resting()
        val start = over("one line", oneLine)
        fun atEnd(what: String) {
            val now = resting()
            assertEquals("$what: the latest as far over the box as with one line, $now", start, over(what, now), 1.5f * dp)
        }
        for (n in 2..7) {
            lines += "Firing notes, line $n"
            app.onNodeWithTag("composer").performTextReplacement(lines.joinToString("\n"))
            atEnd("$n lines")
        }
        app.onNodeWithTag("composer").performTextInput(" and the shelf")
        atEnd("more words on the seventh line")
        assertTrue("the box grew: ${resting().box}, ${oneLine.box}", resting().box!!.height >= oneLine.box!!.height + 3 * 20 * dp)

        // An answer's card over the words; then fewer lines under it; then no answer.
        app.onNode(hasText("Glaze test 30: the cobalt held at cone 6.")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Reply")))
        app.onNodeWithText(t("Reply")).performClick()
        waitUntil("the card of the answer") {
            app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        app.onNodeWithTag("composer").performTextReplacement(lines.joinToString("\n"))
        atEnd("answering, seven lines")
        app.onNodeWithTag("composer").performTextReplacement(lines.first())
        atEnd("answering, one line")
        app.onNodeWithContentDescription(t("Cancel")).performClick()
        waitUntil("the card gone") {
            app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty()
        }
        atEnd("no longer answering")

        // Four lines sent: the box one line high again, the message whole over it.
        app.onNodeWithTag("composer").performTextReplacement("Sent notes:\nthe kiln,\nthe cobalt,\nthe shelf.")
        atEnd("four lines")
        send()
        val sent = hasText("Sent notes:", substring = true)
        waitFor("what was sent", sent)
        val gone = resting(sent)
        over("sent", gone)
        assertTrue("one line high again: ${gone.box}", abs(gone.box!!.height - 48 * dp) <= 1)

        // Scrolled up: a message in the middle of what is in sight stays where it is as the box
        // grows, and what was sent stays out of sight.
        app.onNodeWithTag("messages").performTouchInput { swipeDown(startY = top + height * 0.2f, endY = bottom - height * 0.2f) }
        app.onNodeWithTag("composer").performClick()
        keyboardSettled()
        fun inSight(): List<Pair<String, Rect>> {
            val messages = one(hasTestTag("messages")) ?: return emptyList()
            return app.onAllNodes(hasText("Glaze test ", substring = true)).fetchSemanticsNodes()
                .mapNotNull { node ->
                    node.config.getOrNull(SemanticsProperties.Text)?.map { it.text }?.firstOrNull { it.startsWith("Glaze test ") }
                        ?.let { it to node.boundsInWindow }
                }
                .filter { (_, at) -> at.top >= messages.top && at.bottom <= messages.bottom }
        }
        val up = atRest("scrolled up, at rest") { Triple(inSight(), one(sent), one(hasTestTag("composer-box"))) }
        assertTrue("scrolled up: what was sent out of sight, ${up.second}", up.second == null)
        val middle = one(hasTestTag("messages"))!!.center.y
        val (held, was) = up.first.minByOrNull { (_, at) -> abs(at.center.y - middle) } ?: throw AssertionError("no message in sight, scrolled up")
        val boxWas = up.third!!
        app.onNodeWithTag("composer").performTextReplacement((1..7).joinToString("\n") { "Scrolled-up notes, line $it" })
        val after = atRest("scrolled up, the box grown") { Triple(one(hasText(held)), one(hasTestTag("composer-box")), one(sent)) }
        val now = after.first ?: throw AssertionError("scrolled up, the box grown: \"$held\" out of sight (was $was)")
        val grown = after.second!!.height - boxWas.height
        assertTrue("scrolled up: the box grew, ${after.second}, $boxWas", grown >= 3 * 20 * dp)
        assertTrue("scrolled up: \"$held\" in sight, $now", now.top >= one(hasTestTag("messages"))!!.top - 1)
        assertEquals("scrolled up: \"$held\" where it was, the box grown by $grown: $was, $now", was.top, now.top, 3f)
        assertTrue("scrolled up: not taken to the end, ${after.third}", after.third == null)
    }

    /**
     * Scrolled up and answering an older message near the top of what is in sight, a long answer
     * typed a line at a time: what is read stays where it is (that message, within a few pixels)
     * as the answer's card comes over the box, as the box grows with every line and shrinks
     * again, and as the card goes; and the conversation is never taken to its end. As on the
     * web and iOS. (Android's list, which keeps its foot, moved up with the card and with every
     * line, and once the message was pushed past the top it was brought back with a jump of the
     * whole view: a report from the owner, December 2026.)
     */
    @Test
    fun scrolledUpWhatIsReadStaysWhileALongAnswerIsTyped() {
        register("ivy$run", "ivy-secret-1")
        val bas = register("bas$run", "bas-secret-1")
        val basToken = token("bas$run", "bas-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val name = "Kiln diary $run"
        val room = runBlocking { account.everyone().single().createRoom(name, listOf(bas), false, null) }
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), basToken)
        fun says(text: String) {
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                basToken,
            )
        }
        for (n in 1..40) says("Kiln diary $n: the shelf held at cone 6.")
        val latestWords = "The kiln is cooling now; we open it tomorrow morning."
        says(latestWords)
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the latest", hasText(latestWords))
        waitFor("the one before it", hasText("Kiln diary 40: the shelf held at cone 6."))

        fun one(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().firstOrNull()?.boundsInWindow
        // The messages wholly in sight, by their words, top first.
        fun inSight(): List<Pair<String, Rect>> {
            val messages = one(hasTestTag("messages")) ?: return emptyList()
            return app.onAllNodes(hasText("Kiln diary ", substring = true)).fetchSemanticsNodes()
                .mapNotNull { node ->
                    node.config.getOrNull(SemanticsProperties.Text)?.map { it.text }?.firstOrNull { it.startsWith("Kiln diary ") }
                        ?.let { it to node.boundsInWindow }
                }
                .filter { (_, at) -> at.top >= messages.top && at.bottom <= messages.bottom }
                .sortedBy { it.second.top }
        }
        // Where the latest is, if any of it is among the messages in sight.
        fun latestInSight(): Rect? {
            val messages = one(hasTestTag("messages")) ?: return null
            return one(hasText(latestWords))?.takeIf { it.bottom > messages.top && it.top < messages.bottom }
        }

        // Scrolled up by half the view at a time, slowly, until the latest is out of sight and the
        // way back to it is in the corner.
        for (swipes in 1..4) {
            app.onNodeWithTag("messages").performTouchInput {
                swipe(Offset(centerX, top + height * 0.25f), Offset(centerX, top + height * 0.75f), durationMillis = 1200)
            }
            val away = runCatching {
                app.waitUntil(2_000) { app.onAllNodes(hasTestTag("jump-latest")).fetchSemanticsNodes().isNotEmpty() }
            }
            if (away.isSuccess) break
        }
        waitFor("the way back to the latest", hasTestTag("jump-latest"))
        // The keyboard up, where there is one: its coming is not the box's growing.
        app.onNodeWithTag("composer").performClick()
        keyboardSettled()
        val up = atRest("scrolled up, at rest") { inSight() to latestInSight() }
        assertTrue("scrolled up: the latest out of sight, ${up.second}", up.second == null)
        assertTrue("scrolled up: messages in sight, ${up.first}", up.first.size >= 3)
        // The message answered is watched: the first one a little way under the top of what is in
        // sight (clear of the day that floats over the top for a moment), which the box growing
        // under a list that keeps its foot pushes past the top.
        val list = one(hasTestTag("messages"))!!
        val from = up.first.indexOfFirst { (_, at) -> at.top >= list.top + 100 * dp }
        assertTrue("scrolled up: a message under the top, ${up.first}", from >= 0)
        var (watched, was) = up.first[from]
        val answered = watched
        val keyboard = imeBottom()

        // Each step: where the watched message stands, and whether the latest is in sight.
        val steps = mutableListOf<String>()
        var wrong = false
        fun look(what: String) {
            val (at, latest) = atRest("$what, at rest") { one(hasText(watched)) to latestInSight() }
            val moved = at?.let { it.top - was.top }
            val box = one(hasTestTag("composer-box"))?.height
            steps += "$what: moved ${moved ?: "out of sight"}, box $box, the latest ${if (latest == null) "out of sight" else "in sight"}"
            if (moved == null || abs(moved) > 3f || latest != null) wrong = true
        }

        app.onNode(hasText(answered)).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Reply")))
        app.onNodeWithText(t("Reply")).performClick()
        waitUntil("the card of the answer") {
            app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        keyboardSettled()
        if (imeBottom() != keyboard) {
            // (A keyboard that came up again with the answer: from here on.)
            val again = atRest("the keyboard up again") { one(hasText(watched)) }
            if (again != null) was = again else watched = inSight().first().also { was = it.second }.first
            steps += "the keyboard came up again with the answer: from here on"
        } else {
            look("the card")
        }
        // Eight lines, one at a time, as they are typed.
        for (n in 1..8) {
            app.onNodeWithTag("composer").performTextInput((if (n == 1) "" else "\n") + "A long answer, line $n")
            look("$n lines")
        }
        // Back to one line, and the card gone.
        app.onNodeWithTag("composer").performTextReplacement("A long answer, line 1")
        look("back to one line")
        app.onNodeWithContentDescription(t("Cancel")).performClick()
        waitUntil("the card gone") {
            app.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty()
        }
        look("no longer answering")
        assertTrue("what is read stays where it is (\"$watched\" within 3 px), and the latest out of sight:\n" + steps.joinToString("\n"), !wrong)
    }
}
