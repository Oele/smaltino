package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.TimelineListener
import net.oele.smaltino.core.EventBody
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.delay
import java.util.concurrent.atomic.AtomicReference
import net.oele.smaltino.core.TimelineItem
import androidx.compose.ui.semantics.Role
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Finding messages by what they say, in one conversation and in all of them. */
@RunWith(AndroidJUnit4::class)
class SearchTest : AppTest() {
    private val quiet = object : TimelineListener {
        override fun onUpdate(items: List<TimelineItem>) = Unit
    }

    @Test
    fun searchAConversationAndAllOfThem() {
        val gus = register("gus$run", "gus-secret-1")
        register("hal$run", "hal-secret-1")
        val hal = peer("hal$run", "hal-secret-1")
        signIn("gus$run", "gus-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))

        // An encrypted room, with gus in it while it fills: his device holds what is said.
        val studio = runBlocking { hal.createRoom("Studio", listOf(gus), true, null) }
        waitFor("the invitation in the list", hasText("Studio"))
        app.onNodeWithText("Studio").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        runBlocking {
            val timeline = hal.openTimeline(studio, quiet).kept()
            timeline.sendText("The kiln is free on Friday")
            // A long message that says what is searched for only near its end.
            timeline.sendText(STORY)
            for (n in 1..30) timeline.sendText("shelf $n is full")
            timeline.close()
        }
        waitFor("the last of hal's messages", hasText("shelf 30 is full"))
        // Moved up from the end, a button in the corner leads back down to it; at the end
        // there is none.
        assertTrue("no way down at the end", app.onAllNodes(hasTestTag("jump-latest")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("messages").performTouchInput { swipeDown() }
        waitFor("the way down to the latest", hasTestTag("jump-latest"))
        // What comes meanwhile is counted on it.
        assertTrue("nothing counted yet", app.onAllNodes(hasTestTag("jump-latest-count")).fetchSemanticsNodes().isEmpty())
        runBlocking {
            val timeline = hal.openTimeline(studio, quiet).kept()
            timeline.sendText("shelf 31 is full")
            timeline.sendText("shelf 32 is full")
            timeline.close()
        }
        waitFor("two counted", hasTestTag("jump-latest-count") and hasText("2"))
        shot("jump-latest")
        app.onNodeWithTag("jump-latest").performClick()
        waitUntil("the way down gone") { app.onAllNodes(hasTestTag("jump-latest")).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText("shelf 32 is full")).assertIsDisplayed()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A room that is not encrypted, filled before gus is in it: only the server has it.
        val notices = runBlocking {
            val room = hal.createRoom("Notices", emptyList(), false, null)
            val sent = AtomicReference<List<TimelineItem>>(emptyList())
            val timeline = hal.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = sent.set(items)
                },
            ).kept()
            timeline.sendText("The cobalt arrived on Monday")
            // Far more than is at hand when the room is opened: the find lies a long way back.
            for (n in 1..120) timeline.sendText("crate $n is unpacked")
            // All of it is with the server before the room is left to itself.
            withTimeout(120_000) {
                while (sent.get().none {
                        it is TimelineItem.Event && it.eventId != null && (it.body as? EventBody.Text)?.text == "crate 120 is unpacked"
                    }
                ) {
                    delay(200)
                }
            }
            timeline.close()
            hal.invite(room, gus)
            room
        }
        waitFor("the invitation in the list", hasText("Notices"))
        app.onNodeWithText("Notices").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // In this conversation: the server searches, and a touch leads to the message.
        app.onNodeWithContentDescription(t("Search")).performClick()
        waitFor("the search", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("monday COBALT")
        waitFor("what the server found", hasText("The cobalt arrived on Monday"))
        waitFor("who searched", hasText(t("The server searched all of this room's history.")))
        shot("search")
        app.onNodeWithText("The cobalt arrived on Monday").performClick()
        // While it is looked for, which takes a few seconds in a long conversation, that
        // is said at the top.
        waitFor("said that the message is looked for", hasTestTag("looking") and hasText(t("Looking for the message…")))
        // The room is opened at the message, far back as it is: there is no writing from
        // there, and one touch leads back to the latest.
        waitFor("the way back to the latest", hasTestTag("to-latest"))
        // In the box's place, a banner whose main action is filled, as the box's own is.
        ButtonLook(app, instrumentation.targetContext.resources.displayMetrics.density).assertFilled("Back to the latest", hasTestTag("to-latest"))
        waitFor("the found message in its part of the conversation", hasText("The cobalt arrived on Monday"))
        app.onNode(hasText("The cobalt arrived on Monday")).assertIsDisplayed()
        waitUntil("no longer said once it is there") { app.onAllNodes(hasTestTag("looking")).fetchSemanticsNodes().isEmpty() }
        assertTrue("the latest is shown too", app.onAllNodes(hasText("crate 120 is unpacked")).fetchSemanticsNodes().isEmpty())
        shot("found")
        shotInEach("banner-older")
        app.onNodeWithTag("to-latest").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("its latest message", hasText("crate 120 is unpacked"))

        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the search the room was opened from", hasTestTag("search"))
        app.onNodeWithText("The cobalt arrived on Monday").assertIsSelected()
        app.onNodeWithTag("search").performTextReplacement("crate")
        val results = hasTestTag("results")
        waitFor("a long list of results", hasText("crate 120 is unpacked") and hasAnyAncestor(results))

        fun openAndReturn(words: String) {
            app.onNode(results).performScrollToNode(hasText(words))
            val hit = app.onNode(hasText(words) and hasAnyAncestor(results))
            val position = app.onNode(results).fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value()
            hit.performClick()
            waitFor("the opened message in the conversation", hasText(words) and hasAnyAncestor(hasTestTag("messages")))
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the message in the results again", hasText(words) and hasAnyAncestor(results))
            hit.assertIsSelected().assertIsDisplayed()
            assertEquals(position, app.onNode(results).fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value(), 0.001f)
        }

        openAndReturn("crate 99 is unpacked")
        openAndReturn("crate 98 is unpacked")
        app.onNode(results).performScrollToNode(hasText("crate 99 is unpacked"))
        app.onNodeWithText("crate 99 is unpacked").assertIsNotSelected()
        shot("search-last-opened")
        app.onNodeWithTag("search").performTextReplacement("monday COBALT")
        waitFor("the earlier query again", hasText("The cobalt arrived on Monday") and hasAnyAncestor(results))
        app.onNodeWithText("The cobalt arrived on Monday").assertIsNotSelected()

        // From the room list, the search is of all conversations, and begins with them by
        // name: none is called that, and its messages are the other tab. This device finds
        // what it holds of the encrypted room, and the find leads into that room. The way
        // back from there leads to the search.
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasTestTag("search-open"))
        assertTrue("no field to find a room in the list any more", app.onAllNodes(hasTestTag("find")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("search-open").performClick()
        waitFor("the search", hasTestTag("search"))
        // (It keeps what was sought in the conversation; its cross empties it and leaves it
        // focused, and is there only while there are words.)
        app.onNodeWithTag("search").requestFocus()
        app.onNodeWithTag("search").performTextReplacement("kiln")
        waitFor("no conversation by that name", hasText(t("No conversation by that name.")))
        app.onNodeWithTag("search-clear").performClick()
        waitUntil("the search emptied, its cross gone") {
            app.onNodeWithTag("search").fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text == "" &&
                app.onAllNodes(hasTestTag("search-clear")).fetchSemanticsNodes().isEmpty()
        }
        app.onNodeWithTag("search").assertIsFocused()
        app.onNodeWithTag("search").performTextReplacement("kiln")
        waitFor("no conversation by that name", hasText(t("No conversation by that name.")))
        app.onNodeWithTag("search-tab-messages").performClick()
        // (A segment of two, radio buttons: the one chosen is selected.)
        assertEquals(Role.RadioButton, app.onNodeWithTag("search-tab-messages").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Role))
        assertEquals(true, app.onNodeWithTag("search-tab-messages").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Selected))
        assertEquals(false, app.onNodeWithTag("search-tab-chats").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Selected))
        waitFor("what this device found", hasText("The kiln is free on Friday"))
        waitFor(
            "who searched what",
            hasText(t("The server searched all the history of the 1 conversation it can read."), substring = true) and
                hasText(t("This device searched the 1 encrypted conversation, which the server cannot search: the {messages} messages it holds of them, back to {since}.").substringBefore(","), substring = true),
        )
        shot("search-all")
        // Of a long message, what is shown is where it says it, not cut off before.
        app.onNodeWithTag("search").performTextReplacement("manganese")
        waitFor("the long message, where it says it", hasText("the last firing the manganese ran.", substring = true))
        // (The text itself, not the row it stands in with the room, who and when.)
        val shown = app.onNode(hasText("the last firing the manganese ran.", substring = true), useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsProperties.Text].joinToString("") { it.text }
        assertTrue("an excerpt, not all of it: $shown", shown.startsWith("…") && shown.length < STORY.length)
        shot("search-long")
        app.onNodeWithTag("search").performTextReplacement("kiln")
        waitFor("what this device found, again", hasText("The kiln is free on Friday"))
        app.onNodeWithText("The kiln is free on Friday").performClick()
        waitFor("the conversation it is in", hasTestTag("composer"))
        waitFor("the found message in it", hasText("The kiln is free on Friday"))
        app.onNode(hasText("The kiln is free on Friday")).assertIsDisplayed()
        // The room's name is in the bar above the conversation.
        app.onNode(hasText("Studio")).assertIsDisplayed()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the search again, as it was", hasTestTag("search"))
        waitFor("its find still there", hasText("The kiln is free on Friday"))
        app.onNodeWithText("The kiln is free on Friday").assertIsSelected()

        // Chats: the conversations whose name has what is typed; a touch opens one.
        app.onNodeWithTag("search").performTextReplacement("stud")
        app.onNodeWithTag("search-tab-chats").performClick()
        waitFor("the studio by its name", hasTestTag("chats") and hasAnyDescendant(hasText("Studio")))
        shot("search-chats")
        app.onNode(hasText("Studio") and hasAnyAncestor(hasTestTag("chats"))).performClick()
        waitFor("the studio opened", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        // The list whole again, not narrowed down to that name.
        waitFor("the room list, whole", hasText("Notices"))
    }

    @Test
    fun searchWithFiltersAsTheServerReadsItAndFurtherBack() {
        val ivo = register("ivo$run", "ivo-secret-1")
        register("jet$run", "jet-secret-1")
        val kim = register("kim$run", "kim-secret-1")
        val jet = peer("jet$run", "jet-secret-1")
        val kimApp = peer("kim$run", "kim-secret-1")
        val myName = "Oele $run Studio"
        val otherName = "Oel$run"
        runBlocking { kimApp.setDisplayName(otherName) }
        signIn("ivo$run", "ivo-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))

        runBlocking { account.everyone().single().setDisplayName(myName) }

        // An encrypted room, searched on ivo's device: a message of jet's and one of kim's,
        // both about the kiln's glaze, kim's with a link.
        val glazes = runBlocking { jet.createRoom("Glazes", listOf(ivo, kim), true, null) }
        runBlocking { kimApp.joinRoom(glazes) }
        waitFor("the invitation in the list", hasText("Glazes"))
        app.onNodeWithText("Glazes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        runBlocking {
            val timeline = jet.openTimeline(glazes, quiet).kept()
            timeline.sendText("the kiln glaze is ready")
            timeline.close()
        }
        waitFor("jet's message", hasText("the kiln glaze is ready"))
        runBlocking {
            val timeline = kimApp.openTimeline(glazes, quiet).kept()
            timeline.sendText("kiln glaze notes at https://example.org/glaze")
            timeline.close()
        }
        waitFor("kim's message", hasText("kiln glaze notes at https://example.org/glaze"))

        val myText = "my next glaze sample"
        app.onNodeWithTag("composer").performTextReplacement(myText)
        send()
        waitFor("ivo's own message", hasText(myText))
        app.onNodeWithContentDescription(t("Search")).performClick()
        waitFor("the search", hasTestTag("search"))
        val results = hasAnyAncestor(hasTestTag("results"))
        val dialog = hasAnyAncestor(isDialog())
        val shortcut = hasTestTag("search-from-me") and hasText(t("From me")) and dialog
        val directoryPerson = hasText(otherName) and hasText(kim) and dialog
        val ownRow = hasText(myName) and hasText(ivo) and dialog
        app.onNodeWithTag("search").performTextReplacement("glaze")
        waitFor("three matching messages before filtering", hasText(t("{n} messages", "n" to 3)))
        app.onNodeWithTag("search-from").performClick()
        app.onNode(shortcut).assertIsDisplayed()
        app.onNodeWithTag("people").performTextReplacement("O")
        app.onNode(ownRow).assertDoesNotExist()
        app.onNodeWithTag("people").performTextReplacement("  oEl  ")
        waitFor("ivo's profile by the start of his display name", ownRow)
        app.onNode(shortcut).assertIsDisplayed()
        app.onNodeWithTag("people").performTextReplacement(otherName)
        waitFor("another matching account alongside the shortcut", directoryPerson)
        app.onNode(ownRow).assertDoesNotExist()
        app.onNode(shortcut).assertIsDisplayed().performClick()
        waitFor("From me is active", hasTestTag("search-from") and hasText(t("From me")))
        waitFor("only ivo's message matches", hasText(t("1 message")))
        app.onNode(hasText(myText) and results).assertIsDisplayed()
        app.onNode(hasText("the kiln glaze is ready") and results).assertDoesNotExist()
        app.onNode(hasText("kiln glaze notes at https://example.org/glaze") and results).assertDoesNotExist()

        app.onNodeWithTag("search-from").performClick()
        app.onNode(shortcut).assertIsSelected()
        app.onNodeWithTag("search-from-anyone").performClick()
        waitFor("all three senders return", hasText(t("{n} messages", "n" to 3)))

        app.onNodeWithTag("search-from").performClick()
        app.onNodeWithTag("people").performTextReplacement("@IvO${run.take(2)}")
        waitFor("ivo's profile by part of his Matrix ID", ownRow)
        app.onNodeWithTag("people").performTextReplacement(ivo)
        waitFor("ivo by exact Matrix ID", ownRow)
        waitUntil("the directory finishes the exact-ID lookup") {
            app.onAllNodes(hasText(t("Searching…")) and dialog).fetchSemanticsNodes().isEmpty()
        }
        assertEquals("one profile when the direct lookup also returns ivo", 1, app.onAllNodes(ownRow).fetchSemanticsNodes().size)
        app.onNodeWithTag("people").performTextReplacement("  eLe $run st  ")
        waitFor("ivo by the middle of his display name", ownRow)
        waitUntil("the directory finishes searching") {
            app.onAllNodes(hasText(t("Searching…")) and dialog).fetchSemanticsNodes().isEmpty()
        }
        app.onNode(hasText(t("Nobody found. Try their full address, like @name:server.").substringBefore(".") + ".", substring = true) and dialog).assertDoesNotExist()
        app.onNode(shortcut).assertIsDisplayed()
        app.onNode(ownRow).performClick()
        waitFor("selecting the profile applies From me", hasTestTag("search-from") and hasText(t("From me")))
        waitFor("selecting the profile finds only ivo's message", hasText(t("1 message")))
        app.onNode(hasText(myText) and results).assertIsDisplayed()
        app.onNodeWithTag("search-from").performClick()
        app.onNodeWithTag("search-from-anyone").performClick()
        waitFor("From anyone is active again", hasTestTag("search-from") and hasText(t("From anyone")))
        waitFor("all three messages are visible again", hasText(t("{n} messages", "n" to 3)))
        app.onNodeWithTag("search").performTextReplacement("kiln glaze")
        waitFor("both", hasText(t("{n} messages", "n" to 2)))

        // From whom: jet.
        app.onNodeWithTag("search-from").performClick()
        app.onNodeWithTag("people").performTextReplacement("@jet$run:" + ivo.substringAfter(':'))
        waitFor("jet, found", hasText("jet$run") and hasAnyAncestor(isDialog()))
        app.onNode(hasText("jet$run") and hasAnyAncestor(isDialog())).performClick()
        waitFor("the chip says it", hasTestTag("search-from") and hasText(t("From {name}", "name" to "jet$run")))
        waitFor("only jet's", hasText(t("1 message")))
        shot("search-from")

        // What kind: links. Jet sent none; anyone did.
        app.onNodeWithTag("search-kind").performClick()
        app.onNodeWithTag("search-kind-links").performClick()
        waitFor("none of jet's", hasText(t("No message says that.")))
        app.onNodeWithTag("search-from").performClick()
        app.onNodeWithTag("search-from-anyone").performClick()
        waitFor("kim's link", hasText(t("1 message")))
        waitFor("which is kim's", hasText("https://example.org/glaze", substring = true) and hasAnyAncestor(hasTestTag("results")))

        // When: the year before this one does not have it (a year is one of the calendar:
        // "last year" was read as that); this year and the last 7 days do.
        val thisYear = java.util.Calendar.getInstance().get(java.util.Calendar.YEAR)
        app.onNodeWithTag("search-when").performClick()
        app.onNodeWithTag("search-year-before").performClick()
        waitFor("the chip says it", hasTestTag("search-when") and hasText((thisYear - 1).toString()))
        waitFor("none then", hasText(t("No message says that.")))
        app.onNodeWithTag("search-when").performClick()
        app.onNodeWithTag("search-year-this").performClick()
        waitFor("kim's link this year", hasText(t("1 message")))
        app.onNodeWithTag("search-when").performClick()
        app.onNodeWithTag("search-last-week").performClick()
        waitFor("the chip says it", hasTestTag("search-when") and hasText(t("Last 7 days")))
        waitFor("still kim's link", hasText(t("1 message")))
        shot("search-filters")
        val linkHit = hasText("https://example.org/glaze", substring = true) and hasAnyAncestor(hasTestTag("results"))
        app.onNode(linkHit).performClick()
        waitFor("the linked message in the room", hasTestTag("messages"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the filtered result again", linkHit)
        app.onNode(linkHit).assertIsSelected()
        app.onNodeWithTag("search-kind").performClick()
        app.onNodeWithText(t("Any kind")).performClick()
        waitFor("both again", hasText(t("{n} messages", "n" to 2)))
        app.onNode(linkHit).assertIsNotSelected()

        // A filter alone, without words: the device searches what it holds for it. (With
        // no filter at all, it says that one will do.)
        app.onNodeWithTag("search-when").performClick()
        app.onNodeWithText(t("Any time")).performClick()
        app.onNodeWithTag("search-clear").performClick()
        waitFor("said that a filter will do", hasText(t("Type {SHORTEST} letters or more, or choose a filter.", "SHORTEST" to 3)))
        app.onNodeWithTag("search-kind").performClick()
        app.onNodeWithTag("search-kind-links").performClick()
        waitFor("kim's link, without words", hasText(t("1 message")))
        app.onNodeWithTag("search-kind").performClick()
        app.onNodeWithText(t("Any kind")).performClick()

        // What is typed, as the server reads it: a phrase, a word left out, either.
        app.onNodeWithTag("search").performTextReplacement("\"glaze is ready\"")
        waitFor("the phrase", hasText(t("1 message")))
        app.onNodeWithTag("search").performTextReplacement("kiln -notes")
        waitFor("without the notes", hasText(t("1 message")))
        waitFor("which is jet's", hasText("the kiln glaze is ready") and hasAnyAncestor(hasTestTag("results")))
        app.onNodeWithTag("search").performTextReplacement("ready or notes")
        waitFor("either", hasText(t("{n} messages", "n" to 2)))

        // Further back: the device loads the rest of the conversation, which is all of it.
        waitFor("searched here", hasText(t("Searched on this device: the {n} messages it holds of this room, back to {since}. The room is encrypted, so the server cannot search it.").substringBefore(":"), substring = true))
        app.onNodeWithTag("search-further").performClick()
        waitFor("all of it", hasText(t("That is all of its history."), substring = true))
        waitUntil("no further back to go") { app.onAllNodes(hasTestTag("search-further")).fetchSemanticsNodes().isEmpty() }
        shot("search-further")
    }

    /**
     * Answering a message far back where it was found: the box comes in the banner's place, with
     * the card of what is answered, the keyboard up for it and the message still in sight; the
     * button in the corner leads to the latest. Sent, the answer is seen at the latest. Given
     * up with nothing written, the banner is back; what was in the box before the jump keeps
     * the box there. As on the web and iOS, and in Element X.
     */
    @Test
    fun aMessageFoundFarBackIsAnsweredWhereItIs() {
        val lou = register("lou$run", "lou-secret-1")
        register("max$run", "max-secret-1")
        val max = peer("max$run", "max-secret-1")
        signIn("lou$run", "lou-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // A room that is not encrypted, filled before lou is in it: the find lies a long way back.
        // Each of the four jumps can add two pages to the live timeline, plus a page
        // to fill the view. Keep the original beyond all of them for the last jump.
        val crates = 420
        runBlocking {
            val room = max.createRoom("Glaze notes", emptyList(), false, null)
            val sent = AtomicReference<List<TimelineItem>>(emptyList())
            val timeline = max.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = sent.set(items)
                },
            ).kept()
            timeline.sendText("The cobalt arrived on Monday")
            for (n in 1..crates) timeline.sendText("crate $n is unpacked")
            // (They go one after another, and a busy server takes a third of a second for each.)
            withTimeout(300_000) {
                while (sent.get().none {
                        it is TimelineItem.Event && it.eventId != null && (it.body as? EventBody.Text)?.text == "crate $crates is unpacked"
                    }
                ) {
                    delay(200)
                }
            }
            timeline.close()
            max.invite(room, lou)
        }
        waitFor("the invitation in the list", hasText("Glaze notes"))
        app.onNodeWithText("Glaze notes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("its latest message", hasText("crate $crates is unpacked"))

        val cobalt = hasText("The cobalt arrived on Monday") and hasAnyAncestor(hasTestTag("messages"))
        fun none(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isEmpty()
        // (Up as far as it goes takes a moment more: until then the box has not moved up with it.)
        fun keyboardUp() = (ViewCompat.getRootWindowInsets(app.activity.window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0) > 0
        /** Whether the found message is wholly in sight among the messages. */
        fun cobaltInSight(): Boolean {
            // (None while the part of the room opens.)
            val list = app.onAllNodes(hasTestTag("messages")).fetchSemanticsNodes().firstOrNull()?.boundsInRoot ?: return false
            return app.onAllNodes(cobalt).fetchSemanticsNodes().any {
                it.boundsInRoot.height > 0 && it.boundsInRoot.top >= list.top - 1 && it.boundsInRoot.bottom <= list.bottom + 1
            }
        }
        /** Goes to the message from the search: the room is opened at it, far back. */
        fun goBack() {
            app.onNodeWithContentDescription(t("Search")).performClick()
            waitFor("the search", hasTestTag("search"))
            app.onNodeWithTag("search").performTextReplacement("monday COBALT")
            val found = hasText("The cobalt arrived on Monday") and hasAnyAncestor(hasTestTag("results"))
            waitFor("what the server found", found)
            app.onNode(found).performClick()
            waitFor("the found message in its part of the conversation", cobalt)
            waitUntil("no longer looked for") { none(hasTestTag("looking")) }
            waitUntil("the message in sight") { cobaltInSight() }
            assertTrue("the latest is shown too", none(hasText("crate $crates is unpacked")))
        }
        fun reply() {
            app.onNode(cobalt).performTouchInput { longClick() }
            waitFor("what can be done with it", hasText(t("Reply")))
            app.onNodeWithText(t("Reply")).performClick()
            waitFor("the card of what is answered", hasContentDescription(t("Replying to {who}: {text}", "who" to "max$run", "text" to "The cobalt arrived on Monday")))
        }

        goBack()
        waitFor("the banner with the way back", hasTestTag("to-latest"))
        assertTrue("a box under an older part", none(hasTestTag("composer")))
        assertTrue("the button in the corner beside the banner", none(hasTestTag("jump-latest")))

        // The keyboard on the screen for this, as on a device without keys: the emulator has
        // keys, and the tests keep it off the screen otherwise.
        keysOnScreen(true)
        try {
            // "Reply": the box in the banner's place, with the card, the keyboard up for it;
            // still the same part of the room, the message in sight, and the way to the
            // latest in the corner.
            reply()
            waitUntil("the banner gone") { none(hasTestTag("to-latest")) }
            waitUntil("the keyboard up for the box") { keyboardUp() }
            keyboardSettled()
            app.onNodeWithTag("composer").assertIsFocused()
            waitFor("the way to the latest in the corner", hasTestTag("jump-latest"))
            waitUntil("the message in sight over the box") { cobaltInSight() }
            assertTrue("the latest is shown", none(hasText("crate $crates is unpacked")))
            shot("older-answering")

            // Given up with nothing written: the banner again, and no box.
            app.onNode(hasContentDescription(t("Cancel")) and hasAnyAncestor(hasTestTag("composer-box"))).performClick()
            waitFor("the banner again", hasTestTag("to-latest"))
            waitUntil("no box") { none(hasTestTag("composer")) }
            waitUntil("no button in the corner") { none(hasTestTag("jump-latest")) }
            waitUntil("the message in sight") { cobaltInSight() }

            // Answered: sent, the conversation is at its latest, where the answer is, with what
            // it answers; the box is there as ever.
            reply()
            waitUntil("the keyboard up for the box") { keyboardUp() }
            keyboardSettled()
            waitUntil("the message in sight over the keyboard") { cobaltInSight() }
            app.onNodeWithTag("composer").performTextReplacement("it was the wrong blue")
            send()
            waitFor("the latest", hasText("crate $crates is unpacked"))
            val answer = hasText("it was the wrong blue") and hasAnyAncestor(hasTestTag("messages"))
            waitFor("the answer there", answer)
            app.onNode(answer).assertIsDisplayed()
            waitFor("what it answers, on it", cobalt)
            assertTrue("the banner", none(hasTestTag("to-latest")))
            assertTrue("the card", none(hasTestTag("draft-card")))
            waitFor("the box", hasTestTag("composer"))
            waitUntil("the button in the corner gone") { none(hasTestTag("jump-latest")) }
        } finally {
            keysOnScreen(false)
        }
        keyboardSettled()

        // A tap on the quote opens the old original in context and marks it.
        app.onNode(cobalt).performClick()
        waitFor("the marked original after tapping its quote", cobalt and SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message")))
        waitUntil("the original in sight") { cobaltInSight() }
        waitFor("the way back from the original", hasTestTag("to-latest"))
        app.onNodeWithTag("to-latest").performClick()
        waitFor("the reply at the latest again", hasText("it was the wrong blue"))

        // Words in the box before going far back are not hidden there: the box stays, with
        // them, and the button leads back to the latest, the words still in the box.
        app.onNodeWithTag("composer").performTextReplacement("half a thought about the glaze")
        goBack()
        waitFor("the box with the words", hasTestTag("composer") and hasText("half a thought about the glaze"))
        assertTrue("the banner over the words", none(hasTestTag("to-latest")))
        waitFor("the way to the latest in the corner", hasTestTag("jump-latest"))
        app.onNodeWithTag("jump-latest").performClick()
        waitFor("the latest", hasText("crate $crates is unpacked"))
        waitFor("the box with the words still", hasTestTag("composer") and hasText("half a thought about the glaze"))
        // Emptied in an older part of the room, the box goes: the banner is there again.
        goBack()
        waitFor("the box with the words", hasTestTag("composer") and hasText("half a thought about the glaze"))
        app.onNodeWithTag("composer").performTextReplacement("")
        waitFor("the banner again", hasTestTag("to-latest"))
        waitUntil("no box") { none(hasTestTag("composer")) }
    }

    private fun keysOnScreen(shown: Boolean) {
        val command = "settings put secure show_ime_with_hard_keyboard ${if (shown) 1 else 0}"
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command)).use { it.readBytes() }
    }

    private companion object {
        val STORY = "The pots went in early and came out late, ".repeat(10) + "and in the last firing the manganese ran."
    }
}
