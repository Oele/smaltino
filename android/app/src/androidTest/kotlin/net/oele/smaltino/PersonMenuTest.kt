package net.oele.smaltino

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.util.concurrent.atomic.AtomicReference
import java.util.regex.Pattern
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A long press on someone's name or picture beside a message brings up what can be done
 * about them, as the sheet about them has it, in its order, with the trout among it: as on
 * the web and iOS. Their Matrix ID in that sheet is selected and copied.
 * A long press on the message itself still offers what can be done with the message.
 */
@RunWith(AndroidJUnit4::class)
class PersonMenuTest : AppTest() {
    private fun menuShown() = app.onAllNodes(hasTestTag("person-menu-about")).fetchSemanticsNodes().isNotEmpty()

    /** Presses `on` long until the person's menu shows: a long press now and then gets lost in a loaded emulator. */
    private fun holdUntilMenu(what: String, on: SemanticsMatcher) {
        repeat(3) {
            if (!menuShown()) app.onNode(on).performTouchInput { longClick() }
            try {
                app.waitUntil(8_000) { menuShown() }
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor(what, hasTestTag("person-menu-about"))
    }

    @Test
    fun aLongPressOnWhoWroteAMessageOffersWhatCanBeDoneAboutThem() {
        val ivo = register("ivo$run", "ivo-secret-1")
        register("jan$run", "jan-secret-1")
        val jan = peer("jan$run", "jan-secret-1")
        signIn("ivo$run", "ivo-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { jan.createRoom("Kiln", listOf(ivo), false, null) }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "jan$run")))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val jans = runBlocking {
            jan.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun atJan() = seen.get().filterIsInstance<TimelineItem.Event>()
        runBlocking { jans.sendText("the kiln is hot") }
        waitFor("jan's message", hasText("the kiln is hot"))
        waitFor("jan's name over it", hasText("jan$run"))

        // On the name: what can be done about jan, in the order of the sheet about them.
        // (Ivo keeps no order in jan's room: no roles, no taking out or banning.)
        holdUntilMenu("jan's menu", hasText("jan$run"))
        val order = listOf("about", "mention", "message", "slap", "ignore", "report")
        for (entry in order) waitFor("$entry in jan's menu", hasTestTag("person-menu-$entry"))
        val tops = order.map { app.onNodeWithTag("person-menu-$it").fetchSemanticsNode().boundsInRoot.top }
        assertTrue("in the order of the sheet: $order at $tops", tops.zipWithNext().all { (a, b) -> a < b })
        for (absent in listOf("role-member", "remove", "ban", "unban")) {
            assertTrue("no $absent for one who keeps no order", app.onAllNodes(hasTestTag("person-menu-$absent")).fetchSemanticsNodes().isEmpty())
        }
        assertTrue("the words of the sheet", app.onAllNodes(hasText(t("About {name}", "name" to "jan$run"))).fetchSemanticsNodes().isNotEmpty())
        assertTrue("not the message's actions", app.onAllNodes(hasText(t("Reply"))).fetchSemanticsNodes().isEmpty())
        shot("person-menu")

        // Named in the box from there, the message points at them.
        app.onNodeWithTag("person-menu-mention").performClick()
        waitUntil("jan named in the box") {
            app.onAllNodes(hasTestTag("composer") and hasText("@jan$run ", substring = true)).fetchSemanticsNodes().isNotEmpty()
        }
        send()
        waitUntil("the message that names jan, standing out at jan's") {
            atJan().any { (it.body as? EventBody.Text)?.text?.contains("jan$run") == true && it.highlighted }
        }

        // On the picture, the same menu; the trout is said in the room, of jan, by name.
        holdUntilMenu("jan's menu, from the picture", hasContentDescription(t("Picture of {name}", "name" to "jan$run")))
        app.onNodeWithTag("person-menu-slap").performClick()
        waitUntil("the menu gone") { !menuShown() }
        waitFor("the slap, in the conversation", hasText("around a bit with a large trout", substring = true))
        waitUntil("the slap at jan's, naming jan") {
            atJan().any { item ->
                val emote = item.body as? EventBody.Emote
                emote != null && emote.text.contains("around a bit with a large trout") && emote.text.contains("jan$run") && item.highlighted
            }
        }

        // What is asked first is asked in the sheet about them: reporting, with why.
        // (On the picture: the name is in the message that named jan now as well.)
        holdUntilMenu("jan's menu once more", hasContentDescription(t("Picture of {name}", "name" to "jan$run")))
        app.onNodeWithTag("person-menu-report").performClick()
        waitFor("the question, in the sheet about jan", hasText(t("Report {name}?", "name" to "jan$run")))
        waitFor("the sheet's reason for it", hasTestTag("report-reason"))
        assertTrue("no calling while reporting", app.onAllNodes(hasTestTag("person-voice-call")).fetchSemanticsNodes().isEmpty())
        shot("person-report")
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("a voice call from the profile", hasTestTag("person-voice-call") and hasText(t("Voice call")))
        waitFor("a video call from the profile", hasTestTag("person-video-call") and hasText(t("Video call")))

        // Their Matrix ID in the sheet about them is selected with a long press and copied
        // from Android's own bar over it: all of it, after "Select all" where the press took
        // a part (as the web's one click and iOS's long press take all of it).
        waitFor("jan's ID in the sheet", hasTestTag("person-id") and hasText(jan.userId()))
        val board = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
        fun copied(): String? {
            var text: String? = null
            instrumentation.runOnMainSync { text = board?.primaryClip?.getItemAt(0)?.text?.toString() }
            return text
        }
        instrumentation.runOnMainSync { board?.setPrimaryClip(ClipData.newPlainText("test", "before")) }
        val device = UiDevice.getInstance(instrumentation)
        fun bar(words: String) = By.text(Pattern.compile(Pattern.quote(words), Pattern.CASE_INSENSITIVE))
        var copy: UiObject2? = null
        // (A long press now and then gets lost in a loaded emulator: pressed again then.)
        repeat(3) {
            if (copy == null) {
                app.onNodeWithTag("person-id").performTouchInput { longClick() }
                copy = device.wait(Until.findObject(bar("Copy")), 8_000)
            }
        }
        assertTrue("no bar to copy jan's ID from, after a long press on it", copy != null)
        shot("person-id-selected")
        device.findObject(bar("Select all"))?.let { all ->
            all.click()
            device.wait(Until.gone(bar("Select all")), 8_000)
            copy = device.wait(Until.findObject(bar("Copy")), 8_000)
        }
        copy!!.click()
        waitUntil("jan's ID, copied whole") { copied() == jan.userId() }
        app.onNodeWithText(t("Close")).performClick()
        waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }

        // A long press on the message itself still offers what can be done with it.
        app.onNode(hasText("the kiln is hot")).performTouchInput { longClick() }
        waitFor("what can be done with the message", hasText(t("Reply")))
        assertTrue("not jan's menu", !menuShown())
        shot("message-actions")
    }
}
