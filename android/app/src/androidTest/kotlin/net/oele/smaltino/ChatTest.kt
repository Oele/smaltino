package net.oele.smaltino

import android.content.ClipboardManager
import android.content.Intent
import android.content.res.Configuration
import android.os.ParcelFileDescriptor
import android.view.accessibility.AccessibilityNodeInfo
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasParent
import androidx.compose.ui.test.hasStateDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.unit.em
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import net.oele.smaltino.JoinRequestsListener
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.Mention
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.Joining
import net.oele.smaltino.core.JoinRequest
import net.oele.smaltino.core.Presence
import net.oele.smaltino.core.Privacy
import net.oele.smaltino.core.Role
import net.oele.smaltino.core.Status
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Emojis
import net.oele.smaltino.ui.Fonts
import net.oele.smaltino.ui.Exporting
import net.oele.smaltino.ui.Here
import net.oele.smaltino.ui.Typeface
import net.oele.smaltino.ui.Whereabouts
import net.oele.smaltino.ui.clock
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.net.URLEncoder
import java.util.Calendar
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.SettingsPage

/** Rooms and messages: what two people do with each other. */
@RunWith(AndroidJUnit4::class)
class ChatTest : AppTest() {
    @Test
    fun signInBeInvitedJoinAndTalk() {
        val ann = register("ann$run", "ann-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")

        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))

        // An invitation shows in the list; opening it offers to join.
        val room = runBlocking { ben.createRoom("Plans", listOf(ann), true, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "ben$run")))
        shot("list")
        app.onNodeWithText("Plans").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        shot("invitation")
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        // The conversation is black on white, or white on black when the phone is set to
        // dark: not the theme's grey ground; the box it is written in a filled field a step
        // off that ground (its surfaceContainerHigh, ComposerRow.kt). (ColoursTest has both
        // sides for the colours themselves.)
        val night = app.activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK ==
            Configuration.UI_MODE_NIGHT_YES
        val ground = (if (night) Color.Black else Color.White).toArgb()
        assertEquals("the conversation's ground", ground, pixel("messages") { _, _ -> 2 to 2 })
        val filled = (if (night) Color(0xFF242424) else Color(0xFFECECEC)).toArgb()
        assertEquals("the box's ground", filled, pixel("composer") { w, h -> w - h / 2 to h / 2 })
        shot("conversation-joined")

        // What the other writes arrives, readable.
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val bens = runBlocking {
            ben.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        runBlocking { bens.sendText("lunch at one?") }
        waitFor("ben's message", hasText("lunch at one?")) { "ben's own view: ${seen.get().filterIsInstance<TimelineItem.Event>().map { it.body to it.sendState }}" }

        // A table arrives as a grid: three rows of two cells, each row's cells level, each
        // column's in line.
        runBlocking { bens.sendText("| kiln | cone |\n|---|---|\n| small | six |\n| large | ten |") }
        waitFor("ben's table", hasText("large"))
        val table = listOf(listOf("kiln", "cone"), listOf("small", "six"), listOf("large", "ten"))
        val inTable = hasAnyAncestor(hasTestTag("message-table") and hasAnyDescendant(hasText("small")))
        val tableCell = inTable and (hasTestTag("table-cell") or hasTestTag("table-heading"))
        val cells = app.onAllNodes(tableCell, useUnmergedTree = true).fetchSemanticsNodes()
        assertEquals("the table's cells: ${cells.map { it.boundsInRoot }}", 6, cells.size)
        fun cell(some: String): Rect = app.onNode(tableCell and hasAnyDescendant(hasText(some)), useUnmergedTree = true)
            .fetchSemanticsNode().boundsInRoot
        for (row in table) assertEquals("${row[1]} level with ${row[0]}", cell(row[0]).top, cell(row[1]).top, 0.5f)
        for (c in 0 until 2) for (row in table) assertEquals("${row[c]} under ${table[0][c]}", cell(table[0][c]).left, cell(row[c]).left, 0.5f)
        assertTrue("the rows one under the other", (0 until 2).all { cell(table[it][0]).bottom <= cell(table[it + 1][0]).top + 0.5f })
        assertTrue("the columns side by side", cell("kiln").right <= cell("cone").left + 0.5f)

        // What the other formatted arrives formatted, and an address in it can be followed.
        runBlocking { bens.sendText("**done**: the `kiln` log is at https://example.org/kiln (see page 2).") }
        // (Code in a line has a little room either side, on its ground: a space that does not break.)
        val formatted = "done: the \u00A0kiln\u00A0 log is at https://example.org/kiln (see page 2)."
        waitFor("ben's formatted message", hasText(formatted))
        val words = app.onNode(hasText(formatted)).fetchSemanticsNode().config[SemanticsProperties.Text]
            .first { it.text == formatted }
        assertEquals(
            listOf("https://example.org/kiln"),
            words.getLinkAnnotations(0, words.length).mapNotNull { (it.item as? LinkAnnotation.Url)?.url },
        )
        // (And the code copies itself when touched: see codeAmongWordsIsCopiedByATouch.)
        assertEquals(
            listOf(" kiln "),
            words.getLinkAnnotations(0, words.length).filter { it.item is LinkAnnotation.Clickable }.map { words.text.substring(it.start, it.end) },
        )
        assertTrue(
            "\"done\" in bold: ${words.spanStyles}",
            words.spanStyles.any { it.item.fontWeight == FontWeight.Bold && words.text.substring(it.start, it.end) == "done" },
        )

        // An address written from www. on is a link too, to https (as other clients show it).
        runBlocking { bens.sendText("lunch spot: www.example.org/lunch.") }
        val spot = "lunch spot: www.example.org/lunch."
        waitFor("ben's address from www. on", hasText(spot))
        val spotWords = app.onNode(hasText(spot)).fetchSemanticsNode().config[SemanticsProperties.Text]
            .first { it.text == spot }
        assertEquals(
            listOf("https://www.example.org/lunch"),
            spotWords.getLinkAnnotations(0, spotWords.length).map { (it.item as LinkAnnotation.Url).url },
        )

        // A numbered list keeps its numbers, and what is quoted stands apart, in a quieter
        // colour (behind a bar that is drawn: see codeAndQuotesLookAsOnTheWeb).
        runBlocking { bens.sendText("to bring:\n\n1. clay\n2. glaze\n\n> as agreed on Monday") }
        waitFor("ben's list", hasText("1. clay", substring = true))
        val said = app.onNode(hasText("1. clay", substring = true)).fetchSemanticsNode().config[SemanticsProperties.Text]
        val list = said.joinToString("\n") { it.text }
        assertTrue("the second item with its number: $list", list.contains("2. glaze"))
        assertTrue("the quote on a line of its own: $list", list.lines().contains("as agreed on Monday"))
        val quoted = said.first { "as agreed" in it.text }
        val at = quoted.text.indexOf("as agreed")
        assertTrue(
            "the quote in a colour of its own: ${quoted.spanStyles}",
            quoted.spanStyles.any { it.start <= at && at < it.end && it.item.color.isSpecified },
        )

        // What is written here reaches the other, readable.
        app.onNodeWithTag("composer").performTextReplacement("yes, see you there")
        send()
        waitUntil("the answer at ben") {
            seen.get().any { it is TimelineItem.Event && (it.body as? EventBody.Text)?.text == "yes, see you there" }
        }

        // A command at the start of what is written is done, not sent: "/me" says what
        // one does, and "/help" lists them all.
        app.onNodeWithTag("composer").performTextReplacement("/me packs the clay")
        send()
        waitUntil("what was done, at ben") {
            seen.get().any { it is TimelineItem.Event && (it.body as? EventBody.Emote)?.text == "packs the clay" }
        }
        app.onNodeWithTag("composer").performTextReplacement("/help")
        send()
        waitFor("the list of commands", hasText("/me words"))
        shot("commands")
        // In a sheet, as the other lists are: it goes with the back key.
        inASheet("the commands", hasTestTag("commands"))
        back()
        waitUntil("the list of commands gone") {
            app.onAllNodes(hasText("/me words")).fetchSemanticsNodes().isEmpty()
        }
        assertTrue("\"/help\" was not sent", seen.get().none { it is TimelineItem.Event && (it.body as? EventBody.Text)?.text == "/help" })

        // A poll asked from the attach panel: several answers may be chosen, and who chose
        // what is kept until it has ended. A field more comes as the last is filled.
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-poll").performClick()
        waitFor("the poll's form", hasTestTag("poll-question"))
        app.onNodeWithTag("poll-question").performTextReplacement("Which glazes?")
        app.onNodeWithTag("poll-answer-0").performTextReplacement("celadon")
        app.onNodeWithTag("poll-answer-1").performTextReplacement("tenmoku")
        app.onNodeWithTag("poll-answer-2").performTextReplacement("shino")
        app.onNodeWithText(t("Several answers may be chosen")).performClick()
        app.onNodeWithText(t("Results only when the poll has ended")).performClick()
        app.onNodeWithTag("poll-ask").performClick()
        waitUntil("the poll at ben: several answers, the results kept") {
            seen.get().any {
                it is TimelineItem.Event && (it.body as? EventBody.Poll)?.let { poll ->
                    poll.question == "Which glazes?" && poll.answers.size == 3 && poll.maxSelections == 3u && !poll.showsVotes
                } == true
            }
        }

        // A poll is asked with a command, and voted in with a touch on an answer.
        app.onNodeWithTag("composer").performTextReplacement("/poll Which day? | Friday | Saturday")
        send()
        waitFor("the poll", hasText(t("No votes yet.")))
        // A touch that was lost is made again; one that was only slow is not, for a
        // second touch would take the vote back.
        for (attempt in 1..3) {
            if (app.onAllNodes(hasText(t("1 person voted."))).fetchSemanticsNodes().isNotEmpty()) break
            app.onNodeWithText("Friday").performClick()
            try {
                app.waitUntil(8_000) { app.onAllNodes(hasText(t("1 person voted."))).fetchSemanticsNodes().isNotEmpty() }
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor("the vote counted", hasText(t("1 person voted.")))
        waitUntil("the vote, at ben") {
            seen.get().any { it is TimelineItem.Event && (it.body as? EventBody.Poll)?.answers?.firstOrNull()?.voters?.size == 1 }
        }
        shot("poll")
        bens.close()
        shot("conversation")

        // Started again, the app shows the conversation that was open, and in its box what
        // was written there and not sent.
        app.onNodeWithTag("composer").performTextReplacement("half a thought")
        fun inTheBox() = app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        startAgain()
        waitFor("the conversation after a new start", hasTestTag("composer"))
        waitFor("what was said in it", hasText("yes, see you there"))
        assertEquals("half a thought", inTheBox())

        // Back in the list the room is among the rooms, with the last message under it.
        val lastSaid = "${t("You")}: ${t("Poll: {question}", "question" to "Which day?")}"
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room in the list", hasText(lastSaid))
        val screen = app.onRoot().fetchSemanticsNode().boundsInWindow
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        // A long press on a room leads to what can be done about it: kept among the
        // favourites, found with their filter, and heard of less or not at all.
        fun more() {
            app.onNode(hasText(lastSaid)).performTouchInput { longClick() }
            waitFor("what can be done about the room", hasText(t("Notifications")))
        }
        more()
        // Check the bottom edge with its last lines in view.
        expandSheet()
        val leave = app.onNodeWithText(t("Leave room")).performScrollTo().assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        val report = app.onNodeWithText(t("Report room")).assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        val mute = app.onNodeWithText(t("Mute")).assertIsDisplayed().fetchSemanticsNode().boundsInWindow
        assertTrue("Mute above Report and Leave", mute.bottom <= report.top && report.bottom <= leave.top)
        val under = screen.bottom - leave.bottom
        assertTrue("the sheet at the bottom, $under px under its last line", under >= 0f && under < 120 * dp)
        shot("room-sheet")
        app.onNodeWithText(t("Add to favourites")).performScrollTo().performClick()
        toggleConversationFilter("Favourites")
        waitFor("the room in Favourites", hasText(lastSaid))
        more()
        expandSheet()
        app.onNodeWithText(t("Mute")).performScrollTo().performClick()
        waitUntil("the choices gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
        more()
        expandSheet()
        app.onNodeWithText(t("All messages")).performScrollTo().performClick()
        waitUntil("the choices gone again") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
        more()
        app.onNodeWithText(t("Remove from favourites")).performClick()
        waitFor("no favourites left", hasText(t("No conversations match this filter.")))
        clearConversationFilters()
        waitFor("the room in All conversations", hasText(lastSaid))
        // Put aside as of low priority: a section of its own, last; and back again.
        more()
        app.onNodeWithText(t("Mark as low priority")).performClick()
        waitFor("one room put aside", hasTestTag("section-Low priority") and hasText("${t("Low priority")} (1)"))
        waitUntil("the room is folded away") { app.onAllNodes(hasText(lastSaid)).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("section-Low priority").performClick()
        more()
        app.onNodeWithText(t("Remove from low priority")).performClick()
        waitUntil("nothing put aside") { app.onAllNodes(hasTestTag("section-Low priority")).fetchSemanticsNodes().isEmpty() }
        // And back in the room, what was written is still there, until it is taken out.
        app.onNodeWithText("Plans").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        assertEquals("half a thought", inTheBox())
        app.onNodeWithTag("composer").performTextReplacement("")
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room in the list again", hasText(lastSaid))

        // "Share" in another app, with smaltino chosen: the conversations to send the words
        // to, over the list, in smaltino's own window (none of smaltino is left in the other
        // app's); nothing goes before one is ticked and sent to, and "Cancel" sends nothing.
        val smaltino = instrumentation.targetContext.packageName
        instrumentation.targetContext.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, smaltino)
                .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                .putExtra(Intent.EXTRA_TEXT, "seen on the way here")
                // (A window of its own each time, as the one before may still be there.)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
        waitFor("the conversations to share to", hasText(t("Share to")))
        waitUntil("one window of smaltino, not another in the other app's") { smaltinoWindows().size == 1 }
        app.onNodeWithTag("send-to").assertIsNotEnabled()
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the choice gone") { app.onAllNodes(hasTestTag("choose-rooms")).fetchSemanticsNodes().isEmpty() }
        waitFor("the room in the list, nothing shared", hasText(lastSaid))
        // A file of the other app's, shared the same way: smaltino may still read it in its
        // own window, as the permission to read it goes along with it; laid ready in the one
        // conversation chosen, which opens, and nothing is sent by that.
        instrumentation.targetContext.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, smaltino)
                .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                .putExtra(OtherApp.FILE, "plans.txt")
                // (A window of its own each time, as the one before may still be there.)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
        waitFor("the conversations to share the file to", hasText(t("Share to")))
        waitUntil("still one window of smaltino") { smaltinoWindows().size == 1 }
        app.onNode(hasTestTag("choose-room") and hasText("Plans")).performClick()
        waitFor("that it opens there, on the way", hasTestTag("send-to") and hasText(t("Open in conversation")))
        app.onNodeWithTag("send-to").performClick()
        waitFor("the conversation chosen, open", hasTestTag("composer"))
        waitFor("the shared file in the box, read", hasText("plans.txt", substring = true))
        assertTrue(
            "nothing unreadable",
            app.onAllNodes(hasText(t("What was shared could not be read."))).fetchSemanticsNodes().isEmpty(),
        )
        app.onNodeWithContentDescription(t("Remove")).performClick()
        waitUntil("the file taken out") { app.onAllNodes(hasText("plans.txt", substring = true)).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room in the list, the file not sent", hasText(lastSaid))

        // And started again from the list, it shows the list.
        startAgain()
        waitFor("the list after a new start", hasText(lastSaid))
        assertTrue("no conversation open", app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isEmpty())

        // One's own picture and name over the list lead to the account.
        signOutHere()
        waitFor("the sign-in form", hasText(t("Sign in")))
        assertTrue(account.stage.value is Stage.SignedOut)
    }

    /**
     * The tasks that hold an activity of smaltino's, by number, as Android lists them: from
     * the tasks' own lists of activities ("Hist #"), not from whatever else names one, such as
     * the screen's history of turns, which keeps activities long gone (WideTest turns it).
     */
    private fun smaltinoWindows(): Set<String> {
        val said = instrumentation.uiAutomation.executeShellCommand("dumpsys activity activities")
        val text = android.os.ParcelFileDescriptor.AutoCloseInputStream(said).bufferedReader().use { it.readText() }
        val smaltino = Regex.escape(instrumentation.targetContext.packageName)
        return Regex("""Hist\s+#\d+: ActivityRecord\{\S+ u\d+ $smaltino/[\w.$]+ t(\d+)""").findAll(text).map { it.groupValues[1] }.toSet()
    }

    /**
     * A file another app shares by a `file:` address is not read: smaltino would read it with
     * its own rights, so that one of its own files (its drafts, its settings, a session) was
     * laid ready to be sent in the conversation opened next.
     */
    @Test
    fun anotherAppCannotShareSmaltinosOwnFiles() {
        val eli = register("eli$run", "eli-secret-1")
        register("fay$run", "fay-secret-1")
        val fay = peer("fay$run", "fay-secret-1")
        runBlocking { fay.createRoom("Kiln", listOf(eli), true, null) }
        signIn("eli$run", "eli-secret-1")
        waitFor("the invitation", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        val own = java.io.File(instrumentation.targetContext.filesDir, "not-for-sharing.txt").apply { writeText("smaltino's own") }
        try {
            instrumentation.targetContext.startActivity(
                Intent()
                    .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                    .putExtra(OtherApp.PACKAGE, instrumentation.targetContext.packageName)
                    .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                    .putExtra(OtherApp.STREAM, android.net.Uri.fromFile(own).toString())
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
            )
            waitFor("the conversations to share the file to", hasText(t("Share to")))
            app.onNode(hasTestTag("choose-room") and hasText("Kiln")).performClick()
            app.onNodeWithTag("send-to").performClick()
            waitFor("the conversation, to share in", hasTestTag("composer"))
            waitFor("word that it could not be read", hasText(t("What was shared could not be read.")))
            assertTrue(
                "nothing of smaltino's own laid ready",
                app.onAllNodes(hasText("not-for-sharing.txt", substring = true)).fetchSemanticsNodes().isEmpty(),
            )
        } finally {
            own.delete()
        }
    }

    /**
     * Where the user may not write (only moderators may, as in a room for announcements), the
     * box gives way to a line that says so, before anything is written: by the level the room
     * asks for the kind of event a message is (`m.room.message`, named), or for every kind.
     * Answering goes with writing; reacting stays where only messages take a moderator, and
     * goes where everything does. Made a moderator, she has the box again, as it happens. As
     * on the web and iOS (Element X's advice).
     */
    @Test
    fun whereOnlySomeMembersMayWriteALineStandsInTheBoxsPlace() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val hall = runBlocking { jon.createRoom("Hall", listOf(ida), false, null) }
        runBlocking { peer("ida$run", "ida-secret-1").joinRoom(hall) }
        val jons = runBlocking {
            jon.openTimeline(
                hall,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        runBlocking { jons.sendText("the kiln is lit") }
        // What it takes to write, put by Jon over the plain API as another client would.
        val token = JSONObject(jon.session()).getString("access_token")
        val levelsAt = "/_matrix/client/v3/rooms/${java.net.URLEncoder.encode(hall, "UTF-8")}/state/m.room.power_levels/"
        fun levels(change: JSONObject.() -> Unit) {
            val now = JSONObject(send("GET", levelsAt, "", token))
            now.change()
            send("PUT", levelsAt, now, token)
        }
        signInAnotherDevice("ida$run", "ida-secret-1")
        waitFor("the room in the list", hasText("Hall"))
        app.onNodeWithText("Hall").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("jon's message", hasText("the kiln is lit"))
        val line = hasTestTag("may-not-post")
        assertTrue("no line while she may write", app.onAllNodes(line).fetchSemanticsNodes().isEmpty())
        // What the message's actions offer, the sheet closed again after.
        fun offers(what: SemanticsMatcher): Boolean {
            app.onNode(hasText("the kiln is lit")).performTouchInput { longClick() }
            waitFor("what can be done with the message", hasText(t("Copy text")))
            val there = app.onAllNodes(what).fetchSemanticsNodes().isNotEmpty()
            back()
            waitUntil("the actions closed") { app.onAllNodes(hasText(t("Copy text"))).fetchSemanticsNodes().isEmpty() }
            return there
        }
        val reply = hasText(t("Reply"))
        val reactions = hasTestTag("more-reactions")

        // Messages take a moderator, by name: the line in the box's place; no answering, but
        // reacting still.
        levels { put("events", optJSONObject("events") ?: JSONObject()).getJSONObject("events").put("m.room.message", 50) }
        waitFor("the line in the box's place", line and hasText(t("Only some members can write in this conversation."), substring = true))
        assertTrue("no box", app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isEmpty())
        assertTrue("no answering", !offers(reply))
        assertTrue("reacting still", offers(reactions))
        // Everything does: no reacting either.
        levels { put("events_default", 50) }
        var reacting = true
        for (look in 1..20) {
            reacting = offers(reactions)
            if (!reacting) break
            Thread.sleep(500)
        }
        assertTrue("no reacting either", !reacting)
        themedShots("may-not-post")

        // Made a moderator, she may: the box is back, and what goes with it.
        runBlocking { jon.setRole(hall, ida, Role.MODERATOR) }
        waitFor("the box again", hasTestTag("composer"))
        assertTrue("no line", app.onAllNodes(line).fetchSemanticsNodes().isEmpty())
        assertTrue("answering again", offers(reply))
        app.onNodeWithTag("composer").performTextInput("on my way")
        send()
        waitFor("what she wrote", hasText("on my way"))
    }

    /**
     * A message the server refuses (in a room where only moderators write) says why under it,
     * in the app's words for that kind of refusal and in the app's language, and then, quieter,
     * what the server said; not the refusal as the core passes it on ("[403 / M_FORBIDDEN] …").
     * "Try again" and "Delete" stay as they were. As on the web and iOS. Run in Dutch too
     * (SMALTINO_ANDROID_LANGUAGE=nl).
     *
     * Where the user may not write the app offers no box (only a line in its place), so the
     * refusal comes as it would to someone muted while sending: what she sends waits at the
     * lab proxy (a "stall": before the server has seen it) until the hall is one where only
     * moderators write, and her app shows the line; then it goes on, and the server refuses it.
     */
    @Test
    fun whyAMessageWasNotSentIsSaidInPlainWords() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("the lab proxy (scripts/test-android.sh names it)", proxy != null)
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val hall = runBlocking { jon.createRoom("Hall", listOf(ida), false, null) }
        runBlocking { peer("ida$run", "ida-secret-1").joinRoom(hall) }
        signIn("ida$run", "ida-secret-1", server = proxy!!)
        confirmLater()
        waitFor("the room in the list", hasText("Hall"))
        app.onNodeWithText("Hall").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val held = JSONObject(
            send(
                "POST",
                "/_proxy/rules",
                JSONObject().put("action", "stall").put("method", "PUT").put("path", "/send/m\\.room\\.message/"),
                null,
                to = proxy,
            ),
        ).getInt("id")
        try {
            app.onNodeWithTag("composer").performTextInput("is the kiln on?")
            send()
            waitUntil("the message held on its way") {
                val rules = org.json.JSONArray(send("GET", "/_proxy/rules", "", null, to = proxy))
                (0 until rules.length()).map(rules::getJSONObject).any { it.getInt("id") == held && it.getInt("holding") > 0 }
            }
            runBlocking { jon.roomSettings(hall).levels.let { jon.setLevels(hall, it, it.copy(say = Role.MODERATOR)) } }
            waitFor("the line in the box's place", hasTestTag("may-not-post"))
        } finally {
            send("DELETE", "/_proxy/rules/$held", "", null, to = proxy)
        }
        waitFor("the message, not sent", hasTestTag("send-again"))
        val sentence = t("You may not write in this conversation.")
        if (Language.current == "nl") assertTrue("in Dutch: $sentence", sentence != "You may not write in this conversation.")
        // (The message reads as one: its parts are found in the tree as it is laid out.)
        fun unmerged(matcher: SemanticsMatcher) = app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes()
        val why = hasTestTag("not-sent-why")
        runCatching { waitUntil("why, in plain words") { unmerged(why and hasText(sentence)).isNotEmpty() } }.onFailure {
            throw AssertionError("why, in plain words; said: " + unmerged(why).map { node -> node.config.getOrNull(SemanticsProperties.Text) }, it)
        }
        val serverSaid = t("The server said: {words}", "words" to "").trim()
        val detailed = hasTestTag("not-sent-detail")
        waitUntil("what the server said, after them") { unmerged(detailed and hasText(serverSaid, substring = true)).isNotEmpty() }
        val detail = unmerged(detailed).single().config[SemanticsProperties.Text].joinToString { it.text }
        assertTrue("the server's words: $detail", detail.removePrefix(serverSaid).trim().length > 5)
        assertTrue("the server's words under the app's", unmerged(detailed).single().boundsInWindow.top >= unmerged(why).single().boundsInWindow.bottom - 1)
        for (code in listOf("M_FORBIDDEN", "[403", "the server returned an error")) {
            assertTrue("the refusal as the core passes it on: $code", app.onAllNodes(hasText(code, substring = true)).fetchSemanticsNodes().isEmpty())
        }
        // Under the words, the two things to do about it, as they were.
        assertTrue("try again", app.onAllNodes(hasTestTag("send-again") and hasText(t("Try again"))).fetchSemanticsNodes().isNotEmpty())
        assertTrue("delete", app.onAllNodes(hasTestTag("unsent-delete") and hasText(t("Delete"))).fetchSemanticsNodes().isNotEmpty())
        themedShots("not-sent-why")
    }

    /**
     * Words and a file shared from another app go to several conversations at once (as
     * Element X shares to several rooms): sought by name, each ticked, "Send to 3
     * conversations"; then how it went in each, and a touch on one opens it. One of them is
     * encrypted; each has the file with the words under it, once. The third, where only
     * moderators may write, says why not in plain words, not in the server's.
     */
    @Test
    fun aShareGoesToSeveralConversationsAtOnce() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val (kiln, shed) = runBlocking {
            jon.createRoom("Kiln", listOf(ida), false, null) to jon.createRoom("Shed", listOf(ida), true, null)
        }
        val hall = runBlocking { jon.createRoom("Hall", listOf(ida), false, null) }
        val herself = peer("ida$run", "ida-secret-1")
        runBlocking {
            herself.joinRoom(kiln)
            herself.joinRoom(shed)
            herself.joinRoom(hall)
            jon.roomSettings(hall).levels.let { jon.setLevels(hall, it, it.copy(say = Role.MODERATOR)) }
        }
        signInAnotherDevice("ida$run", "ida-secret-1")
        waitFor("the rooms", hasText("Kiln"))
        waitFor("the rooms", hasText("Shed"))
        waitFor("the rooms", hasText("Hall"))
        instrumentation.targetContext.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, instrumentation.targetContext.packageName)
                .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                .putExtra(Intent.EXTRA_TEXT, "the plans for Friday")
                .putExtra(OtherApp.FILE, "plans.txt")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
        waitFor("the conversations to share to", hasText(t("Share to")))
        // (The box for words of one's own is a forward's: what is shared has its own.)
        assertTrue("no box here", app.onAllNodes(hasTestTag("forward-words")).fetchSemanticsNodes().isEmpty())
        // Sought by name: only the one that has it.
        app.onNodeWithTag("rooms-search").performTextInput("ki")
        waitUntil("the shed, not by that name") {
            app.onAllNodes(hasTestTag("choose-room") and hasText("Shed")).fetchSemanticsNodes().isEmpty()
        }
        app.onNode(hasTestTag("choose-room") and hasText("Kiln")).performClick()
        waitFor("one chosen", hasTestTag("send-to") and hasText(t("Open in conversation")))
        app.onNodeWithTag("rooms-search").performTextReplacement("")
        app.onNode(hasTestTag("choose-room") and hasText("Shed")).performClick()
        waitFor("two chosen", hasTestTag("send-to") and hasText(t("Send to {n} conversations", "n" to 2)))
        app.onNode(hasTestTag("choose-room") and hasText("Hall")).performClick()
        waitFor("three chosen", hasTestTag("send-to") and hasText(t("Send to {n} conversations", "n" to 3)))
        shotInEach("share-picker")
        app.onNodeWithTag("send-to").performClick()
        waitFor("how it went in each", hasText(t("Not sent to {n} of {total} conversations", "n" to 1, "total" to 3)))
        assertEquals("a line for each", 3, app.onAllNodes(hasTestTag("sent-to-room")).fetchSemanticsNodes().size)
        val why = t("Not sent: you may not send there, or you left it.")
        waitFor("why not, in the hall", hasTestTag("sent-to-room") and hasText("Hall", substring = true) and hasText(why, substring = true))
        assertShareFailureShown(why, "Hall")
        assertTrue(
            "the server's words kept for the logs",
            app.onAllNodes(hasText("M_FORBIDDEN", substring = true)).fetchSemanticsNodes().isEmpty(),
        )
        shotInEach("share-summary")
        // There, in each, once: the file with the words under it.
        for (room in listOf(kiln, shed)) {
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            runBlocking {
                jon.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                    },
                )
            }
            waitUntil("the file with the words, in $room") {
                seen.get().filterIsInstance<TimelineItem.Event>().count { item ->
                    (item.body as? EventBody.Media)?.let { it.filename == "plans.txt" && it.text == "the plans for Friday" } == true
                } == 1
            }
        }
        // A touch on one opens it.
        app.onNode(hasTestTag("sent-to-room") and hasText("Shed", substring = true)).performClick()
        waitFor("the shed, open", hasTestTag("composer"))
        waitFor("the file there", hasText("plans.txt", substring = true))
        app.onNodeWithContentDescription("Back to rooms").performClick()
        val refused = hasClickAction() and hasText("Hall") and hasText("Not sent:", substring = true)
        waitFor("the refused share in the hall's preview", refused)
        app.onNode(refused).assertIsDisplayed()
        shot("share-refused-preview")
    }

    /**
     * Words and a file shared from another app, to one conversation alone: "Open in
     * conversation", and nothing is sent by that. It opens with the words in its box and the
     * file laid ready above it, as before several could be chosen; the words can still be
     * changed, and "Send" sends the file with them under it, once.
     */
    @Test
    fun aShareToOneConversationWaitsInItsBox() {
        val una = register("una$run", "una-secret-1")
        register("vic$run", "vic-secret-1")
        val vic = peer("vic$run", "vic-secret-1")
        val (kiln, shed) = runBlocking {
            vic.createRoom("Kiln", listOf(una), false, null) to vic.createRoom("Shed", listOf(una), false, null)
        }
        val herself = peer("una$run", "una-secret-1")
        runBlocking {
            herself.joinRoom(kiln)
            herself.joinRoom(shed)
        }
        signInAnotherDevice("una$run", "una-secret-1")
        waitFor("the rooms", hasText("Kiln"))
        waitFor("the rooms", hasText("Shed"))
        // (Kept to the end: Vic's view of the kiln, which hears what comes there.)
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val vics = runBlocking {
            vic.openTimeline(
                kiln,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun shared() = seen.get().filterIsInstance<TimelineItem.Event>().filter { (it.body as? EventBody.Media)?.filename == "plans.txt" }
        instrumentation.targetContext.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, instrumentation.targetContext.packageName)
                .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                .putExtra(Intent.EXTRA_TEXT, "the kiln at noon")
                .putExtra(OtherApp.FILE, "plans.txt")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
        waitFor("the conversations to share to", hasText(t("Share to")))
        app.onNode(hasTestTag("choose-room") and hasText("Kiln")).performClick()
        waitFor("that it opens there, on the way", hasTestTag("send-to") and hasText(t("Open in conversation")))
        shotInEach("share-open-one")
        app.onNodeWithTag("send-to").performClick()
        waitFor("the conversation chosen, open", hasTestTag("composer"))
        fun inTheBox() = app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        waitUntil("the shared words in the box") { inTheBox() == "the kiln at noon" }
        waitFor("the shared file, laid ready above the box", hasText("plans.txt", substring = true))
        assertTrue(
            "nothing unreadable",
            app.onAllNodes(hasText(t("What was shared could not be read."))).fetchSemanticsNodes().isEmpty(),
        )
        assertTrue("no word of how it went: nothing was sent", app.onAllNodes(hasTestTag("sent-to")).fetchSemanticsNodes().isEmpty())
        // The words changed, after them: still in the box, and nothing sent yet.
        app.onNodeWithTag("composer").performTextInputSelection(TextRange("the kiln at noon".length))
        app.onNodeWithTag("composer").performTextInput(", not at ten")
        waitUntil("the words, changed in the box") { inTheBox() == "the kiln at noon, not at ten" }
        shotInEach("share-laid-ready")
        Thread.sleep(2000)
        assertTrue("sent before Send", shared().isEmpty())
        // Sent: the file, with the words under it as changed, once.
        keyboardSettled()
        send()
        waitUntil("the box, empty again") { inTheBox().isEmpty() }
        waitFor("the file, in the conversation", hasText("plans.txt", substring = true))
        try {
            waitUntil("the file with the changed words, at Vic's") {
                shared().count { (it.body as EventBody.Media).text == "the kiln at noon, not at ten" } == 1
            }
        } catch (e: AssertionError) {
            throw AssertionError("${e.message}; Vic sees ${seen.get().filterIsInstance<TimelineItem.Event>().map { it.body }}", e)
        }
        Thread.sleep(2000)
        assertEquals("sent once", 1, shared().size)
        // (Vic's view, reached to the end, so that it is not let go of on the way.)
        vics.leftAt()
    }

    /**
     * Two people of the same name in a conversation are told apart: each one's Matrix ID
     * stands beside the name over their messages (the core says when a name is not one
     * person's alone). One could write as the other, who looked the same.
     */
    @Test
    fun twoOfTheSameNameAreToldApart() {
        val lea = register("lea$run", "lea-secret-1")
        val max = register("max$run", "max-secret-1")
        val ned = register("ned$run", "ned-secret-1")
        val maxs = peer("max$run", "max-secret-1")
        val neds = peer("ned$run", "ned-secret-1")
        runBlocking {
            maxs.setDisplayName("Pim Glaze")
            neds.setDisplayName("Pim Glaze")
        }
        val room = runBlocking { maxs.createRoom("Twins", listOf(lea, ned), false, null) }
        runBlocking { neds.joinRoom(room) }
        val listener = object : TimelineListener {
            override fun onUpdate(items: List<TimelineItem>) {}
        }
        runBlocking { maxs.openTimeline(room, listener).sendText("the real one") }
        runBlocking { neds.openTimeline(room, listener).sendText("the other one") }
        signIn("lea$run", "lea-secret-1")
        waitFor("the invitation", hasText("Twins"))
        app.onNodeWithText("Twins").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the other one's message", hasText("the other one"))
        waitFor("max, by name and ID", hasText("Pim Glaze ($max)"))
        waitFor("ned, by name and ID", hasText("Pim Glaze ($ned)"))
    }

    /**
     * A share that smaltino cannot unpack (a Parcelable of a class that only the sharing app
     * has) is let go of: it stopped the app, which read it as it came in (on Android 12 and
     * older any extra read unpacks them all; from 13 on, the shared file itself).
     */
    @Test
    fun aShareThatCannotBeUnpackedStopsNothing() {
        register("gil$run", "gil-secret-1")
        signIn("gil$run", "gil-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // That the share came in at all: else this would pass with nothing tried.
        val cameIn = java.util.concurrent.CountDownLatch(1)
        val application = instrumentation.targetContext.applicationContext as android.app.Application
        val watching = object : android.app.Application.ActivityLifecycleCallbacks {
            override fun onActivityCreated(activity: android.app.Activity, state: android.os.Bundle?) {
                if (activity is ShareActivity && activity.intent?.action == Intent.ACTION_SEND) cameIn.countDown()
            }
            override fun onActivityStarted(activity: android.app.Activity) {}
            override fun onActivityResumed(activity: android.app.Activity) {}
            override fun onActivityPaused(activity: android.app.Activity) {}
            override fun onActivityStopped(activity: android.app.Activity) {}
            override fun onActivitySaveInstanceState(activity: android.app.Activity, state: android.os.Bundle) {}
            override fun onActivityDestroyed(activity: android.app.Activity) {}
        }
        application.registerActivityLifecycleCallbacks(watching)
        try {
            instrumentation.targetContext.startActivity(
                Intent()
                    .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                    .putExtra(OtherApp.PACKAGE, instrumentation.targetContext.packageName)
                    .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                    .putExtra(OtherApp.STRANGER, true)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
            )
            assertTrue("the share came in", cameIn.await(20, java.util.concurrent.TimeUnit.SECONDS))
        } finally {
            application.unregisterActivityLifecycleCallbacks(watching)
        }
        // (Long enough for it to have been handed on and read: that is at once.)
        Thread.sleep(5_000)
        // A share let go of brings smaltino to nothing: the other app is still in front.
        val context = instrumentation.targetContext
        context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT))
        instrumentation.waitForIdleSync()
        waitFor("the room list, still there", hasText(t("No conversations yet.")))
        assertTrue(
            "nothing waiting to be shared",
            app.onAllNodes(hasText(t("Share to"))).fetchSemanticsNodes().isEmpty(),
        )
    }

    /** What can be done with a message: answer it, correct it, react to it, delete it. */
    @OptIn(ExperimentalTestApi::class)
    @Test
    fun answerCorrectReactAndDelete() {
        val cas = register("cas$run", "cas-secret-1")
        register("dee$run", "dee-secret-1")
        val dee = peer("dee$run", "dee-secret-1")
        signIn("cas$run", "cas-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { dee.createRoom("Plans", listOf(cas), true, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "dee$run")))
        app.onNodeWithText("Plans").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val dees = runBlocking {
            dee.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun atDee() = seen.get().filterIsInstance<TimelineItem.Event>()
        fun said(event: TimelineItem.Event) = (event.body as? EventBody.Text)?.text
        runBlocking { dees.sendText("lunch at one?") }
        waitFor("dee's message", hasText("lunch at one?"))

        // A long press offers what can be done. An answer says what it answers, on both sides.
        app.onNode(hasText("lunch at one?")).performTouchInput { longClick() }
        waitFor("what can be done with the message", hasText(t("Reply")))
        shot("actions")
        app.onNodeWithText(t("Reply")).performClick()
        waitFor("the card that says what is answered", hasContentDescription(t("Replying to {who}: {text}", "who" to "dee$run", "text" to "lunch at one?")))
        // In the box, at its top, as in Element X.
        run {
            // (The card's words, a node of their own; the box, with the card, the plus, the
            // words and the emoji in it: ComposerRow.kt.)
            val card = app.onNodeWithTag("draft-card", useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
            val writing = app.onNodeWithTag("composer-box").fetchSemanticsNode().boundsInWindow
            assertTrue("the card $card in the box $writing", card.top >= writing.top && card.bottom <= writing.bottom && card.left >= writing.left)
        }
        shot("replying")
        app.onNodeWithTag("composer").performTextReplacement("yes, at the usual place")
        send()
        waitUntil("the answer at dee, as an answer") {
            atDee().any { said(it) == "yes, at the usual place" && it.replyTo?.text == "lunch at one?" }
        }
        // It carries the mark that the server has it, until someone has read it.
        waitFor("the mark that it was sent", hasContentDescription(t("Sent")))
        runBlocking { dee.setTyping(room, true) }
        waitFor("dee typing", hasText(t("{name} is typing…", "name" to "dee$run")))
        runBlocking { dee.setTyping(room, false) }
        runBlocking { dees.markAsRead() }
        waitFor("dee has read it", hasContentDescription(t("Read by {names}", "names" to "dee$run")))
        // Who has read it shows under the message, on the right, off its ground: below the words, and right of where they end.
        // (Once the list has settled: the row of who has read it grows into its place.)
        waitUntil("read-by under the answer and right of its words") {
            val read = app.onNode(hasContentDescription(t("Read by {names}", "names" to "dee$run"))).fetchSemanticsNode().boundsInWindow
            val answer = app.onNode(hasText("yes, at the usual place"), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
            read.top > answer.bottom && read.left > answer.right
        }
        // A touch on who has read it lists them, and each of them leads to who it is.
        app.onNode(hasContentDescription(t("Read by {names}", "names" to "dee$run"))).performClick()
        waitFor("the list of readers", hasTestTag("reader"))
        app.onNodeWithTag("reader").performClick()
        waitFor("who dee is", hasText("@dee$run:", substring = true))
        app.onNodeWithText(t("Close")).performClick()
        shot("answered")

        // One's own message can be corrected: it comes back into the box.
        app.onNode(hasText("yes, at the usual place")).performTouchInput { longClick() }
        waitFor("what can be done with one's own message", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the card that says what is corrected", hasContentDescription(t("Editing your message")))
        app.onNodeWithTag("composer").performTextReplacement("yes, at the new place")
        app.onNodeWithContentDescription(t("Save")).performClick()
        waitUntil("the correction at dee") { atDee().any { said(it) == "yes, at the new place" && it.edited } }
        waitFor("the corrected message here", hasText("yes, at the new place"))
        // What it said before: from what can be done with it.
        app.onNode(hasText("yes, at the new place")).performTouchInput { longClick() }
        waitFor("the way to its versions", hasText(t("Earlier versions")))
        expandSheet()
        app.onNodeWithText(t("Earlier versions")).performClick()
        waitFor("its versions", hasTestTag("versions"))
        waitFor("as it was sent", hasText("yes, at the usual place"))
        shot("versions")
        // In a sheet, as the other lists are: as it was sent, then the correction, each under
        // when; the sheet goes with the back key.
        inASheet("the versions", hasTestTag("versions"))
        val sent = app.onNode(hasText(t("Sent {time}").substringBefore("{time}"), substring = true) and hasAnyAncestor(hasTestTag("versions"))).fetchSemanticsNode().boundsInWindow
        val corrected = app.onNode(hasText(t("Corrected {time}").substringBefore("{time}"), substring = true) and hasAnyAncestor(hasTestTag("versions"))).fetchSemanticsNode().boundsInWindow
        val first = app.onNode(hasText("yes, at the usual place") and hasAnyAncestor(hasTestTag("versions"))).fetchSemanticsNode().boundsInWindow
        val then = app.onNode(hasText("yes, at the new place") and hasAnyAncestor(hasTestTag("versions"))).fetchSemanticsNode().boundsInWindow
        assertTrue("as it was sent, under when, then the correction under when", sent.top < first.top && first.top < corrected.top && corrected.top < then.top)
        back()
        waitUntil("the versions gone") { app.onAllNodes(hasTestTag("versions")).fetchSemanticsNodes().isEmpty() }

        // A reaction, and taking it back with a touch on it. (The answer quotes the message;
        // the message itself is the one without the answer's words that can be held: the
        // quote is a button of its own, which goes to the message.)
        app.onNode(lunchItself).performTouchInput { longClick() }
        waitFor("the reactions on offer", hasContentDescription(t("React with {key}", "key" to "👍")))
        app.onNode(hasContentDescription(t("React with {key}", "key" to "👍"))).performClick()
        waitUntil("the reaction at dee") {
            atDee().any { said(it) == "lunch at one?" && it.reactions.any { reaction -> reaction.key == "👍" } }
        }
        waitFor("the reaction here", hasText("👍 1"))
        // Under the message, as in WhatsApp, lying a little over the
        // bottom of its ground: below its words, and starting where they start.
        run {
            val chip = app.onNode(hasText("👍 1")).fetchSemanticsNode().boundsInWindow
            // (The message itself, over the answer that quotes it.)
            val lunch = app.onAllNodes(hasText("lunch at one?"), useUnmergedTree = true).fetchSemanticsNodes()
                .minBy { it.boundsInWindow.top }.boundsInWindow
            val dp = instrumentation.targetContext.resources.displayMetrics.density
            assertTrue("the reaction at ${chip.top}, under the words ending at ${lunch.bottom}", chip.top > lunch.bottom - dp)
            assertTrue("the reaction at ${chip.left}, where the words start at ${lunch.left}", abs(chip.left - lunch.left) < 2 * dp)
        }
        shot("reaction")
        // A long press on it lists who gave it.
        app.onNode(hasText("👍 1")).performTouchInput { longClick() }
        waitFor("who reacted, by name", hasTestTag("reacted"))
        // That list alone: the long press is not also taken as one on the message.
        check(app.onAllNodes(hasContentDescription(t("React with {key}", "key" to "👍"))).fetchSemanticsNodes().isEmpty()) {
            "a long press on a reaction also opened what can be done with the message"
        }
        // (A sheet: it goes with the back key.)
        back()
        waitUntil("the list gone") { app.onAllNodes(hasTestTag("reacted")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithText("👍 1").performClick()
        waitUntil("the reaction gone at dee") { atDee().none { it.reactions.isNotEmpty() } }

        // Any other emoji is behind the quick ones, in a picker. (Once EmojiCompat has its
        // font or none: what it draws is offered too, see below.)
        waitUntil("EmojiCompat settled") { Emojis.Compat.now().settled }
        app.onNode(lunchItself).performTouchInput { longClick() }
        waitFor("the way to more reactions", hasContentDescription(t("More reactions")))
        app.onNode(hasContentDescription(t("More reactions"))).performClick()
        // All of them in one list, group after group under its name; a sign for each group
        // goes to it, and is marked. And a search by name.
        waitFor("the picker with its emoji", hasContentDescription("grinning face"))
        app.onNode(hasContentDescription(t("Food & Drink"))).performClick()
        waitFor("the emoji of another group", hasContentDescription("grapes"))
        waitFor("that group's name over them", hasText(t("Food & Drink")))
        waitUntil("the first group scrolled away") { app.onAllNodes(hasContentDescription("grinning face")).fetchSemanticsNodes().isEmpty() }
        waitFor("the group's sign marked", hasContentDescription(t("Food & Drink")) and isSelected())
        // The list is Emoji 18's: an emoji of 2025 is offered where the device draws it, by its
        // own font or EmojiCompat's, and left out where it would show an empty box.
        app.onNodeWithTag("emoji-search").performTextReplacement("distorted face")
        if (Emojis.Compat.drawn("🫪", android.graphics.Paint(), Emojis.Compat.now())) {
            waitFor("an emoji of Emoji 17, which this device draws", hasContentDescription("distorted face"))
        } else {
            waitFor("the search done", hasText("distorted face"))
            assertTrue(app.onAllNodes(hasContentDescription("distorted face")).fetchSemanticsNodes().isEmpty())
        }
        app.onNodeWithTag("emoji-search").performTextReplacement("grinning face")
        waitFor("the emoji found by name", hasContentDescription("grinning face"))
        shot("emoji-picker")
        app.onNode(hasContentDescription("grinning face")).performClick()
        waitUntil("the picked reaction at dee") {
            atDee().any { said(it) == "lunch at one?" && it.reactions.any { reaction -> reaction.key == "😀" } }
        }
        waitFor("the picked reaction here", hasText("😀 1"))
        // Kept with the account among those picked, for every device (and Element).
        val mine = account.everyone().single()
        waitUntil("the emoji among those picked") { runBlocking { mine.recentEmoji() }?.firstOrNull() == "😀" }
        keyboardSettled() // it was up for the search in the picker
        app.onNodeWithText("😀 1").performClick()
        waitUntil("the picked reaction gone at dee") { atDee().none { it.reactions.isNotEmpty() } }

        // A link to a message, for others to open: copied from what can be done with it.
        app.onNode(lunchItself).performTouchInput { longClick() }
        waitFor("the way to a link", hasText(t("Copy link to message")))
        expandSheet()
        app.onNodeWithText(t("Copy link to message")).performClick()
        waitUntil("the link, copied") {
            var copied: String? = null
            instrumentation.runOnMainSync {
                val board = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
                copied = board?.primaryClip?.getItemAt(0)?.text?.toString()
            }
            copied.orEmpty().startsWith("https://matrix.to/#/!")
        }

        // A link to a room is followed in the app: to one that cas is not in, it asks first.
        val elsewhere = runBlocking { dee.createRoom("Elsewhere", emptyList(), false, null) }
        val link = "https://matrix.to/#/$elsewhere"
        app.onNodeWithTag("composer").performTextReplacement(link)
        send()
        waitFor("the link, sent", hasText(link))
        for (attempt in 1..3) {
            if (app.onAllNodes(hasText(t("Join this room?"))).fetchSemanticsNodes().isNotEmpty()) break
            app.onNode(hasText(link)).performClick()
            try {
                app.waitUntil(8_000) { app.onAllNodes(hasText(t("Join this room?"))).fetchSemanticsNodes().isNotEmpty() }
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor("the question before joining", hasText(t("Join this room?")))
        // What the room is, where the server tells (a room nobody may look into from
        // outside may say nothing): then where the link leads.
        waitFor("the room it leads to", hasTestTag("room-preview") or hasText(t("The link leads to {address}, a room you are not in.", "address" to elsewhere)))
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasText(t("Join this room?"))).fetchSemanticsNodes().isEmpty() }

        // A thread under the message: begun from what can be done with it, read and
        // answered on a screen of its own; the conversation says how many answers it has.
        app.onNode(lunchItself).performTouchInput { longClick() }
        waitFor("the way into a thread", hasText(t("Reply in thread")))
        expandSheet()
        app.onNodeWithText(t("Reply in thread")).performClick()
        waitFor("the thread", hasText(t("Thread")))
        waitFor("the message it hangs under", hasText("lunch at one?"))
        app.onNodeWithTag("composer").performTextReplacement("soup, in the thread")
        send()
        waitFor("the answer in the thread", hasText("soup, in the thread"))
        shot("thread")
        app.onNodeWithContentDescription(t("Back to the conversation")).performClick()
        waitFor("the thread under the message", hasTestTag("thread-under"))
        waitFor("how many answers it has", hasText(t("1 reply")))
        assertTrue(
            "the answer stands in the conversation too",
            app.onAllNodes(hasText("soup, in the thread")).fetchSemanticsNodes().isEmpty(),
        )
        waitUntil("the thread at dee") { atDee().any { said(it) == "lunch at one?" && it.thread?.replies == 1u } }
        shot("thread-under")
        // The room's threads in a list, in its info: this one; a touch opens it.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the way to the threads", hasTestTag("threads-row"))
        app.onNodeWithTag("threads-row").performScrollTo().performClick()
        waitFor("the thread, listed", hasTestTag("room-thread") and hasText("lunch at one?", substring = true))
        waitFor("with its answer", hasText(t("1 reply"), substring = true))
        app.onNodeWithTag("room-thread").performClick()
        waitFor("the thread open", hasText("soup, in the thread"))
        waitFor("the thread's screen", hasContentDescription(t("Back to the conversation")))
        app.onNodeWithContentDescription(t("Back to the conversation")).performClick()
        waitFor("the conversation again", hasTestTag("thread-under"))

        // Naming someone: "@" and the start of their name offers them, and the message
        // that names them stands out on their side.
        // A name is completed where the cursor is, also in the middle of what is written.
        app.onNodeWithTag("composer").performTextReplacement("@de is it you?")
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(3))
        waitFor("dee on offer", hasText("@dee$run:", substring = true))
        app.onNode(hasText("@dee$run:", substring = true)).performClick()
        waitUntil("the name in its place, the cursor behind it") {
            val box = app.onNodeWithTag("composer").fetchSemanticsNode().config
            box[SemanticsProperties.EditableText].text == "@dee$run is it you?" &&
                box[SemanticsProperties.TextSelectionRange] == TextRange("@dee$run ".length)
        }
        app.onNodeWithTag("composer").performTextReplacement("")

        app.onNodeWithTag("composer").performTextReplacement("tell me, @de")
        waitFor("dee on offer", hasText("@dee$run:", substring = true))
        app.onNode(hasText("@dee$run:", substring = true)).performClick()
        // The name is written out, and the cursor stands after it: writing goes on there.
        waitUntil("the cursor after the completed name") {
            val box = app.onNodeWithTag("composer").fetchSemanticsNode().config
            val words = box[SemanticsProperties.EditableText].text
            words.endsWith(" ") && words.length > "tell me, @de".length &&
                box[SemanticsProperties.TextSelectionRange] == TextRange(words.length)
        }
        waitFor("dee named in the box", hasText("tell me, @dee$run "))
        // In the box the name is a pill already, as in the message (and as in Element): its
        // words in the pill's colour, on the pill's ground drawn behind them.
        val boxLaid = mutableListOf<TextLayoutResult>()
        app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(boxLaid)
        val inBox = boxLaid.first().layoutInput.text
        assertTrue(
            "the name in the pill's colour: ${inBox.spanStyles}",
            inBox.spanStyles.any { it.item.color != Color.Unspecified && inBox.text.substring(it.start, it.end) == "@dee$run" },
        )
        shot("mention-composer")
        send()
        waitUntil("the message that names dee, standing out there") {
            atDee().any { said(it) == "tell me, @dee$run" && it.highlighted }
        }

        // A touch on the name in the message shows who that is, as a member of the room.
        // (As sent, the name stands without its "@", as the link it is.)
        waitFor("the message that names dee, here", hasText("tell me, dee$run"))
        // What is said is set in Inter unless something else was chosen, in the measures
        // Inter goes by (15 on lines of 22, as on the web); in Roboto, in Material's.
        fun measures(): Pair<TextUnit, TextUnit> {
            val laid = mutableListOf<TextLayoutResult>()
            app.onNode(hasText("tell me, dee$run"), useUnmergedTree = true)
                .fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
            return laid.first().layoutInput.style.let { it.fontSize to it.lineHeight }
        }
        // (Chosen here, for a device on which an earlier test left another choice.)
        instrumentation.runOnMainSync { Fonts.chooseChat(instrumentation.targetContext, Typeface.INTER) }
        waitUntil("what is said, set as Inter is") { measures() == (15.sp to 22.sp) }
        instrumentation.runOnMainSync { Fonts.chooseChat(instrumentation.targetContext, Typeface.ROBOTO) }
        waitUntil("what is said, set as Roboto is") { measures() == (16.sp to 24.sp) }
        instrumentation.runOnMainSync { Fonts.chooseChat(instrumentation.targetContext, Typeface.INTER) }
        waitUntil("what is said, set as before") { measures() == (15.sp to 22.sp) }
        // A message of emoji and nothing else is three times as large, as Element shows one:
        // one emoji, or a row of them with spaces between. Words with an emoji among them
        // are words.
        fun letters(words: String): TextUnit {
            val laid = mutableListOf<TextLayoutResult>()
            app.onNode(hasText(words), useUnmergedTree = true)
                .fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
            return laid.first().layoutInput.style.fontSize
        }
        for (words in listOf("👍", "🍵 🍵 🍵 🍵 🍵 🍵", "fine 👍")) {
            app.onNodeWithTag("composer").performTextReplacement(words)
            send()
            waitFor("\"$words\", said", hasText(words))
        }
        waitUntil("an emoji alone, large") { letters("👍") == 45.sp }
        waitUntil("a row of emoji, large") { letters("🍵 🍵 🍵 🍵 🍵 🍵") == 45.sp }
        check(letters("fine 👍") == 15.sp) { "words with an emoji are as large as words: ${letters("fine 👍")}" }
        shot("emoji-only")
        val naming = app.onNode(hasText("tell me, dee$run"), useUnmergedTree = true)
        val laidOut = mutableListOf<TextLayoutResult>()
        naming.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laidOut)
        val onTheName = laidOut.first().getBoundingBox("tell me, d".length).center
        naming.performTouchInput { click(onTheName) }
        waitFor("dee, looked at closely", hasText(t("Message")))
        waitFor("dee's address there", hasText("@dee$run:", substring = true))
        app.onNodeWithText(t("Close")).performClick()
        waitUntil("the closer look gone") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }
        // A touch on the picture beside a message does what a touch on the name over it does.
        touchUntil("dee, looked at closely, from the picture", hasContentDescription(t("Picture of {sender}", "sender" to "dee$run")), hasText("@dee$run:", substring = true))
        // From there, the trout, as mIRC had it: said in the room, of the one looked at.
        app.onNodeWithTag("slap").performClick()
        waitUntil("the closer look gone again") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }
        waitFor("the slap, in the conversation", hasText("around a bit with a large trout", substring = true))

        // A mention is drawn as Element draws it: a pill with the person's picture and the
        // name they go by in the room now, whatever words the writer's app put in the link
        // (Element X puts the Matrix ID there). What is read out is that name too.
        runBlocking { dees.sendText("ask [$cas](https://matrix.to/#/$cas) about the glaze") }
        waitFor("the mention, by name", hasText("ask cas$run about the glaze"))
        shot("mention-pill")
        // As in Element X: the text starts a little
        // inside the right edge of the sender's picture, and under it; the name beside the
        // picture keeps clear of it.
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val picture = app.onAllNodes(hasContentDescription(t("Picture of {sender}", "sender" to "dee$run"))).fetchSemanticsNodes()
            .maxBy { it.boundsInWindow.top }.boundsInWindow
        val words = app.onNode(hasText("ask cas$run about the glaze"), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
        assertTrue("the text ${picture.right - words.left} px inside the picture's edge", picture.right - words.left in 0f..4 * dp)
        // (The first line's box begins a little higher than its letters.)
        assertTrue("the text ${words.top - picture.bottom} px from under the picture", words.top > picture.bottom - 4 * dp)
        val name = app.onAllNodes(hasText("dee$run"), useUnmergedTree = true).fetchSemanticsNodes()
            .minBy { abs(it.boundsInWindow.top - picture.top) }.boundsInWindow
        assertTrue("the name ${name.left - picture.right} px past the picture", name.left - picture.right >= 4 * dp)
        // A touch on the pill shows who it is.
        val pill = app.onNode(hasText("ask cas$run about the glaze"), useUnmergedTree = true)
        val pillLaid = mutableListOf<TextLayoutResult>()
        pill.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(pillLaid)
        val onThePill = pillLaid.first().getBoundingBox("ask ".length).center
        pill.performTouchInput { click(onThePill) }
        waitFor("cas, looked at closely", hasText("$cas", substring = true))
        app.onNodeWithText(t("Close")).performClick()
        waitUntil("that closer look gone") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }

        // Every message has a ground of its own, barely off the conversation's, and one that
        // names the user stands out; either reaches a little past the text, so that the text
        // does not touch its edge.
        runBlocking { dees.sendMessage("cas$run, the kiln is hot", listOf(Mention(cas, "cas$run"))) }
        waitFor("the message that names cas", hasText("cas$run, the kiln is hot"))
        /** The colour just left of something, and the conversation's at the screen's edge. */
        fun besideOf(at: Rect): Pair<Int, Int> {
            val root = app.onRoot()
            val origin = root.fetchSemanticsNode().boundsInWindow
            val image = root.captureToImage().asAndroidBitmap()
            val y = (at.center.y - origin.top).toInt()
            return image.getPixel((at.left - origin.left - 2 * dp).toInt(), y) to image.getPixel((2 * dp).toInt(), y)
        }
        fun beside(words: String) =
            besideOf(app.onNode(hasText(words), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow)
        waitUntil("the highlight reaching past the text") {
            beside("cas$run, the kiln is hot").let { (left, ground) -> left != ground }
        }
        val (plain, ground) = beside("ask cas$run about the glaze")
        assertTrue("a message's own ground past its text", plain != ground)
        assertTrue("the highlight unlike a plain message's ground", beside("cas$run, the kiln is hot").first != plain)
        // Only the message is on its ground: the name over it is not.
        val deeName = app.onAllNodes(hasText("dee$run"), useUnmergedTree = true).fetchSemanticsNodes()
            .maxBy { it.boundsInWindow.top }.boundsInWindow
        besideOf(deeName).let { (left, edge) -> assertTrue("the name off the message's ground", left == edge) }
        // Every message has its own time, also one that follows another of the same sender:
        // on its ground, so in what is read out of it.
        val clock = Regex("""\d{1,2}:\d{2}""")
        for (said in listOf("ask cas$run about the glaze", "cas$run, the kiln is hot")) {
            val read = app.onNode(hasText(said)).fetchSemanticsNode().config[SemanticsProperties.Text]
            assertTrue("the time of \"$said\" in $read", read.any { clock.containsMatchIn(it.text) })
        }
        // The user's own messages stand on the right, everyone else's on the left, as in
        // Element X.
        val wide = app.onRoot().fetchSemanticsNode().boundsInWindow
        val own = app.onNode(hasText("tell me, dee$run"), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
        val theirs = app.onNode(hasText("ask cas$run about the glaze"), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
        assertTrue("another's message at ${theirs.left} of ${wide.width}, on the left", theirs.left < wide.width * 0.2f)
        assertTrue("an own message at ${own.left}, not on the left", own.left - theirs.left > 32 * dp)
        assertTrue("an own message ending at ${own.right} of ${wide.width}, on the right", own.right > wide.width * 0.6f)
        shot("mention-halo")

        // Deleting asks first, and deletes for both; the reason, where one is given, is the
        // room's to read.
        fun askToDelete(message: String) {
            app.onNode(hasText(message)).performTouchInput { longClick() }
            waitFor("the offer to delete", hasText(t("Delete")))
            expandSheet()
            app.onNodeWithText(t("Delete")).performScrollTo().performClick()
            waitFor("the question", hasText(t("Delete this message?")))
            waitFor("who sees the reason", hasText(t("Others in the room can see the reason.")))
            assertEquals("", app.onNodeWithTag("delete-reason").fetchSemanticsNode().config[SemanticsProperties.EditableText].text)
        }
        fun redactionAtDee(id: String): JSONObject {
            waitUntil("the message deleted at dee") { atDee().any { it.eventId == id && it.body is EventBody.Redacted } }
            val token = JSONObject(dee.session()).getString("access_token")
            val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/messages?dir=b&limit=20"
            val events = JSONObject(send("GET", path, "", token)).getJSONArray("chunk")
            // (What it deletes stands in its content since room version 11.)
            return (0 until events.length()).map { events.getJSONObject(it) }.single {
                it.optString("type") == "m.room.redaction" &&
                    (it.optString("redacts") == id || it.getJSONObject("content").optString("redacts") == id)
            }.getJSONObject("content")
        }
        val answer = "yes, at the new place"
        val answerId = atDee().single { said(it) == answer }.eventId!!
        askToDelete(answer)
        app.onNodeWithTag("delete-reason").performTextReplacement("  change of plans  ")
        keyboardSettled()
        shotInEach("delete-reason")
        app.onNodeWithText(t("Delete")).performClick()
        assertEquals("change of plans", redactionAtDee(answerId).getString("reason"))
        waitFor("the message gone here", hasText(t("Message deleted")))

        val another = "two at the usual place"
        app.onNodeWithTag("composer").performTextReplacement(another)
        send()
        waitUntil("the new message at dee") { atDee().any { said(it) == another } }
        val anotherId = atDee().single { said(it) == another }.eventId!!
        keyboardSettled()
        askToDelete(another)
        app.onNodeWithTag("delete-reason").performTextReplacement("discard this reason")
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("delete-reason")).fetchSemanticsNodes().isEmpty() }
        keyboardSettled()
        assertTrue("the message still at dee", atDee().any { said(it) == another })
        askToDelete(another)
        app.onNodeWithTag("delete-reason").performTextReplacement("   ")
        app.onNodeWithText(t("Delete")).performClick()
        assertTrue("a blank reason left out", !redactionAtDee(anotherId).has("reason"))
        waitUntil("the second message gone here") { app.onAllNodes(hasText(another)).fetchSemanticsNodes().isEmpty() }
        dees.close()
    }
    // Going back through a conversation, the day of what is at the top shows over it while
    // the reader moves, as in WhatsApp: "Today" over today's messages too, and not for long.
    // And from further up, sending a message leads to the latest; writing one moves nothing.
    // A drag down takes the keyboard down with it.
    @Test
    fun goingBackShowsTheDay() {
        val eve = register("eve$run", "eve-secret-1")
        register("fay$run", "fay-secret-1")
        val fay = peer("fay$run", "fay-secret-1")
        signIn("eve$run", "eve-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { fay.createRoom("Days", listOf(eve), true, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "fay$run")))
        app.onNodeWithText("Days").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        // A room this new is seen from its very beginning, which is said, as on the web.
        waitFor("the beginning", hasText(t("This is the beginning of the conversation.")))
        val fays = runBlocking {
            fay.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        runBlocking { for (n in 1..60) fays.sendText("line $n of the day") }
        waitFor("the last line", hasText("line 60 of the day"))
        // A slow pull down, towards what was said before, by a quarter of the screen.
        fun goBack() = app.onNodeWithTag("messages").performTouchInput {
            swipe(Offset(centerX, height * 0.4f), Offset(centerX, height * 0.65f), durationMillis = 600)
        }
        val chip = hasTestTag("day-chip")

        // Going back through today, the day shows as any other does: "Today". (It showed
        // nothing there once, which looked the same as its not working.)
        goBack()
        waitFor("today over the conversation", chip and hasText(t("Today")))
        shot("day-label-today")
        waitUntil("today gone again") { app.onAllNodes(chip).fetchSemanticsNodes().isEmpty() }
        // A day later the same messages were said yesterday: the day shows while the reader
        // goes back, and goes when they stop.
        clock = { System.currentTimeMillis() + 24L * 60 * 60 * 1000 }
        try {
            goBack()
            waitFor("the day over the conversation", chip and hasText(t("Yesterday")))
            shot("day-chip")
            waitUntil("the day gone again") { app.onAllNodes(chip).fetchSemanticsNodes().isEmpty() }
        } finally {
            clock = { System.currentTimeMillis() }
        }

        // What she writes while she is further up moves nothing: she may be looking
        // something up for it.
        val wayDown = hasTestTag("jump-latest")
        app.onNodeWithTag("messages").performTouchInput { swipeDown() }
        waitFor("the way down, further up in the conversation", wayDown)
        app.onNodeWithTag("composer").performTextInput("and so on")
        app.waitForIdle()
        assertTrue("still further up while she writes", app.onAllNodes(wayDown).fetchSemanticsNodes().isNotEmpty())
        // Sent, it brings her to the latest message, as in Element: there it is, hers.
        send()
        waitFor("what she sent", hasText("and so on"))
        waitUntil("at the latest once it was sent") { app.onAllNodes(wayDown).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText("and so on")).assertIsDisplayed()
        // A poll asked from its dialog is a message sent like any other: from further up,
        // it brings her to the latest, where the poll stands.
        app.onNodeWithTag("messages").performTouchInput { swipeDown() }
        waitFor("the way down again, further up", wayDown)
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-poll").performClick()
        waitFor("the poll's form", hasTestTag("poll-question"))
        app.onNodeWithTag("poll-question").performTextReplacement("Shall we go on?")
        app.onNodeWithTag("poll-answer-0").performTextReplacement("yes")
        app.onNodeWithTag("poll-answer-1").performTextReplacement("no")
        app.onNodeWithTag("poll-ask").performClick()
        waitFor("the poll she asked", hasText("Shall we go on?"))
        waitUntil("at the latest once the poll was asked") { app.onAllNodes(wayDown).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText("Shall we go on?")).assertIsDisplayed()

        // Dragging the conversation down takes the keyboard down with it, as on iOS: the box
        // gives up its focus, what is written in it stays, and the drag moves the conversation
        // as any drag does. A drag up leaves the keyboard where it is. (The keyboard on the
        // screen for this, as on a device without keys: the emulator has keys, and the tests
        // keep it off the screen otherwise.)
        keysOnScreen(true)
        try {
            val box = app.onNodeWithTag("composer")
            fun keyboardUp() = ViewCompat.getRootWindowInsets(app.activity.window.decorView)?.isVisible(WindowInsetsCompat.Type.ime()) == true
            box.performClick()
            waitUntil("the keyboard up for the box") { keyboardUp() }
            box.performTextInput("half a thought")
            keyboardSettled()
            box.assertIsFocused()
            app.onNodeWithTag("messages").performTouchInput { swipe(Offset(centerX, height * 0.65f), Offset(centerX, height * 0.4f), durationMillis = 600) }
            app.waitForIdle()
            assertTrue("the keyboard up still, after a drag up", keyboardUp())
            box.assertIsFocused()
            // How far a message is above the conversation's foot: the keyboard going down
            // leaves that as it is (the list keeps its latest at its foot), a drag down adds to it.
            fun aboveFoot(): Float = app.onNodeWithTag("messages").fetchSemanticsNode().boundsInWindow.bottom -
                app.onNode(hasText("line 60 of the day")).fetchSemanticsNode().boundsInWindow.top
            val before = aboveFoot()
            goBack()
            waitUntil("the keyboard down with the drag") { !keyboardUp() }
            keyboardSettled()
            app.waitForIdle()
            box.assertIsNotFocused()
            box.assert(hasText("half a thought"))
            val moved = (before - aboveFoot()) / instrumentation.targetContext.resources.displayMetrics.density
            assertTrue("the drag moved the conversation $moved dp down, not as a drag of a quarter of it does", moved > 40f)
            shot("keyboard-down")
        } finally {
            keysOnScreen(false)
        }
        fays.close()
    }

    /**
     * Whether the keyboard comes on the screen for a field although the emulator has keys
     * (`show_ime_with_hard_keyboard`): the tests keep it off (scripts/test-android.sh), which is
     * put back after a step that needs it.
     */
    private fun keysOnScreen(shown: Boolean) {
        val command = "settings put secure show_ime_with_hard_keyboard ${if (shown) 1 else 0}"
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command)).use { it.readBytes() }
    }

    /** The colour of a node as it is drawn, at a point worked out from its size, as ARGB. */
    private fun pixel(tag: String, at: (Int, Int) -> Pair<Int, Int>): Int {
        val image = app.onNodeWithTag(tag).captureToImage().asAndroidBitmap()
        val (x, y) = at(image.width, image.height)
        return image.getPixel(x, y)
    }

    /** Several messages forwarded together: chosen one by one, sent on in the order they were said. */
    @Test
    fun severalMessagesAreChosenAndForwardedTogether() {
        register("ana$run", "ana-secret-1")
        signIn("ana$run", "ana-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        runBlocking { client.createRoom("Notes", emptyList(), true, null) }
        runBlocking { client.createRoom("Kiln", emptyList(), true, null) }
        waitFor("the rooms", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        for (words in listOf("the first glaze", "the second glaze", "the third glaze")) {
            app.onNodeWithTag("composer").performTextReplacement(words)
            send()
            waitFor("sent: $words", hasText(words))
        }
        // The third first, from what can be done with it; then the first, with a touch.
        app.onNode(hasText("the third glaze")).performTouchInput { longClick() }
        waitFor("the way to choose", hasText(t("Select")))
        expandSheet()
        app.onNodeWithText(t("Select")).performClick()
        waitFor("the bar", hasTestTag("choosing-bar"))
        waitFor("one chosen", hasText(t("1 message chosen")))
        assertTrue("no box meanwhile", app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isEmpty())
        // A mark by each message, and by nothing else.
        app.onAllNodes(hasTestTag("choose")).fetchSemanticsNodes().size.let { assertEquals("a mark by each", 3, it) }
        app.onNode(hasContentDescription(t("Choose: {words}", "words" to "the first glaze"))).performClick()
        waitFor("two chosen", hasText(t("{n} messages chosen", "n" to 2)))
        shot("choosing")
        shotInEach("banner-choosing")
        app.onNodeWithTag("forward-chosen").performClick()
        waitFor("where to", hasText(t("Forward to")))
        app.onNodeWithTag("forward-words").performTextInput("my own glaze")
        app.onNodeWithText("Notes").performClick()
        waitFor("how many, on the way", hasTestTag("send-to") and hasText(t("Forward to 1 conversation")))
        app.onNodeWithTag("send-to").performClick()
        waitFor("said so", hasText(t("{n} forwarded to {room}.", "n" to 2, "room" to "Notes")))
        waitFor("the box again", hasTestTag("composer"))
        // There, in the order they were said, under the words written with them.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasText("Notes"))
        app.onNodeWithText("Notes").performClick()
        waitFor("the first there", hasText("the first glaze"))
        waitFor("the third there", hasText("the third glaze"))
        val first = app.onNode(hasText("the first glaze")).fetchSemanticsNode().boundsInWindow.top
        val third = app.onNode(hasText("the third glaze")).fetchSemanticsNode().boundsInWindow.top
        assertTrue("the first ($first) above the third ($third)", first < third)
        waitFor("the words there", hasText("my own glaze"))
        val words = app.onNode(hasText("my own glaze")).fetchSemanticsNode().boundsInWindow.top
        assertTrue("the words ($words) above the first ($first)", words < first)
        assertTrue("not the second", app.onAllNodes(hasText("the second glaze")).fetchSemanticsNodes().isEmpty())
    }

    /**
     * A place, from the attach panel: where the device is (said for the test, as Android's
     * location cannot be in an emulator's test), with words, and a pin moved elsewhere. In an
     * encrypted room a place is shown without a map (OpenStreetMap would learn where it is)
     * until maps are switched on for such rooms; then its map stands there. Its tiles come
     * from the lab proxy, never from OpenStreetMap (Runner).
     */
    @Test
    fun aPlaceIsSentAndShownOnAMapWhereThatIsAllowed() {
        Whereabouts.forTests = Here(52.3702, 4.8952, 12.0)
        try {
            register("ana$run", "ana-secret-1")
            signIn("ana$run", "ana-secret-1")
            waitFor("an empty room list", hasText(t("No conversations yet.")))
            val client = account.everyone().single()
            runBlocking { client.createRoom("Kiln", emptyList(), true, null) }
            waitFor("the room", hasText("Kiln"))
            app.onNodeWithText("Kiln").performClick()
            waitFor("the conversation", hasTestTag("composer"))

            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-location").performClick()
            waitFor("the map, where the device is", hasTestTag("map") and hasStateDescription("52.37020° N, 4.89520° E"))
            waitFor("whose map it is", hasText("© OpenStreetMap contributors"))
            shot("location")
            app.onNodeWithTag("location-words").performTextReplacement("The kiln")
            app.onNodeWithTag("send-my-location").performClick()
            waitFor("the place", hasText("52.37020° N, 4.89520° E (± 12 m)"))
            waitFor("its words", hasText("The kiln"))
            // The room is encrypted: no map. (Inside the message, which is read out as one.)
            waitUntil("without a map") { app.onAllNodes(hasTestTag("place-plain"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
            assertTrue("no map", app.onAllNodes(hasTestTag("map"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty())

            // A pin put elsewhere: the map zoomed out and dragged down, so further north.
            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-location").performClick()
            waitFor("the map again", hasTestTag("map") and hasStateDescription("52.37020° N, 4.89520° E"))
            // A touch just beside a zoom button, which is drawn 40 dp wide, is the button's
            // and not the map's: three of them zoom in as far as the map goes, and back.
            repeat(3) {
                app.onNodeWithTag("map-zoom-in").performTouchInput { click(Offset(centerX - 23.dp.toPx(), centerY)) }
                app.waitForIdle()
            }
            app.onNodeWithTag("map-zoom-in").assertIsNotEnabled()
            repeat(3) { app.onNodeWithTag("map-zoom-out").performClick() }
            app.onNodeWithTag("map-zoom-in").assertIsEnabled()
            app.onNodeWithTag("map-zoom-out").performClick()
            app.onNodeWithTag("map").performTouchInput { swipeDown() }
            waitUntil("the map moved north") {
                val said = app.onNodeWithTag("map").fetchSemanticsNode().config.getOrElse(SemanticsProperties.StateDescription) { "" }
                said.substringBefore("°").toDouble() > 52.3702
            }
            val north = app.onNodeWithTag("map").fetchSemanticsNode().config[SemanticsProperties.StateDescription]
            app.onNodeWithTag("send-place").performClick()
            waitFor("the pin", hasText(north)) { "the map said $north" }
            waitFor("called a place", hasText(t("Place")))

            // Maps switched on for encrypted rooms: there is the map.
            app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
            waitFor("the list, with what it is", hasText("[${t("Location")}]", substring = true))
            openSettings(SettingsPage.PRIVACY)
            waitFor("the switch", hasTestTag("maps-on"))
            app.onNodeWithTag("maps-on").performScrollTo().performClick()
            waitFor("the switch, turned", hasTestTag("maps-off"))
            leaveSettings()
            app.onNodeWithText("Kiln").performClick()
            waitFor("the map of the kiln", hasContentDescription(t("Map of {place}", "place" to "The kiln")))
            shot("place")
        } finally {
            Whereabouts.forTests = null
        }
    }

    /**
     * One's place shared as it changes (live location), from the location sheet, for an hour:
     * the other side sees it, and where it moved to, on the one item; a bar over the room says
     * it is shared, with Stop, after which it is over on both sides. Where the device is is
     * said for the test, and so is each move (as Android's location cannot be in a test).
     */
    @Test
    fun aPlaceIsSharedAsItChangesAndStopped() {
        Whereabouts.forTests = Here(52.3702, 4.8952, 20.0)
        LocationSharing.atMostEvery = 1_000
        try {
            register("kai$run", "kai-secret-1")
            val lou = register("lou$run", "lou-secret-1")
            val lous = peer("lou$run", "lou-secret-1")
            signIn("kai$run", "kai-secret-1")
            waitFor("an empty room list", hasText(t("No conversations yet.")))
            val client = account.everyone().single()
            val room = runBlocking { client.createRoom("Walk", listOf(lou), true, null) }
            runBlocking { lous.joinRoom(room) }
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            val atLou = runBlocking {
                lous.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                    },
                )
            }.kept()
            fun shared() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.LiveLocation }
            waitFor("the room", hasText("Walk"))
            app.onNodeWithText("Walk").performClick()
            waitFor("the conversation", hasTestTag("composer"))

            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-location").performClick()
            waitFor("the map, where the device is", hasTestTag("map") and hasStateDescription("52.37020° N, 4.89520° E"))
            app.onNodeWithTag("share-for-60").performClick()
            shot("live-location-sheet")
            app.onNodeWithTag("share-live").performClick()
            waitFor("the bar that says it is shared", hasTestTag("sharing-here"))

            waitUntil("the place at lou") {
                shared().singleOrNull()?.let { it.live && it.place?.latitude?.let { lat -> abs(lat - 52.3702) < 1e-6 } == true } == true
            }
            // Moved: there a moment later, on the same item.
            LocationSharing.moved(instrumentation.targetContext, Here(52.3809, 4.9027, 15.0))
            waitUntil("the new place at lou") {
                shared().singleOrNull()?.place?.latitude?.let { abs(it - 52.3809) < 1e-6 } == true
            }
            waitUntil("the place here too") {
                app.onAllNodes(hasTestTag("live-location-place") and hasText("52.38090° N, 4.90270° E (± 15 m)"), useUnmergedTree = true)
                    .fetchSemanticsNodes().isNotEmpty()
            }
            shot("live-location")
            shotInEach("banner-place")

            // Stopped, from the bar: over on both sides, and nothing more to stop.
            app.onNodeWithTag("sharing-here-stop").performClick()
            waitUntil("the bar gone") { app.onAllNodes(hasTestTag("sharing-here")).fetchSemanticsNodes().isEmpty() }
            waitUntil("over at lou") { shared().singleOrNull()?.live == false }
            waitUntil("over here") {
                app.onAllNodes(hasText(t("No longer shared"), substring = true), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
            }
            assertTrue("nothing more to stop", app.onAllNodes(hasTestTag("live-location-stop"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty())
            atLou.hashCode()
        } finally {
            Whereabouts.forTests = null
            LocationSharing.atMostEvery = 10_000
        }
    }

    /**
     * A conversation exported from its start, from the room's info: as text, each line with
     * when, who and what (a change marked so, the room's beginning told), and as JSON. Saved
     * where Android's "save as" says; for the test, handed over instead. While it goes, how
     * far it has come. And over a period only, its days chosen in Material's date picker:
     * up to yesterday, none of today's messages; today alone, all of them; a first day after
     * the last is said to be wrong, and the export waits until it is right.
     */
    @Test
    fun aConversationIsExportedAsTextAndAsJson() {
        val saved = AtomicReference<Pair<String, String>?>(null)
        // While a gate is set, what was exported waits for it before it is saved: the dialog
        // stays, showing how far it came. (The save is made off the main thread.)
        val gate = AtomicReference<CountDownLatch?>(null)
        Exporting.saveForTests = { name, contents ->
            gate.get()?.await(TIMEOUT, TimeUnit.MILLISECONDS)
            saved.set(name to contents)
        }
        try {
            register("ute$run", "ute-secret-1")
            signIn("ute$run", "ute-secret-1")
            waitFor("an empty room list", hasText(t("No conversations yet.")))
            val client = account.everyone().single()
            val room = runBlocking { client.createRoom("Glaze", emptyList(), true, null) }
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            val timeline = runBlocking {
                client.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                    },
                )
            }.kept()
            fun sent(text: String) = seen.get().filterIsInstance<TimelineItem.Event>()
                .find { (it.body as? EventBody.Text)?.text == text && it.eventId != null }
            runBlocking { timeline.sendText("first coat thin") }
            waitUntil("the first sent") { sent("first coat thin") != null }
            runBlocking { timeline.sendText("second coat tick") }
            waitUntil("the second sent") { sent("second coat tick") != null }
            runBlocking { timeline.edit(sent("second coat tick")!!.id, "second coat thick") }
            waitUntil("the second changed") { sent("second coat thick") != null }
            waitFor("the room", hasText("Glaze"))
            app.onNodeWithText("Glaze").performClick()
            waitFor("the conversation", hasTestTag("composer"))

            app.onNodeWithTag("room-title").performClick()
            waitFor("the room's info", hasText(t("Room info")))
            app.onNodeWithTag("export-room").performScrollTo().performClick()
            waitFor("the choice of form", hasTestTag("export"))
            shot("export")
            // How far it has come, while it goes. This conversation is one page, gathered in
            // a moment: its last step is seen, held there until it was.
            val holding = CountDownLatch(1)
            gate.set(holding)
            app.onNodeWithTag("export-go").performClick()
            val created = java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM, Language.locale).format(java.util.Date())
            waitFor("how far back it came", hasTestTag("export-gathered") and hasText(t("Gathered {n} events, back to {date}…").substringAfter("{n}").substringBefore("{date}").trim(), substring = true))
            val gathered = app.onNodeWithTag("export-gathered").fetchSemanticsNode().config[SemanticsProperties.Text].single().text
            assertTrue(gathered, Regex("^" + wordsPattern("Gathered {n} events, back to {date}…", "n" to "\\d+", "date" to Regex.escape(created)) + "$").matches(gathered))
            assertEquals(1f, app.onNodeWithTag("export-progress").fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo].current, 0f)
            app.onNodeWithTag("export-percent").assertTextEquals("100%")
            // Nothing to change while it goes.
            app.onNodeWithTag("export-go").assertIsNotEnabled()
            app.onNodeWithTag("export-json").assertIsNotEnabled()
            app.onNodeWithTag("export-period").assertIsNotEnabled()
            shot("export-progress")
            gate.set(null)
            holding.countDown()
            waitUntil("the text saved") { saved.get() != null }
            val (name, text) = saved.getAndSet(null)!!
            assertTrue(name, Regex("^Glaze \\d{4}-\\d\\d-\\d\\d\\.txt$").matches(name))
            val lines = text.lines()
            assertTrue(lines[0], Regex("^" + wordsPattern("{room}, exported by Smaltino on {time}", "room" to "Glaze", "time" to "\\d{4}-\\d\\d-\\d\\d \\d\\d:\\d\\d") + "$").matches(lines[0]))
            assertTrue(text, lines.any { Regex("^\\[[^\\]]+\\] — " + wordsPattern("{who} created the room", "who" to ".*") + "$").matches(it) })
            val said = lines.filter { "coat" in it }
            assertTrue(said.toString(), said.size == 2)
            assertTrue(said[0], Regex("^\\[[^\\]]+\\] ute$run: first coat thin$").matches(said[0]))
            assertTrue(said[1], Regex("^\\[[^\\]]+\\] ute$run: second coat thick ${Regex.escape(t("(edited)"))}$").matches(said[1]))

            app.onNodeWithTag("export-room").performScrollTo().performClick()
            app.onNodeWithTag("export-json").performClick()
            app.onNodeWithTag("export-go").performClick()
            waitUntil("the JSON saved") { saved.get() != null }
            val (jsonName, json) = saved.getAndSet(null)!!
            assertTrue(jsonName, jsonName.endsWith(".json"))
            val exported = org.json.JSONObject(json)
            assertEquals("Glaze", exported.getString("name"))
            val texts = (0 until exported.getJSONArray("events").length())
                .map { exported.getJSONArray("events").getJSONObject(it) }
                .filter { it.getJSONObject("body").getString("type") == "text" }
                .map { it.getJSONObject("body").getString("text") to it.getBoolean("edited") }
            assertEquals(listOf("first coat thin" to false, "second coat thick" to true), texts)

            // Over a period: from the same day a month ago up to today, until others are chosen.
            val today = Calendar.getInstance().apply {
                set(Calendar.HOUR_OF_DAY, 0)
                set(Calendar.MINUTE, 0)
                set(Calendar.SECOND, 0)
                set(Calendar.MILLISECOND, 0)
            }
            fun day(days: Int, months: Int = 0) = (today.clone() as Calendar).apply {
                add(Calendar.MONTH, months)
                add(Calendar.DAY_OF_MONTH, days)
            }
            val yesterday = day(-1)
            val monthAgo = day(0, -1)
            fun named(day: Calendar) = java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM, Language.locale).format(day.time)
            // Material's picker names each day in full, in the device's language ("Today,
            // Wednesday, November 25, 2026"); a touch on one that can be chosen chooses it.
            fun full(day: Calendar): String {
                val pattern = android.text.format.DateFormat.getBestDateTimePattern(Locale.getDefault(), "yMMMMEEEEd")
                return java.text.SimpleDateFormat(pattern, Locale.getDefault()).format(day.time)
            }
            fun inPicker(day: Calendar) = hasText(full(day), substring = true) and hasAnyAncestor(hasTestTag("export-day-picker"))
            /** Chooses `day` in the date picker of the field tagged `field`, which opens at `shown`. */
            fun choose(field: String, shown: Calendar, day: Calendar) {
                app.onNodeWithTag(field).performScrollTo().performClick()
                waitFor("the date picker", hasTestTag("export-day-picker"))
                val months = (day.get(Calendar.YEAR) - shown.get(Calendar.YEAR)) * 12 + day.get(Calendar.MONTH) - shown.get(Calendar.MONTH)
                repeat(abs(months)) {
                    val way = if (months > 0) "Change to next month" else "Change to previous month"
                    app.onAllNodes(hasContentDescription(way) and hasClickAction()).onFirst().performClick()
                    app.waitForIdle()
                }
                val target = inPicker(day) and hasClickAction()
                waitFor("${full(day)} in the date picker", target)
                app.onNode(target).performClick()
                shot("export-day-picker")
                app.onNodeWithTag("export-day-ok").performClick()
                waitUntil("the date picker gone") { app.onAllNodes(hasTestTag("export-day-picker")).fetchSemanticsNodes().isEmpty() }
                app.onNodeWithTag(field).assert(hasStateDescription(named(day)))
            }
            // No day after today, as on the web and iOS: tomorrow, where the picker (which opens
            // at the month of the day the field holds) shows it, not on a month's last day.
            val tomorrow = day(1).takeIf { it.get(Calendar.MONTH) == today.get(Calendar.MONTH) }
            /**
             * Whether today and tomorrow can be chosen in the date picker of the field tagged
             * `field`, which holds today; today chosen again, which leaves the field as it was.
             */
            fun upToToday(field: String) {
                app.onNodeWithTag(field).performScrollTo().performClick()
                waitFor("the date picker", hasTestTag("export-day-picker"))
                waitFor("${full(today)} in the date picker", inPicker(today) and hasClickAction())
                app.onAllNodes(inPicker(today)).onFirst().assertIsEnabled()
                tomorrow?.let { app.onAllNodes(inPicker(it)).onFirst().assertIsNotEnabled() }
                app.onNode(inPicker(today) and hasClickAction()).performClick()
                app.onNodeWithTag("export-day-ok").performClick()
                waitUntil("the date picker gone") { app.onAllNodes(hasTestTag("export-day-picker")).fetchSemanticsNodes().isEmpty() }
                app.onNodeWithTag(field).assert(hasStateDescription(named(today)))
            }
            app.onNodeWithTag("export-room").performScrollTo().performClick()
            waitFor("the choice of form", hasTestTag("export"))
            app.onNodeWithTag("export-all").assertIsSelected()
            app.onNodeWithTag("export-period").performClick()
            waitFor("the first day", hasTestTag("export-first"))
            app.onNodeWithTag("export-first").assert(hasStateDescription(named(monthAgo)))
            app.onNodeWithTag("export-last").assert(hasStateDescription(named(today)))
            upToToday("export-last")
            // Up to yesterday: none of what was said today.
            choose("export-last", today, yesterday)
            shot("export-period")
            app.onNodeWithTag("export-go").performClick()
            waitUntil("the period saved") { saved.get() != null }
            val (_, before) = saved.getAndSet(null)!!
            val beforeLines = before.lines()
            assertTrue(beforeLines[0], Regex("^" + wordsPattern("{room}, exported by Smaltino on {time}", "room" to "Glaze", "time" to "\\d{4}-\\d\\d-\\d\\d \\d\\d:\\d\\d") + "$").matches(beforeLines[0]))
            assertTrue(before, beforeLines.none { "coat" in it || t("{who} created the room").replace("{who}", "").trim() in it })

            // The first day after the last: said so, and no export until it is right.
            app.onNodeWithTag("export-room").performScrollTo().performClick()
            waitFor("the choice of form", hasTestTag("export"))
            app.onNodeWithTag("export-period").performClick()
            waitFor("the first day", hasTestTag("export-first"))
            choose("export-first", monthAgo, today)
            choose("export-last", today, yesterday)
            waitFor("the days out of order, said", hasTestTag("export-order") and hasText(t("The first day comes after the last.")))
            app.onNodeWithTag("export-go").assertIsNotEnabled()
            shot("export-period-order")
            upToToday("export-first")
            // Today alone: all of what was said.
            choose("export-last", yesterday, today)
            waitUntil("the order right") { app.onAllNodes(hasTestTag("export-order")).fetchSemanticsNodes().isEmpty() }
            app.onNodeWithTag("export-go").assertIsEnabled().performClick()
            waitUntil("today saved") { saved.get() != null }
            val (_, todays) = saved.getAndSet(null)!!
            val todaysSaid = todays.lines().filter { "coat" in it }
            assertTrue(todaysSaid.toString(), todaysSaid.size == 2)
            assertTrue(todaysSaid[0], Regex("^\\[[^\\]]+\\] ute$run: first coat thin$").matches(todaysSaid[0]))
            assertTrue(todaysSaid[1], Regex("^\\[[^\\]]+\\] ute$run: second coat thick ${Regex.escape(t("(edited)"))}$").matches(todaysSaid[1]))
            assertTrue(todays, todays.lines().any { Regex("^\\[[^\\]]+\\] — " + wordsPattern("{who} created the room", "who" to ".*") + "$").matches(it) })
        } finally {
            gate.get()?.countDown()
            Exporting.saveForTests = null
        }
    }

    /**
     * Going to a date, from a day's line among the messages: the room's beginning, and a day
     * chosen (today, whose first event is the room's start). The room is shown there.
     */
    @Test
    fun aDaysLineGoesToTheBeginningAndToADayChosen() {
        register("vic$run", "vic-secret-1")
        signIn("vic$run", "vic-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val room = runBlocking { client.createRoom("Dates", emptyList(), true, null) }
        val timeline = runBlocking {
            client.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        runBlocking { for (n in 1..5) timeline.sendText("entry $n") }
        waitFor("the room", hasText("Dates"))
        app.onNodeWithText("Dates").performClick()
        waitFor("the last entry", hasText("entry 5"))

        waitFor("the day's line", hasTestTag("day-line"))
        app.onAllNodesWithTag("day-line").onFirst().performClick()
        waitFor("where to go", hasTestTag("date-beginning"))
        shot("go-to-date")
        app.onNodeWithTag("date-beginning").performClick()
        waitFor("the room's start", hasText(t("{who} created the room").replace("{who}", "").trim(), substring = true))
        assertTrue("shown", app.onAllNodes(hasText(t("{who} created the room").replace("{who}", "").trim(), substring = true)).fetchSemanticsNodes().any { it.boundsInRoot.height > 0 })

        app.onAllNodesWithTag("day-line").onFirst().performClick()
        waitFor("where to go", hasTestTag("date-choose"))
        app.onNodeWithTag("date-choose").performClick()
        waitFor("the day to choose", hasTestTag("date-go"))
        app.onNodeWithTag("date-go").performClick()
        waitUntil("the choice gone") { app.onAllNodes(hasTestTag("date-go")).fetchSemanticsNodes().isEmpty() }
        waitFor("the room's start again", hasText(t("{who} created the room").replace("{who}", "").trim(), substring = true))
    }

    /**
     * The formatting bar, from the "+" menu: a mark around what is selected, and away again;
     * a list made of lines; a link with its address to type. What is sent is formatted.
     */
    @Test
    fun theFormattingBarMarksWhatIsSelected() {
        register("wil$run", "wil-secret-1")
        signIn("wil$run", "wil-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val room = runBlocking { client.createRoom("Marks", emptyList(), true, null) }
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val watching = runBlocking {
            client.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        waitFor("the room", hasText("Marks"))
        app.onNodeWithText("Marks").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-formatting").performClick()
        waitFor("the bar", hasTestTag("format-bar"))
        fun typed() = app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        app.onNodeWithTag("composer").performTextReplacement("glaze the kiln")
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(10, 14))
        app.onNodeWithTag("format-bold").performScrollTo().performClick()
        waitUntil("bold") { typed() == "glaze the **kiln**" }
        app.onNodeWithTag("format-close").assertIsDisplayed()
        shot("formatting")
        // Chosen again: away again, the word still selected.
        app.onNodeWithTag("format-bold").performScrollTo().performClick()
        waitUntil("bold no more") { typed() == "glaze the kiln" }
        assertEquals(TextRange(10, 14), app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange])

        app.onNodeWithTag("composer").performTextReplacement("cobalt\npotash")
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(0, "cobalt\npotash".length))
        app.onNodeWithTag("format-bullets").performScrollTo().performClick()
        waitUntil("a list") { typed() == "- cobalt\n- potash" }
        app.onNodeWithTag("composer").performTextReplacement("the shop")
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(4, 8))
        app.onNodeWithTag("format-link").performScrollTo().performClick()
        waitUntil("a link") { typed() == "the [shop](https://)" }

        // Sent formatted.
        app.onNodeWithTag("composer").performTextReplacement("glaze the kiln")
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(10, 14))
        app.onNodeWithTag("format-bold").performScrollTo().performClick()
        waitUntil("bold again") { typed() == "glaze the **kiln**" }
        send()
        waitUntil("sent formatted") {
            seen.get().filterIsInstance<TimelineItem.Event>().any { (it.body as? EventBody.Text)?.html?.contains("<strong>kiln</strong>") == true }
        }
        // Underlined: not in the plain text; to correct it, there again with its marks.
        app.onNodeWithTag("composer").performTextReplacement("fire it slowly")
        app.onNodeWithTag("composer").performTextInputSelection(TextRange(8, 14))
        app.onNodeWithTag("format-underline").performScrollTo().performClick()
        waitUntil("underlined") { typed() == "fire it <u>slowly</u>" }
        send()
        waitUntil("sent underlined, in words without marks") {
            seen.get().filterIsInstance<TimelineItem.Event>().any { one ->
                (one.body as? EventBody.Text)?.let { it.text == "fire it slowly" && it.html == "fire it <u>slowly</u>" } == true
            }
        }
        waitFor("it here", hasText("fire it slowly", substring = true))
        shot("underlined")
        app.onNodeWithTag("format-close").performClick()
        waitUntil("the bar gone") { app.onAllNodes(hasTestTag("format-bar")).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText("fire it slowly", substring = true) and !hasTestTag("composer")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitUntil("its words with the marks") { typed() == "fire it <u>slowly</u>" }
        watching.hashCode()
    }

    /**
     * What the user tells others, from the settings: being online, which another person sees
     * (and the user sees of them, in their details), and how far they have read. Switched
     * off, they are offline to others (at once on asaroton; Synapse may take a minute), and
     * it is kept with the account.
     */
    @Test
    fun onlineStatusAndReadReceiptsAreKeptToOneself() {
        val ann = register("ann$run", "ann-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        runBlocking { ben.createRoom("Plans", listOf(ann), true, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "ben$run")))
        app.onNodeWithText("Plans").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Ben is online, in his details.
        val line = hasText(t("{who} created the room", "who" to "ben$run"))
        revealRoomChange(line)
        waitFor("the line about ben", line)
        app.onNode(line).performClick()
        waitFor("ben online", hasTestTag("person-presence") and hasText(t("Online")))
        shot("presence")
        back()
        waitFor("the conversation again", hasTestTag("composer"))

        // Ann keeps both to herself.
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        openSettings(SettingsPage.PRIVACY)
        waitFor("the switches", hasTestTag("online-status-off"))
        app.onNodeWithTag("read-receipts-off").performScrollTo().performClick()
        waitFor("read receipts off", hasTestTag("read-receipts-on"))
        app.onNodeWithTag("online-status-off").performScrollTo().performClick()
        waitFor("online status off", hasText(t("Off: you appear offline to others.")))
        val quiet = Privacy(readReceipts = false, presence = false, typingNotices = true)
        waitUntil("kept with the account") { runBlocking { account.everyone().single().privacy() } == quiet }
        val gone = System.currentTimeMillis() + 70_000
        var seen: Presence? = null
        while (System.currentTimeMillis() < gone) {
            seen = runBlocking { ben.presenceOf(ann) }
            if (seen is Presence.Offline) break
            Thread.sleep(1000)
        }
        assertTrue("ann offline to ben: $seen", seen is Presence.Offline)
    }

    /**
     * A status of one's own (MSC4426), from the profile: chosen from the suggestions and seen
     * by someone in a room with one; theirs seen in their details; taken away again.
     */
    @Test
    fun aStatusOfOnesOwnIsSetSeenAndCleared() {
        val ann = register("ann$run", "ann-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        runBlocking { ben.createRoom("Studio", listOf(ann), true, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "ben$run")))
        app.onNodeWithText("Studio").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Ben's status, in his details.
        runBlocking { ben.setStatus(Status("📅", "In a meeting")) }
        val line = hasText(t("{who} created the room", "who" to "ben$run"))
        revealRoomChange(line)
        waitFor("the line about ben", line)
        app.onNode(line).performClick()
        waitFor("ben's status", hasTestTag("person-status") and hasText("📅 In a meeting"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))

        // Ann's own, from the suggestions.
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        openSettings(SettingsPage.ACCOUNT)
        waitFor("her status", hasTestTag("set-status"))
        app.onNodeWithTag("set-status").performScrollTo().performClick()
        waitFor("the suggestions", hasText("🌴 ${t("On holiday")}"))
        shot("status")
        app.onNodeWithText("🌴 ${t("On holiday")}").performClick()
        app.onNodeWithTag("save-status").performClick()
        // (The suggestions say the same words. And Ben is not to ask before the server has it:
        // that there is none is not asked about again for ten minutes, unless sync says more.)
        waitUntil("it at the server") { app.onAllNodes(hasTestTag("save-status")).fetchSemanticsNodes().isEmpty() }
        waitFor("it set", hasText("🌴 ${t("On holiday")}"))
        waitUntil("ann's status at ben") { runBlocking { ben.statusOf(ann) } == Status("🌴", t("On holiday")) }
        app.onNodeWithTag("clear-status").performScrollTo().performClick()
        waitFor("it gone", hasText(t("No status")))
        waitUntil("ann's status gone at ben") { runBlocking { ben.statusOf(ann) } == null }
    }

    /**
     * Knocking, both ways: Ann asks to join Ben's room by its address, with why, sees that
     * she asked, is let in and joins; Ben asks to join Ann's, and she lets him in from the
     * bar over her conversation.
     */
    @Test
    fun askingToJoinAndLettingIn() {
        val ann = register("ann$run", "ann-secret-1")
        val benId = register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val bens = runBlocking {
            ben.createRoom("Glaze course", emptyList(), false, null).also { ben.setJoining(it, Joining.ASKING) }
        }
        val askedOfBen = AtomicReference<List<JoinRequest>>(emptyList())
        val listening = ben.subscribeJoinRequests(
            bens,
            object : JoinRequestsListener {
                override fun onUpdate(requests: List<JoinRequest>) = askedOfBen.set(requests)
            },
        ).kept()

        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-join"))
        app.onNodeWithTag("start-join").performClick()
        waitFor("the field for a room to join", hasTestTag("join-sought"))
        app.onNodeWithTag("join-sought").performTextReplacement(bens)
        waitFor("the way to ask", hasTestTag("knock-reason"))
        app.onNodeWithTag("knock-reason").performTextReplacement("for the course")
        app.onNodeWithTag("ask-to-join").performClick()
        waitFor("asked", hasTestTag("asked-to-join"))
        shot("asked-to-join")
        waitUntil("ann's request at ben") { askedOfBen.get().any { it.userId == ann && it.reason == "for the course" } }
        runBlocking { ben.answerJoinRequest(bens, ann, true, null) }
        waitFor("the invitation", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("in the room", hasTestTag("composer"))
        listening.cancel()

        // Ann's own room, which Ben asks to join.
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        val anns = runBlocking {
            val client = account.everyone().single()
            client.createRoom("Wheel room", emptyList(), false, null).also { client.setJoining(it, Joining.ASKING) }
        }
        waitFor("her room", hasText("Wheel room"))
        app.onNodeWithText("Wheel room").performClick()
        waitFor("her conversation", hasTestTag("composer"))
        runBlocking { ben.knock(anns, "may I?") }
        waitFor("the bar", hasText(t("1 person asks to join")))
        shot("join-requests")
        shotInEach("banner-join-requests")
        app.onNodeWithTag("join-requests-view").performClick()
        waitFor("why he asks", hasText("“may I?”"))
        app.onNodeWithTag("let-in").performClick()
        waitUntil("the bar gone") { app.onAllNodes(hasTestTag("join-requests")).fetchSemanticsNodes().isEmpty() }
        waitUntil("ben invited") { runCatching { runBlocking { ben.standing(anns, benId) }.membership }.getOrNull() == Membership.INVITED }
    }

    /**
     * A room upgraded from its settings: Ann, its admin, upgrades a room on version 11 and
     * is in the new room, which leads back to the old; Ben, in the old room, is led to the
     * new one; the list shows it once.
     */
    @Test
    fun aRoomIsUpgradedAndFollowed() {
        val ann = register("ann$run", "ann-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        // A room on version 11, made over the API (the app makes rooms of the server's own version).
        val annToken = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password").put("identifier", JSONObject().put("type", "m.id.user").put("user", "ann$run"))
                    .put("password", "ann-secret-1"),
            ),
        ).getString("access_token")
        val benId = runBlocking { ben.userId() }
        val old = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Old kiln").put("preset", "private_chat").put("room_version", "11")
                    .put("invite", org.json.JSONArray().put(benId)),
                annToken,
            ),
        ).getString("room_id")
        runBlocking { ben.joinRoom(old) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the room", hasText("Old kiln"))
        app.onNodeWithText("Old kiln").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        app.onNodeWithTag("room-title").performClick()
        waitFor("the info", hasTestTag("room-settings"))
        app.onNodeWithTag("room-settings").performScrollTo().performClick()
        waitFor("the version", hasText(t("Room version {version}.", "version" to 11)))
        app.onNodeWithTag("upgrade-room").performScrollTo().performClick()
        waitFor("the question", hasTestTag("upgrade-confirm"))
        app.onNodeWithTag("upgrade-confirm").performClick()
        waitFor("the new room, leading back", hasTestTag("older-messages"))
        waitFor("its box", hasTestTag("composer"))
        shot("upgraded")
        shotInEach("banner-continues")
        // The old room, from there: in place of its box, the way to the new one.
        app.onNodeWithTag("older-messages").performClick()
        waitFor("the old room, replaced", hasTestTag("replaced"))
        shotInEach("banner-replaced")
        app.onNodeWithTag("follow-upgrade").performClick()
        waitFor("the new room again, leading back", hasTestTag("older-messages"))
        waitFor("its box again", hasTestTag("composer"))

        // Ben follows, from the old room.
        val newRoom = runBlocking {
            var found: String? = null
            repeat(100) {
                found = runCatching { ben.followUpgrade(old) }.getOrNull()
                if (found != null) return@runBlocking found
                kotlinx.coroutines.delay(200)
            }
            found
        }
        assertTrue("ben followed", newRoom != null)
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        waitUntil("the old room left out of the list") { app.onAllNodes(hasText("Old kiln")).fetchSemanticsNodes().size == 1 }
    }

    /**
     * A room that `from` (registered here) makes and invites `who` to, with messages from
     * `from` in it as another app would send them: the words, and the formatting that it
     * writes itself. `who` signs in, joins it, and waits for the one with `last` in its words.
     */
    private fun joinedWithFormatting(who: String, from: String, name: String, last: String, messages: List<Pair<String, String?>>) {
        val invited = register("$who$run", "$who-secret-1")
        register("$from$run", "$from-secret-1")
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "$from$run"))
                    .put("password", "$from-secret-1"),
            ),
        ).getString("access_token")
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", name).put("invite", org.json.JSONArray().put(invited)), token),
        ).getString("room_id")
        for ((sent, message) in messages.withIndex()) {
            val (text, html) = message
            val content = JSONObject().put("msgtype", "m.text").put("body", text)
            if (html != null) content.put("format", "org.matrix.custom.html").put("formatted_body", html)
            val path = "/_matrix/client/v3/rooms/${java.net.URLEncoder.encode(room, "UTF-8")}/send/m.room.message/$from-$run-$sent"
            send("PUT", path, content, token)
        }
        signIn("$who$run", "$who-secret-1")
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "$from$run")))
        app.onNodeWithText(name).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the last of them", hasText(last, substring = true))
        app.waitForIdle()
    }

    /** dee's "lunch at one?" itself: not the answer, nor the quote in it (a button of its own). */
    private val lunchItself = hasText("lunch at one?") and !hasText("yes, at the new place") and
        SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)

    /**
     * The app's words for `text` (`t`) as a pattern: the words as they are, each `{name}` in
     * them the pattern that `patterns` gives for it.
     */
    private fun wordsPattern(text: String, vararg patterns: Pair<String, String>): String {
        val given = patterns.toMap()
        val said = t(text)
        val pattern = StringBuilder()
        var at = 0
        for (place in Regex("""\{(\w+)\}""").findAll(said)) {
            pattern.append(Regex.escape(said.substring(at, place.range.first)))
            pattern.append(given[place.groupValues[1]] ?: Regex.escape(place.value))
            at = place.range.last + 1
        }
        return pattern.append(Regex.escape(said.substring(at))).toString()
    }

    /** The words of a message in the conversation, by themselves: found by some of them. */
    private fun wordsOf(some: String) = app.onNode(
        hasText(some, substring = true) and hasAnyAncestor(hasTestTag("messages")),
        useUnmergedTree = true,
    )

    /** How the words of a message, found by some of them, were laid out. */
    private fun laidOut(some: String): TextLayoutResult {
        val laid = mutableListOf<TextLayoutResult>()
        wordsOf(some).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first()
    }

    /** The words of a message, found by some of them, as they are read out, with their links: where something is hidden, how it was laid out is not told. */
    private fun readOut(some: String) = wordsOf(some).fetchSemanticsNode().config[SemanticsProperties.Text].first()

    /**
     * A person's or a room's address written out in a message is a link, as it was written: it
     * opens the person, or shows the room. Among a sender's formatting too, but not in code or
     * in what is hidden, until that is shown.
     */
    @Test
    fun typedAddressesOpenPeopleAndRooms() {
        val ann = register("ann$run", "ann-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val bens = peer("ben$run", "ben-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val alias = "#clay$run:${ann.substringAfter(':')}"
        val written = "Ask ($ben), see $alias."
        val token = JSONObject(bens.session()).getString("access_token")
        val room = runBlocking {
            bens.createRoom("Clay $run", emptyList(), false, null, true, "clay$run")
            bens.createRoom("Plans", listOf(ann), false, null)
        }
        fun say(body: String, html: String? = null) {
            val content = JSONObject().put("msgtype", "m.text").put("body", body).put("m.mentions", JSONObject())
            if (html != null) content.put("format", "org.matrix.custom.html").put("formatted_body", html)
            val path = "/_matrix/client/v3/rooms/${java.net.URLEncoder.encode(room, "UTF-8")}/send/m.room.message"
            send("PUT", "$path/typed-$run-${body.hashCode()}", content, token)
        }
        waitFor("the invitation", hasText("Plans"))
        app.onNodeWithText("Plans").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        say("Dressed $alias", "Dressed <b>$alias</b> <code>$ben</code> <a href=\"https://example.org/help\">$ben</a> <span data-mx-spoiler>hid $ben</span>")
        say(written)

        waitFor("the message, as it was written", hasText(written))
        fun links(some: String) = readOut(some).let { words ->
            words.getLinkAnnotations(0, words.length).sortedBy { it.start }
                .map { words.text.substring(it.start, it.end) to (it.item as? LinkAnnotation.Clickable)?.tag }
        }
        assertEquals(listOf(ben to "person", alias to "matrix"), links("Ask ("))
        shot("typed-addresses")
        waitFor("the formatted one", hasText("Dressed", substring = true))
        val dressed = links("Dressed")
        assertEquals("the room's, once; and the person's in the sender's own link only", listOf(alias, ben), dressed.filter { it.second in listOf("matrix", "person", null) }.map { it.first })
        assertEquals("the person's own is no link: it is code, a link elsewhere, or hidden", 0, dressed.count { it.second == "person" })

        fun touch(part: String) {
            val point = laidOut("Ask (").getBoundingBox(written.indexOf(part) + 1).center
            wordsOf("Ask (").performTouchInput { click(point) }
        }
        touch(ben)
        waitFor("who that is", hasText(ben, substring = true) and !hasAnyAncestor(hasTestTag("messages")))
        app.onNodeWithText(t("Close")).performClick()
        waitUntil("the conversation again") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }
        touch(alias)
        waitFor("the room, before it is joined", hasText("Clay $run") and hasAnyAncestor(hasTestTag("room-preview")))
        app.onNodeWithText(t("Cancel")).performClick()
    }

    /**
     * Paragraphs, lists, quotes and code in a message keep the distances Element has, as on
     * the web and iOS: 16 under each, 4 between the things of a list, none under the last.
     * Measured as how much higher such a message's words are than two lines of words. The
     * other side writes the formatting itself, as another app would send it. A block of code
     * is higher by the room on its ground over and under its lines, as on the web.
     */
    @Test
    fun paragraphsListsQuotesAndCodeKeepTheirDistances() {
        joinedWithFormatting(
            "ned",
            "hal",
            "Notes $run",
            "zeta one",
            listOf(
                "four ways to write two lines" to null,
                "beta one\nbeta two" to "beta one<br>beta two",
                "alpha one\n\nalpha two" to "<p>alpha one</p>\n<p>alpha two</p>\n",
                "gamma one\ngamma two" to "<ul>\n<li>gamma one</li>\n<li>gamma two</li>\n</ul>\n",
                "delta one\ndelta two" to "<blockquote>\n<p>delta one</p>\n</blockquote>\n<p>delta two</p>\n",
                "epsilon one\nepsilon two" to "<pre><code>epsilon one\n</code></pre>\n<p>epsilon two</p>\n",
                "zeta one\nzeta two" to "<ol>\n<li>zeta one</li>\n</ol>\n<p>zeta two</p>\n",
            ),
        )
        // The words of each message, by themselves: how high they are, and what they say.
        fun high(first: String) = wordsOf(first).fetchSemanticsNode().size.height.toFloat()
        fun said(first: String) = wordsOf(first).fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("") { it.text }
        val density = wordsOf("beta one").fetchSemanticsNode().layoutInfo.density
        val (under, between, near) = with(density) { listOf(16.sp.toPx(), 4.sp.toPx(), 1.5.dp.toPx()) }
        // (The room on a block of code's ground: half the words' letters over it, as much under it.)
        val letters = with(density) { laidOut("epsilon one").layoutInput.style.fontSize.toPx() }
        val lines = high("beta one")
        shot("distances")
        assertTrue("two lines of words: $lines", lines > with(density) { 40.dp.toPx() })
        val measured = listOf("alpha", "gamma", "delta", "epsilon", "zeta").associateWith { high("$it one") - lines }
        val wanted = mapOf("alpha" to under, "gamma" to between, "delta" to under, "epsilon" to under + letters, "zeta" to under)
        for ((which, more) in measured) {
            assertEquals(
                "$which: ${if (which == "gamma") "between the things of a list" else "under the first thing"}, in px (all: $measured, wanted $wanted)",
                wanted.getValue(which),
                more,
                near,
            )
        }
        // The words read as before: each thing on a line of its own, and nothing between (but
        // the line break that leaves the room over a block of code that begins a message).
        assertEquals("alpha one\nalpha two", said("alpha one"))
        assertEquals("\u2003• gamma one\n\u2003• gamma two", said("gamma one"))
        assertEquals("delta one\ndelta two", said("delta one"))
        assertEquals("\nepsilon one\nepsilon two", said("epsilon one"))
        assertEquals("1. zeta one\nzeta two", said("zeta one").trimStart('\u2003'))
    }

    /**
     * Code and quotes in a message look as they do on the web: code in a line on a rounded ground of the theme's
     * outline-variant, in a typewriter's letters a little smaller, with a little room either
     * side; a block of code on such a ground as wide as the message, its lines set in from
     * its edge and the spaces that begin them kept; a quote behind a bar of that colour, its
     * words upright, in on-surface-variant, set in from the bar. The distances between them
     * stay. Light, then dark.
     */
    @Test
    fun codeAndQuotesLookAsOnTheWeb() {
        joinedWithFormatting(
            "ida",
            "kai",
            "Kiln log $run",
            "G-12",
            listOf(
                "A quote in a quote, a long line, a list" to "<blockquote>\n<p>outer</p>\n<blockquote>\n<p>inner</p>\n</blockquote>\n" +
                    "<pre><code>quoted(1);\n</code></pre>\n</blockquote>\n" +
                    "<pre><code>let fired = kiln.fire(cone_six, reduction, glaze_blue, glaze_white, kept_for_hours);\n</code></pre>\n" +
                    "<ul>\n<li>then:\n<pre><code>make cool\n</code></pre>\n</li>\n</ul>\n",
                "Code G-12 and a quote" to "<p>Code <code>G-12</code> and</p>\n<blockquote>\n<p>a quote of two<br>lines</p>\n</blockquote>\n" +
                    "<pre><code>fn fire() {\n    kiln(1);\n}\n</code></pre>\n",
            ),
        )
        val laid = laidOut("G-12")
        val text = laid.layoutInput.text
        val density = laid.layoutInput.density
        val letters = with(density) { laid.layoutInput.style.fontSize.toPx() }
        val (under, near, bar) = with(density) { listOf(16.sp.toPx(), 1.5.dp.toPx(), 3.dp.toPx()) }
        // (The room after the bar is the web's `var(--space-m)`, in sp: it grows with the words.)
        val step = bar + with(density) { 12.sp.toPx() }
        // What is read out: the words as they stand, each thing on a line of its own; code in
        // a line with a space that does not break either side of it, and a block with the
        // spaces at the start of its lines kept. (A line break where the room under the block is.)
        val nb = '\u00A0'
        assertEquals("Code ${nb}G-12$nb and\na quote of two\nlines\nfn fire() {\n$nb$nb$nb${nb}kiln(1);\n}\n", text.text)
        val code = text.text.indexOf("G-12")
        val quote = text.text.indexOf("a quote")
        val quoteEnd = text.text.indexOf("lines") + "lines".length
        val block = text.text.indexOf("fn fire")
        val blockEnd = text.text.indexOf("}") + 1
        // Code in a typewriter's letters, 0.9 of the words' size.
        for (at in listOf(code, block, blockEnd - 1)) {
            val styles = text.spanStyles.filter { it.start <= at && at < it.end }
            assertTrue("monospace at $at: $styles", styles.any { it.item.fontFamily == FontFamily.Monospace })
            assertTrue("0.9 of the size at $at: $styles", styles.any { it.item.fontSize == 0.9.em })
        }
        // The quote's words upright, in the quieter colour; set in from the bar's edge by the
        // bar and 12 more.
        val night = app.activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK ==
            Configuration.UI_MODE_NIGHT_YES
        val muted = if (night) 0xFFB3B3B3.toInt() else 0xFF5E5E5E.toInt()
        assertTrue("words upright", laid.layoutInput.style.fontStyle != FontStyle.Italic)
        val inQuote = text.spanStyles.filter { it.start < quoteEnd && quote < it.end }
        assertTrue("the quote upright: $inQuote", inQuote.none { it.item.fontStyle == FontStyle.Italic })
        assertEquals("the quote's colour", muted, inQuote.single { it.item.color.isSpecified }.item.color.toArgb())
        assertEquals("the quote's words after its bar", step, laid.getBoundingBox(quote).left, near)
        // A block's lines set in 0.7 of the letters from its ground's edge.
        assertEquals("the block's lines set in", letters * 0.7f, laid.getBoundingBox(block).left, near)
        // The distances: 16 between the line before the quote and it, 16 between the quote and
        // the block's ground, which reaches half the letters over its first line and as much
        // under its last, to the end of the words.
        val first = laid.getLineForOffset(quote)
        val pad = letters / 2
        assertEquals("over the quote", under, laid.getLineTop(first) - laid.getLineBottom(laid.getLineForOffset(code)), near)
        val groundTop = laid.getLineTop(laid.getLineForOffset(block)) - pad
        val groundBottom = laid.getLineBottom(laid.getLineForOffset(blockEnd - 1)) + pad
        assertEquals("between the quote and the block's ground", under, groundTop - laid.getLineBottom(laid.getLineForOffset(quoteEnd - 1)), near)
        assertEquals("the block's ground to the end of the words", laid.size.height.toFloat(), groundBottom, near)

        // As drawn: the grounds and the bar in the theme's outline-variant, and the message's
        // own ground around them.
        fun look(dark: Boolean) {
            val ground = if (dark) 0xFF3A3A3A.toInt() else 0xFFD4D4D4.toInt()
            val root = app.onRoot()
            val origin = root.fetchSemanticsNode().boundsInWindow
            val at = wordsOf("G-12").fetchSemanticsNode().boundsInWindow
            val image = root.captureToImage().asAndroidBitmap()
            fun colour(what: String, x: Float, y: Float): Int =
                image.getPixel((at.left - origin.left + x).toInt(), (at.top - origin.top + y).toInt())
                    .also { android.util.Log.i("smaltino-test", "$what at $x,$y: ${Integer.toHexString(it)}") }
            fun middle(line: Int) = (laid.getLineTop(line) + laid.getLineBottom(line)) / 2
            // Code in a line: on its ground where the room before it is (no letter there),
            // and the message's ground before that.
            val onCode = laid.getLineBaseline(laid.getLineForOffset(code)) - letters * 0.3f
            assertEquals("code's ground", ground, colour("code's ground", laid.getBoundingBox(code - 1).center.x, onCode))
            val message = colour("the message's ground", laid.getBoundingBox(code - 2).center.x, onCode)
            assertTrue("the message's ground, not code's", message != ground)
            // The quote's bar, 3 wide, then the message's ground up to its words.
            val quoteLine = middle(first)
            assertEquals("the bar", ground, colour("the bar", bar / 2, quoteLine))
            assertEquals("after the bar", message, colour("after the bar", bar + (step - bar) / 2, quoteLine))
            // The block's ground: at its edge before its lines, inside it over its first line,
            // and past the end of its longest line, into the room kept at the words' end; the
            // message's ground just over it.
            val blockLine = middle(laid.getLineForOffset(block))
            assertEquals("the block's ground before its lines", ground, colour("block, left", letters * 0.35f, blockLine))
            assertEquals("the block's ground over its first line", ground, colour("block, top", letters * 0.35f, groundTop + 3))
            assertEquals("the message's ground over the block", message, colour("over the block", letters * 0.35f, groundTop - 3))
            assertEquals("the block's ground past its lines", ground, colour("block, right", laid.size.width + letters * 0.35f, blockLine))
        }
        look(dark = night)
        shot("code-and-quotes")
        // A quote in a quote stands behind a bar more; a block in a quote is set in past the
        // quote's bar; a line too long for the message is broken, on the block's ground; a
        // block in a thing of a list is code on each of its lines, under the thing's words.
        val more = laidOut("outer")
        val said = more.layoutInput.text.text
        fun left(of: String) = more.getBoundingBox(said.indexOf(of)).left
        fun line(of: String) = more.getLineForOffset(said.indexOf(of))
        assertEquals("the outer quote's words", step, left("outer"), near)
        assertEquals("the inner quote's words", 2 * step, left("inner"), near)
        assertEquals("a block in a quote", step + letters * 0.7f, left("quoted(1)"), near)
        assertEquals("a block not in one", letters * 0.7f, left("let fired"), near)
        assertTrue("the long line broken", line("let fired") < line("kept_for_hours"))
        assertTrue("the block in the list under the thing's words", line("then:") < line("make cool"))
        // And dark (or light, where the device is dark).
        app.runOnUiThread { Appearance.choose(app.activity, if (night) Brightness.LIGHT else Brightness.DARK) }
        waitUntil("drawn the other way") {
            (android.graphics.Color.luminance(app.onRoot().captureToImage().asAndroidBitmap().getPixel(4, 4)) < 0.5f) != night
        }
        app.waitForIdle()
        try {
            look(dark = !night)
            shot("code-and-quotes-other")
        } finally {
            app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
        }
    }

    /**
     * A block of code keeps the lines its writer wrote and breaks one too long for the
     * message where it reaches the block's edge (all of it in sight, nothing to scroll
     * sideways), as on the web and iOS. A button in the block's top right corner copies the
     * block, and nothing else of the message, and covers none of its lines; a long press on
     * it is the message's, as anywhere on it. Where a message holds exactly one block, its
     * actions copy that too; of two, each block's button copies its own.
     */
    @Test
    fun aBlockOfCodeBreaksItsLongLinesAndItsButtonCopiesIt() {
        val code = "fn fire(kiln: &mut Kiln) {\n" +
            "    let fired = kiln.fire(cone_six, reduction, glaze_blue, glaze_white, kept_for_hours, cooled_slowly);\n" +
            "    log(\"https://example.org/kilns/the-big-one/firings/2026-11-27/cone-six-reduction-glaze-blue-and-white\");\n" +
            "}"
        val written = code.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")
        joinedWithFormatting(
            "uma",
            "vic",
            "Kiln code $run",
            "Two blocks",
            listOf(
                "The firing, with cone_six:\n\n```rust\n$code\n```" to
                    "<p>The firing, with <code>cone_six</code>:</p>\n<pre><code class=\"language-rust\">$written\n</code></pre>\n",
                "Two blocks: first(1); and second(2);" to
                    "<p>Two blocks:</p>\n<pre><code>first(1);\n</code></pre>\n<p>and</p>\n<pre><code>second(2);\n</code></pre>\n",
            ),
        )
        shot("codeblock")
        val laid = laidOut("The firing")
        val said = laid.layoutInput.text.text
        val density = laid.layoutInput.density
        val letters = with(density) { laid.layoutInput.style.fontSize.toPx() }
        val near = with(density) { 1.5.dp.toPx() }
        fun line(of: String) = laid.getLineForOffset(said.indexOf(of).also { assertTrue("$of in: $said", it >= 0) })
        // Each line that was written begins a line; the long ones are broken, an address too.
        assertTrue("the lines as written", line("fn fire") < line("let fired") && line("let fired") < line("log(") && line("log(") < line("}"))
        assertTrue("the long line broken", line("let fired") < line("cooled_slowly"))
        assertTrue("the address broken", line("https://") < line("blue-and-white"))
        // No line runs past the words: what is laid out stays inside the message.
        for (n in 0 until laid.lineCount) assertTrue("line $n within the words", laid.getLineRight(n) <= laid.size.width + 0.5f)
        val words = wordsOf("The firing").fetchSemanticsNode().boundsInRoot
        assertTrue("the words within the screen: $words", words.right <= app.onRoot().fetchSemanticsNode().boundsInRoot.right)

        // The button: one for each block, the first in the first message's block, in its top
        // right corner (32 drawn, 2 from the corner) with the touch of 48 around that, beside
        // the block's lines rather than over them.
        val buttons = app.onAllNodes(hasContentDescription(t("Copy code")) and hasClickAction())
        waitUntil("a button for each block") { buttons.fetchSemanticsNodes().size == 3 }
        val (first, second) = buttons.fetchSemanticsNodes().sortedBy { it.boundsInRoot.top }
        val touch = with(density) { 48.dp.toPx() }
        assertEquals("its touch, across", touch, first.boundsInRoot.width, near)
        assertEquals("its touch, down", touch, first.boundsInRoot.height, near)
        val groundTop = words.top + laid.getLineTop(line("fn fire")) - letters / 2
        val (inset, drawn, gap) = with(density) { listOf(2.dp.toPx(), 32.dp.toPx(), 6.dp.toPx()) }
        assertEquals("over the block's first line", groundTop + inset + drawn / 2, first.boundsInRoot.center.y, near)
        assertEquals("beside the lines", words.right + gap + drawn / 2, first.boundsInRoot.center.x, near)
        assertTrue("the second message's below: ${second.boundsInRoot}", second.boundsInRoot.top > words.bottom)

        // A touch on it copies the block's words as written, and nothing else. Android says
        // so itself from Android 13 on; before that, the app's toast does.
        val board = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
        fun copied(): String? {
            var text: String? = null
            instrumentation.runOnMainSync { text = board?.primaryClip?.getItemAt(0)?.text?.toString() }
            return text
        }
        fun clear() = instrumentation.runOnMainSync { board?.setPrimaryClip(android.content.ClipData.newPlainText("test", "before")) }
        clear()
        clickCopy(0)
        waitUntil("the block copied") { copied() == code }
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU) {
            waitFor("word that it was copied", hasText(t("Code copied.")))
        } else {
            app.waitForIdle()
            assertEquals("no word of the app's beside Android's own", 0, app.onAllNodesWithTag("toast").fetchSemanticsNodes().size)
        }
        assertEquals("no actions come up for it", 0, app.onAllNodes(hasText(t("Copy text"))).fetchSemanticsNodes().size)
        shot("codeblock-copied")

        // A long press on the button is the message's: its actions, which copy the block too.
        clear()
        copyButtons()[0].performTouchInput { longClick() }
        waitFor("the message's actions", hasText(t("Copy text")))
        expandSheet()
        app.onNode(hasText(t("Copy code"))).performClick()
        waitUntil("the block copied from the actions") { copied() == code }

        // Of two blocks, each button copies its own; the actions offer neither.
        clickCopy(1)
        waitUntil("the first of two") { copied() == "first(1);" }
        clickCopy(2)
        waitUntil("the second of two") { copied() == "second(2);" }
        wordsOf("Two blocks").performTouchInput { longClick() }
        waitFor("its actions", hasText(t("Copy text")))
        assertEquals("no one block to copy", 0, app.onAllNodes(hasText(t("Copy code"))).fetchSemanticsNodes().size)
        back()
    }

    /**
     * Code among words copies itself, as there is no room for a button beside it in a
     * sentence: a touch on a piece copies its words as written, and
     * nothing else; a long press is the message's, as anywhere on it, and copies nothing.
     * Those who hear the screen read find "Copy code" among the message's actions, and where
     * there are several pieces, each by its words. Code in a link stays a link. As on the web
     * and iOS.
     */
    @Test
    fun codeAmongWordsIsCopiedByATouch() {
        val glazed = "glaze <blue> & white"
        joinedWithFormatting(
            "wim",
            "xan",
            "Kiln words $run",
            "One piece",
            listOf(
                "Fire it at `cone_six` with `$glazed`, as [`the_kiln`](https://example.org/kiln) says." to
                    "<p>Fire it at <code>cone_six</code> with <code>glaze &lt;blue&gt; &amp; white</code>, as " +
                    "<a href=\"https://example.org/kiln\"><code>the_kiln</code></a> says.</p>\n",
                "One piece: `kiln_shelf`" to "<p>One piece: <code>kiln_shelf</code></p>\n",
            ),
        )
        val board = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
        fun copied(): String? {
            var text: String? = null
            instrumentation.runOnMainSync { text = board?.primaryClip?.getItemAt(0)?.text?.toString() }
            return text
        }
        fun clear() = instrumentation.runOnMainSync { board?.setPrimaryClip(android.content.ClipData.newPlainText("test", "before")) }
        val words = wordsOf("Fire it at")
        val laid = laidOut("Fire it at")
        val said = laid.layoutInput.text.text
        // The middle of a piece of the words, where the words are drawn.
        fun middleOf(piece: String): Offset {
            val at = said.indexOf(piece).also { assertTrue("$piece in: $said", it >= 0) }
            return laid.getBoundingBox(at + piece.length / 2).center
        }
        // Code in a link is the link's: it does not copy.
        val links = laid.layoutInput.text.getLinkAnnotations(0, said.length).sortedBy { it.start }
        assertEquals(
            "the pieces that copy, and the link",
            listOf(" cone_six " to true, " $glazed " to true, " the_kiln " to false),
            links.map { said.substring(it.start, it.end) to (it.item is LinkAnnotation.Clickable) },
        )
        // The pieces that copy look as code, not as links: not underlined (2026-12-10).
        for (piece in links.filter { it.item is LinkAnnotation.Clickable }) {
            assertEquals(
                "the look of ${said.substring(piece.start, piece.end)}",
                TextDecoration.None,
                (piece.item as LinkAnnotation.Clickable).styles?.style?.textDecoration,
            )
        }

        // A touch on a piece copies its words as written. Android says so itself from Android
        // 13 on; before that, the app's toast does. No actions come up for it.
        clear()
        words.performTouchInput { click(middleOf("cone_six")) }
        waitUntil("the first piece copied") { copied() == "cone_six" }
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU) {
            waitFor("word that it was copied", hasText(t("Code copied.")))
        }
        app.waitForIdle()
        assertEquals("no actions come up for it", 0, app.onAllNodes(hasText(t("Copy text"))).fetchSemanticsNodes().size)
        words.performTouchInput { click(middleOf("blue")) }
        waitUntil("the second piece copied, as written") { copied() == glazed }

        // A long press on a piece is the message's: its actions, and nothing copied.
        clear()
        words.performTouchInput { longClick(middleOf("cone_six")) }
        waitFor("the message's actions", hasText(t("Copy text")))
        app.waitForIdle()
        assertEquals("nothing copied by the long press", "before", copied())
        back()
        waitUntil("the actions gone") { app.onAllNodes(hasText(t("Copy text"))).fetchSemanticsNodes().isEmpty() }

        // To those who hear the screen read: an action for each piece among the message's,
        // named by its words where there are several, and just "Copy code" where there is one.
        fun actionsOf(some: String) = app.onNode(
            hasText(some, substring = true) and hasAnyAncestor(hasTestTag("messages")) and
                SemanticsMatcher.keyIsDefined(SemanticsActions.CustomActions),
        ).fetchSemanticsNode().config[SemanticsActions.CustomActions]
        assertEquals(
            "the actions of the message with two pieces",
            listOf(t("Copy code: {code}", "code" to "cone_six"), t("Copy code: {code}", "code" to glazed)),
            actionsOf("Fire it at").map { it.label },
        )
        val one = actionsOf("One piece").filter { it.label.startsWith(t("Copy code")) }
        assertEquals("the action of the message with one", listOf(t("Copy code")), one.map { it.label })
        clear()
        app.runOnUiThread { one.single().action() }
        waitUntil("the one piece copied by its action") { copied() == "kiln_shelf" }
    }

    /**
     * What its writer hid (a spoiler) is kept from everyone alike until it is opened: who hears
     * the screen read is told that something is hidden, and not its words, which were only
     * drawn in the colour of their cover. A touch opens it, or an action of the message, one for
     * each; then its words are read as any other. All of it is hidden, also where there are
     * words in a colour of their own in it. As on the web and iOS.
     */
    @Test
    fun whatAMessageHidesIsNotReadOutUntilItIsOpened() {
        joinedWithFormatting(
            "ida",
            "jon",
            "Endings $run",
            "That is all",
            listOf(
                "The ending: the red pot survives. And the thief is Oskar, see https://example.org/thief, or so they say." to
                    "<p>The ending: <span data-mx-spoiler>the <span data-mx-color=\"#ff0000\">red</span> <b>pot</b> survives</span>. And the thief is " +
                    "<span data-mx-spoiler=\"who\"><i>Oskar</i>, see <a href=\"https://example.org/thief\">the <code>proof</code></a></span>, or so they say.</p>",
                "That is all" to null,
            ),
        )
        // What Android tells a screen reader of the screen: every node's words, and what can be
        // done with it.
        fun told(): String {
            val said = StringBuilder()
            fun read(node: AccessibilityNodeInfo?) {
                if (node == null) return
                for (words in listOf(node.text, node.contentDescription) + node.actionList.map { it.label }) if (words != null) said.append(words).append('\n')
                for (n in 0 until node.childCount) read(node.getChild(n))
            }
            read(instrumentation.uiAutomation.rootInActiveWindow)
            return said.toString()
        }
        val pot = Regex("""\b(red|pot|survives)\b""")
        val thief = Regex("""\b(Oskar|see|proof|example)\b""")
        val hidden = t("hidden text")
        fun saidOfIt() = wordsOf("The ending").fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("")
        fun actions() = wordsOf("The ending").fetchSemanticsNode().config.getOrNull(SemanticsActions.CustomActions).orEmpty()

        waitUntil("the message told to a screen reader") { "The ending" in told() }
        shot("hidden-covered")
        val before = told()
        assertEquals("hidden words told to a screen reader", emptyList<String>(), (pot.findAll(before) + thief.findAll(before)).map { it.value }.toList())
        assertEquals("what is read out", "The ending: $hidden. And the thief is (who) $hidden, or so they say.", saidOfIt())
        assertEquals(
            "the message's actions",
            listOf(t("Show hidden text, {n} of {total}", "n" to 1, "total" to 2), t("Show hidden text, {n} of {total}", "n" to 2, "total" to 2)),
            actions().map { it.label },
        )
        val high = wordsOf("The ending").fetchSemanticsNode().size.height

        // A touch on the first opens that one, and it alone.
        val covers = app.onAllNodes(hasClickAction() and hasParent(hasText("The ending", substring = true)), useUnmergedTree = true)
        assertEquals("what can be touched in it", 2, covers.fetchSemanticsNodes().size)
        covers.onFirst().performTouchInput { click() }
        waitUntil("the first opened") { "the red pot survives" in told() }
        shot("hidden-one-opened")
        assertEquals("the other still covered", emptyList<String>(), thief.findAll(told()).map { it.value }.toList())
        assertEquals("what is read out then", "The ending: the red pot survives. And the thief is (who) $hidden, or so they say.", saidOfIt())
        assertEquals("the words as high as they were covered", high, wordsOf("The ending").fetchSemanticsNode().size.height)

        // The message's action opens the other: all of it is there, and its link.
        val left = actions()
        assertEquals("the action left", listOf(t("Show hidden text")), left.map { it.label })
        app.runOnUiThread { left.single().action() }
        waitUntil("the second opened") { "Oskar, see the" in told() }
        assertEquals("no action left", 0, actions().size)
        val laid = laidOut("The ending").layoutInput.text
        val links = laid.getLinkAnnotations(0, laid.length).map { laid.substring(it.start, it.end) to (it.item as? LinkAnnotation.Url)?.url }
        assertTrue("its link: $links", links.any { (words, address) -> "proof" in words && address == "https://example.org/thief" })
        shot("hidden-opened")
    }

    /**
     * A table in a message is drawn as a grid, as on the web and iOS: its cells in rows and
     * columns, each column as wide as its widest cell, a thin line of the theme's
     * outline-variant around each cell; a heading in bold, standing in the middle unless its
     * writer aligned it; each cell's words as its writer aligned them (markdown's `:-:` and
     * `--:`, which the core keeps as `align`); code, links in the cells as anywhere. It
     * keeps the room of a paragraph from the words around it. A table wider than the message
     * scrolls sideways inside it rather than squeezing its cells, and no cell is wider than
     * the message: the words of a long one break. The message's actions copy its text as it
     * was written. Light, then dark.
     */
    @Test
    fun aTableIsDrawnAsAGrid() {
        val written = "The kilns:\n\n| Kiln | Cone | Hours | Log |\n|---|:-:|--:|---|\n" +
            "| big one | six | 12 h | `fire(6)` |\n| small | ten | 9 h | [the firings](https://example.org/kilns) |\n\nThat is all."
        val long = "Crawled where the glaze ran thick over the shoulder of the pot and pooled in the foot ring, a pity"
        joinedWithFormatting(
            "ora",
            "pim",
            "Pots $run",
            "glaze_white_matte",
            listOf(
                written to "<p>The kilns:</p>\n<table>\n<thead>\n<tr>\n<th>Kiln</th>\n<th style=\"text-align: center\">Cone</th>\n" +
                    "<th style=\"text-align: right\">Hours</th>\n<th>Log</th>\n</tr>\n</thead>\n<tbody>\n" +
                    "<tr>\n<td>big one</td>\n<td style=\"text-align: center\">six</td>\n<td style=\"text-align: right\">12 h</td>\n" +
                    "<td><code>fire(6)</code></td>\n</tr>\n<tr>\n<td>small</td>\n<td style=\"text-align: center\">ten</td>\n" +
                    "<td style=\"text-align: right\">9 h</td>\n<td><a href=\"https://example.org/kilns\">the firings</a></td>\n</tr>\n" +
                    "</tbody>\n</table>\n<p>That is all.</p>\n",
                "Glazes" to "<table><tr><th>Glaze</th><th>Firing</th><th>Notes</th><th>Next</th></tr>" +
                    "<tr><td>glaze_blue_celadon_reduction</td><td>cone_nine_oxidation_slow</td><td>$long</td>" +
                    "<td>glaze_white_matte</td></tr></table>",
            ),
        )
        val density = wordsOf("big one").fetchSemanticsNode().layoutInfo.density
        val (under, near, padding) = with(density) { listOf(16.sp.toPx(), 1.5.dp.toPx(), 8.dp.toPx()) }
        fun cell(some: String): Rect = app.onNode(
            hasAnyDescendant(hasText(some, substring = true)) and (hasTestTag("table-cell") or hasTestTag("table-heading")),
            useUnmergedTree = true,
        ).fetchSemanticsNode().boundsInRoot
        fun words(some: String): Rect = wordsOf(some).fetchSemanticsNode().boundsInRoot
        val tables = app.onAllNodes(hasTestTag("message-table"), useUnmergedTree = true).fetchSemanticsNodes().sortedBy { it.boundsInRoot.top }
        assertEquals("two tables", 2, tables.size)
        val (kilns, glazes) = tables

        // A grid: three rows of four cells, each row's cells level, each column's in line.
        val grid = listOf(listOf("Kiln", "Cone", "Hours", "Log"), listOf("big one", "six", "12 h", "fire(6)"), listOf("small", "ten", "9 h", "the firings"))
        val inKilns = hasAnyAncestor(hasTestTag("message-table") and hasAnyDescendant(hasText("big one")))
        val cells = app.onAllNodes(inKilns and (hasTestTag("table-cell") or hasTestTag("table-heading")), useUnmergedTree = true).fetchSemanticsNodes()
        assertEquals("its cells: ${cells.map { it.boundsInRoot }} in ${kilns.boundsInRoot}, the other ${glazes.boundsInRoot}", 12, cells.size)
        for (row in grid) for (other in row) assertEquals("$other level with ${row[0]}", cell(row[0]).top, cell(other).top, 0.5f)
        for (c in 0 until 4) for (row in grid) {
            assertEquals("${row[c]} under ${grid[0][c]}", cell(grid[0][c]).left, cell(row[c]).left, 0.5f)
            assertEquals("${row[c]} as wide as ${grid[0][c]}", cell(grid[0][c]).width, cell(row[c]).width, 0.5f)
        }
        assertTrue("the columns side by side", (0 until 3).all { cell(grid[0][it]).right < cell(grid[0][it + 1]).left })
        assertEquals("the narrow one does not scroll", 0f, kilns.config[SemanticsProperties.HorizontalScrollAxisRange].maxValue(), 0.5f)
        // The headings bold; the rest not.
        fun bold(some: String) = laidOut(some).layoutInput.text.spanStyles.any { it.item.fontWeight == FontWeight.Bold }
        assertTrue("headings in bold", grid[0].all(::bold))
        assertTrue("cells not", grid[1].take(3).none(::bold))
        // Where the words stand in their cells: a heading in the middle, as in a browser, but
        // where its writer aligned it; the other cells as written, at the start where not said.
        fun middle(some: String) = abs(words(some).center.x - cell(some).center.x)
        assertTrue("Kiln in the middle: ${middle("Kiln")}", middle("Kiln") < near)
        assertTrue("Cone in the middle", middle("Cone") < near)
        assertTrue("six in the middle", middle("six") < near)
        assertEquals("Hours at the right", cell("Hours").right - padding, words("Hours").right, near)
        assertEquals("12 h at the right", cell("12 h").right - padding, words("12 h").right, near)
        assertEquals("big one at the start", cell("big one").left + padding, words("big one").left, near)
        assertEquals("small at the start", cell("small").left + padding, words("small").left, near)
        // Code in a cell is code; a link is a link.
        val code = laidOut("fire(6)").layoutInput.text
        assertTrue("code's letters: ${code.spanStyles}", code.spanStyles.any { it.item.fontFamily == FontFamily.Monospace })
        val link = laidOut("the firings").layoutInput.text
        assertEquals("the link", "https://example.org/kilns", (link.getLinkAnnotations(0, link.length).single().item as LinkAnnotation.Url).url)
        // The room of a paragraph over and under the table.
        val before = laidOut("The kilns:")
        assertEquals("over the table", under, kilns.boundsInRoot.top - (words("The kilns:").top + before.getLineBottom(0)), near)
        val after = laidOut("That is all.")
        val afterLine = after.getLineForOffset(after.layoutInput.text.text.indexOf("That"))
        assertEquals("under the table", under, words("That is all.").top + after.getLineTop(afterLine) - kilns.boundsInRoot.bottom, near)

        // As drawn: a line of the theme's outline-variant between the rows and around the
        // cells, and the message's ground inside them.
        fun look(dark: Boolean) {
            val line = if (dark) 0xFF3A3A3A.toInt() else 0xFFD4D4D4.toInt()
            val root = app.onRoot()
            val origin = root.fetchSemanticsNode().boundsInRoot
            var image = root.captureToImage().asAndroidBitmap()
            fun colour(what: String, x: Float, y: Float): Int = image.getPixel((x - origin.left).toInt(), (y - origin.top).toInt())
                .also { android.util.Log.i("smaltino-test", "$what at $x,$y: ${Integer.toHexString(it)}") }
            val heading = cell("Cone")
            val first = cell("six")
            // (Once the colours have come over from the other look, which takes a moment.)
            waitUntil("the line under the headings in ${Integer.toHexString(line)}") {
                image = root.captureToImage().asAndroidBitmap()
                colour("under the headings", heading.center.x, (heading.bottom + first.top) / 2) == line
            }
            assertEquals("the line between two cells", line, colour("between cells", (cell("Kiln").right + heading.left) / 2, heading.center.y))
            assertEquals("the line round the table", line, colour("round the table", heading.center.x, heading.top - 0.5f))
            val ground = colour("in a cell", heading.left + padding / 2, heading.center.y)
            assertTrue("the message's ground in a cell", ground != line)
        }
        val night = app.activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        look(dark = night)
        shot("table")

        // The wide one scrolls sideways inside the message: no wider than the message, its
        // cells as wide as their words (one line each), but for the long one, which is no
        // wider than the message and breaks its words.
        val range = glazes.config[SemanticsProperties.HorizontalScrollAxisRange]
        assertTrue("it scrolls: ${range.maxValue()}", range.maxValue() > 0f)
        val bubble = glazes.boundsInRoot
        assertTrue("no wider than the screen: $bubble", bubble.right <= app.onRoot().fetchSemanticsNode().boundsInRoot.right)
        for (some in listOf("glaze_blue_celadon_reduction", "cone_nine_oxidation_slow", "Glaze", "Firing")) {
            assertEquals("$some on one line", 1, laidOut(some).lineCount)
        }
        val crawled = laidOut("Crawled")
        assertTrue("the long one broken: ${crawled.lineCount}", crawled.lineCount > 1)
        // (Its whole size, of which a part is out of sight.)
        val crawledWide = app.onNode(hasAnyDescendant(hasText("Crawled", substring = true)) and hasTestTag("table-cell"), useUnmergedTree = true)
            .fetchSemanticsNode().size.width
        assertTrue("the long one no wider than the table: $crawledWide ${bubble.width}", crawledWide <= bubble.width + 0.5f)
        // A finger moves it sideways; at its end, its last cell is in sight.
        val wide = app.onNode(hasTestTag("message-table") and hasAnyDescendant(hasText("Crawled", substring = true)), useUnmergedTree = true)
        fun scrolled() = wide.fetchSemanticsNode().config[SemanticsProperties.HorizontalScrollAxisRange].value()
        assertEquals("not scrolled yet", 0f, scrolled(), 0.5f)
        // Its frame whole at the message's corners: it begins the message, its top corners
        // at those of what the message holds, which were rounded off with Radius.s and cut
        // its lines there (until 2026-12-03). The 8 dp of its top line and of its side
        // nearest each corner are of the line's colour: the left one now, the right one
        // at its end.
        val edge = if (night) 0xFF3A3A3A.toInt() else 0xFFD4D4D4.toInt()
        fun cornerWhole(right: Boolean) {
            val frame = wide.fetchSemanticsNode().boundsInRoot
            val origin = app.onRoot().fetchSemanticsNode().boundsInRoot
            val image = app.onRoot().captureToImage().asAndroidBitmap()
            val x = (if (right) frame.right - 1 else frame.left).toInt() - origin.left.toInt()
            val y = frame.top.toInt() - origin.top.toInt()
            val inward = if (right) -1 else 1
            val reach = with(density) { 8.dp.roundToPx() }
            val cut = (0 until reach).flatMap { i -> listOf(x + inward * i to y, x to y + i) }
                .filter { (px, py) -> image.getPixel(px, py) != edge }
            assertTrue("the ${if (right) "right" else "left"} corner's lines whole, not at $cut (in $frame)", cut.isEmpty())
        }
        cornerWhole(right = false)
        assertEquals("the last cell out of sight", 0f, cell("glaze_white_matte").width, 0.5f)
        wide.performTouchInput { swipe(Offset(width * 0.9f, centerY), Offset(width * 0.1f, centerY), 400) }
        waitUntil("scrolled sideways") { scrolled() > 0f }
        wide.performSemanticsAction(SemanticsActions.ScrollBy) { it(range.maxValue(), 0f) }
        waitUntil("at the end") { abs(scrolled() - range.maxValue()) < 1f }
        val last = cell("glaze_white_matte")
        assertTrue("the last cell in sight: $last in $bubble", last.width > 0f && last.right <= bubble.right + 0.5f)
        cornerWhole(right = true)
        shot("table-scrolled")

        // The message's text, copied from its actions, as it was written: a row on each line.
        val board = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
        instrumentation.runOnMainSync { board?.setPrimaryClip(android.content.ClipData.newPlainText("test", "before")) }
        wordsOf("six").performTouchInput { longClick() }
        waitFor("its actions", hasText(t("Copy text")))
        app.onNode(hasText(t("Copy text"))).performClick()
        waitUntil("the text copied") {
            var text: String? = null
            instrumentation.runOnMainSync { text = board?.primaryClip?.getItemAt(0)?.text?.toString() }
            text == written
        }

        // And dark (or light, where the device is dark).
        app.runOnUiThread { Appearance.choose(app.activity, if (night) Brightness.LIGHT else Brightness.DARK) }
        waitUntil("drawn the other way") {
            (android.graphics.Color.luminance(app.onRoot().captureToImage().asAndroidBitmap().getPixel(4, 4)) < 0.5f) != night
        }
        app.waitForIdle()
        try {
            look(dark = !night)
            shot("table-other")
        } finally {
            app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
        }
    }

    /** The buttons that copy a block of code, from the top of the screen down. */
    private fun copyButtons() =
        app.onAllNodes(hasContentDescription(t("Copy code")) and hasClickAction()).fetchSemanticsNodes()
            .sortedBy { it.boundsInRoot.top }
            .map { node -> app.onNode(SemanticsMatcher("node ${node.id}") { it.id == node.id }) }

    /** Touches the `n`th button that copies a block of code, from the top. */
    private fun clickCopy(n: Int) {
        copyButtons()[n].performClick()
        app.waitForIdle()
    }
}
