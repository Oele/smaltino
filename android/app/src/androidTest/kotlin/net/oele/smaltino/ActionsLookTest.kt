package net.oele.smaltino

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import java.util.concurrent.atomic.AtomicReference
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.PackUse
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.DarkColors
import net.oele.smaltino.ui.LightColors
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The rows of what can be done, drawn as the lists of people and rooms are (ListRow,
 * SectionHeader): the sheet of a room in the list and its head, the sheet of the "+", the
 * sheet of what can be done with a message, someone's menu beside a message, the room's
 * info and its pages of files and threads, and the closer look at someone. Each row is as
 * tall as its kind is, its drawing in line with the others and its words where a drawing of
 * 24 leaves them; what cannot be undone, or takes someone out, is in the error colour, on a
 * menu as on a page.
 *
 * And the buttons around them (design step 6): the closer look at someone has a dialog's
 * corners and its Close at its end, and each question it asks (report, remove, ban) has the
 * way out first and its answer last at the line's end, in red words and not a red button; the
 * cell for more reactions, the search's chips and the sticker pack have drawings where they had
 * characters (⋯, ▾, ✓, +), and "Jump to first unread" an arrow drawn before its words. With
 * `-e smaltinoShots 1` each is kept as a picture (`actions-…`).
 */
@RunWith(AndroidJUnit4::class)
class ActionsLookTest : AppTest() {
    /** A small picture: a square of one colour. */
    private fun square(red: Int, green: Int, blue: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.rgb(red, green, blue)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Return the handle to its opening position before testing dismissal with Back. */
    private fun closeSheet() {
        val handle = SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss) and SemanticsMatcher.keyIsDefined(SemanticsActions.Collapse)
        if (app.onAllNodes(handle).fetchSemanticsNodes().isNotEmpty()) {
            app.onNode(handle).performSemanticsAction(SemanticsActions.Collapse)
        }
        back()
    }

    /** A picture of the screen once what moves has come to rest. */
    private fun still(name: String) {
        app.waitForIdle()
        Thread.sleep(800)
        shot("actions-$name")
    }

    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /** That the row `row` finds is as tall as its kind of row is (ListRow.kt; Material's menu items). */
    private fun row(what: String, row: SemanticsMatcher, high: Int) {
        val bounds = app.onAllNodes(row).onFirst().fetchSemanticsNode().boundsInWindow
        assertTrue("$what is ${bounds.height / dp} dp high, not $high", abs(bounds.height / dp - high) < 1f)
    }

    /** Where the words `text` begin, in dp from the edge of their window (or of what `edge` finds). */
    private fun begins(text: SemanticsMatcher, edge: SemanticsMatcher? = null): Float {
        val at = app.onAllNodes(text, useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow.left
        val from = edge?.let { app.onAllNodes(it, useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow.left } ?: 0f
        return (at - from) / dp
    }

    /** That the words `text` begin `at` dp from the edge of their window, or of what `edge` finds. */
    private fun words(what: String, text: SemanticsMatcher, at: Float, edge: SemanticsMatcher? = null) {
        val found = begins(text, edge)
        assertTrue("$what: its words at $found dp, not $at", abs(found - at) < 1f)
    }

    private fun words(what: String, text: String, at: Float, edge: SemanticsMatcher? = null) = words(what, hasText(t(text)), at, edge)

    /** That the words of each of `texts` begin where those of the first do. */
    private fun inLine(what: String, texts: List<SemanticsMatcher>) {
        val lefts = texts.map { begins(it) }
        assertTrue("$what: words at $lefts dp", lefts.all { abs(it - lefts.first()) < 1f })
    }

    /** The colour the words `text` are written in, as laid out. */
    private fun colourOf(text: SemanticsMatcher): Color {
        val laid = mutableListOf<TextLayoutResult>()
        app.onAllNodes(text, useUnmergedTree = true).onFirst().fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first().layoutInput.style.color
    }

    /** The error colours of the themes (light, dark; black has dark's). */
    private val errors = setOf(LightColors.error, DarkColors.error)

    /** That `text` is in the error colour: it cannot be undone, or takes someone out. */
    private fun danger(what: String, text: SemanticsMatcher) {
        val colour = colourOf(text)
        assertTrue("$what in $colour, not the error colour", colour in errors)
    }

    private val look by lazy { ButtonLook(app, dp) }

    /** No text on the screen has `glyph` in it, where a drawing took its place. */
    private fun noGlyph(what: String, glyph: String) {
        val found = app.onAllNodes(hasText(glyph, substring = true), useUnmergedTree = true).fetchSemanticsNodes()
        assertTrue("$what: \"$glyph\" still written", found.isEmpty())
    }

    /** That the drawing tagged `tag` is there, `size` dp square. */
    private fun drawn(what: String, tag: String, size: Float) {
        val (width, height) = look.size(hasTestTag(tag))
        assertTrue("$what: a drawing of $width by $height dp, not $size", abs(width - size) < 1f && abs(height - size) < 1f)
    }

    /** That `text` is not in the error colour. */
    private fun plain(what: String, text: SemanticsMatcher) {
        val colour = colourOf(text)
        assertTrue("$what in the error colour", colour !in errors)
    }

    private fun token(client: Client): String = JSONObject(client.session()).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private var said = 0

    /** A message in `room` as whoever `token` is, in the thread under `under` if given; its event's ID. */
    private fun say(token: String, room: String, text: String, under: String? = null): String {
        val body = JSONObject().put("msgtype", "m.text").put("body", text)
        if (under != null) {
            body.put(
                "m.relates_to",
                JSONObject().put("rel_type", "m.thread").put("event_id", under).put("is_falling_back", true)
                    .put("m.in_reply_to", JSONObject().put("event_id", under)),
            )
        }
        val answer = send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/actions-$run-${said++}", body, token)
        return JSONObject(answer).getString("event_id")
    }

    private fun menuShown() = app.onAllNodes(hasTestTag("person-menu-about")).fetchSemanticsNodes().isNotEmpty()

    /** Presses `on` long until someone's menu shows: a long press now and then gets lost in a loaded emulator. */
    private fun holdUntilMenu(what: String, on: SemanticsMatcher) {
        repeat(3) {
            if (!menuShown()) app.onAllNodes(on).onFirst().performTouchInput { longClick() }
            try {
                app.waitUntil(8_000) { menuShown() }
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor(what, hasTestTag("person-menu-about"))
    }

    /**
     * "Not now" to notifications, touched below so that the question is not in the pictures,
     * is kept for the app, not for the account, until its data is cleared, which is not between
     * tests: taken back after this one (the notifier's choice, `notify` in its preferences), or
     * NotifyTest and the missed call in CallsTest, which come after it, find notifications
     * turned off. (The picker's tab, kept the same way, is put back before every test: AppTest.)
     */
    @After
    fun notificationsUndecided() {
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit().remove("notify").apply()
    }

    @Test
    fun everyRowOfWhatCanBeDone() {
        register("pia$run", "pia-secret-1")
        val ada = register("ada$run", "ada-secret-1")
        val adas = peer("ada$run", "ada-secret-1")
        runBlocking {
            adas.setDisplayName("Ada Vermeer")
            adas.setAvatar("image/png", square(0, 71, 171))
        }
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        // Hers, with ada in it, whom she may take out and ban; and one to forward to.
        val kiln = runBlocking { mine.createRoom("Kiln club", listOf(ada), false, null) }
        runBlocking {
            mine.createRoom("Notes", emptyList(), false, null)
            adas.joinRoom(kiln)
        }
        // A file in it, a thread, and what ada said last.
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val talk = runBlocking {
            mine.openTimeline(
                kiln,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        runBlocking { talk.sendFile(Attachment("glaze.png", "image/png", square(190, 80, 30), 96u, 96u, null, null, null, null)) }
        // Her room's own stickers, which she offers in every room.
        runBlocking {
            mine.addToPack(kiln, "", "cone", square(240, 200, 60), PackUse.STICKER)
            mine.setPackEverywhere(kiln, "", true)
        }
        // (With the server before ada says anything: it is sent after its upload, and what ada
        // says is to be the last word in the room.)
        waitUntil("the file at the server") {
            seen.get().filterIsInstance<TimelineItem.Event>().any { it.body is EventBody.Media && it.eventId != null }
        }
        val adaToken = token(adas)
        val root = say(adaToken, kiln, "Glaze test on Friday")
        say(adaToken, kiln, "I will bring the cones", under = root)
        say(adaToken, kiln, "The kiln is at 1200 degrees")
        waitFor("the room", hasText("Kiln club"))
        // (Notifications not asked about now: the question would stand above the list in each
        // picture. A band: folded away before the pictures begin.)
        if (app.onAllNodes(hasText(t("Not now"))).fetchSemanticsNodes().isNotEmpty()) {
            app.onNodeWithText(t("Not now")).performClick()
            waitUntil("the offer put away") { app.onAllNodes(hasTestTag("notify-offer")).fetchSemanticsNodes().isEmpty() }
        }

        // The room's sheet, from the list: its head, what can be done, how much is heard of it.
        waitFor("what ada said last", hasText("Ada Vermeer: The kiln is at 1200 degrees"))
        app.onNode(hasText("Kiln club")).performTouchInput { longClick() }
        waitFor("what can be done about the room", hasText(t("Notifications")))
        waitFor("how much is heard of it", hasText(t("All messages")))
        // (Marked once the room has said it: for the picture, not a check.)
        try {
            app.waitUntil(10_000) { app.onAllNodes(isSelected() and hasTestTag("hear-default")).fetchSemanticsNodes().isNotEmpty() }
        } catch (_: ComposeTimeoutException) {
        }
        expandSheet()
        still("room-menu")
        if (checking) {
            // The head as a row of one line with the room's picture; each thing to do a row of
            // one line with its drawing 16 from the edge and its words 16 after it, the choices
            // as well (their mark where the drawings are), the header in line with the drawings.
            row("the sheet's head", hasTestTag("room-menu-head"), 56)
            words("the sheet's head", hasText("Kiln club") and hasAnyAncestor(hasTestTag("room-menu-head")), 72f)
            row("the default", hasTestTag("hear-default"), 56)
            words("the default", hasText(t("Default ({mode})", "mode" to t("All messages"))), 56f)
            for (action in listOf("Add to favourites", "Mark as low priority", "Mark as read", "All messages", "Mute", "Report room", "Leave room")) {
                app.onNodeWithText(t(action)).performScrollTo()
                row(action, hasText(t(action)), 56)
                words(action, action, 56f)
                when (action) {
                    "Add to favourites" -> plain("a favourite", hasText(t(action)))
                    "Report room" -> danger("reporting the room", hasText(t(action)))
                    "Leave room" -> danger("leaving", hasText(t(action)))
                }
            }
            app.onNodeWithText(t("Notifications")).performScrollTo()
            words("the header over the choices", "Notifications", 16f)
        }
        closeSheet()
        waitUntil("the room's sheet gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }

        // What the "+" starts.
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-person"))
        expandSheet()
        still("new")
        if (checking) {
            for (kind in listOf("person", "room", "space", "join")) row("starting $kind", hasTestTag("start-$kind"), 56)
            words("a conversation with someone", "Chat with someone", 56f)
            words("joining", "Join a room", 56f)
            words("inviting to the app", "Invite people to Smaltino", 56f)
        }
        closeSheet()
        waitUntil("the sheet of the + gone") { app.onAllNodes(hasTestTag("start-person")).fetchSemanticsNodes().isEmpty() }

        // What can be done with a message of ada's: all there is, as the room's admin.
        app.onNodeWithText("Kiln club").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("what ada said", hasText("The kiln is at 1200 degrees"))
        app.onNode(hasText("The kiln is at 1200 degrees")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Reply")))
        waitFor("which message it is about", hasTestTag("actions-about") and hasText("The kiln is at 1200 degrees"))
        waitFor("to the end of it", hasText(t("Delete")))
        expandSheet()
        still("message-actions")
        if (checking) {
            for (action in listOf("Reply", "Copy text", "Reply in thread", "Forward", "Report", "Delete")) {
                row(action, hasText(t(action)), 56)
                words(action, action, 56f)
            }
            danger("deleting", hasText(t("Delete")))
            danger("reporting", hasText(t("Report")))
            // More reactions: a cell as the emoji have, with the drawing of more in it.
            noGlyph("more reactions", "⋯")
            val more = app.onNode(hasContentDescription(t("More reactions"))).fetchSemanticsNode()
            assertTrue("more reactions written as text", more.config.getOrNull(SemanticsProperties.Text).isNullOrEmpty())
            drawn("more reactions", "more-reactions-drawing", 24f)
        }
        // The room's admin may report it, or delete it: what is told to the server alone is
        // never the reason that the room can read.
        app.onNodeWithText(t("Report")).performScrollTo().performClick()
        waitFor("the reason for reporting", hasTestTag("report-reason"))
        app.onNodeWithTag("report-reason").performTextReplacement("for the server only")
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the report gone") { app.onAllNodes(hasTestTag("report-reason")).fetchSemanticsNodes().isEmpty() }
        keyboardSettled()
        app.onNode(hasText("The kiln is at 1200 degrees")).performTouchInput { longClick() }
        waitFor("the offer to delete ada's message", hasText(t("Delete")))
        expandSheet()
        app.onNodeWithText(t("Delete")).performScrollTo().performClick()
        waitFor("the reason for deleting", hasTestTag("delete-reason"))
        val reason = app.onNodeWithTag("delete-reason").fetchSemanticsNode().config[SemanticsProperties.EditableText]
        assertTrue("the reason starts empty", reason.text.isEmpty())
        waitFor("who sees it", hasText(t("Others in the room can see the reason.")))
        still("delete-reason")
        if (checking) danger("confirming deletion", hasText(t("Delete")))
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasText(t("Delete"))).fetchSemanticsNodes().isEmpty() }
        waitFor("ada's message kept", hasText("The kiln is at 1200 degrees"))

        // The search's filters, each a chip with the drawing of what it opens at its end.
        app.onNodeWithContentDescription(t("Search")).performClick()
        waitFor("the search's filters", hasTestTag("search-from"))
        still("search-filters")
        if (checking) {
            noGlyph("the chips", "▾")
            val chips = listOf("search-from", "search-when", "search-kind").filter { app.onAllNodes(hasTestTag(it)).fetchSemanticsNodes().isNotEmpty() }
            for (chip in chips) {
                val marks = app.onAllNodes(hasTestTag("opens") and hasAnyAncestor(hasTestTag(chip)), useUnmergedTree = true).fetchSemanticsNodes()
                assertTrue("the chip $chip has ${marks.size} drawings of what it opens", marks.size == 1)
                val bounds = marks.single().boundsInWindow
                assertTrue("the chip $chip: its drawing ${bounds.width / dp} dp, not 18", abs(bounds.width / dp - 18f) < 1f)
            }
        }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))

        // Her stickers: the pack in every room with a tick before the words, a plus over "Add".
        val button = hasClickAction() and SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)
        val openPicker = button and hasContentDescription(t("Emoji"))
        val closePicker = button and hasContentDescription(t("Close emoji picker"))
        val emojiTab = hasTestTag("tab-Emoji") and hasContentDescription(t("Emoji")) and
            SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
        app.onNode(openPicker).assertIsEnabled()
        touchUntil("the picker's tabs", hasContentDescription("Emoji"), hasTestTag("tab-Stickers"))
        app.onNode(closePicker).assertIsEnabled().performClick()
        waitUntil("closed with the composer button") { app.onAllNodes(hasTestTag("picker")).fetchSemanticsNodes().isEmpty() }
        app.onNode(openPicker).assertIsEnabled()
        touchUntil("the picker again", openPicker, hasTestTag("tab-Stickers"))
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("the pack's sticker", hasTestTag("sticker"))
        app.onNode(openPicker).assertDoesNotExist()
        app.onNode(closePicker).assertIsEnabled()
        app.onNode(emojiTab).assertIsNotSelected()
        waitFor("the pack in every room", hasTestTag("pack-everywhere"))
        waitFor("the way to add one", hasTestTag("sticker-add"))
        Thread.sleep(1500)
        still("stickers")
        if (checking) {
            noGlyph("the sticker pack", "✓")
            noGlyph("the sticker pack", "+ ")
            assertTrue("in every room", app.onAllNodes(hasTestTag("pack-everywhere") and hasText(t("In every room"))).fetchSemanticsNodes().isNotEmpty())
            drawn("in every room", "pack-everywhere-drawing", 18f)
            assertTrue("adding one", app.onAllNodes(hasTestTag("sticker-add") and hasText(t("Add"))).fetchSemanticsNodes().isNotEmpty())
            drawn("adding one", "sticker-add-drawing", 24f)
            look.assertText("in every room", hasTestTag("pack-everywhere"))
        }
        // (Back on the emoji: the picker keeps its tab for the app, and the tests after this one
        // look for what the emoji tab holds.)
        app.onNodeWithTag("tab-Emoji").performClick()
        app.onNode(emojiTab).assertIsSelected()
        app.onNode(closePicker).assertIsEnabled()
        back()
        waitUntil("the picker gone") { app.onAllNodes(hasTestTag("tab-Stickers")).fetchSemanticsNodes().isEmpty() }
        app.onNode(openPicker).assertIsEnabled()
        app.onNode(closePicker).assertDoesNotExist()

        // Ada's menu, by her name over what she said: Material's menu, its words in line,
        // also those of her roles, and taking her out and banning her in the error colour.
        holdUntilMenu("ada's menu", hasText("Ada Vermeer"))
        waitFor("her roles", hasTestTag("person-menu-role-member"))
        waitFor("the way to ban her", hasTestTag("person-menu-ban"))
        still("person-menu")
        if (checking) {
            for (entry in listOf("about", "role-member", "remove", "ban", "report")) row("the menu's $entry", hasTestTag("person-menu-$entry"), 48)
            inLine("the menu's words", (listOf(t("About {name}", "name" to "Ada Vermeer")) + listOf("Member", "Moderator", "Remove from room", "Ban from room", "Report").map { t(it) }).map { hasText(it) })
            danger("taking her out, in the menu", hasText(t("Remove from room")))
            danger("banning her, in the menu", hasText(t("Ban from room")))
            danger("reporting her, in the menu", hasText(t("Report")))
        }
        back()
        waitUntil("her menu gone") { !menuShown() }

        // The room's info: the ways to its pages, and what can be done with it.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        waitFor("its people", hasText(t("People ({size})", "size" to 2)))
        still("room-info")
        if (checking) {
            for (page in listOf("people-row", "polls-row", "files-row", "threads-row", "room-settings", "room-roles")) row("the way to $page", hasTestTag(page), 56)
            words("the way to its people", t("People ({size})", "size" to 2), 56f)
            words("the way to its files", "Files", 56f)
        }
        // (All of it on one screen of a device such as the emulator; scrolled to the end where not.)
        app.onNodeWithTag("leave-room").performScrollTo()
        if (checking) {
            for (action in listOf("favourite-room", "export-room", "report-room", "leave-room")) row(action, hasTestTag(action), 56)
            words("keeping it among the favourites", "Favourite", 56f)
            words("exporting", "Export conversation", 56f)
            words("leaving", "Leave room", 56f)
            danger("leaving, on the page as in the sheet", hasText(t("Leave room")))
            plain("exporting", hasText(t("Export conversation")))
        }

        // Its files: each a row with its picture, and the way to its message at its end.
        app.onNodeWithTag("files-row").performScrollTo().performClick()
        waitFor("the file", hasText("glaze.png"))
        still("files")
        if (checking) {
            row("a file", hasTestTag("room-file"), 72)
            words("a file", "glaze.png", 88f)
            row("the way to its message", hasContentDescription(t("Show in conversation")), 40)
            val touched = app.onAllNodes(hasContentDescription(t("Show in conversation"))).onFirst().fetchSemanticsNode().touchBoundsInRoot
            assertTrue("the way to its message is touched ${touched.height / dp} dp high", touched.height > 47 * dp)
        }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room's info again", hasTestTag("threads-row"))

        // Its threads: each by who began it, what they said and how many answered.
        app.onNodeWithTag("threads-row").performScrollTo().performClick()
        waitFor("the thread", hasTestTag("room-thread") and hasText("Glaze test on Friday", substring = true))
        still("threads")
        if (checking) {
            // Three lines, as a row of three lines is (84), the words after ada's picture.
            row("a thread", hasTestTag("room-thread"), 84)
            words("a thread", hasText("Ada Vermeer") and hasAnyAncestor(hasTestTag("room-thread")), 72f)
        }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room's info again", hasTestTag("people-row"))

        // A closer look at ada, from the people: what can be done about her, as in her menu.
        app.onNodeWithTag("people-row").performScrollTo().performClick()
        waitFor("ada among the people", hasText("Ada Vermeer") and hasText(ada))
        app.onNode(hasText("Ada Vermeer") and hasText(ada)).performClick()
        waitFor("what can be done about her", hasText(t("Remove from room")))
        waitFor("to the end of it", hasText(t("Ban from room")))
        waitFor("the voice call button", hasTestTag("person-voice-call"))
        waitFor("the video call button", hasTestTag("person-video-call"))
        still("person")
        val inDialog = hasAnyAncestor(isDialog())
        if (checking) {
            // With the call buttons the last rows may start below the fold.
            app.onNodeWithTag("person-close").performScrollTo()
            app.waitForIdle()
            for (action in listOf("Slap", "Remove from room", "Ban from room", "Ignore", "Report")) {
                row(action, hasText(t(action)) and inDialog, 56)
                // The drawing where the dialog's padding ends (the row reaches out over it), the words 16 after.
                words(action, hasText(t(action)) and inDialog, 64f, isDialog())
            }
            danger("taking her out, on the page as in the menu", hasText(t("Remove from room")))
            danger("banning her, on the page as in the menu", hasText(t("Ban from room")))
            danger("reporting her", hasText(t("Report")) and inDialog)
        }
        // A dialog's corners (28), and its one answer, Close, at its end: in from the card's
        // edge by the card's padding (24).
        val card = SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, t("About {name}", "name" to "Ada Vermeer"))
        val lineEnd = { look.end(card) - 24f }
        if (checking) {
            look.assertDialogCorners("the closer look", card)
            val close = look.end(hasTestTag("person-close"))
            assertTrue("Close ends at $close dp, not at the dialog's end, ${lineEnd()}", abs(close - lineEnd()) < 1f)
            look.assertText("Close", hasText(t("Close")) and inDialog)
        }

        // Each question it asks in place: Cancel first, the answer last at the line's end, in
        // red words and not a red button.
        for ((name, row, answer) in listOf(
            Triple("report", hasTestTag("report-person"), "report-person-confirm"),
            Triple("remove", hasText(t("Remove from room")), "remove-person-confirm"),
            Triple("ban", hasText(t("Ban from room")), "ban-person-confirm"),
        )) {
            app.onNode(row and inDialog).performScrollTo().performClick()
            waitFor("the question to $name her", hasText(t("Cancel")) and inDialog)
            app.onNodeWithTag(answer).performScrollTo()
            still("person-$name")
            if (checking) {
                val answered = hasTestTag(answer)
                look.assertAnswers("the question to $name her", hasText(t("Cancel")) and inDialog, answered, lineEnd())
                danger("the answer to $name her", hasAnyAncestor(answered) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text))
                look.assertText("the answer to $name her", answered)
            }
            app.onNode(hasText(t("Cancel")) and inDialog).performClick()
            waitUntil("the question to $name her gone") { app.onAllNodes(hasText(t("Cancel")) and inDialog).fetchSemanticsNodes().isEmpty() }
        }
        app.onNodeWithText(t("Close")).performClick()
        waitUntil("the closer look gone") { app.onAllNodes(hasText(t("Remove from room"))).fetchSemanticsNodes().isEmpty() }

        // Back to the list; forty messages of ada's come while she is away, and the way up to
        // the first of them floats over the conversation as she opens it again.
        repeat(5) {
            if (app.onAllNodes(hasContentDescription(t("New chat, room or space"))).fetchSemanticsNodes().isEmpty()) back()
        }
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        for (n in 1..40) say(adaToken, kiln, "Firing log $n")
        waitFor("what came, in the list", hasText("Ada Vermeer: Firing log 40"))
        app.onNodeWithText("Kiln club").performClick()
        waitFor("the way to the first unread", hasTestTag("jump-unread"))
        still("jump-unread")
        if (checking) {
            noGlyph("jumping to the first unread", "↑")
            assertTrue("its words", app.onAllNodes(hasTestTag("jump-unread") and hasText(t("Jump to first unread"))).fetchSemanticsNodes().isNotEmpty())
            drawn("jumping to the first unread", "jump-unread-drawing", 18f)
        }
        talk.close()
    }

    /** Whether the looks are checked as well as shown (false only to take pictures of the look before it). */
    private val checking = true
}
