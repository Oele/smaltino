package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.Joining
import net.oele.smaltino.core.Role
import net.oele.smaltino.core.TimelineItem
import kotlin.math.abs
import net.oele.smaltino.ui.clock
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The rows of people, wherever they are listed: a room's members in their groups, the
 * pickers (a new conversation, those invited to a new room, an invitation, a search's
 * sender), who to name, where to forward to, who read and who reacted, who asks to join, the
 * other accounts. With `-e smaltinoShots 1` each is kept as a picture (`people-…`).
 */
@RunWith(AndroidJUnit4::class)
class PeopleTest : AppTest() {
    /** A small picture for someone: a square of one colour. */
    private fun square(red: Int, green: Int, blue: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(red, green, blue)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Someone else, signed in as the core alone, with a name (and a picture, if given). */
    private fun named(name: String, display: String, picture: ByteArray? = null): Pair<String, Client> {
        val id = register("$name$run", "$name-secret-1")
        val client = peer("$name$run", "$name-secret-1")
        runBlocking {
            client.setDisplayName(display)
            if (picture != null) client.setAvatar("image/png", picture)
        }
        return id to client
    }

    /** A picture of the screen once a dialog that opens has come to rest. */
    private fun still(name: String) {
        app.waitForIdle()
        Thread.sleep(800)
        shot(name)
    }

    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /**
     * That the row `row` finds is as tall as its kind of row is wherever it is (two lines 72,
     * compact 48: ListRow.kt), and, with `field`, that its words begin where they would after
     * a picture that lines up with that field.
     */
    private fun row(what: String, row: SemanticsMatcher, high: Int, words: String? = null, field: SemanticsMatcher? = null) {
        val bounds = app.onAllNodes(row).onFirst().fetchSemanticsNode().boundsInWindow
        assertTrue("$what is ${bounds.height / dp} dp high, not $high", abs(bounds.height / dp - high) < 1f)
        if (words != null && field != null) {
            val begins = app.onAllNodes(hasText(words), useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow.left
            val edge = app.onNode(field).fetchSemanticsNode().boundsInWindow.left
            // A picture of 40 and 16 to its words, from the field's edge.
            assertTrue("$what: its words at ${begins / dp} dp, the field at ${edge / dp}", abs((begins - edge) / dp - 56) < 1f)
        }
    }

    /**
     * Where something is drawn at the start of the row `row` finds (its picture, or a reaction
     * where that stands), in dp from the row's top left: what differs well from the row's
     * ground in its first 64 dp. From a picture of the row.
     */
    private fun drawnAtStart(row: SemanticsMatcher): android.graphics.RectF {
        val image = app.onAllNodes(row).onFirst().captureToImage().asAndroidBitmap()
        val ground = image.getPixel((4 * dp).toInt(), image.height / 2)
        fun differs(colour: Int) = abs(Color.red(colour) - Color.red(ground)) + abs(Color.green(colour) - Color.green(ground)) +
            abs(Color.blue(colour) - Color.blue(ground)) > 60
        val drawn = android.graphics.RectF(Float.MAX_VALUE, Float.MAX_VALUE, -1f, -1f)
        for (y in 0 until image.height) {
            for (x in 0 until minOf(image.width, (64 * dp).toInt())) {
                if (differs(image.getPixel(x, y))) drawn.union(x / dp, y / dp, (x + 1) / dp, (y + 1) / dp)
            }
        }
        return drawn
    }

    /** Someone's row, by their name and address both. */
    private fun person(name: String, id: String) = hasText(name) and hasText(id)

    /** What the field for finding someone finds for `words`. */
    private fun seek(words: String, found: SemanticsMatcher) {
        waitFor("the field for finding someone", hasTestTag("people"))
        app.onNodeWithTag("people").performTextReplacement(words)
        waitFor("found by “$words”", found)
        keyboardSettled()
    }

    @Test
    fun peopleOnARoomsPageAndInThePickers() {
        register("pia$run", "pia-secret-1")
        val (ada, adas) = named("ada", "Ada Vermeer", square(0, 71, 171))
        val (bas, bass) = named("bas", "Bas Vermeer")
        val (cor, cors) = named("cor", "Cor Vermeer", square(190, 80, 30))
        val dirk = register("dirk$run", "dirk-secret-1")
        val eve = register("eve$run", "eve-secret-1")
        val fay = register("fay$run", "fay-secret-1")
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val kiln = runBlocking { mine.createRoom("Kiln club", listOf(ada, bas, cor, dirk), false, null) }
        runBlocking {
            mine.createRoom("Notes", emptyList(), false, null)
            adas.joinRoom(kiln)
            bass.joinRoom(kiln)
            cors.joinRoom(kiln)
        }
        runBlocking {
            mine.setRole(kiln, bas, Role.MODERATOR)
            mine.banMember(kiln, eve, "never fired a pot")
        }
        waitFor("the room", hasText("Kiln club"))
        app.onNodeWithText("Kiln club").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val said = "The kiln is at 1200 degrees"
        app.onNodeWithTag("composer").performTextReplacement(said)
        send()
        waitFor("the message", hasText(said))

        // Who to name, as a name is begun with @.
        app.onNodeWithTag("composer").performTextReplacement("@Ver")
        // (By the address under the name: the lines of who joined have the names too.)
        waitFor("those that could be named", hasText(cor))
        keyboardSettled()
        still("people-mention")
        row("who to name", person("Cor Vermeer", cor), 72)
        app.onNodeWithTag("composer").performTextReplacement("")
        keyboardSettled()

        // Where a message is forwarded to: one, and those chosen.
        app.onNode(hasText(said)).performTouchInput { longClick() }
        waitFor("the way to send it on", hasText(t("Forward")))
        expandSheet()
        app.onNodeWithText(t("Forward")).performClick()
        waitFor("where to", hasText(t("Forward to")))
        waitFor("the other room", hasText("Notes") and hasAnyAncestor(isDialog()))
        still("people-forward")
        row("a room to forward to", hasText("Notes") and hasAnyAncestor(isDialog()), 48)
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the choice gone") { app.onAllNodes(hasText(t("Forward to"))).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText(said)).performTouchInput { longClick() }
        waitFor("the way to choose", hasText(t("Select")))
        expandSheet()
        app.onNodeWithText(t("Select")).performClick()
        waitFor("the bar", hasTestTag("choosing-bar"))
        app.onNodeWithTag("forward-chosen").performClick()
        waitFor("where to", hasText(t("Forward to")))
        waitFor("the other room", hasText("Notes") and hasAnyAncestor(isDialog()))
        still("people-forward-chosen")
        row("a room to forward those chosen to", hasText("Notes") and hasAnyAncestor(isDialog()), 48)
        app.onNode(hasText(t("Cancel")) and hasAnyAncestor(isDialog())).performClick()
        waitUntil("the choice gone") { app.onAllNodes(hasText(t("Forward to"))).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("the box again", hasTestTag("composer"))

        // The room's people, in their groups.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        app.onNodeWithTag("people-row").performClick()
        waitFor("the search among the people", hasTestTag("people-search"))
        waitFor("who runs the room", hasText("${t("Admins")} (1)"))
        waitFor("bas, who moderates", hasText("${t("Moderators")} (1)"))
        waitFor("dirk, invited", hasText("${t("Invited")} (1)"))
        waitFor("eve, banned", hasText(t("Banned ({size})", "size" to 1)))
        still("people-members")
        row("a member", person("Ada Vermeer", ada), 72)
        row("one invited", person("dirk$run", dirk), 72)
        // A call is for someone else. Looking at either profile and closing it starts nothing.
        app.onNode(hasTestTag("room-person") and hasText(mine.userId())).performClick()
        waitFor("my own profile", hasTestTag("person-id") and hasText(mine.userId()))
        for (button in listOf("person-voice-call", "person-video-call")) {
            assertTrue("no $button to oneself", app.onAllNodes(hasTestTag(button)).fetchSemanticsNodes().isEmpty())
        }
        app.onNodeWithTag("person-close").performScrollTo().performClick()
        waitUntil("my profile closed") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
        app.onNode(person("Ada Vermeer", ada)).performClick()
        waitFor("call Ada", hasTestTag("person-voice-call") and hasText(t("Voice call")))
        waitFor("with the camera", hasTestTag("person-video-call") and hasText(t("Video call")))
        still("people-call")
        app.onNodeWithTag("person-close").performScrollTo().performClick()
        waitUntil("Ada's profile closed") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
        assertTrue("no call on closing the profile", Calls.state.value == null)
        app.onNodeWithContentDescription(t("Back")).performClick()

        // Someone invited, found by their address.
        waitFor("the room's info", hasText(t("Room info")))
        app.onNodeWithText(t("Invite")).performClick()
        waitFor("the invitation's title", hasText(t("Invite to {name}", "name" to "Kiln club")))
        seek(fay, hasText("fay$run") and hasAnyAncestor(isDialog()))
        still("people-invite")
        row("one found to invite", person("fay$run", fay), 72)
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the invitation gone") { app.onAllNodes(hasText(t("Invite to {name}", "name" to "Kiln club"))).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A conversation with someone, found by their address (see below).
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-person"))
        app.onNodeWithTag("start-person").performClick()
        seek(cor, hasText("Cor Vermeer"))
        still("people-new-chat")
        row("one found to talk to", person("Cor Vermeer", cor), 72, "Cor Vermeer", hasTestTag("people"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // Those invited as a room is made, and one more found.
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-room"))
        app.onNodeWithTag("start-room").performClick()
        waitFor("the field for the room's name", hasTestTag("room-name"))
        app.onNodeWithTag("room-name").performTextReplacement("Glaze club")
        // (Each found by their address: a server's directory may hold others of these names,
        // from other tests' public rooms, which the lab's Synapse keeps from run to run; found
        // by name, the one sought was now and then below the keyboard, or one of three.)
        seek(ada, person("Ada Vermeer", ada))
        app.onNode(person("Ada Vermeer", ada)).performClick()
        waitFor("ada among those to invite", hasContentDescription(t("Do not invite {name}", "name" to "Ada Vermeer")))
        seek(bas, person("Bas Vermeer", bas))
        app.onNode(person("Bas Vermeer", bas)).performClick()
        waitFor("bas among those to invite", hasContentDescription(t("Do not invite {name}", "name" to "Bas Vermeer")))
        seek(cor, hasText("Cor Vermeer"))
        still("people-inviting")
        row("one to be invited", person("Ada Vermeer", ada), 72, "Ada Vermeer", hasTestTag("people"))
        row("one more found", person("Cor Vermeer", cor), 72)
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A search's sender.
        waitFor("the room list", hasContentDescription(t("Search")))
        app.onNodeWithContentDescription(t("Search")).performClick()
        waitFor("the search", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("kiln")
        waitFor("the messages' tab", hasTestTag("search-tab-messages"))
        app.onNodeWithTag("search-tab-messages").performClick()
        waitFor("the message", hasText(t("1 message")))
        app.onNodeWithTag("search-from").performClick()
        seek(cor, hasText("Cor Vermeer") and hasAnyAncestor(isDialog()))
        still("people-from-whom")
        row("a sender found", person("Cor Vermeer", cor) and hasAnyAncestor(isDialog()), 72)
        app.onNode(hasText(t("Cancel")) and hasAnyAncestor(isDialog())).performClick()
    }

    @Test
    fun whoReadAndWhoReacted() {
        register("pia$run", "pia-secret-1")
        val (ada, adas) = named("ada", "Ada Vermeer", square(0, 71, 171))
        val (bas, bass) = named("bas", "Bas Vermeer")
        val (cor, cors) = named("cor", "Cor Vermeer", square(190, 80, 30))
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val kiln = runBlocking { account.everyone().single().createRoom("Kiln club", listOf(ada, bas, cor), false, null) }
        runBlocking {
            adas.joinRoom(kiln)
            bass.joinRoom(kiln)
            cors.joinRoom(kiln)
        }
        waitFor("the room", hasText("Kiln club"))
        app.onNodeWithText("Kiln club").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Each of them by their own timeline: an item's id is that timeline's.
        fun watched(client: Client): Pair<Timeline, AtomicReference<List<TimelineItem>>> {
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            val timeline = runBlocking {
                client.openTimeline(
                    kiln,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                    },
                )
            }.kept()
            return timeline to seen
        }
        val asked = "Lunch at one?"
        fun idOf(seen: AtomicReference<List<TimelineItem>>, who: String): String {
            waitUntil("the message at $who") {
                seen.get().filterIsInstance<TimelineItem.Event>().any { (it.body as? EventBody.Text)?.text == asked && it.eventId != null }
            }
            return seen.get().filterIsInstance<TimelineItem.Event>().first { (it.body as? EventBody.Text)?.text == asked }.id
        }
        val (atAda, adaSees) = watched(adas)
        val (atBas, basSees) = watched(bass)
        val (atCor, corSees) = watched(cors)
        // And Pia's, as her screen has it.
        val (atPia, piaSees) = watched(account.everyone().single())
        runBlocking { atAda.sendText(asked) }
        waitFor("ada's message", hasText(asked))
        // One's own reaction counts as read up to there by itself, from when it was given,
        // and the message keeps the first time someone is seen to have read it: a receipt that
        // comes later, on the reactions after it, does not move it (the SDK's timeline). So who
        // read it last is who reacted last: Bas, then Cor, then Ada, each once the reactions
        // before have come to them, so that the server has them in that order. (Given one
        // after the other without that, they went out each from its own sending queue, and
        // came to the server in any order: Cor's before Bas's lists Bas first, as seen on
        // Synapse now and then, until 4 December 2026.)
        fun reactionsAt(seen: AtomicReference<List<TimelineItem>>, who: String, count: Int) = waitUntil("$count reactions at $who") {
            seen.get().filterIsInstance<TimelineItem.Event>()
                .firstOrNull { (it.body as? EventBody.Text)?.text == asked }?.reactions?.sumOf { it.by.size } == count
        }
        runBlocking { atBas.toggleReaction(idOf(basSees, "bas"), "👍") }
        reactionsAt(corSees, "cor", 1)
        runBlocking { atCor.toggleReaction(idOf(corSees, "cor"), "👍") }
        reactionsAt(adaSees, "ada", 2)
        runBlocking { atAda.toggleReaction(idOf(adaSees, "ada"), "🎉") }
        // And they read it, Cor a moment after Bas: where the message is shown anew from what
        // was kept, it has these receipts instead, in the same order.
        reactionsAt(basSees, "bas", 3)
        reactionsAt(corSees, "cor", 3)
        val basMarks = System.currentTimeMillis()
        runBlocking { atBas.markAsRead() }
        Thread.sleep(1100)
        val corMarks = System.currentTimeMillis()
        runBlocking { atCor.markAsRead() }
        waitFor("the reactions", hasText("👍 2"))
        waitFor("who read it", hasContentDescription(t("Read by"), substring = true) and hasContentDescription("Cor Vermeer", substring = true))
        // Pia's device sees Cor read it after Bas before the sheet is opened.
        fun readAt(who: String) = piaSees.get().filterIsInstance<TimelineItem.Event>()
            .firstOrNull { (it.body as? EventBody.Text)?.text == asked }?.readBy?.firstOrNull { it.person.userId == who }?.timestamp
        val readTimes = { "ada ${readAt(ada)}, bas ${readAt(bas)}, cor ${readAt(cor)}; marked read $basMarks, $corMarks" }
        try {
            waitUntil("cor's read after bas's, at pia") {
                val (basRead, corRead) = readAt(bas) to readAt(cor)
                basRead != null && corRead != null && corRead > basRead
            }
        } catch (e: AssertionError) {
            throw AssertionError("${e.message}: ${readTimes()}", e)
        }
        android.util.Log.i("smaltino-test", "read at pia: ${readTimes()}")
        atPia.close()

        // Who read it, in a sheet from below as who reacted is, after Element X's "Seen by" (asked
        // 2026-12-02): the latest first (Ada's own receipt is on her message from when she
        // sent it), each with their picture, their name, their address and when they read it:
        // the time alone today.
        fun texts(node: SemanticsNode) = node.config.getOrElse(SemanticsProperties.Text) { emptyList() }.map { it.text }
        fun readers() = app.onAllNodes(hasTestTag("reader")).fetchSemanticsNodes().sortedBy { it.boundsInWindow.top }
        val time = Regex("""\d{1,2}:\d{2}([\s\u00A0\u202F]?[AaPp]\.?\s?[Mm]\.?)?""")
        app.onNode(hasContentDescription(t("Read by"), substring = true)).performClick()
        waitFor("the list of readers", hasTestTag("reader"))
        waitUntil("all three who read it") { readers().size == 3 }
        still("people-readers")
        inASheet("who read it", hasTestTag("readers-list"))
        waitFor("the sheet's title", hasText(t("Read by")) and isHeading())
        assertEquals(listOf("Cor Vermeer", "Bas Vermeer", "Ada Vermeer"), readers().map { texts(it)[0] })
        assertEquals(listOf(cor, bas, ada), readers().map { texts(it)[1] })
        for (reader in readers()) assertTrue("read at: ${texts(reader)}", texts(reader).size == 3 && time.matches(texts(reader)[2]))
        row("a reader", hasTestTag("reader"), 72)
        back()
        waitUntil("the readers gone") { app.onAllNodes(hasTestTag("reader")).fetchSemanticsNodes().isEmpty() }
        // Seen a day later, it says it was yesterday, and at what time.
        clock = { System.currentTimeMillis() + 24L * 60 * 60 * 1000 }
        try {
            app.onNode(hasContentDescription(t("Read by"), substring = true)).performClick()
            waitFor("the list of readers, a day later", hasTestTag("reader"))
            waitUntil("all three, a day later") { readers().size == 3 }
            for (reader in readers()) {
                val said = texts(reader).getOrNull(2).orEmpty()
                assertTrue("read at: ${texts(reader)}", said.startsWith("${t("Yesterday")}, ") && time.matches(said.removePrefix("${t("Yesterday")}, ")))
            }
            // A touch on someone leads to who it is.
            app.onNode(hasTestTag("reader") and hasText("Bas Vermeer")).performClick()
            waitFor("who Bas is", hasTestTag("person-id") and hasText(bas))
            app.onNodeWithTag("person-close").performClick()
            waitUntil("who Bas is, gone") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
            waitUntil("the readers gone, a day later") { app.onAllNodes(hasTestTag("reader")).fetchSemanticsNodes().isEmpty() }
        } finally {
            clock = { System.currentTimeMillis() }
        }

        // Who reacted, after a long press on a reaction, in a sheet (as in Slack): tabs, "All" first with how many reactions there are, then each reaction
        // with how many gave it, in the message's order (its chips').
        val order = listOf("👍 2", "🎉 1").sortedBy { app.onNode(hasText(it)).fetchSemanticsNode().boundsInWindow.left }
        app.onNode(hasText("👍 2")).performTouchInput { longClick() }
        waitFor("who reacted, by name", hasTestTag("reacted"))
        waitFor("what the reactions are called", hasTestTag("reacted") and hasText("party popper"))
        still("people-reactions")
        fun tabs() = app.onAllNodes(hasTestTag("reactions-tab")).fetchSemanticsNodes().sortedBy { it.boundsInWindow.left }
        fun said(node: SemanticsNode) = node.config.getOrElse(SemanticsProperties.ContentDescription) { emptyList() }.joinToString(" ")
        fun chosen(node: SemanticsNode) = node.config.getOrElse(SemanticsProperties.Selected) { false }
        assertEquals(listOf("${t("All")} 3") + order, tabs().map(::said))
        assertEquals(listOf(true, false, false), tabs().map(::chosen))

        // "All": a row of two lines for each reaction of each person, the reactions in the tabs'
        // order: the reaction as large as a picture, where a picture stands, the person's name,
        // and under it what the reaction is called.
        fun words(node: SemanticsNode) = node.config.getOrElse(SemanticsProperties.Text) { emptyList() }.map { it.text }
        val given = app.onAllNodes(hasTestTag("reacted")).fetchSemanticsNodes().sortedBy { it.boundsInWindow.top }
        assertEquals(
            setOf(listOf("Bas Vermeer", "thumbs up"), listOf("Cor Vermeer", "thumbs up"), listOf("Ada Vermeer", "party popper")),
            given.map(::words).toSet(),
        )
        val called = mapOf("👍 2" to listOf("thumbs up", "thumbs up"), "🎉 1" to listOf("party popper"))
        assertEquals(order.flatMap { called.getValue(it) }, given.map { words(it)[1] })
        row("a reaction of someone's", hasTestTag("reacted"), 72)
        // Where the picture of someone stands in a row: its first part.
        fun lead(tag: String) = app.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes()
            .sortedBy { it.boundsInWindow.top }.map { it.children.first() }
        val drawn = lead("reacted")
        assertEquals(3, drawn.size)
        // (Where the first stands, kept: the nodes go with their tab.)
        val reaction = drawn[0].boundsInWindow
        for (one in drawn) {
            assertEquals("reaction-drawn", one.config.getOrElse(SemanticsProperties.TestTag) { "" })
            val box = one.boundsInWindow
            assertTrue("a reaction ${box.width / dp} by ${box.height / dp} dp, not 40", abs(box.width / dp - 40) < 1f && abs(box.height / dp - 40) < 1f)
        }
        // The thumb as it is drawn, in Bas's row (kept: the rows go with their tab).
        val thumbDrawn = drawnAtStart(hasTestTag("reacted") and hasText("Bas Vermeer"))
        // The sheet stays as high whichever tab is open (asked 2026-12-01: it jumped between
        // its tabs): its title where it stood, its list as high as "All"'s (its three rows and
        // the room above and under them), and a shorter tab's rows at the top of that, with
        // room under them.
        val title = hasText(t("Reactions")) and isHeading()
        fun top(what: SemanticsMatcher) = app.onAllNodes(what).fetchSemanticsNodes().minOf { it.positionInWindow.y }
        fun listHigh() = app.onNodeWithTag("reactions-list").fetchSemanticsNode().size.height.toFloat()
        val allTitle = top(title)
        val allList = listHigh()
        val allFirst = top(hasTestTag("reacted"))
        assertTrue("All's list ${allList / dp} dp high, not ${3 * 72 + 8 + 16}", abs(allList / dp - (3 * 72 + 8 + 16)) < 1f)
        fun held(what: String, rows: String) {
            app.waitForIdle()
            assertTrue("$what: the sheet's title at ${top(title) / dp} dp, not ${allTitle / dp}", abs(top(title) - allTitle) < dp)
            assertTrue("$what: the list ${listHigh() / dp} dp high, not ${allList / dp}", abs(listHigh() - allList) < dp)
            assertTrue("$what: its first row at ${top(hasTestTag(rows)) / dp} dp, not ${allFirst / dp}", abs(top(hasTestTag(rows)) - allFirst) < dp)
        }
        still("reactions-height-all")

        // A reaction's own tab: who gave it, each with their picture, their name and their address.
        val thumbs = hasTestTag("reactions-tab") and hasContentDescription("👍 2")
        app.onNode(thumbs).performClick()
        waitFor("who gave the thumb", hasTestTag("reactor"))
        still("people-reactions-thumb")
        assertEquals(listOf(false, true), tabs().map(::chosen).let { listOf(it[0], it[order.indexOf("👍 2") + 1]) })
        val reactors = app.onAllNodes(hasTestTag("reactor")).fetchSemanticsNodes().sortedBy { it.boundsInWindow.top }
        assertEquals(setOf(listOf("Bas Vermeer", bas), listOf("Cor Vermeer", cor)), reactors.map(::words).toSet())
        row("one who gave the thumb", hasTestTag("reactor"), 72)
        held("the thumb's tab", "reactor")
        val pictures = lead("reactor")
        assertEquals(2, pictures.size)
        // Their pictures as large as the reactions in "All", where those stood.
        for (picture in pictures) {
            val box = picture.boundsInWindow
            assertTrue("a picture ${box.width / dp} dp wide, a reaction ${reaction.width / dp}", abs(box.width - reaction.width) < dp)
            assertTrue("a picture at ${box.left / dp} dp, a reaction at ${reaction.left / dp}", abs(box.left - reaction.left) < dp)
        }
        // And the thumb as it is drawn as large as Cor's picture is: the larger of its sides
        // within a tenth of the picture's (an emoji's own shape: a thumb is taller than wide),
        // and where the picture is, within 4 dp.
        val pictureDrawn = drawnAtStart(hasTestTag("reactor") and hasText("Cor Vermeer"))
        val ratio = maxOf(thumbDrawn.width(), thumbDrawn.height()) / maxOf(pictureDrawn.width(), pictureDrawn.height())
        assertTrue("the thumb drawn $thumbDrawn dp, Cor's picture $pictureDrawn", ratio > 0.9f && ratio < 1.1f)
        assertTrue("the thumb drawn from ${thumbDrawn.left} dp, the picture from ${pictureDrawn.left}", abs(thumbDrawn.left - pictureDrawn.left) < 4f)
        app.onNode(hasTestTag("reactions-tab") and hasContentDescription("🎉 1")).performClick()
        waitUntil("who gave the party popper") {
            app.onAllNodes(hasTestTag("reactor")).fetchSemanticsNodes().map(::words) == listOf(listOf("Ada Vermeer", ada))
        }
        held("the party popper's tab", "reactor")
        still("reactions-height-tab")
        app.onNode(hasTestTag("reactions-tab") and hasContentDescription("${t("All")} 3")).performClick()
        waitUntil("all of them again") { app.onAllNodes(hasTestTag("reacted")).fetchSemanticsNodes().size == 3 }
        assertTrue("All is the tab shown", chosen(tabs().first()))
        held("All again", "reacted")

        // A touch on someone leads to who it is.
        app.onNode(hasTestTag("reacted") and hasText("Cor Vermeer")).performClick()
        waitFor("who Cor is", hasTestTag("person-id") and hasText(cor))
        app.onNodeWithTag("person-close").performClick()
        waitUntil("the sheet gone") { app.onAllNodes(hasTestTag("reacted")).fetchSemanticsNodes().isEmpty() }
        waitUntil("who Cor is, gone") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
        // And the sheet goes as a sheet does, with the back key.
        app.onNode(hasText("👍 2")).performTouchInput { longClick() }
        waitFor("who reacted, again", hasTestTag("reacted"))
        back()
        waitUntil("the list gone") { app.onAllNodes(hasTestTag("reacted")).fetchSemanticsNodes().isEmpty() }
    }

    @Test
    fun whoAsksToJoinAndTheOtherAccounts() {
        val pia = register("pia$run", "pia-secret-1")
        register("pim$run", "pim-secret-1")
        val (ada, adas) = named("ada", "Ada Vermeer", square(0, 71, 171))
        val (_, bass) = named("bas", "Bas Vermeer")
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val wheel = runBlocking {
            mine.setDisplayName("Pia Vermeer")
            mine.setAvatar("image/png", square(40, 120, 70))
            mine.createRoom("Wheel room", emptyList(), false, null).also { mine.setJoining(it, Joining.ASKING) }
        }
        waitFor("the room", hasText("Wheel room"))
        app.onNodeWithText("Wheel room").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        runBlocking {
            adas.knock(wheel, "for the course")
            bass.knock(wheel, null)
        }
        waitFor("the bar", hasText(t("{n} people ask to join", "n" to 2)))
        app.onNodeWithTag("join-requests-view").performClick()
        waitFor("why ada asks", hasText("“for the course”"))
        still("people-join-requests")
        row("one who asks", hasText(ada) and hasAnyAncestor(isDialog()), 72)
        app.onNodeWithText(t("Close")).performClick()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A further account: the first is then among the others.
        waitFor("the list", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("add-account").performScrollTo().performClick()
        waitFor("the form", hasTestTag("server"))
        signIn("pim$run", "pim-secret-1")
        waitFor("pim's empty list", hasText(t("No conversations yet.")))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        waitFor("pia among the accounts", hasText(pia))
        waitFor("by her name", hasText("Pia Vermeer"))
        app.onNodeWithTag("add-account").performScrollTo()
        still("people-accounts")
        row("the other account", person("Pia Vermeer", pia), 72)
    }
}
