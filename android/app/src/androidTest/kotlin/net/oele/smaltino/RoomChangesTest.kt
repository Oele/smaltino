package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.test.ext.junit.runners.AndroidJUnit4
import net.oele.smaltino.core.BundledPreview
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.foldRoomChanges
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Changes of the room that follow each other, in one line that opens (ui/RoomChanges.kt). */
@RunWith(AndroidJUnit4::class)
class RoomChangesTest : MadeRoomTest() {
    private val lines = hasTestTag("room-changes") and hasClickAction()
    private val closed = lines and SemanticsMatcher.keyIsDefined(SemanticsActions.Expand)
    private val open = lines and SemanticsMatcher.keyIsDefined(SemanticsActions.Collapse)
    private val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))

    private fun many(n: Int) = hasText(t("{count} room changes", "count" to n))

    private fun event(id: String, body: EventBody, folds: Boolean = true) = TimelineItem.Event(
        id = id, eventId = "$$id", sender = "@ada:test", senderName = null, senderNameAmbiguous = false,
        senderAvatar = null, timestamp = 1uL, isOwn = false, body = body, edited = false, sendState = null,
        reactions = emptyList(), replyTo = null, forwardedFrom = null, thread = null, editable = false,
        actionable = true, readBy = emptyList(), highlighted = false, effect = null, effectUntil = null, emojiOnly = false,
        shield = null, sharedBy = null, linkPreview = BundledPreview.Absent, words = null, links = null, typed = null, folds = folds, namesRoom = false,
    )

    @Test
    fun onlySmallChangesThatFollowEachOtherMakeOneLine() {
        fun run(name: String) = (3 downTo 1).map { event("$name$it", EventBody.State("m.room.topic")) }
        val (newer, older) = run("b") to run("a")
        // (What does not fold is the core's to say: someone removed or banned, the room encrypted.)
        for (between in listOf(
            event("banned", EventBody.Membership("@ada:test", null, "banned", "@bo:test", null, null), folds = false),
            event("said", EventBody.Text("hello", null), folds = false),
            TimelineItem.DateDivider("day", 1uL), TimelineItem.ReadMarker("new"),
        )) {
            val short = newer.take(2) + between + older.take(1)
            assertEquals(short, foldRoomChanges(short, emptySet()).shown)
            val all = newer + between + older
            val rows = foldRoomChanges(all, emptySet())
            assertEquals(listOf(null, between, null), rows.shown)
            assertEquals(listOf("\$b3", "\$b2", "\$b1"), rows.changes.getValue(0).ids)
            // Open for one that is gone to, its line over them; and as it was opened.
            val sought = foldRoomChanges(all, emptySet(), "\$b2")
            assertEquals(newer + null + between + null, sought.shown)
            assertSame(newer[1], sought.shown[1])
            assertEquals(sought.shown, foldRoomChanges(all, rows.changes.getValue(0).turned(emptySet())).shown)
        }
        // A run that grows at either end stays open, and its line keeps its key as a newer one comes.
        val line = foldRoomChanges(older, emptySet()).changes.getValue(0)
        val grown = listOf(event("later", EventBody.State("m.room.name"))) + older
        val now = foldRoomChanges(grown, line.turned(emptySet()))
        assertEquals(grown + null, now.shown)
        assertEquals(line.key, now.changes.getValue(4).key)
        val both = grown + event("earlier", EventBody.State("m.room.create"))
        val still = foldRoomChanges(both, line.turned(emptySet()))
        assertEquals(both + null, still.shown)
        assertEquals(listOf(null), foldRoomChanges(both, still.changes.getValue(5).turned(line.turned(emptySet()))).shown)
    }

    @Test
    fun changesFoldOpenStayOpenAndLeaveWhoIsBannedInSight() {
        val name = "ida$run"
        register(name, "ida-secret-1")
        val jon = register("jon$run", "jon-secret-1")
        val token = tokenOf(name, "ida-secret-1")
        val room = MadeRoom("Workshop $run", token, listOf(jon))
        room.join(tokenOf("jon$run", "jon-secret-1"))
        fun topic(words: String) = room.state("m.room.topic", JSONObject().put("topic", words))
        room.say("Before the changes")
        signIn(name, "ida-secret-1")
        openRoom("Workshop $run")
        waitFor("the message", hasText("Before the changes"))
        val topics = hasText(t("{who} changed the topic", "who" to name)) and hasClickAction()
        fun topics() = app.onAllNodes(topics).fetchSemanticsNodes().size
        topic("Cobalt")
        topic("Copper")
        waitUntil("two changes by themselves") { topics() == 2 }
        topic("Iron")
        waitFor("one line for the three", closed and many(3))
        waitUntil("the three put away") { topics() == 0 }
        assertTrue("the message stays", shown(hasText("Before the changes")))
        shotInEach("room-changes")
        app.onNode(closed and many(3)).performClick()
        waitUntil("the three, opened") { topics() == 3 }
        topic("Tin")
        waitFor("still open as one more comes", open and many(4))
        waitUntil("four of them") { topics() == 4 }
        shotInEach("room-changes-open")

        // Banned, among other changes: that stays in sight.
        room.state("m.room.member", JSONObject().put("membership", "ban").put("reason", "clay on the ceiling"), jon)
        for (words in listOf("Shelves", "Tools", "Aprons")) topic(words)
        waitFor("who was banned, and why", hasText("${t("You removed and banned {who}", "who" to "jon$run")}: clay on the ceiling"))
        waitFor("the changes after it in a line of their own", closed and many(3))
        app.onNode(open and many(4)).performClick()
        waitFor("closed again", closed and many(4))
        assertEquals(0, topics())
    }

    @Test
    fun aLinkToAChangeOpensItsLine() {
        val name = "lia$run"
        register(name, "lia-secret-1")
        val room = MadeRoom("Studio $run", tokenOf(name, "lia-secret-1"))
        room.say("Before the changes")
        room.state("m.room.topic", JSONObject().put("topic", "Blue"))
        val change = room.change("m.room.topic", JSONObject().put("topic", "Green"))
        room.state("m.room.avatar", JSONObject())
        room.state("m.room.topic", JSONObject().put("topic", "Red"))
        for (i in 1..30) room.say("Shelf $i")
        val link = "https://matrix.to/#/${room.id}/$change"
        room.say(link)
        signIn(name, "lia-secret-1")
        openRoom("Studio $run")
        waitFor("the link", hasText(link))
        app.onNode(hasText(link)).performClick()
        val target = linked and hasText(t("{who} changed the topic", "who" to name))
        waitFor("the change, marked", target)
        assertEquals("only that one", 1, app.onAllNodes(linked).fetchSemanticsNodes().size)
        waitFor("its line, open", open)
        shotInEach("room-changes-linked")
        app.onNode(open).performClick()
        waitUntil("closed, and nothing marked") { shown(closed) && !shown(linked) }
        app.onNode(hasTestTag("messages")).performScrollToIndex(0)
        waitFor("the link again", hasText(link))
        app.onNode(hasText(link)).performClick()
        waitFor("gone to once more", target)
    }

    @Test
    fun itsLineStaysWhereItIsAsItOpensAndCloses() {
        val name = "noa$run"
        register(name, "noa-secret-1")
        val room = MadeRoom("Long log $run", tokenOf(name, "noa-secret-1"))
        fun topics(n: Int) = repeat(n) { room.state("m.room.topic", JSONObject().put("topic", "Topic $n.$it")) }
        for (i in 1..25) room.say("early line $i")
        topics(12)
        for (i in 1..14) room.say("late line $i")
        topics(5)
        signIn(name, "noa-secret-1")
        openRoom("Long log $run")
        // At the end: what opens is in sight, and the end with it.
        waitFor("the last changes in one line", closed and many(5))
        app.onNode(closed and many(5)).performClick()
        val changed = hasText(t("{who} changed the topic", "who" to name)) and hasClickAction()
        waitUntil("all five in sight, with their line") { app.onAllNodes(changed).fetchSemanticsNodes().size == 5 && shown(open and many(5)) }
        app.onNode(open and many(5)).performClick()
        waitFor("closed", closed and many(5))
        room.say("the end is followed")
        waitFor("what is said next", hasText("the end is followed"))

        // Further up: the line stays, and so does what is over it.
        // (Away from the end first, a little at a time: a tall screen has that line in sight there.)
        for (turn in 1..12) {
            app.onNode(hasTestTag("messages")).performTouchInput { swipeDown(centerY, centerY + height / 5, 800) }
            app.waitForIdle()
            if (shown(closed and many(12))) break
        }
        val long = lines and many(12)
        waitFor("the long run in one line", closed and many(12))
        val before = standsAt("the line", long)
        app.onNode(long).performClick()
        waitFor("open", open and many(12))
        assertEquals("as it opened", before, standsAt("the line", long), 2f)
        app.onNode(long).performClick()
        waitFor("closed again", closed and many(12))
        assertEquals("as it closed", before, standsAt("the line", long), 2f)
    }

    /** More than the screen holds, opened at the end: the line they stand under is at the top, not out of sight. */
    @Test
    fun aLongRunOpenedAtTheEndKeepsItsLineInSight() {
        val name = "ola$run"
        register(name, "ola-secret-1")
        val room = MadeRoom("Shelves $run", tokenOf(name, "ola-secret-1"))
        room.say("Before the changes")
        repeat(45) { room.state("m.room.topic", JSONObject().put("topic", "Shelf $it")) }
        signIn(name, "ola-secret-1")
        openRoom("Shelves $run")
        waitFor("all in one line", closed and many(45))
        app.onNode(closed and many(45)).performClick()
        waitFor("open, with its line in sight", open and many(45))
        val line = standsAt("the line", open and many(45))
        val list = standsAt("the messages", hasTestTag("messages"))
        assertTrue("at the top of the messages ($list): $line", line >= list && line < list + 200)
        app.onNode(open and many(45)).performClick()
        waitFor("closed again", closed and many(45))
        assertTrue("the message over it in sight", shown(hasText("Before the changes")))
    }
}
