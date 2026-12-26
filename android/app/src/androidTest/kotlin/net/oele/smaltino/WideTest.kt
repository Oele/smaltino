package net.oele.smaltino

import android.Manifest
import android.app.NotificationManager
import android.app.UiAutomation
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.ParcelFileDescriptor
import android.view.View
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry
import androidx.test.runner.lifecycle.Stage as LifecycleStage
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.TimelineItem
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The list and the conversation side by side on a wide window (ui/Panes.kt): the phone-sized
 * emulator is given a tablet's screen for the test (`wm size`), and turned; both are put
 * back after it, also where it fails.
 */
@RunWith(AndroidJUnit4::class)
class WideTest : AppTest() {
    /** What the emulator's screen was set to before the test: its rotation, as it is kept. */
    private var turning = ""
    private var turned = ""

    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
            .use { String(it.readBytes()).trim() }

    private val manager get() = instrumentation.targetContext.getSystemService(NotificationManager::class.java)

    /** Whether a room is announced now (Notifier.kt: a room's notification has its ID's hash). */
    private fun announced(room: String) = manager.activeNotifications.any { it.id == room.hashCode() }

    @Before
    fun screenNoted() {
        turning = shell("settings get system accelerometer_rotation")
        turned = shell("settings get system user_rotation")
        // What the user would be asked, from Android 13 on: the app announces what comes in
        // the rooms that are not on screen.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        manager.cancelAll()
    }

    @After
    fun screenAsItWas() {
        instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_FREEZE_0)
        instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_UNFREEZE)
        shell("wm size reset")
        if (turning.toIntOrNull() != null) shell("settings put system accelerometer_rotation $turning")
        if (turned.toIntOrNull() != null) shell("settings put system user_rotation $turned")
        // (The list's width and how much of it shows, as the test left them, are not kept for
        // what comes after.)
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit()
            .remove("list-width").remove("list-fold").remove("list-fold-shown").commit()
        // (The core's room lists of two hundred again, where a test asked for fewer.)
        setRoomPage(0u)
    }

    /**
     * The screen as `size` pixels, held as it comes (the emulator's 420 dpi: 2400x1500 is
     * 914 by 571dp, a tablet held sideways), or as it is again with null.
     */
    private fun screen(size: String?) {
        shell(if (size == null) "wm size reset" else "wm size $size")
        // (Until the app's window has it, where it is not turned.)
        if (size != null) {
            val wide = size.substringBefore('x').toInt()
            waitUntil("the window $size") { shownWindow()?.width == wide }
        }
        app.waitForIdle()
    }

    /** The window of the app's screen that is up, anew where the change of size made it anew. */
    private fun shownWindow(): View? {
        var shown: View? = null
        instrumentation.runOnMainSync {
            shown = ActivityLifecycleMonitorRegistry.getInstance().getActivitiesInStage(LifecycleStage.RESUMED).firstOrNull()?.window?.decorView
        }
        return shown
    }

    private fun turn(rotation: Int) {
        instrumentation.uiAutomation.setRotation(rotation)
        app.waitForIdle()
    }

    private val inList = hasAnyAncestor(hasTestTag("list-pane"))

    private fun shownNow(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()

    /** The list's width, in dp. */
    private fun listWidth(): Float {
        val node = app.onNodeWithTag("list-pane").fetchSemanticsNode()
        return node.size.width / instrumentation.targetContext.resources.displayMetrics.density
    }

    @Test
    fun theListAndTheConversationSideBySide() {
        val me = register("una$run", "una-secret-1")
        register("vic$run", "vic-secret-1")
        val vic = peer("vic$run", "vic-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val una = account.everyone().single()
        val said = mapOf(
            "Kiln rota" to listOf("the kiln is booked on Friday", "bring your own cones"),
            "Glaze notes" to listOf("the celadon ran again"),
            "Clay orders" to listOf("two bags of stoneware, please"),
        )
        // Each room, and vic's timeline of it to write in.
        val rooms = said.mapValues { (name, words) ->
            runBlocking {
                val room = vic.createRoom(name, listOf(me), false, null)
                una.join(room)
                val timeline = vic.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = Unit
                    },
                ).kept()
                for (one in words) timeline.sendText(one)
                room to timeline
            }
        }.kept()
        for ((_, words) in said) waitFor("the last message in the list", hasText(words.last(), substring = true))
        fun room(name: String) = rooms.getValue(name).first
        fun write(name: String, words: String) = runBlocking { rooms.getValue(name).second.sendText(words) }

        // As narrow as a device held upright: one screen at a time, as ever.
        assertTrue("no list pane on a narrow screen", !shownNow(hasTestTag("list-pane")))

        // A tablet held sideways: the list, and beside it what it is for.
        screen("2400x1500")
        waitFor("the list in a pane of its own", hasTestTag("list-pane"))
        waitFor("the pane beside it, empty", hasText(t("Pick a conversation, or start a new one.")))
        waitFor("the edge between the two", hasTestTag("list-edge") and hasContentDescription(t("Width of the list")))
        val first = listWidth()
        assertTrue("the list 360dp wide at first: $first", abs(first - 360f) < 2f)
        // (What was announced while the list was on screen put aside, for the pictures: once
        // all three have come, as if each had been seen, so that none stands over them.)
        val roomIds = said.keys.map(::room)
        waitUntil("what vic said, announced") { roomIds.all(::announced) }
        val notifier = (instrumentation.targetContext.applicationContext as SmaltinoApplication).notifier
        instrumentation.runOnMainSync { for (id in roomIds) notifier.seen(id, me) }
        waitUntil("the announcements put aside") { roomIds.none(::announced) }
        Thread.sleep(1000)
        shot("wide-empty")

        // Both the action and the field remain on screen in two panes.
        val launcher = hasTestTag("search-open") and hasContentDescription(t("Search"))
        app.onNode(launcher).performClick()
        waitFor("the search beside the list", hasTestTag("search") and hasContentDescription(t("Search chats and messages")))
        app.onNode(launcher).assertIsDisplayed()
        app.onNode(hasContentDescription(t("Back"))).performClick()
        waitUntil("the search closed") { !shownNow(hasTestTag("search")) }

        // A room chosen opens beside the list, which stays, with that room lit; the room's bar
        // has no way back to the list, which is in sight.
        app.onNode(hasText("Kiln rota") and inList).performClick()
        waitFor("the conversation beside the list", hasTestTag("composer"))
        waitFor("its messages", hasText("bring your own cones"))
        waitFor("the list still there", hasText("Glaze notes") and inList)
        waitFor("the room lit in the list", hasText("Kiln rota") and inList and isSelected())
        assertTrue("no way back to the list", !shownNow(hasContentDescription(t("Back to rooms"))))
        // The list and the conversation each have a search button, by names of their own.
        val inRoom = hasContentDescription(t("Search this conversation")) and hasClickAction() and
            hasAnyAncestor(hasTestTag("detail-pane"))
        app.onNode(inRoom).assertIsDisplayed()
        app.onNode(hasContentDescription(t("Search")) and hasClickAction()).assertIsDisplayed()
        app.onNode(launcher and inList).assertIsDisplayed()
        shotInEach("wide")

        // Another takes its place; the light moves with it.
        app.onNode(hasText("Glaze notes") and inList).performClick()
        waitFor("the other conversation", hasText("the celadon ran again"))
        waitFor("that room lit", hasText("Glaze notes") and inList and isSelected())
        waitUntil("the first no longer lit") { !shownNow(hasText("Kiln rota") and inList and isSelected()) }

        // Marked as unread from its row, beside its conversation: it stays so while what comes in
        // there is read, until its row is chosen again.
        val marked = hasText("Glaze notes") and inList and hasContentDescription(t("Marked as unread"))
        app.onNode(hasText("Glaze notes") and inList).performTouchInput { longClick() }
        waitFor("the way to mark it as unread", hasText(t("Mark as unread")))
        expandSheet()
        app.onNodeWithText(t("Mark as unread")).performScrollTo().performClick()
        waitFor("its dot", marked)
        write("Glaze notes", "and once more")
        waitFor("what came in, in the conversation", hasText("and once more") and hasAnyAncestor(hasTestTag("detail-pane")))
        Thread.sleep(3000)
        assertTrue("the mark still there", shownNow(marked))
        app.onNode(hasText("Glaze notes") and inList).performClick()
        waitUntil("the mark gone") { !shownNow(marked) }

        // The room's info, from its name, in the same pane, beside the list; Back to the conversation.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        waitFor("the list beside it", hasText("Kiln rota") and inList)
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("still beside the list", hasText("Kiln rota") and inList)

        // The edge moves the list's width: dragged, set by what reads the screen out, and back
        // to its own width with a double touch.
        val density = instrumentation.targetContext.resources.displayMetrics.density
        app.onNodeWithTag("list-edge").performTouchInput { swipe(center, center + Offset(80 * density, 0f), 400) }
        app.waitForIdle()
        val dragged = listWidth()
        assertTrue("wider after a drag: $dragged", dragged > first + 40f)
        app.onNodeWithTag("list-edge").performSemanticsAction(SemanticsActions.SetProgress) { it(300f) }
        app.waitForIdle()
        assertTrue("300dp as set: ${listWidth()}", abs(listWidth() - 300f) < 2f)
        app.onNodeWithTag("list-edge").performTouchInput { doubleClick() }
        app.waitForIdle()
        assertTrue("its own width again: ${listWidth()}", abs(listWidth() - 360f) < 2f)

        // Turned upright, the conversation alone, still open; turned back, beside the list again.
        turn(UiAutomation.ROTATION_FREEZE_90)
        waitUntil("the list's pane gone") { !shownNow(hasTestTag("list-pane")) }
        waitFor("the conversation alone", hasText("the celadon ran again"))
        waitFor("with its way back to the list", hasContentDescription(t("Back to rooms")))
        turn(UiAutomation.ROTATION_FREEZE_0)
        waitFor("the list again", hasTestTag("list-pane"))
        waitFor("the same conversation beside it", hasText("the celadon ran again"))
        waitFor("still lit", hasText("Glaze notes") and inList and isSelected())

        // The room beside the list is the conversation on screen: what comes there is not
        // announced; what comes in another room is, and a touch on that opens it beside the list.
        manager.cancelAll()
        write("Glaze notes", "three coats")
        waitFor("the message beside the list", hasText("three coats"))
        write("Clay orders", "and a bag of grog")
        waitUntil("the other room announced") { announced(room("Clay orders")) }
        assertTrue("the room beside the list announced", !announced(room("Glaze notes")))

        // As wide as a tablet held upright ("medium"): one screen at a time, as Material has it.
        screen("1900x2400")
        waitUntil("one pane on a medium-wide screen") { !shownNow(hasTestTag("list-pane")) }
        waitFor("the conversation, kept", hasText("the celadon ran again"))
        screen("2400x1500")
        waitFor("two panes again", hasTestTag("list-pane"))

        // The announcement touched opens its room beside the list, and goes.
        manager.activeNotifications.first { it.id == room("Clay orders").hashCode() }.notification.contentIntent.send()
        waitFor("the announced room", hasText("and a bag of grog"))
        waitFor("lit in the list beside it", hasText("Clay orders") and inList and isSelected())
        waitUntil("its announcement gone") { !announced(room("Clay orders")) }

        // Back from there leaves the app, as from the list itself (Material's list-detail:
        // choosing a room changed nothing to go back to); the room stays open.
        back()
        waitUntil("the app left") { app.activityRule.scenario.state != Lifecycle.State.RESUMED }
        startAgain()
        waitFor("the list, on coming back", hasTestTag("list-pane"))
        waitFor("the room still open beside it", hasText("and a bag of grog"))
        waitFor("and lit", hasText("Clay orders") and inList and isSelected())

        // Back on a device held upright: the narrow way, unchanged.
        screen(null)
        waitUntil("one pane again") { !shownNow(hasTestTag("list-pane")) }
        back()
        waitFor("the list by itself", hasContentDescription(t("New chat, room or space")))
        assertTrue("nothing lit in a list by itself", !shownNow(hasText("Clay orders") and isSelected()))
        for ((_, timeline) in rooms.values) timeline.close()
    }

    /**
     * A sheet comes up whole where half of it says too little: on a device held sideways, the
     * attach panel with all its buttons in one row, and beside the list on a tablet, a message's
     * actions down to the last. The room's info and the account's pages are no wider there
     * than a page.
     */
    @Test
    fun sheetsComeUpWholeAndPagesStayNarrow() {
        // (Android is not asked for the photos here: RecentPhotosTest does that.)
        instrumentation.targetContext.getSharedPreferences("photos", Context.MODE_PRIVATE).edit().putBoolean("asked", true).commit()
        register("ott$run", "ott-secret-1")
        signIn("ott$run", "ott-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val name = "Low and wide $run"
        runBlocking { account.everyone().single().createRoom(name, emptyList(), false, null) }
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("composer").performTextReplacement("the kiln is lit")
        send()
        waitFor("the message", hasText("the kiln is lit"))
        val dp = instrumentation.targetContext.resources.displayMetrics.density

        // As high as a device held sideways: 914 by 411dp.
        screen("2400x1080")
        waitFor("the plus", hasContentDescription(t("Attach")) and isEnabled())
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        val buttons = listOf("gallery", "photo", "video", "files", "poll", "location", "formatting").map { "attach-$it" }
        waitFor("the panel's last button", hasTestTag(buttons.last()))
        app.waitForIdle()
        val tops = buttons.map { app.onNodeWithTag(it).assertIsDisplayed().fetchSemanticsNode().boundsInWindow }
        assertTrue("all in one row: $tops", tops.all { abs(it.top - tops[0].top) < 1f })
        val foot = shownWindow()!!.height
        assertTrue("their names above the screen's foot, $foot: $tops", tops.all { it.bottom <= foot + 1 })
        shot("low-attach")
        back()
        waitUntil("the panel gone") { !shownNow(hasTestTag("attach-panel")) }

        // A large tablet held sideways, 1143 by 686dp: beside the list there is room for more than a page.
        screen("3000x1800")
        waitFor("the list in a pane of its own", hasTestTag("list-pane"))
        waitFor("the message", hasText("the kiln is lit") and inDetail)
        app.onNode(hasText("the kiln is lit") and inDetail).performTouchInput { longClick() }
        waitFor("the last of its actions", hasText(t("Delete")) and hasClickAction())
        app.waitForIdle()
        app.onNode(hasText(t("Delete")) and hasClickAction()).assertIsDisplayed()
        shot("wide-actions")
        back()
        waitUntil("the actions gone") { !shownNow(hasText(t("Delete")) and hasClickAction()) }

        // The attach panel there: whole too.
        waitFor("the plus", hasContentDescription(t("Attach")) and isEnabled())
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        waitFor("the panel's last button", hasTestTag(buttons.last()))
        app.waitForIdle()
        for (one in buttons) app.onNodeWithTag(one).assertIsDisplayed()
        shot("wide-attach")
        back()
        waitUntil("the panel gone") { !shownNow(hasTestTag("attach-panel")) }

        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        waitFor("one of its rows", hasText(t("Files")) and hasClickAction())
        // (Once the page has come in: it grows to its width. What of a row is lit at a touch keeps
        // 4dp from either side of the page.)
        fun row() = app.onNode(hasText(t("Files")) and hasClickAction()).fetchSemanticsNode().size.width / dp
        waitUntil("a row of the info as wide as a page: 640dp") { abs(row() + 2 * 4f - 640f) < 2f }
        shot("wide-info")
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        screen(null)
    }

    /** A room's picture in the compact list, by its name (said first, then what waits in it). */
    private fun railRoom(name: String) = hasTestTag("rail-room") and hasContentDescription(name, substring = true)

    /** Chooses one of the three ways the list shows, from the "List view" button over it. */
    private fun listView(choice: String) {
        app.onNode(hasTestTag("list-view")).performClick()
        val inMenu = hasAnyAncestor(hasTestTag("list-view-menu"))
        waitFor("the list's three ways to show", hasText(choice) and inMenu)
        app.onNode(hasText(choice) and inMenu).performClick()
        app.waitForIdle()
    }

    /**
     * Beside the conversation the list shows in full, compact (a rail of the rooms' pictures,
     * with what waits in each) or not at all, as chosen over it; hidden, the room's bar has the
     * way to show it again, as it last showed. What the full list says over itself about the
     * account (here: that recovery is not set up) stands over the conversation instead while
     * it is compact or hidden, and never in both. The choice is kept on the device; a narrow
     * screen shows one pane at a time, as ever, without it.
     */
    @Test
    fun theListFullCompactOrHidden() {
        val me = register("ola$run", "ola-secret-1")
        register("pim$run", "pim-secret-1")
        val pim = peer("pim$run", "pim-secret-1")
        signIn("ola$run", "ola-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val ola = account.everyone().single()
        val said = mapOf("Kiln shifts" to "the kiln is on at nine", "Wheel bookings" to "the wheel is free")
        val rooms = said.mapValues { (name, words) ->
            runBlocking {
                val room = pim.createRoom(name, listOf(me), false, null)
                ola.join(room)
                val timeline = pim.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = Unit
                    },
                ).kept()
                timeline.sendText(words)
                room to timeline
            }
        }.kept()
        for (words in said.values) waitFor("the last message in the list", hasText(words, substring = true))
        manager.cancelAll()

        // Wide: the full list, and over it the way to choose how it shows.
        screen("2400x1500")
        waitFor("the list in a pane of its own", hasTestTag("list-pane"))
        waitFor("the list's view button", hasTestTag("list-view") and hasContentDescription(t("List view")))
        app.onNode(hasText("Kiln shifts") and inList).performClick()
        waitFor("the conversation beside the list", hasText("the kiln is on at nine"))
        // The account's first device vouches for itself; the full list says what it lacks.
        waitFor("the recovery banner over the list", recovery and inList)
        assertTrue("the recovery banner over the conversation too", !shownNow(recovery and inDetail))
        quiet()
        shot("list-full")

        // Compact: a rail of pictures in the list's place, the open room lit there.
        listView(t("Compact list"))
        waitFor("the rail", hasTestTag("list-rail"))
        waitUntil("the full list gone") { !shownNow(hasTestTag("list-pane")) }
        assertTrue("no edge to drag beside the rail", !shownNow(hasTestTag("list-edge")))
        waitFor("the open room lit in the rail", railRoom("Kiln shifts") and isSelected())
        waitFor("the conversation, still beside it", hasText("the kiln is on at nine"))
        // The rail has no room for it: the banner stands over the conversation.
        overTheConversation("compact", "the kiln is on at nine")
        // What waits in another room shows on its picture, and is said with its name.
        runBlocking { rooms.getValue("Wheel bookings").second.sendText("and booked after lunch") }
        waitFor("the unread count on the other room's picture", railRoom("Wheel bookings") and hasContentDescription(t("{unread} unread", "unread" to 2), substring = true))
        assertTrue("the rail as wide as Material's rail", abs(width("list-rail") - 80f) < 2f)
        // (What was announced put aside, for the picture.)
        quiet()
        shot("list-compact")
        // A picture touched opens its room, lit in its turn.
        app.onNode(railRoom("Wheel bookings")).performClick()
        waitFor("the other conversation", hasText("and booked after lunch"))
        waitFor("that room lit", railRoom("Wheel bookings") and isSelected())
        waitUntil("the first no longer lit") { !shownNow(railRoom("Kiln shifts") and isSelected()) }

        // Hidden: the conversation alone, with the way to show the list in its bar.
        listView(t("Hide the list"))
        waitUntil("the rail gone") { !shownNow(hasTestTag("list-rail")) && !shownNow(hasTestTag("list-pane")) }
        waitFor("the way to show the list", hasTestTag("show-list") and hasContentDescription(t("Show the list")))
        waitFor("the conversation, still open", hasText("and booked after lunch"))
        assertTrue("no way back to rooms beside it", !shownNow(hasContentDescription(t("Back to rooms"))))
        overTheConversation("hidden", "and booked after lunch")
        quiet()
        shot("list-hidden")

        // Kept on the device: a new start of the app has it hidden still.
        startAgain()
        waitFor("the conversation, on coming back", hasText("and booked after lunch"))
        waitFor("still with the way to show the list", hasTestTag("show-list"))
        assertTrue("the list still hidden", !shownNow(hasTestTag("list-rail")) && !shownNow(hasTestTag("list-pane")))
        overTheConversation("hidden, started again", "and booked after lunch")
        // Shown again as it last showed: compact.
        app.onNode(hasTestTag("show-list")).performClick()
        waitFor("the rail again", hasTestTag("list-rail"))
        waitFor("the room lit", railRoom("Wheel bookings") and isSelected())
        assertTrue("the way to show it gone", !shownNow(hasTestTag("show-list")))

        // A device held upright: one pane at a time, as ever, without any of it.
        screen(null)
        waitUntil("one pane") { !shownNow(hasTestTag("list-rail")) && !shownNow(hasTestTag("list-pane")) }
        waitFor("the way back to rooms", hasContentDescription(t("Back to rooms")))
        assertTrue("no way to show the list on a narrow screen", !shownNow(hasTestTag("show-list")))
        back()
        waitFor("the list by itself", hasContentDescription(t("New chat, room or space")))
        waitFor("its rows in full", hasText("and booked after lunch", substring = true))
        assertTrue("no list view on a narrow screen", !shownNow(hasTestTag("list-view")))

        // Wide again: compact, as chosen; and full again from there, with its edge.
        screen("2400x1500")
        waitFor("the rail, as chosen", hasTestTag("list-rail"))
        listView(t("Full list"))
        waitFor("the full list again", hasTestTag("list-pane"))
        waitFor("with its edge", hasTestTag("list-edge"))
        waitUntil("the rail gone") { !shownNow(hasTestTag("list-rail")) }
        // Over the full list again, and no longer over the conversation.
        waitFor("the recovery banner over the list again", recovery and inList)
        waitUntil("the recovery banner gone from over the conversation") { !shownNow(recovery and inDetail) }
        for ((_, timeline) in rooms.values) timeline.close()
    }

    /**
     * While the list is compact or hidden, what it says over itself about the account (here:
     * that recovery is not set up) stands over what is beside it where no conversation is: the
     * empty pane, and the search (from the rail, or from a conversation with the list hidden),
     * once, over what that holds, as over a conversation; with the list whole again, over the
     * list only. (Until 2026-12-22 it stood over a conversation only, and nowhere else.)
     */
    @Test
    fun theListsNoticesStandOverThePaneWithoutAConversation() {
        val me = register("una$run", "una-secret-1")
        register("vos$run", "vos-secret-1")
        val vos = peer("vos$run", "vos-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val una = account.everyone().single()
        runBlocking {
            val room = vos.createRoom("Slip recipes", listOf(me), false, null)
            una.join(room)
        }
        waitFor("the room in the list", hasText("Slip recipes"))

        // Wide, nothing open: over the full list only.
        screen("2400x1500")
        waitFor("the list in a pane of its own", hasTestTag("list-pane"))
        waitFor("nothing open beside it", hasTestTag("nothing-open"))
        waitFor("the recovery banner over the list", recovery and inList)
        assertTrue("the recovery banner beside the list too", !shownNow(recovery and inDetail))

        // Compact: over the empty pane, above what it says.
        listView(t("Compact list"))
        waitFor("the rail", hasTestTag("list-rail"))
        overWhatIsBeside("compact, nothing open", hasText(t("Pick a conversation, or start a new one.")))
        shot("list-compact-nothing-open")
        // The search, from the rail: over its field.
        app.onNode(hasTestTag("search-open")).performClick()
        val field = hasTestTag("search") and hasSetTextAction()
        waitFor("the search beside the rail", field)
        overWhatIsBeside("compact, the search", field)
        // (By its "Back": the system's back would put the keyboard away first.)
        app.onNode(hasContentDescription(t("Back")) and inDetail).performClick()
        waitFor("nothing open again", hasTestTag("nothing-open"))

        // Hidden: over the empty pane, clear of the way to show the list (beside it).
        listView(t("Hide the list"))
        waitFor("the way to show the list", hasTestTag("show-list"))
        overWhatIsBeside("hidden, nothing open", hasText(t("Pick a conversation, or start a new one.")))
        val shown = app.onNode(hasTestTag("show-list")).fetchSemanticsNode().boundsInRoot
        val said = app.onNode(recovery and inDetail).fetchSemanticsNode().boundsInRoot
        assertTrue("hidden: the banner $said over the way to show the list $shown", said.left >= shown.right - 1 || said.top >= shown.bottom - 1)
        shot("list-hidden-nothing-open")
        // A conversation's search, the list hidden: over its field.
        app.onNode(hasTestTag("show-list")).performClick()
        waitFor("the list again", hasTestTag("list-rail"))
        app.onNode(railRoom("Slip recipes")).performClick()
        waitFor("the conversation, lit in the rail", railRoom("Slip recipes") and isSelected())
        listView(t("Hide the list"))
        waitUntil("the rail gone") { !shownNow(hasTestTag("list-rail")) }
        app.onNode(hasContentDescription(t("Search this conversation")) and inDetail).performClick()
        waitFor("the conversation's search", field)
        overWhatIsBeside("hidden, the conversation's search", field)
        app.onNode(hasContentDescription(t("Back")) and inDetail).performClick()
        waitUntil("the search closed") { !shownNow(field) }

        // Whole again: over the list only.
        app.onNode(hasTestTag("show-list")).performClick()
        waitFor("the rail again", hasTestTag("list-rail"))
        listView(t("Full list"))
        waitFor("the full list again", hasTestTag("list-pane"))
        waitFor("the recovery banner over the list again", recovery and inList)
        waitUntil("the recovery banner gone from beside the list") { !shownNow(recovery and inDetail) }
    }

    /**
     * On a screen of 320dp the viewer's bar has no room for every button beside the way back:
     * turning a picture is in the menu at the bar's end then, and works from there.
     */
    @Test
    fun theViewersBarKeepsItsWayBackOnANarrowScreen() {
        val me = register("nar$run", "nar-secret-1")
        register("voz$run", "voz-secret-1")
        val voz = peer("voz$run", "voz-secret-1")
        signIn("nar$run", "nar-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        val nar = account.everyone().single()
        val room = runBlocking { voz.createRoom("Narrow shelf", listOf(me), false, null).also { nar.join(it) } }
        val timeline = runBlocking {
            voz.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} })
        }.kept()
        val tile = ByteArrayOutputStream().also {
            Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(30, 80, 190)) }.compress(Bitmap.CompressFormat.PNG, 100, it)
        }.toByteArray()
        runBlocking { timeline.sendFile(Attachment("tile.png", "image/png", tile, 64u, 48u, null, null, null, null)) }

        screen("840x1680")
        waitFor("the room in the list", hasText("Narrow shelf"))
        app.onNodeWithText("Narrow shelf").performClick()
        val picture = hasContentDescription(t("Picture: {name}", "name" to "tile.png"))
        waitFor("the picture", picture)
        app.onNode(picture).performSemanticsAction(SemanticsActions.OnClick)
        val alone = hasContentDescription(t("{name}, full size", "name" to "tile.png"))
        waitFor("the picture by itself", alone)
        fun shape() = app.onNode(alone).fetchSemanticsNode().boundsInWindow
        waitUntil("the picture wider than high") { shape().let { it.width > it.height * 1.2f } }
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        // (The arrow, and beside it who sent it and when.)
        val wayBack = app.onNode(hasContentDescription(t("Back to {room}", "room" to "Narrow shelf"))).fetchSemanticsNode().boundsInWindow
        val from = app.onNodeWithTag("viewer-from").fetchSemanticsNode().boundsInWindow
        assertTrue("the way back is $wayBack, who sent it $from at $dp", from.right - wayBack.left >= 90 * dp && from.left >= wayBack.right)
        waitFor("Share", hasContentDescription(t("Share")) and hasClickAction())
        val behind = listOf("Turn right", "Details", "Download")
        for (words in behind) assertTrue("$words is in the bar too", !shownNow(hasContentDescription(t(words))))
        shot("viewer-narrow-bar")
        app.onNodeWithTag("viewer-more").performClick()
        for (words in behind) waitFor("$words in the menu", hasText(t(words)) and hasAnyAncestor(hasTestTag("viewer-menu")))
        shot("viewer-narrow-menu")
        app.onNode(hasText(t("Turn right")) and hasAnyAncestor(hasTestTag("viewer-menu"))).performClick()
        waitUntil("the picture on its side") { shape().let { it.height > it.width * 1.2f } }
        timeline.close()
    }

    /**
     * That the recovery banner stands over what is beside the list, above [under] (what that
     * holds), once: not over the list as well.
     */
    private fun overWhatIsBeside(where: String, under: SemanticsMatcher) {
        waitFor("$where: the recovery banner beside the list", recovery and inDetail)
        app.waitForIdle()
        val banner = app.onNode(recovery and inDetail).fetchSemanticsNode().boundsInRoot
        val below = app.onNode(under and inDetail).fetchSemanticsNode().boundsInRoot
        assertTrue("$where: the banner $banner not above $below", banner.bottom <= below.top + 1)
        assertTrue("$where: the banner more than once", app.onAllNodes(recovery).fetchSemanticsNodes().size == 1)
    }

    /**
     * The compact list reaches the rooms beyond the list's first ones, as the full list does
     * with "Show more rooms" at its foot: the rail has the same at its end, and the rooms it
     * brings come into the rail. (The rail held only the rooms the list had loaded, with no
     * way to the rest.) With a page of twelve rooms, the core's for tests, in place of two
     * hundred, and fourteen rooms: the two joined first are beyond the first page. (Made by
     * two others, seven each: Synapse lets one account make ten rooms at once, then one a
     * minute.)
     */
    @Test
    fun theCompactListReachesBeyondItsFirstRooms() {
        val me = register("rua$run", "rua-secret-1")
        register("sid$run", "sid-secret-1")
        register("tia$run", "tia-secret-1")
        val makers = listOf(token("sid$run", "sid-secret-1"), token("tia$run", "tia-secret-1"))
        val mine = token("rua$run", "rua-secret-1")
        val rooms = (1..14).map { n ->
            val made = send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Shelf %02d".format(n)).put("preset", "private_chat").put("invite", JSONArray().put(me)),
                makers[if (n <= 7) 0 else 1],
            )
            JSONObject(made).getString("room_id")
        }
        for (room in rooms) send("POST", "/_matrix/client/v3/join/${URLEncoder.encode(room, "UTF-8")}", JSONObject(), mine)
        for (token in makers + mine) send("POST", "/_matrix/client/v3/logout", JSONObject(), token)
        setRoomPage(12u)
        signIn("rua$run", "rua-secret-1")
        // (Which of them are in sight: the list keeps the row it showed first in its place as
        // the others come above it.)
        waitFor("the rooms in the list", hasText("Shelf", substring = true))
        screen("2400x1500")
        waitFor("the list in a pane of its own", hasTestTag("list-pane"))
        listView(t("Compact list"))
        waitFor("the rail", hasTestTag("list-rail"))
        waitFor("the latest room in the rail", railRoom("Shelf 14"))

        // At the rail's end: the last room of the first page, and the way to more.
        val rail = app.onNodeWithTag("conversation-rail")
        rail.performScrollToNode(railRoom("Shelf 03"))
        rail.performScrollToNode(hasTestTag("rail-more") and hasContentDescription(t("Show more rooms")))
        assertTrue("the rooms beyond the first page, not yet", !shownNow(railRoom("Shelf 02")) && !shownNow(railRoom("Shelf 01")))
        quiet()
        shot("list-compact-more")

        // Touched: the rest of the rooms come into the rail, at its end, and the way to more goes.
        app.onNode(hasTestTag("rail-more")).performClick()
        waitUntil("the oldest room at the rail's end") { runCatching { rail.performScrollToNode(railRoom("Shelf 01")) }.isSuccess }
        rail.performScrollToNode(railRoom("Shelf 02"))
        waitUntil("no more to show") { !shownNow(hasTestTag("rail-more")) }
        // And it opens as any room in the rail.
        app.onNode(railRoom("Shelf 01")).performClick()
        waitFor("the room opened, lit in the rail", railRoom("Shelf 01") and isSelected())
    }

    /** A sign-in of `name`'s own, over the API, for what the test does as them: its token. */
    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    /** The banner that says recovery is not set up: the account's first device lacks it. */
    private val recovery get() = hasText(t("If you lose this device now, your message history is lost with it."))

    private val inDetail = hasAnyAncestor(hasTestTag("detail-pane"))

    /**
     * That the recovery banner stands over the conversation beside the list ([said] one of its
     * messages, under it), once: not over the list as well.
     */
    private fun overTheConversation(where: String, said: String) {
        waitFor("$where: the recovery banner over the conversation", recovery and inDetail)
        app.waitForIdle()
        val banner = app.onNode(recovery and inDetail).fetchSemanticsNode().boundsInRoot
        val message = app.onNode(hasText(said) and inDetail).fetchSemanticsNode().boundsInRoot
        assertTrue("$where: the banner $banner not over the message $message", banner.bottom <= message.top + 1)
        assertTrue("$where: the banner more than once", app.onAllNodes(recovery).fetchSemanticsNodes().size == 1)
    }

    /** Whatever was announced, put aside, and its banner gone from over the app. */
    private fun quiet() {
        manager.cancelAll()
        Thread.sleep(800)
    }

    /** How wide what has [tag] is, in dp. */
    private fun width(tag: String): Float =
        app.onNodeWithTag(tag).fetchSemanticsNode().size.width / instrumentation.targetContext.resources.displayMetrics.density
}
