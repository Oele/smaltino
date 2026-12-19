package net.oele.smaltino

import android.Manifest
import android.app.NotificationManager
import android.app.UiAutomation
import android.content.Context
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.TimelineItem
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
        // (The list's width as the test left it is not kept for what comes after.)
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit().remove("list-width").commit()
    }

    /**
     * The screen as `size` pixels, held as it comes (the emulator's 420 dpi: 2400x1500 is
     * 914 by 571dp, a tablet held sideways), or as it is again with null.
     */
    private fun screen(size: String?) {
        shell(if (size == null) "wm size reset" else "wm size $size")
        app.waitForIdle()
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
                )
                for (one in words) timeline.sendText(one)
                room to timeline
            }
        }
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

        // A room chosen opens beside the list, which stays, with that room lit; the room's bar
        // has no way back to the list, which is in sight.
        app.onNode(hasText("Kiln rota") and inList).performClick()
        waitFor("the conversation beside the list", hasTestTag("composer"))
        waitFor("its messages", hasText("bring your own cones"))
        waitFor("the list still there", hasText("Glaze notes") and inList)
        waitFor("the room lit in the list", hasText("Kiln rota") and inList and isSelected())
        assertTrue("no way back to the list", !shownNow(hasContentDescription(t("Back to rooms"))))
        shotInEach("wide")

        // Another takes its place; the light moves with it.
        app.onNode(hasText("Glaze notes") and inList).performClick()
        waitFor("the other conversation", hasText("the celadon ran again"))
        waitFor("that room lit", hasText("Glaze notes") and inList and isSelected())
        waitUntil("the first no longer lit") { !shownNow(hasText("Kiln rota") and inList and isSelected()) }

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
}
