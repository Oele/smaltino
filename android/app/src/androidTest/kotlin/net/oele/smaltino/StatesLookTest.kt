package net.oele.smaltino

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Empty, loading and errors as they look (design system, step 7b), on a server: lists whose
 * answers the lab proxy holds wait in placeholder rows as high as the rows that come in their
 * place, where those rows then begin; a room with no threads and no files says so on a page
 * of its own; a conversation that cannot be opened says so in its place, with "Try again",
 * which brings the spinner back and then the conversation; older messages that could not
 * be loaded say so at the top, with "Try again" there; and a field's error stands under its
 * field. Pictures of each in light, dark and black (`states-…`).
 *
 * Run through the lab proxy (`scripts/lab-proxy.py`), named in `smaltinoProxy` by
 * `scripts/test-android.sh`; without it the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class StatesLookTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** Tells the lab proxy a rule (scripts/lab-proxy.py says what one can say); gives its number. */
    private fun rule(rule: JSONObject): Int = JSONObject(post("/_proxy/rules", rule)).getInt("id")

    /** Takes a rule of the proxy away again, and lets go of what it holds. */
    private fun noMore(rule: Int) {
        send("DELETE", "/_proxy/rules/$rule", "", null)
    }

    /** Whether the rule keeps a request waiting now. */
    private fun holding(rule: Int): Boolean {
        val rules = JSONArray(send("GET", "/_proxy/rules", "", null))
        return (0 until rules.length()).map(rules::getJSONObject).any { it.getInt("id") == rule && it.getInt("holding") > 0 }
    }

    /** Holds the answers to this account's requests whose path matches [path]. */
    private fun hold(path: String): Int = rule(JSONObject().put("action", "hold").put("token", token()).put("path", path))

    /**
     * Refuses this account's requests whose path matches [path], with [status] and the
     * server's [errcode]. (Not a 500: the SDK takes that for passing and asks again for
     * minutes, as it does a connection that is cut; what it takes for an answer fails at once.)
     */
    private fun refuse(path: String, status: Int, errcode: String, error: String): Int = rule(
        JSONObject().put("action", "answer").put("status", status).put("token", token()).put("path", path)
            .put("json", JSONObject().put("errcode", errcode).put("error", error)),
    )

    private fun token(): String = JSONObject(account.everyone().single().session()).getString("access_token")

    @After
    fun noMoreRules() {
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
    }

    private val density get() = instrumentation.targetContext.resources.displayMetrics.density

    private fun bounds(matcher: SemanticsMatcher): Rect = app.onNode(matcher).fetchSemanticsNode().boundsInRoot

    private fun near(what: String, expected: Float, actual: Float) =
        assertTrue("$what: $expected dp expected, $actual dp", abs(expected - actual) <= 1f)

    /**
     * The placeholder rows shown now, said as [words]: [count] of [high] dp. Then the rows
     * held back come (the rule let go of), and where [row] finds the first of them, it is as
     * high as a placeholder and begins where the placeholders began: nothing moved.
     */
    private fun placeholdersGiveWay(name: String, held: Int, words: String, count: Int, high: Int, row: SemanticsMatcher?) {
        waitUntil("the request held") { holding(held) }
        waitFor("placeholder rows: $words", hasTestTag("loading-rows") and hasContentDescription(t(words)))
        val waiting = bounds(hasTestTag("loading-rows"))
        near("$words: $count rows", (count * high).toFloat(), waiting.height / density)
        shotInEach("states-$name-loading")
        noMore(held)
        waitUntil("the placeholder rows gone") { app.onAllNodes(hasTestTag("loading-rows")).fetchSemanticsNodes().isEmpty() }
        if (row == null) return
        waitFor("the rows for $words", row)
        val first = app.onAllNodes(row).fetchSemanticsNodes().first().boundsInRoot
        near("a row in the place of a placeholder", high.toFloat(), first.height / density)
        near("where the first row begins", waiting.top / density, first.top / density)
    }

    @Test
    fun listsWaitInRowsOfTheirHeightAndEmptyPagesSaySo() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val ivo = register("ivo$run", "ivo-secret-1")
        register("pim$run", "pim-secret-1")
        val pim = peer("pim$run", "pim-secret-1")
        signIn("ivo$run", "ivo-secret-1")
        // A new account's list: a page that says it is empty, the words the other tests wait for.
        waitFor("the empty room list", hasText(t("No conversations yet.")) and hasAnyAncestor(hasTestTag("empty-state")))
        shotInEach("states-empty-rooms")

        // A room with a thread and a file in it, and one with neither.
        val shelf = "Shelf $run"
        val bare = "Bare $run"
        runBlocking {
            val room = pim.createRoom(shelf, listOf(ivo), false, null)
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            val talk = pim.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            ).kept()
            talk.sendText("Which shelf for the glazes?")
            talk.sendFile(Attachment("shelves.txt", "text/plain", "top: glazes".toByteArray(), null, null, null, null, null, null))
            val root = withTimeout(60_000) {
                var found: String? = null
                while (found == null) {
                    found = seen.get().filterIsInstance<TimelineItem.Event>()
                        .firstOrNull { (it.body as? EventBody.Text)?.text == "Which shelf for the glazes?" }?.eventId
                    if (found == null) delay(100)
                }
                found
            }
            val thread = pim.openThread(
                room,
                root,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            ).kept()
            thread.sendText("The top one.")
            thread.close()
            talk.close()
            pim.createRoom(bare, listOf(ivo), false, null)
        }
        for (name in listOf(shelf, bare)) {
            waitFor("the invitation to $name", hasText(name))
            app.onNodeWithText(name).performClick()
            waitFor("the offer to join", hasTestTag("accept"))
            app.onNodeWithTag("accept").performClick()
            waitFor("the conversation", hasTestTag("composer"))
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the list", hasText(bare))
        }

        // The people, while the full list is fetched from the server (the first look at the
        // room's info): the rows that are known, two-line rows as placeholder rows are, and
        // at their end that the rest is on its way.
        app.onNodeWithText(shelf).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        var held = hold("/members")
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("people-row"))
        app.onNodeWithTag("people-row").performScrollTo().performClick()
        waitFor("the people", hasTestTag("room-person"))
        for (person in app.onAllNodes(hasTestTag("room-person")).fetchSemanticsNodes()) {
            near("a person's row, as high as a placeholder row", 72f, person.boundsInRoot.height / density)
        }
        if (holding(held)) {
            waitFor("the rest said to be on its way", hasText(t("Fetching the full list…")))
            shotInEach("states-people-loading")
        }
        noMore(held)
        waitUntil("the full list") { app.onAllNodes(hasText(t("Fetching the full list…"))).fetchSemanticsNodes().isEmpty() }
        back()

        // The threads, three rows of three lines while they come; then the one thread there is.
        waitFor("the room's info", hasTestTag("threads-row"))
        held = hold("/threads")
        app.onNodeWithTag("threads-row").performScrollTo().performClick()
        placeholdersGiveWay("threads", held, "Loading threads…", 3, 84, hasTestTag("room-thread"))
        back()

        // The files: rows with a small square picture.
        waitFor("the room's info", hasTestTag("files-row"))
        held = hold("/messages.*contains_url")
        app.onNodeWithTag("files-row").performScrollTo().performClick()
        placeholdersGiveWay("files", held, "Looking for files…", 3, 72, hasTestTag("room-file"))
        back()

        back()

        // A room with neither: each page says so, as a page.
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasText(bare))
        app.onNodeWithText(bare).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("threads-row"))
        app.onNodeWithTag("threads-row").performScrollTo().performClick()
        waitFor("no threads, said as a page", hasText(t("No threads in this room yet.")) and hasAnyAncestor(hasTestTag("empty-state")))
        shotInEach("states-threads-empty")
        back()
        waitFor("the room's info", hasTestTag("files-row"))
        app.onNodeWithTag("files-row").performScrollTo().performClick()
        waitFor("no files, said as a page", hasText(t("Nothing has been shared here yet.")) and hasAnyAncestor(hasTestTag("empty-state")))
        shotInEach("states-files-empty")
        back()
        back()

        // The devices, while the server is asked for them.
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasText(bare))
        held = hold("/devices$")
        app.onNodeWithTag("me").performClick()
        accountTab("devices")
        placeholdersGiveWay("devices", held, "Loading devices…", 3, 72, null)
        waitFor("this device", hasTestTag("devices current"))
    }

    @Test
    fun aConversationThatDoesNotOpenSaysSoAndTriesAgain() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val ivo = register("ivo$run", "ivo-secret-1")
        register("pim$run", "pim-secret-1")
        val pim = peer("pim$run", "pim-secret-1")
        // A room with a pinned message far back: more after it than a room brings when opened.
        val room = "Archive $run"
        runBlocking {
            val id = pim.createRoom(room, listOf(ivo), false, null)
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            val talk = pim.openTimeline(
                id,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            ).kept()
            talk.sendText("The kiln was fired first in May")
            for (n in 1..60) talk.sendText("entry $n of the log")
            withTimeout(120_000) {
                while (seen.get().none { it is TimelineItem.Event && it.eventId != null && (it.body as? EventBody.Text)?.text == "entry 60 of the log" }) {
                    delay(200)
                }
            }
            val first = seen.get().filterIsInstance<TimelineItem.Event>()
                .first { (it.body as? EventBody.Text)?.text == "The kiln was fired first in May" }.eventId!!
            pim.setPinned(id, first, true)
            talk.close()
        }
        signIn("ivo$run", "ivo-secret-1")
        waitFor("the invitation", hasText(room))
        // The server refuses every page of older messages from here on.
        val older = refuse("/messages", 403, "M_FORBIDDEN", "Not now.")
        app.onNodeWithText(room).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the latest", hasText("entry 60 of the log"))

        // Up at the top of what came: older messages could not be loaded, said there, with
        // the way to try again in place.
        val reached = System.currentTimeMillis() + TIMEOUT
        while (app.onAllNodes(hasTestTag("older-failed")).fetchSemanticsNodes().isEmpty()) {
            check(System.currentTimeMillis() < reached) { "timed out waiting for older messages that could not be loaded" }
            app.onNodeWithTag("messages").performTouchInput { swipeDown() }
            Thread.sleep(300)
        }
        waitFor("said at the top, in place", hasText(t("Older messages could not be loaded.")) and hasAnyAncestor(hasTestTag("older-failed")))
        waitFor("with the way to try again", hasText(t("Try again")) and hasAnyAncestor(hasTestTag("older-failed")))
        shotInEach("states-older-failed")

        // The pinned message, far back, looked for: neither a page back nor the room opened
        // at it can be had. The conversation says so in its place, with "Try again".
        val opening = refuse("/context/", 404, "M_NOT_FOUND", "Event not found.")
        app.onNodeWithContentDescription(t("1 pinned message")).performClick()
        waitFor("the pinned message", hasText("The kiln was fired first in May"))
        app.onNodeWithText("The kiln was fired first in May").performClick()
        waitFor("the conversation could not be opened", hasTestTag("error-view") and hasAnyDescendant(hasText(t("Could not open the conversation"))))
        // Why, in the app's words: not the core's, which name the message by its ID.
        waitFor("why, in the app's words", hasText(t("That message cannot be shown.")) and hasAnyAncestor(hasTestTag("error-view")))
        assertTrue(
            "no technical words or IDs in the view",
            app.onAllNodes(hasAnyAncestor(hasTestTag("error-view")) and (hasText("timeline:", substring = true) or hasText("$", substring = true)))
                .fetchSemanticsNodes().isEmpty(),
        )
        waitFor("with the way to try again", hasText(t("Try again")) and hasAnyAncestor(hasTestTag("error-view")))
        assertTrue("one way to try again", app.onAllNodes(hasText(t("Try again")) and hasAnyAncestor(hasTestTag("error-view"))).fetchSemanticsNodes().size == 1)
        shotInEach("states-conversation-failed")

        // The server well again, but slow: "Try again" brings the spinner back, and then the
        // conversation around the message.
        noMore(opening)
        noMore(older)
        val slow = hold("/context/")
        app.onNode(hasText(t("Try again")) and hasAnyAncestor(hasTestTag("error-view"))).performClick()
        app.waitForIdle()
        // A room opened at a message always asks the server for the part around it, also when
        // the device holds the message (the SDK's event-focused cache starts from `/context`):
        // a try after one that failed asks again too, and does not fail at once. (In the SDK
        // 0.19.1 as published, the state of a cache whose start failed stays, and every later
        // try is refused unasked, "The state of a cache is not found".)
        waitUntil("the room asked for again, or refused again") {
            holding(slow) || app.onAllNodes(hasTestTag("error-view")).fetchSemanticsNodes().isNotEmpty()
        }
        val refusedAgain = app.onAllNodes(hasAnyAncestor(hasTestTag("error-view"))).fetchSemanticsNodes()
            .flatMap { node -> node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } }
        assertTrue("the room asked for again, not refused at once: $refusedAgain", holding(slow))
        waitFor("the spinner, at once", hasTestTag("loading-view"))
        assertTrue("the error gone", app.onAllNodes(hasTestTag("error-view")).fetchSemanticsNodes().isEmpty())
        shotInEach("states-conversation-opening")
        noMore(slow)
        waitFor("the message, in its part of the conversation", hasText("The kiln was fired first in May") and hasAnyAncestor(hasTestTag("messages")))
        waitFor("the way back to the latest", hasTestTag("to-latest"))
    }

    /**
     * A space chosen above the list: while the server is asked which rooms are its own (the
     * answer held back at the lab proxy), the list stays as it was, under a loading bar along
     * its top, neither emptied nor in placeholder rows; with the answer it narrows to the
     * space's rooms and offers the one not joined. Where they cannot be had, the list says so
     * in their place, with "Try again", which asks again with the bar back at once. As the
     * web's and iOS's tests of a space.
     */
    @Test
    fun aSpaceKeepsTheListAsItWasUntilItsRoomsAreKnown() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val zoe = register("zoe$run", "zoe-secret-1")
        register("yke$run", "yke-secret-1")
        val yke = peer("yke$run", "yke-secret-1")
        signIn("zoe$run", "zoe-secret-1")
        waitFor("the empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val glaze = runBlocking {
            val space = yke.createSpace("Studio", listOf(zoe))
            val wheel = yke.createRoom("Wheel room", listOf(zoe), false, space)
            val other = yke.createRoom("Glaze room", emptyList(), false, space)
            val elsewhere = yke.createRoom("Elsewhere", listOf(zoe), false, null)
            for (room in listOf(wheel, elsewhere, space)) mine.joinRoom(room)
            other
        }
        val chip = hasText("Studio") and hasClickAction() and hasAnyAncestor(hasContentDescription(t("Spaces")))
        val inElsewhere = hasText("Elsewhere")
        val inWheel = hasText("Wheel room")
        fun shown(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()
        waitFor("a room of the space", inWheel)
        waitFor("a room of no space", inElsewhere)
        waitFor("the space above the list", chip)

        // Chosen: while the server is asked, the list as it was, under the bar.
        val held = hold("/hierarchy")
        app.onNode(chip).performClick()
        waitUntil("the space's rooms asked for") { holding(held) }
        val bar = hasTestTag("loading-bar") and hasContentDescription(t("Loading your conversations…"))
        waitFor("a loading bar over the list", bar)
        assertTrue("the room of no space, still in the list", shown(inElsewhere))
        assertTrue("the space's room, still in the list", shown(inWheel))
        assertTrue("no placeholder rows", !shown(hasTestTag("loading-rows")))
        shotNow("space-narrow-after")

        // The answer: the list narrows to the space's rooms, and offers the other one.
        noMore(held)
        waitUntil("the room of no space left out") { !shown(inElsewhere) }
        waitFor("the space's room", inWheel)
        waitFor("the space's other room, to join", hasText("Glaze room"))
        waitUntil("the loading bar gone") { !shown(bar) }

        // Joined, it is in the list, and at once no longer offered: also while the space, asked
        // again, does not answer.
        val offered = hasTestTag("section-${t("More in this space")}")
        assertTrue("under a header of its own", shown(offered))
        val again = hold("/hierarchy")
        runBlocking { mine.joinRoom(glaze) }
        waitUntil("the space's rooms asked for again") { holding(again) }
        waitUntil("not offered while it is in the list") { !shown(offered) }
        assertEquals("the room, once", 1, app.onAllNodes(hasText("Glaze room")).fetchSemanticsNodes().size)
        noMore(again)

        // Back to all; then the space's rooms cannot be had: said where they would be, with
        // "Try again", and neither the whole list nor "none of its rooms".
        app.onNodeWithText(t("All spaces")).performClick()
        waitFor("the whole list again", inElsewhere)
        val refused = refuse("/hierarchy", 403, "M_FORBIDDEN", "Not now.")
        app.onNode(chip).performClick()
        val failed = hasText("Not now.", substring = true)
        waitFor("what went wrong, in the list", failed)
        waitFor("a way to try again", hasText(t("Try again")))
        assertTrue("the room of no space, not in the list", !shown(inElsewhere))
        assertTrue("the space's room, not taken for known", !shown(inWheel))
        assertTrue("not said to be empty", !shown(hasText(t("You are in none of this space's rooms yet."))))
        shotNow("space-failed")

        // Asked again: the space's rooms.
        noMore(refused)
        app.onNodeWithText(t("Try again")).performClick()
        waitFor("the space's room", inWheel)
        waitFor("the space's other room, to join", hasText("Glaze room"))
        waitUntil("what went wrong, gone") { !shown(failed) }
        assertTrue("the room of no space, left out", !shown(inElsewhere))
    }

    @Test
    fun aFieldsErrorStandsUnderItsFieldAndADialogsOverItsAnswers() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("ivo$run", "ivo-secret-1")
        signIn("ivo$run", "ivo-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("change-password").performScrollTo().performClick()
        app.onNodeWithTag("password-old").performTextReplacement("not the password")
        app.onNodeWithTag("password-new").performTextReplacement("ivo-secret-2")
        app.onNodeWithTag("password-again").performTextReplacement("ivo-secret-3")
        // Under the second field, in it as Material has a field's supporting words: the field
        // is marked in error, and the words begin where the field's own begin.
        val words = t("The two new passwords are not the same.")
        waitFor("the field's error", hasText(words))
        val field = app.onNodeWithTag("password-again").fetchSemanticsNode()
        assertTrue("the field marked in error", field.config.contains(SemanticsProperties.Error))
        // (The words themselves: in the merged tree they are part of the field.)
        val said = app.onNode(hasText(words), useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val box = field.boundsInRoot
        assertTrue("the words under the field's box: ${said.top} after ${box.top}", (said.top - box.top) / density >= 56f - 1f)
        near("the words begin where the field's do", 16f, (said.left - box.left) / density)
        shotInEach("states-field-error")

        // Made the same: the wrong current password is said in the dialog, over its answers.
        app.onNodeWithTag("password-again").performTextReplacement("ivo-secret-2")
        waitUntil("the field's error gone") { app.onAllNodes(hasText(words)).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("password-change").performClick()
        waitFor("a wrong one refused", hasText(t("that is not this account's password"), substring = true))
        val refused = bounds(hasText(t("that is not this account's password"), substring = true))
        val answer = bounds(hasTestTag("password-change"))
        assertTrue("over the answers", refused.bottom <= answer.top)
        shotInEach("states-dialog-error")
    }
}
