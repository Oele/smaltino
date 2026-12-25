package net.oele.smaltino

import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.UUID
import kotlin.math.abs
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Themes
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A message that a link leads to is pointed out: of all that is in sight, it alone stands
 * on the theme's tertiary container, and says so to a screen reader, until the reader moves
 * away from it (scrolls it out of sight, or writes). Also where it lies too far back to be at
 * hand, and the room is opened at it. As the web's "a link to a room or a message is
 * followed in the app" and iOS's testLinksToRoomsAndMessagesAreFollowedInTheApp.
 *
 * The message gone to is no screen of its own: one back leaves the room, as it would without
 * it, and the room opened again is at its latest. A sheet or a list over the room is one: back
 * closes that first.
 */
@RunWith(AndroidJUnit4::class)
class LinkedMessageTest : AppTest() {
    private val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))

    /** A sheet halfway up, as one taller than half the screen opens: it can be drawn up from there. */
    private val halfway = SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss) and SemanticsMatcher.keyIsDefined(SemanticsActions.Expand)

    @Test
    fun aQuoteOfAnOldThreadReplyOpensThatReplyInItsThread() {
        val name = "lia$run"
        register(name, "lia-secret-1")
        val token = token(name, "lia-secret-1")
        val roomName = "Firing times $run"
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", roomName), token),
        ).getString("room_id")
        fun say(words: String, relation: JSONObject? = null): String {
            val body = JSONObject().put("msgtype", "m.text").put("body", words)
            if (relation != null) body.put("m.relates_to", relation)
            return JSONObject(
                send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}", body, token),
            ).getString("event_id")
        }
        fun replyTo(id: String) = JSONObject().put("m.in_reply_to", JSONObject().put("event_id", id))
        val root = say("Tuesday firing")
        val inThread = replyTo(root).put("rel_type", "m.thread").put("event_id", root).put("is_falling_back", true)
        val old = say("Start the kiln at nine", inThread)
        // Beyond the first 50 thread events and the two pages an ordinary room tries locally.
        val updates = List(130) { "Firing update $it" }
        updates.forEach { say(it, inThread) }
        say("Has the time changed?", replyTo(old))
        // The room's last message is in the thread: the list of rooms brings it before the rest.
        say("Firing done", inThread)
        val thread = listOf("Tuesday firing", "Start the kiln at nine") + updates + "Firing done"

        signIn(name, "lia-secret-1")
        waitFor("the kiln room", hasText(roomName))
        app.onNodeWithText(roomName).performClick()
        waitFor("the reply in the room", hasText("Has the time changed?"))
        val quote = SemanticsMatcher("the quote's navigation action") {
            it.config.getOrNull(SemanticsActions.OnClick)?.label == t("Go to the message")
        }
        waitFor("the quote button", quote)
        app.onNode(quote).performTouchInput { click() }
        waitFor("the thread", hasText(t("Thread")))
        waitFor("the marked original in the thread", hasText("Start the kiln at nine") and linked)

        // By when each was said, around that answer and from there up to the thread's start: its
        // first message is on top. (The latest answers stood above it once it was reached.)
        val lists = app.onAllNodes(hasTestTag("messages"))
        fun inSight(what: String) = atRest(what) {
            val list = lists.fetchSemanticsNodes().last().id
            app.onAllNodes(hasAnyAncestor(hasTestTag("messages"))).fetchSemanticsNodes()
                .filter { node -> generateSequence(node.parent) { it.parent }.any { it.id == list } }
                .sortedBy { it.boundsInRoot.top }
                .mapNotNull { node ->
                    node.config.getOrNull(SemanticsProperties.Text)?.maxOf { thread.indexOf(it.text) }?.takeIf { it >= 0 }
                }
        }
        val around = inSight("the thread around the marked answer")
        shot("thread-order")
        assertTrue("some of the thread in sight", around.size > 3)
        assertEquals("the thread around the marked answer", around.sorted(), around)
        repeat(2) { lists.onLast().performTouchInput { swipeDown() } }
        val order = inSight("the start of the thread")
        assertTrue("some of the thread's start in sight", order.size > 3)
        assertEquals("the thread from its start", order.indices.toList(), order)
    }

    /**
     * Ignoring someone from another device takes their words out of the open list of pinned
     * messages too, with nothing said in the room; the pin itself stays, to be taken off.
     */
    @Test
    fun ignoringTheSenderElsewhereHidesAnOldPinInTheOpenList() {
        val lia = register("lia$run", "lia-secret-1")
        val max = register("max$run", "max-secret-1")
        val owner = token("lia$run", "lia-secret-1")
        val other = token("max$run", "max-secret-1")
        val title = "Timetable $run"
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", title).put("preset", "private_chat").put("invite", JSONArray().put(max)),
                owner,
            ),
        ).getString("room_id")
        send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), other)
        val base = "/_matrix/client/v3/rooms/${path(room)}"
        fun say(who: String, words: String) = JSONObject(
            send(
                "PUT",
                "$base/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", words),
                who,
            ),
        ).getString("event_id")
        val words = "Kiln booking after lunch"
        val event = say(other, words)
        send("PUT", "$base/state/m.room.pinned_events/", JSONObject().put("pinned", JSONArray().put(event)), owner)
        // The pin is far back. Changing the ignore list leaves the latest message alone.
        repeat(70) { say(owner, "Booking $it") }
        fun ignore(yes: Boolean) {
            val people = JSONObject()
            if (yes) people.put(max, JSONObject())
            send(
                "PUT",
                "/_matrix/client/v3/user/${path(lia)}/account_data/m.ignored_user_list",
                JSONObject().put("ignored_users", people),
                owner,
            )
        }

        signIn("lia$run", "lia-secret-1")
        waitFor("the timetable", hasText(title))
        app.onNodeWithText(title).performClick()
        val bar = hasContentDescription(t("1 pinned message"))
        val row = hasTestTag("pinned-message")
        val hidden = row and hasText(t("Someone")) and hasText(t("A message that cannot be fetched"))
        waitFor("what is pinned, in the bar", bar)
        app.onNode(bar).performClick()
        waitFor("the old message in the list", row and hasText(words))
        ignore(true)
        waitFor("neither name nor words in the open list", hidden)
        ignore(false)
        waitFor("the message back in the open list", row and hasText(words))
        ignore(true)
        waitFor("hidden again", hidden)
        back()
        waitUntil("the sheet put away") { app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() }
        app.onNode(bar).performClick()
        waitFor("still hidden on reopening", hidden)
        app.onNodeWithTag("pinned-unpin").performClick()
        waitFor("the hidden pin taken off", hasText(t("Nothing is pinned here any more.")))
    }

    @Test
    fun aMessageALinkLedToIsMarkedUntilTheReaderMovesOn() {
        val lia = register("lia$run", "lia-secret-1")
        register("max$run", "max-secret-1")
        val liaToken = token("lia$run", "lia-secret-1")
        val maxToken = token("max$run", "max-secret-1")
        fun room(name: String): String {
            val made = JSONObject(
                send(
                    "POST",
                    "/_matrix/client/v3/createRoom",
                    JSONObject().put("name", name).put("preset", "private_chat").put("invite", JSONArray().put(lia)),
                    maxToken,
                ),
            ).getString("room_id")
            send("POST", "/_matrix/client/v3/join/${path(made)}", JSONObject(), liaToken)
            return made
        }
        fun says(room: String, text: String): String = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
                JSONObject().put("msgtype", "m.text").put("body", text),
                maxToken,
            ),
        ).getString("event_id")

        // All said before she signs in here: a message far back, which this device does not
        // hold and which lies further back than is looked through at hand; one with thirty
        // after it, and a link to it after those; and the links to both in another room,
        // each by itself.
        val archive = room("Archive $run")
        val rule = says(archive, "the kiln rules are on the door")
        for (n in 1..150) says(archive, "crate $n is unpacked")
        val wheel = room("Wheel $run")
        val word = says(wheel, "a word to come back to")
        var turn = ""
        for (n in 1..30) says(wheel, "turn $n of the wheel").let { if (n == 15) turn = it }
        // One of the turns pinned there.
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(wheel)}/state/m.room.pinned_events/",
            JSONObject().put("pinned", JSONArray().put(turn)),
            maxToken,
        )
        val glaze = room("Glaze $run")
        val toWord = "https://matrix.to/#/$wheel/$word"
        val toRule = "https://matrix.to/#/$archive/$rule"
        says(wheel, toWord)
        says(glaze, toWord)
        says(glaze, toRule)

        signIn("lia$run", "lia-secret-1")
        waitFor("the room with the links", hasText("Glaze $run"))
        app.onNodeWithText("Glaze $run").performClick()
        waitFor("the link to the far message", hasText(toRule))

        // To a message at hand: brought into view, and it alone on the mark.
        follow(toWord, hasText("a word to come back to"))
        waitFor("the room as it goes on, with its box", hasTestTag("composer"))
        waitUntil("the linked message, and only it, marked") { marked() == listOf("a word to come back to") }
        assertTrue("its ground the tertiary container", onTheMark("a word to come back to"))
        assertTrue("another's not", !onTheMark("turn 1 of the wheel"))
        themedShots("linked-message")
        // Still, a while later: not for a moment only.
        Thread.sleep(3000)
        assertEquals("still marked", listOf("a word to come back to"), marked())
        // Scrolled out of sight, it is no longer marked, also when it is back in sight.
        for (i in 1..10) {
            if (!inSight("a word to come back to")) break
            app.onNodeWithTag("messages").performTouchInput { swipeUp() }
        }
        assertTrue("scrolled away from", !inSight("a word to come back to"))
        waitUntil("the mark gone") { marked().isEmpty() }
        for (i in 1..10) {
            if (inSight("a word to come back to")) break
            app.onNodeWithTag("messages").performTouchInput { swipeDown() }
        }
        assertTrue("back in sight", inSight("a word to come back to"))
        assertTrue("not marked again", marked().isEmpty() && !onTheMark("a word to come back to"))

        // Gone to once more, by the link in this room, at its end: the same message as the
        // last is gone to again. And then she writes: the mark goes too.
        for (i in 1..10) {
            if (inSight(toWord)) break
            app.onNodeWithTag("messages").performTouchInput { swipeUp() }
        }
        follow(toWord, linked)
        waitUntil("marked again") { marked() == listOf("a word to come back to") }
        assertTrue("in sight again", inSight("a word to come back to"))
        // What can be done with it comes up in a sheet, which back closes first: the room
        // and the mark stay as they were. The same for the list of what is pinned. Taller
        // than half the screen, the sheet opens halfway, also the first time in a room, when
        // "Select" and "Forward" come a moment later (Windows.kt): drawn up all the way, back
        // would only let it down to halfway.
        app.onNode(hasText("a word to come back to")).performTouchInput { longClick() }
        waitFor("what can be done with the message", hasText(t("Reply")))
        waitFor("what can be done with it, halfway", halfway)
        back()
        waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Reply"))).fetchSemanticsNodes().isEmpty() }
        assertTrue("still in the room", inTheRoom())
        assertEquals("still marked", listOf("a word to come back to"), marked())
        waitFor("what is pinned, in the bar", hasContentDescription(t("1 pinned message")))
        app.onNodeWithContentDescription(t("1 pinned message")).performClick()
        waitFor("what is pinned, listed", hasTestTag("pinned-message"))
        back()
        waitUntil("the list gone") { app.onAllNodes(hasTestTag("pinned-message")).fetchSemanticsNodes().isEmpty() }
        assertTrue("still in the room", inTheRoom())
        assertEquals("still marked", listOf("a word to come back to"), marked())

        // The pinned message gone to, and then the link once more: the link's message is
        // gone to, the latest asked for, not the pinned one again.
        app.onNodeWithContentDescription(t("1 pinned message")).performClick()
        waitFor("what is pinned, listed", hasTestTag("pinned-message"))
        app.onNodeWithTag("pinned-message").performClick()
        waitUntil("the pinned message marked") { marked() == listOf("turn 15 of the wheel") }
        for (i in 1..10) {
            if (inSight(toWord)) break
            app.onNodeWithTag("messages").performTouchInput { swipeUp() }
        }
        follow(toWord, linked and hasText("a word to come back to", substring = true))
        waitUntil("the link's message marked, alone") { marked() == listOf("a word to come back to") }

        // One back leaves the room, mark and all: to the list, as it would without the link
        // (also where the room was opened from another's link). Opened again, the room is at
        // its latest, with nothing marked.
        back()
        atTheList("the room list, after one back")
        app.onNodeWithText("Wheel $run").performClick()
        waitFor("the room again, at its latest", hasText(toWord))
        waitFor("the room as it goes on", hasTestTag("composer"))
        Thread.sleep(2000)
        assertTrue("nothing marked", marked().isEmpty())
        assertTrue("at its latest", inSight(toWord))

        // The link once more, from there, and then she writes: the mark goes too. (The
        // keyboard is up then, which the back key would put away first: the bar's back
        // leaves the room, in one touch as well.)
        follow(toWord, linked)
        waitUntil("marked once more") { marked() == listOf("a word to come back to") }
        // (On a busy machine the mark can be there a moment before the box is.)
        waitFor("the box to write in", hasTestTag("composer"))
        app.onNodeWithTag("composer").performTextInput("o")
        waitUntil("the mark gone as she writes") { marked().isEmpty() }
        assertTrue("the message still in sight", inSight("a word to come back to"))
        app.onNodeWithTag("composer").performTextReplacement("")
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        atTheList("the room list again")

        // To a message far back: the room is opened at it, and it is marked there the same way.
        // Down to the latest from there, nothing is marked; and one back leaves the room.
        toLinks("Glaze $run", toRule)
        follow(toRule, hasTestTag("to-latest"))
        waitFor("the far message", hasText("the kiln rules are on the door"))
        waitUntil("it, and only it, marked") { marked() == listOf("the kiln rules are on the door") }
        assertTrue("its ground the tertiary container", onTheMark("the kiln rules are on the door"))
        assertTrue("the latest is not there", app.onAllNodes(hasText("crate 150 is unpacked")).fetchSemanticsNodes().isEmpty())
        shot("linked-message-far")
        app.onNodeWithTag("to-latest").performClick()
        waitFor("the latest", hasText("crate 150 is unpacked"))
        assertTrue("nothing marked at the latest", marked().isEmpty())
        back()
        atTheList("the room list, from the latest")

        // Back from the part far back itself leads to the list too, not to the latest first;
        // and the room opened again from there is at its latest, with nothing marked.
        toLinks("Glaze $run", toRule)
        follow(toRule, hasTestTag("to-latest"))
        waitUntil("the far message marked") { marked() == listOf("the kiln rules are on the door") }
        back()
        atTheList("the room list, from the part far back")
        app.onNodeWithText("Archive $run").performClick()
        waitFor("the room again, at its latest", hasText("crate 150 is unpacked"))
        waitFor("the room as it goes on", hasTestTag("composer"))
        assertTrue("no way to the latest: it is there", app.onAllNodes(hasTestTag("to-latest")).fetchSemanticsNodes().isEmpty())
        assertTrue("nothing marked", marked().isEmpty())
    }

    /** From the room list into `room`, where `link` is. */
    private fun toLinks(room: String, link: String) {
        app.onNodeWithText(room).performClick()
        waitFor("the room with the links again", hasText(link))
    }

    /** Whether a room is on screen: its conversation, as it goes on or far back. */
    private fun inTheRoom(): Boolean = app.onAllNodes(hasTestTag("messages")).fetchSemanticsNodes().isNotEmpty()

    /** Waits for the room list, with no room left over it. */
    private fun atTheList(what: String) {
        waitFor(what, hasTestTag("search-open"))
        waitUntil("$what, and no room") { !inTheRoom() }
    }

    /** Touches the message that is `link`, once it is there (the latest can come before it), until what it leads to is. */
    private fun follow(link: String, led: SemanticsMatcher) {
        waitFor("the link $link", hasText(link))
        repeat(3) {
            app.onNode(hasText(link)).performClick()
            try {
                app.waitUntil(15_000) { app.onAllNodes(led).fetchSemanticsNodes().isNotEmpty() }
                return
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor("where $link leads", led)
    }

    /** The words of the messages that say they are the one gone to. */
    private fun marked(): List<String> = app.onAllNodes(linked).fetchSemanticsNodes().map { node ->
        node.config.getOrElse(SemanticsProperties.Text) { emptyList() }.joinToString(" ") { it.text }
            .let { words -> listOf("a word to come back to", "the kiln rules are on the door", "turn 15 of the wheel").firstOrNull { it in words } ?: words }
    }

    /** Whether the ground just left of the message that says `words` is the theme's tertiary container, light or dark. */
    private fun onTheMark(words: String): Boolean {
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        // (The first: the name of a button can stand over it for a moment, a root of its own.)
        val root = app.onAllNodes(isRoot()).onFirst()
        val origin = root.fetchSemanticsNode().boundsInWindow
        val at = app.onNode(hasText(words), useUnmergedTree = true).fetchSemanticsNode().boundsInWindow
        val image = root.captureToImage().asAndroidBitmap()
        val seen = image.getPixel((at.left - origin.left - 2 * dp).toInt(), (at.center.y - origin.top).toInt())
        return listOf(false, true).any { dark ->
            near(seen, Themes.colours(Appearance.theme, Appearance.accent, dark).scheme.tertiaryContainer.toArgb())
        }
    }

    private fun near(a: Int, b: Int): Boolean =
        listOf(16, 8, 0).all { shift -> abs((a shr shift and 0xFF) - (b shr shift and 0xFF)) <= 2 }

    /** Whether a node with exactly `text` is on the screen. */
    private fun inSight(text: String): Boolean {
        val screen = app.onNodeWithTag("messages").fetchSemanticsNode().boundsInRoot
        return app.onAllNodes(hasText(text), useUnmergedTree = true).fetchSemanticsNodes().any {
            it.boundsInRoot.height > 0 && it.boundsInRoot.bottom > screen.top && it.boundsInRoot.top < screen.bottom
        }
    }

    /** An access token for `name`, from a sign-in over the API: another device of theirs. */
    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")
}
