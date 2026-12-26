package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.OwnList
import net.oele.smaltino.ui.OwnLists
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The lists users make of their own conversations (ui/OwnLists.kt): made from "New list",
 * filled from a conversation's menu, narrowed by a filter, renamed, moved and deleted; and one
 * that another app keeps as a tag. What is kept of it at the server is looked at from there. As
 * the web's lists.spec.ts and iOS's OwnListsTests; how a renaming that broke off is gone on
 * with, and what becomes of a room that was upgraded or left, are the core's
 * (crates/smaltino-core/tests/own_lists.rs).
 */
@RunWith(AndroidJUnit4::class)
class OwnListsTest : AppTest() {
    private val mine get() = account.everyone().single()
    private val token get() = JSONObject(mine.session()).getString("access_token")
    private fun encoded(text: String) = URLEncoder.encode(text, "UTF-8").replace("+", "%20")
    private fun gone(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isEmpty()

    private fun tags(room: String): Set<String> =
        JSONObject(send("GET", "/_matrix/client/v3/user/${encoded(mine.userId())}/rooms/${encoded(room)}/tags", "", token))
            .getJSONObject("tags").keys().asSequence().toSet()

    /** Puts a tag on a room, as another app of the account would. */
    private fun tag(room: String, name: String) {
        send("PUT", "/_matrix/client/v3/user/${encoded(mine.userId())}/rooms/${encoded(room)}/tags/${encoded(name)}", JSONObject().put("order", 0.5), token)
    }

    private fun row(name: String) = hasText(name) and hasClickAction() and hasAnyAncestor(hasTestTag("conversation-list"))

    /** Whether a conversation is in the list that is shown: also where, in large text, it is below what fits on the screen. */
    private fun listed(name: String) =
        !gone(row(name)) || runCatching { app.onNodeWithTag("conversation-list").performScrollToNode(row(name)) }.isSuccess

    private fun holds(names: Set<String>, of: List<String>, what: String) = waitUntil("$what: $names") {
        of.all { listed(it) == (it in names) }
    }

    /** Chooses a list above the conversations, or shows all again. */
    private fun choose(name: String, shown: Boolean = true) {
        waitFor("the list $name", hasTestTag("own-list $name"))
        app.onNodeWithTag("own-list $name").performScrollTo().performClick()
        waitUntil("$name, ${if (shown) "shown" else "no longer"}") { gone(hasTestTag("own-list $name") and isSelected()) != shown }
    }

    /** What can be done with the list that is shown, from the dots beside the chips. */
    private fun listMenu(name: String) {
        app.onNodeWithTag("own-list-more").performClick()
        waitFor("what can be done with $name", hasTestTag("own-list-menu-head") and hasText(name))
    }

    /** "Lists…" in a conversation's menu; the long press once more where a loaded emulator lost it. */
    private fun listsOf(name: String) {
        repeat(3) {
            if (gone(hasTestTag("room-lists-open"))) {
                app.onNodeWithTag("conversation-list").performScrollToNode(row(name))
                app.onAllNodes(row(name)).onFirst().performTouchInput { longClick() }
                try {
                    app.waitUntil(8_000) { !gone(hasTestTag("room-lists-open")) }
                } catch (_: ComposeTimeoutException) {
                }
            }
        }
        waitFor("what can be done about $name", hasTestTag("room-lists-open"))
        app.onNodeWithTag("room-lists-open").performScrollTo().performClick()
        waitFor("the lists with $name", hasText(t("Lists with {name}", "name" to name)))
    }

    /** Ticks a conversation in the list's page, or takes its tick away. */
    private fun tick(name: String, on: Boolean) {
        val choice = hasTestTag("own-list-room") and hasText(name)
        waitUntil("$name, to tick") { runCatching { app.onNodeWithTag("own-list-rooms").performScrollToNode(choice) }.isSuccess }
        app.onNode(choice).performClick()
        waitFor("$name, ${if (on) "ticked" else "no longer ticked"}", choice and if (on) isOn() else isOff())
    }

    private fun save() {
        app.onNodeWithTag("own-list-save").performClick()
        waitUntil("the list's page gone") { gone(hasTestTag("own-list-edit")) }
    }

    @Test
    fun aListIsMadeFilledNarrowedRenamedAndDeleted() {
        val me = register("ira$run", "ira-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText(t("No conversations yet.")))
        val rooms = listOf("Wheel", "Glaze", "Kiln")
        val ids = runBlocking { rooms.associateWith { name -> ben.createRoom(name, listOf(me), false, null).also { mine.joinRoom(it) } } }
        val (wheel, glaze, kiln) = rooms.map(ids::getValue)
        holds(rooms.toSet(), rooms, "all conversations")
        send("PUT", "/_matrix/client/v3/rooms/${encoded(wheel)}/send/m.room.message/$run", JSONObject().put("msgtype", "m.text").put("body", "The clay is ready"), JSONObject(ben.session()).getString("access_token"))

        // Made from "New list", with one conversation; it is shown at once.
        app.onNodeWithTag("own-list-new").performScrollTo().performClick()
        typeAtOnce("own-list-name", "Work")
        tick("Glaze", on = true)
        themedShots("own-list-new")
        save()
        waitFor("the new list, shown", hasTestTag("own-list Work") and isSelected())
        holds(setOf("Glaze"), rooms, "the list")
        // Touched again, all conversations.
        choose("Work", shown = false)
        holds(rooms.toSet(), rooms, "all conversations again")

        // From a conversation's menu into the list. What is unread in it is counted on its chip.
        listsOf("Wheel")
        waitFor("not in it yet", hasTestTag("in-list Work") and hasText(t("1 conversation")) and isOff())
        app.onNodeWithTag("in-list Work").performClick()
        waitFor("in it", hasTestTag("in-list Work") and hasText(t("{n} conversations", "n" to 2)) and isOn())
        themedShots("own-lists-of-a-room")
        back()
        waitUntil("the sheet gone") { gone(hasTestTag("room-lists")) }
        waitUntil("the tags, at the server") { tags(wheel) == setOf("u.Work") && tags(glaze) == setOf("u.Work") }
        waitFor("one unread, on its chip", hasTestTag("own-list Work") and hasContentDescription(t("{unread} unread", "unread" to 1), substring = true))

        // The list, and in it only what a filter lets through. "Show all" is all of the list.
        choose("Work")
        holds(setOf("Wheel", "Glaze"), rooms, "the list")
        toggleConversationFilter("Unread")
        holds(setOf("Wheel"), rooms, "what is unread in it")
        toggleConversationFilter("Unread")
        toggleConversationFilter("Favourites")
        waitFor("nothing that matches", hasText(t("No conversations match this filter.")))
        app.onNode(hasText(t("Show all")) and hasClickAction()).performClick()
        holds(setOf("Wheel", "Glaze"), rooms, "all of the list")
        waitFor("still the list", hasTestTag("own-list Work") and isSelected())
        themedShots("own-list")

        // Renamed, with one conversation more and one less: it stays the one that is shown.
        // (Its menu from a long press on its chip here; from the dots further on.)
        app.onNodeWithTag("own-list Work").performScrollTo().performTouchInput { longClick() }
        waitFor("what can be done with the list", hasTestTag("own-list-menu-head") and hasText("Work"))
        for (way in listOf("Move left", "Move right")) assertTrue("nowhere to move the only list", gone(hasText(t(way)) and isEnabled()))
        themedShots("own-list-menu")
        app.onNode(hasText(t("Edit list")) and hasClickAction()).performClick()
        waitFor("what it holds", hasTestTag("own-list-room") and hasText("Wheel") and isOn())
        tick("Glaze", on = false)
        tick("Kiln", on = true)
        app.onNodeWithTag("own-list-rooms").performScrollToNode(hasTestTag("own-list-name"))
        app.onNodeWithTag("own-list-name").performTextReplacement("Work & play")
        themedShots("own-list-edit")
        save()
        waitFor("the renamed list, shown", hasTestTag("own-list Work & play") and isSelected())
        waitUntil("no list by its old name") { gone(hasTestTag("own-list Work")) }
        holds(setOf("Wheel", "Kiln"), rooms, "the list")
        waitUntil("the new tags, at the server") {
            listOf(tags(wheel), tags(glaze), tags(kiln)) == listOf(setOf("u.Work & play"), emptySet(), setOf("u.Work & play"))
        }

        // Another app's list, a tag, comes into the row. It holds nothing once its conversation is
        // taken out, which is said, with the way to put something in it.
        tag(glaze, "u.Family")
        choose("Family")
        holds(setOf("Glaze"), rooms, "the other app's list")
        listMenu("Family")
        app.onNode(hasText(t("Move left")) and hasClickAction()).performClick()
        fun left(name: String) = app.onNodeWithTag("own-list $name").fetchSemanticsNode().let { it.positionInRoot.x }
        waitUntil("moved to the front") { left("Family") < left("Work & play") }
        listsOf("Glaze")
        app.onNodeWithTag("in-list Family").performClick()
        waitFor("out of it", hasTestTag("in-list Family") and isOff())
        back()
        waitFor("a list with nothing in it", hasText(t("Nothing in this list yet.")))
        themedShots("own-list-empty")
        app.onNode(hasText(t("Choose conversations")) and hasClickAction()).performClick()
        waitFor("its page", hasTestTag("own-list-edit"))
        overTheWholeScreen("its page", hasTestTag("own-list-edit"))
        app.onNode(hasContentDescription(t("Cancel")) and hasClickAction()).performClick()
        waitUntil("the page gone") { gone(hasTestTag("own-list-edit")) }

        // Deleted, after a last question: its conversations stay, and so does the other list.
        choose("Work & play")
        listMenu("Work & play")
        app.onNode(hasText(t("Delete list")) and hasClickAction()).performScrollTo().performClick()
        waitFor("the last question", hasText(t("Delete the list {name}?", "name" to "Work & play")))
        waitFor("what stays", hasText(t("Its conversations stay as they are.")))
        themedShots("own-list-delete")
        app.onNode(hasText(t("Delete")) and hasClickAction()).performClick()
        waitUntil("the list, gone") { gone(hasTestTag("own-list Work & play")) }
        holds(rooms.toSet(), rooms, "all conversations")
        waitFor("the other list", hasTestTag("own-list Family"))
        waitUntil("no tag left, at the server") { tags(wheel).isEmpty() && tags(kiln).isEmpty() }
    }

    /** Several lists, some with long names, at the usual size of text and at Android's largest: nothing of them is out of reach. */
    @Test
    fun severalListsAtTheLargestText() {
        val me = register("ira$run", "ira-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText(t("No conversations yet.")))
        val long = "Wheel throwing on Thursday evenings"
        val rooms = listOf("Clay", "Glaze", "Kiln", "Shop floor", "Tools", "Bookings")
        val ids = runBlocking { rooms.associateWith { name -> ben.createRoom(name, listOf(me), false, null).also { mine.joinRoom(it) } } }
        for ((name, id) in ids) {
            if (name != "Bookings") tag(id, "u.Work")
            if (name < "H") tag(id, "u.$long")
            if (name == "Tools") tag(id, "u.عائلة 👩‍🍳")
        }
        try {
            for (scale in listOf(1f, 2f)) {
                if (scale != 1f) {
                    fontScale(scale)
                    startAgain()
                }
                holds(rooms.toSet(), rooms, "all conversations")
                choose("Work")
                holds(rooms.toSet() - "Bookings", rooms, "the list")
                for (beside in listOf("own-list-more", "conversation-filter-clear")) {
                    val bounds = app.onNodeWithTag(beside).fetchSemanticsNode().boundsInRoot
                    assertTrue("$beside beside the chips: $bounds", bounds.width > 0 && bounds.height > 0)
                }
                themedShots("own-lists-$scale")
                listsOf("Tools")
                expandSheet()
                val names = app.onAllNodes(SemanticsMatcher("a list to tick") { it.config.getOrNull(SemanticsProperties.TestTag).orEmpty().startsWith("in-list ") })
                assertEquals("the lists to tick", 3, names.fetchSemanticsNodes().size)
                themedShots("own-lists-room-$scale")
                back()
                // (Taller than half the screen, and drawn up, it goes down to halfway first.)
                if (!gone(hasTestTag("room-lists"))) back()
                waitUntil("the sheet gone") { gone(hasTestTag("room-lists")) }
                // (What a screen reader has for the long press.)
                app.onNodeWithTag("own-list $long").performScrollTo().performSemanticsAction(SemanticsActions.OnLongClick)
                waitFor("what can be done with it", hasTestTag("own-list-menu-head"))
                app.onNode(hasText(t("Edit list")) and hasClickAction()).performClick()
                waitFor("what it holds", hasTestTag("own-list-room") and hasText("Clay") and isOn())
                themedShots("own-lists-edit-$scale")
                app.onNodeWithTag("own-list-rooms").performScrollToNode(hasTestTag("own-list-room") and hasText("Bookings"))
                app.onNode(hasContentDescription(t("Cancel")) and hasClickAction()).performClick()
                waitUntil("the page gone") { gone(hasTestTag("own-list-edit")) }
                clearConversationFilters()
            }
        } finally {
            usualFontScale()
        }
    }

    /** The core can tell of the new name before the renaming is said to be done: the list stays the one that is shown. */
    @Test
    fun aRenamedListStaysShownWhicheverIsSaidFirst() = app.runOnUiThread {
        fun called(vararg names: String) = names.map { OwnList(it, emptyList(), 0u, 0u) }
        for (toldFirst in listOf(true, false)) {
            val own = OwnLists()
            own.take(called("Kilns", "Work"))
            own.choose("Work")
            val key = own.key
            own.renaming("Work", " Work  & play")
            assertEquals("still by its old name", "Work", own.shown?.name)
            if (toldFirst) own.take(called("Kilns", "Work & play"))
            own.renamed("Work", "Work & play")
            if (!toldFirst) own.take(called("Kilns", "Work & play"))
            assertEquals("told first: $toldFirst", "Work & play", own.shown?.name)
            assertEquals("the same choice", key, own.key)
            // Gone at the server: no longer.
            own.take(called("Kilns"))
            assertEquals(null, own.shown)
        }
    }
}
