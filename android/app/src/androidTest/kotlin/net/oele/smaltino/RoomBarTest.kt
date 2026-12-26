package net.oele.smaltino

import android.content.Context
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.File
import java.net.URLEncoder
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * At an accessibility size of text (a font scale of 2, Android 14's largest) the bar over a
 * conversation is one row, as at the usual sizes (the owner's choice, 2026-12-11; the same on
 * the web and iOS: docs/STYLE.md, "Large text"): the way back, the room's picture, its name on
 * one line, cut short where it is long, nothing under it, and "More", whose menu holds the bar's
 * buttons (what is pinned, the call, the search) and the room's info, each doing what its
 * button does. At the usual size the buttons stand in the bar and there is no
 * "More". The device's font scale is set for the test and put back after it; whatever runs the
 * tests puts it back too (a run stopped half-way would leave it).
 */
@RunWith(AndroidJUnit4::class)
class RoomBarTest : AppTest() {
    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    @After
    fun usualFontScale() = fontScale(1f)

    private fun at(matcher: SemanticsMatcher): Rect =
        app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().first().boundsInWindow

    /** Whether something is there: in the tree as a screen reader has it, or (`unmerged`) each part by itself. */
    private fun shown(matcher: SemanticsMatcher, unmerged: Boolean = false): Boolean =
        app.onAllNodes(matcher, useUnmergedTree = unmerged).fetchSemanticsNodes().isNotEmpty()

    /**
     * The app started again shows the conversation, or the list, and the conversation is opened
     * from there. (Not by its name in its own bar, which may be there a moment before the box
     * for a message is: that opens its info.)
     */
    private fun openAgain(name: SemanticsMatcher) {
        val row = name and hasClickAction() and !hasTestTag("room-title")
        waitUntil("the app at twice the size") { shown(hasTestTag("composer")) || shown(row) }
        if (!shown(hasTestTag("composer"))) app.onAllNodes(row).onFirst().performClick()
    }

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /**
     * Back, until what [matcher] finds is there again: a page with a field (the search) puts
     * its keyboard away with the first Back, and goes with the next.
     */
    private fun backTo(what: String, matcher: SemanticsMatcher) {
        repeat(3) {
            back()
            if (runCatching { app.waitUntil(5_000) { shown(matcher) } }.isSuccess) return
        }
        waitFor(what, matcher)
    }

    /** Opens the bar's "More" and touches its item `tag` (RoomBar.kt). */
    private fun fromMore(tag: String) {
        app.onNodeWithTag("room-more").performClick()
        waitFor("the bar's menu", hasTestTag("room-more-$tag"))
        app.onNodeWithTag("room-more-$tag").performClick()
        app.waitForIdle()
    }

    /**
     * The reading view is gone (it was a button of this bar): what it kept on the device, the
     * rooms chosen for it in a file of preferences of its own, is deleted as the app starts.
     */
    @Test
    fun whatTheReadingViewKeptIsDeletedAsTheAppStarts() {
        val context = instrumentation.targetContext
        val file = File(context.dataDir, "shared_prefs/reading.xml")
        assertTrue("the app started without it", !file.exists())
        assertTrue("kept, as an earlier version kept it", context.getSharedPreferences("reading", Context.MODE_PRIVATE).edit().putBoolean("!kiln:lab", true).commit())
        assertTrue("its file", file.exists())
        SmaltinoApplication.forgetLeftBehind(context)
        assertTrue("its file deleted", !file.exists())
        assertTrue("nothing left of it", context.getSharedPreferences("reading", Context.MODE_PRIVATE).all.isEmpty())
    }

    @Test
    fun bothDirectCallChoicesMoveIntoMoreAtLargeText() {
        register("ida$run", "ida-secret-1")
        val jon = register("jon$run", "jon-secret-1")
        val other = peer("jon$run", "jon-secret-1")
        signIn("ida$run", "ida-secret-1")
        waitFor("the empty list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        runBlocking {
            other.setDisplayName("Jon Potters")
            other.joinRoom(mine.startDirectChat(jon))
        }
        val name = hasText("Jon Potters")
        waitFor("the conversation", name)
        app.onNode(name).performClick()
        waitFor("the voice button", hasTestTag("voice-call"))
        waitFor("the video button", hasTestTag("video-call"))
        fontScale(2f)
        startAgain()
        openAgain(name)
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("More", hasTestTag("room-more"))
        for (tag in listOf("voice-call", "video-call", "call-start")) {
            assertTrue("no $tag in the bar", !shown(hasTestTag(tag)))
        }
        app.onNodeWithTag("room-more").performClick()
        val voice = hasTestTag("room-more-voice-call") and hasText(t("Voice call"))
        val video = hasTestTag("room-more-video-call") and hasText(t("Video call"))
        waitFor("voice in More", voice)
        waitFor("video in More", video)
        assertTrue("voice before video", at(hasTestTag("room-more-voice-call")).bottom <= at(hasTestTag("room-more-video-call")).top)
        assertTrue("no third call action", !shown(hasTestTag("room-more-call")))
        assertTrue("room info is still present", shown(hasTestTag("room-more-info")))
        shot("dm-call-more")
        back()
        waitUntil("the menu away") { !shown(hasTestTag("room-more-info")) }
    }

    @Test
    fun atAnAccessibilitySizeTheRoomsBarIsOneRowWithItsButtonsInAMenu() {
        register("ida$run", "ida-secret-1")
        signIn("ida$run", "ida-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Her room, of a long name, with a message in it that is pinned.
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "ida$run"))
                    .put("password", "ida-secret-1"),
            ),
        ).getString("access_token")
        val name = "Mosaic workshop of the northern studio $run"
        val roomId = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", name).put("preset", "private_chat").put("invite", JSONArray()), token),
        ).getString("room_id")
        val said = "The cobalt glass arrived this morning."
        val kept = JSONObject(
            send("PUT", "/_matrix/client/v3/rooms/${path(roomId)}/send/m.room.message/bar$run", JSONObject().put("msgtype", "m.text").put("body", said), token),
        ).getString("event_id")
        send("PUT", "/_matrix/client/v3/rooms/${path(roomId)}/state/m.room.pinned_events/", JSONObject().put("pinned", JSONArray(listOf(kept))), token)
        waitFor("$name in the list", hasText(name) and hasClickAction())
        app.onAllNodes(hasText(name) and hasClickAction()).onFirst().performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the message", hasText(said))
        val under = hasText(t("Only you"), substring = true) and hasAnyAncestor(hasTestTag("room-title"))

        // At the usual size: the buttons in the bar, no "More"; the line under the name.
        waitFor("what is pinned, in the bar", hasContentDescription(t("1 pinned message")))
        assertTrue("the call in the bar", shown(hasTestTag("call-start")))
        assertTrue("the search in the bar", shown(hasContentDescription(t("Search"))))
        assertTrue("no More at the usual size", !shown(hasTestTag("room-more")))
        assertTrue("the line under the name at the usual size", shown(under, unmerged = true))
        shot("room-bar-usual")

        // Twice the size: the app started again at it, at the conversation it showed (or at the
        // list, and the room opened from there).
        fontScale(2f)
        startAgain()
        openAgain(hasText(name))
        waitFor("the conversation, at twice the size", hasTestTag("composer"))
        waitFor("More in the bar", hasTestTag("room-more"))
        waitFor("the room's name in the bar", hasTestTag("room-title") and hasText(name, substring = true))
        shot("room-bar-large")
        for (button in listOf(hasTestTag("call-start"), hasContentDescription(t("Search")), hasContentDescription(t("1 pinned message")))) {
            assertTrue("$button not in the bar", !shown(button, unmerged = true))
        }
        // One row, no higher than the bar's 64: the way back, the name and More level with each
        // other.
        val title = hasText(name) and hasAnyAncestor(hasTestTag("room-title"))
        val back = at(hasContentDescription(t("Back to rooms")))
        val words = at(title)
        val more = at(hasTestTag("room-more"))
        for ((what, box) in listOf("the name" to words, "More" to more)) {
            assertTrue("$what level with the way back: $box, $back", abs(box.center.y - back.center.y) < 4 * dp)
        }
        val row = listOf(back, words, more, at(hasTestTag("room-title")))
        assertTrue("the bar one row: $row", row.maxOf { it.bottom } - row.minOf { it.top } <= 64 * dp)
        assertTrue("the name before More: $words, $more", words.right <= more.left)
        // The name on one line, cut short (it is long); nothing under it.
        val laid = mutableListOf<TextLayoutResult>()
        app.onAllNodes(title, useUnmergedTree = true).onFirst().fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        assertEquals("the name on one line", 1, laid.first().lineCount)
        assertTrue("the long name cut short", laid.first().hasVisualOverflow)
        assertTrue("nothing under the name", !shown(under, unmerged = true))

        // Its menu: what is pinned, the call, the search; the room's info; and nothing else.
        app.onNodeWithTag("room-more").performClick()
        val items = listOf("pins", "call", "search", "info")
        waitFor("the bar's menu", hasTestTag("room-more-info"))
        val tops = items.map { at(hasTestTag("room-more-$it")).top }
        assertEquals("the menu's items in the bar's order", tops.sorted(), tops)
        val anItem = SemanticsMatcher("an item of the bar's menu") { node ->
            node.config.getOrNull(SemanticsProperties.TestTag).let { it != null && it.startsWith("room-more-") && it != "room-more-menu" }
        }
        val held = app.onAllNodes(anItem, useUnmergedTree = true).fetchSemanticsNodes().map { it.config[SemanticsProperties.TestTag] }
        assertEquals("the menu's items, and no others", items.map { "room-more-$it" }.toSet(), held.toSet())
        assertTrue("the call, to start", shown(hasTestTag("room-more-call") and hasText(t("Start a call"), substring = true)))
        shot("room-bar-more-large")
        back()
        waitUntil("the menu away") { !shown(hasTestTag("room-more-info")) }

        // Each item does what its button does.
        fromMore("pins")
        waitFor("what is pinned", hasTestTag("pinned-list"))
        back()
        waitUntil("the pinned messages away") { !shown(hasTestTag("pinned-list")) }
        fromMore("search")
        waitFor("the search", hasTestTag("search"))
        backTo("the conversation again", hasTestTag("room-more"))
        fromMore("info")
        waitFor("the room's info", hasTestTag("people-row"))
        backTo("the conversation again", hasTestTag("room-more"))

        // And a page of settings at this size: a switch under its words, where they begin, on
        // the account's own page as in ListRowTest's rows (ListRow.kt).
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        waitFor("the rooms", hasContentDescription(t("Account")))
        app.onNode(hasContentDescription(t("Account"))).performClick()
        accountTab("settings")
        val receipts = hasTestTag("read-receipts-off") or hasTestTag("read-receipts-on")
        waitFor("the switch of read receipts", receipts)
        app.onNode(receipts).performScrollTo()
        app.waitForIdle()
        shot("settings-switches-large")
        val drawn = app.onAllNodes(hasTestTag("row-switch") and hasAnyAncestor(receipts), useUnmergedTree = true)
            .fetchSemanticsNodes().first().boundsInWindow
        val headline = app.onAllNodes(hasText(t("Read receipts")) and hasAnyAncestor(receipts), useUnmergedTree = true)
            .fetchSemanticsNodes().first().boundsInWindow
        val means = app.onAllNodes((hasText(t("On: others in a room see how far you have read.")) or hasText(t("Off: others do not see how far you have read. You still see how far they have, and your other devices still know."))) and hasAnyAncestor(receipts), useUnmergedTree = true)
            .fetchSemanticsNodes().first().boundsInWindow
        assertTrue("the switch under its words: $drawn, $headline, $means", drawn.top >= means.bottom)
        assertTrue("the switch where its words begin: $drawn, $headline", abs(drawn.left - headline.left) <= dp)
    }
}
