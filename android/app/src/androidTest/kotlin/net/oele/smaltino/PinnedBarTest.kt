package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** The bar over a conversation with what the room keeps pinned (ui/PinnedBar.kt). */
@RunWith(AndroidJUnit4::class)
class PinnedBarTest : MadeRoomTest() {
    private val preview = hasTestTag("pinned-preview") and hasClickAction()
    private val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))

    private fun number(n: Int, total: Int) = t("Pinned message {n} of {total}", "n" to n, "total" to total)

    private fun previews(title: String, words: String) =
        waitFor("\"$title\" with \"$words\" in the bar", preview and hasText(title) and hasText(words, substring = true))

    @Test
    fun theBarStepsThroughWhatIsPinnedAndLeadsToItsList() {
        val name = "lia$run"
        register(name, "lia-secret-1")
        val token = tokenOf(name, "lia-secret-1")
        val firing = MadeRoom("Firing $run", token)
        val monday = firing.say("Monday at noon")
        val friday = firing.say("Friday at six")
        firing.say("See you on Tuesday")
        firing.pin(monday, friday)
        val colours = MadeRoom("Colours $run", token)
        val green = colours.say("Bottle green")
        val blue = colours.say("Cobalt blue")
        colours.pin(green, blue)
        signIn(name, "lia-secret-1")

        fun visit(words: String) {
            app.onNode(preview).performClick()
            waitFor("\"$words\" marked in the conversation", linked and hasText(words))
            assertEquals("only this message marked", 1, app.onAllNodes(linked).fetchSemanticsNodes().size)
        }
        openRoom("Firing $run")
        previews(number(1, 2), "Friday at six")
        shotInEach("pinned-bar")
        visit("Friday at six")
        previews(number(2, 2), "Monday at noon")
        // What is said in the room does not move it back.
        firing.say("Both noted")
        waitFor("the new message", hasText("Both noted"))
        previews(number(2, 2), "Monday at noon")
        visit("Monday at noon")
        previews(number(1, 2), "Friday at six")
        visit("Friday at six")
        back()

        // Another room has its own.
        openRoom("Colours $run")
        previews(number(1, 2), "Cobalt blue")
        visit("Cobalt blue")
        previews(number(2, 2), "Bottle green")
        app.onNode(hasTestTag("pinned-view-all") and hasText(t("View all"))).performClick()
        for (words in listOf("Cobalt blue", "Bottle green")) waitFor("$words in the list", hasTestTag("pinned-message") and hasText(words))
        // The first of them unpinned while the bar stands at the second leaves just that one.
        app.onAllNodes(hasText(t("Unpin"))).onFirst().performClick()
        waitUntil("one pinned message left") { app.onAllNodes(hasTestTag("pinned-message")).fetchSemanticsNodes().size == 1 }
        back()
        waitUntil("the list put away") { !shown(hasTestTag("pinned-list")) }
        previews(t("1 pinned message"), "Bottle green")
        visit("Bottle green")
        previews(t("1 pinned message"), "Bottle green")
        colours.pin()
        colours.say("Nothing to keep")
        waitUntil("the bar gone with the last of them") { !shown(hasTestTag("pinned-bar")) }
    }

    @Test
    fun aDeletedOrAnIgnoredPersonsPinIsNotInTheBar() {
        val name = "mia$run"
        val mia = register(name, "mia-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val token = tokenOf(name, "mia-secret-1")
        val bens = tokenOf("ben$run", "ben-secret-1")
        val room = MadeRoom("Shelf $run", token, listOf(ben))
        room.join(bens)
        val kept = room.say("Never open it hot")
        val theirs = room.say("Mine is the best shelf", bens)
        val old = room.say("The old firing schedule")
        room.say("A newer note")
        room.pin(kept, theirs, old)
        signIn(name, "mia-secret-1")
        openRoom("Shelf $run")
        previews(number(1, 3), "The old firing schedule")
        waitFor("the newer note", hasText("A newer note"))

        // Deleted elsewhere, with nothing said after it: gone at once, from the count as well.
        room.delete(old)
        previews(number(1, 2), "Mine is the best shelf")
        assertTrue("two in the button over the conversation", shown(hasContentDescription(t("{n} pinned messages", "n" to 2))))

        // Ignored: passed over, though it is still pinned; also as the bar goes round.
        send(
            "PUT", "/_matrix/client/v3/user/${path(mia)}/account_data/m.ignored_user_list",
            JSONObject().put("ignored_users", JSONObject().put(ben, JSONObject())), token,
        )
        previews(number(2, 2), "Never open it hot")
        app.onNode(preview).performClick()
        waitFor("it marked in the conversation", linked and hasText("Never open it hot"))
        previews(number(2, 2), "Never open it hot")
        // Only theirs pinned: no bar, and the button still leads to the list.
        room.pin(theirs)
        room.say("Swept the floor")
        waitUntil("no bar") { !shown(hasTestTag("pinned-bar")) }
        waitFor("the button", hasContentDescription(t("1 pinned message")))
    }

    /**
     * Above what the conversation holds nothing shows that a pinned message changed: the bar kept
     * the old words, and a deleted message, until something was said or the list was opened.
     */
    @Test
    fun aPinFarBackThatIsCorrectedOrDeletedChangesInTheBar() {
        val name = "pia$run"
        register(name, "pia-secret-1")
        val room = MadeRoom("Kiln diary $run", tokenOf(name, "pia-secret-1"))
        val kept = room.say("Never open it hot")
        val old = room.say("The old firing schedule")
        room.pin(kept, old)
        for (day in 1..60) room.say("day $day of the diary")
        signIn(name, "pia-secret-1")
        openRoom("Kiln diary $run")
        waitFor("the latest day", hasText("day 60 of the diary"))
        previews(number(1, 2), "The old firing schedule")
        room.send(
            JSONObject().put("msgtype", "m.text").put("body", "* The new firing schedule")
                .put("m.new_content", JSONObject().put("msgtype", "m.text").put("body", "The new firing schedule"))
                .put("m.relates_to", JSONObject().put("rel_type", "m.replace").put("event_id", old)),
        )
        previews(number(1, 2), "The new firing schedule")
        room.delete(old)
        previews(t("1 pinned message"), "Never open it hot")
        room.delete(kept)
        waitUntil("the bar gone with the last of them") { !shown(hasTestTag("pinned-bar")) }
    }

    @Test
    fun whatIsReadStaysWhereItIsAsTheBarComesAndGoes() {
        val name = "noa$run"
        register(name, "noa-secret-1")
        val room = MadeRoom("Long log $run", tokenOf(name, "noa-secret-1"))
        val lines = (1..40).map { room.say("line $it of the log") }
        signIn(name, "noa-secret-1")
        openRoom("Long log $run")
        waitFor("the latest line", hasText("line 40 of the log"))
        repeat(2) { app.onNode(hasTestTag("messages")).performTouchInput { swipeDown() } }
        app.waitForIdle()
        val window = app.activity.window.decorView.height
        val read = (40 downTo 1).map { hasText("line $it of the log") }.first { line ->
            app.onAllNodes(line).fetchSemanticsNodes().any { it.boundsInWindow.top > window * 0.4f && it.boundsInWindow.bottom < window * 0.7f }
        }
        val before = standsAt("the line read", read)
        room.pin(lines[2])
        room.say("pinned the third")
        previews(t("1 pinned message"), "line 3 of the log")
        assertEquals("as the bar came", before, standsAt("the line read", read), 2f)
        room.pin()
        room.say("and off it again")
        waitUntil("the bar gone") { !shown(hasTestTag("pinned-bar")) }
        assertEquals("as the bar went", before, standsAt("the line read", read), 2f)
    }
}
