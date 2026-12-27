package net.oele.smaltino

import android.net.Uri
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What the room list shows and offers as Element X does (as on the web and iOS): a filter that
 * leaves nothing says so, with the way back to the whole list; a muted room is marked with a
 * bell struck through; a count that holds a mention of the user has an "@"; an invitation is
 * answered in its row, and opened shows what the room is and who invited.
 */
@RunWith(AndroidJUnit4::class)
class RoomListExtrasTest : AppTest() {
    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private fun token(client: Client): String = JSONObject(client.session()).getString("access_token")

    /**
     * The invitation to `name` in sight: the list scrolled to its top where the row is not
     * (one that came while the list was scrolled comes above what is shown), and the
     * invitations' section unfolded where the test folded it away.
     */
    private fun invitationsShown(name: String) {
        val invitation = hasText(name) and hasClickAction()
        if (app.onAllNodes(invitation).fetchSemanticsNodes().isEmpty()) {
            app.onNodeWithTag("conversation-list").performScrollToIndex(0)
            waitFor("the invitations' section", hasTestTag("section-Invites"))
            val folded = SemanticsMatcher("folded") { it.config.getOrNull(SemanticsActions.OnClick)?.label == t("Show {title}", "title" to t("Invites")) }
            if (app.onAllNodes(hasTestTag("section-Invites") and folded).fetchSemanticsNodes().isNotEmpty()) {
                app.onNodeWithTag("section-Invites").performClick()
            }
        }
        waitFor("the invitation to $name", invitation)
    }

    /** A long press on the row of `name`, once more where a loaded emulator lost it. */
    private fun holdRow(name: String) {
        repeat(3) {
            if (app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty()) {
                app.onAllNodes(hasText(name) and hasClickAction()).onFirst().performTouchInput { longClick() }
                try {
                    app.waitUntil(8_000) { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isNotEmpty() }
                } catch (_: ComposeTimeoutException) {
                }
            }
        }
        waitFor("what can be done about $name", hasText(t("Notifications")))
    }

    /**
     * The invitations stand open by themselves. Folded away by the user they stay so, also once the
     * app has been away, until one comes that was not there; which opens them again (`invites.rs`).
     */
    @Test
    fun invitationsStandOpenUntilFoldedAwayAndAgainForANewOne() {
        val me = register("ira$run", "ira-secret-1")
        register("lev$run", "lev-secret-1")
        val lev = peer("lev$run", "lev-secret-1")
        runBlocking { lev.createRoom("Kiln", listOf(me), false, null) }
        signIn("ira$run", "ira-secret-1")
        waitFor("the invitation, in sight by itself", hasText("Kiln"))
        shot("invites-open")
        fun gone(name: String) = waitUntil("$name out of sight") { app.onAllNodes(hasText(name)).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("section-Invites").performClick()
        gone("Kiln")
        app.activityRule.scenario.recreate()
        waitFor("the invitations' section", hasTestTag("section-Invites") and hasText("${t("Invites")} (1)"))
        assertTrue("still folded away", app.onAllNodes(hasText("Kiln")).fetchSemanticsNodes().isEmpty())

        runBlocking { lev.createRoom("Glaze", listOf(me), false, null) }
        waitFor("the new one, in sight by itself", hasText("Glaze"))
        waitFor("with the one from before", hasText("Kiln"))
        app.onNodeWithTag("section-Invites").performClick()
        gone("Glaze")
        gone("Kiln")
        app.onNodeWithTag("section-Invites").performClick()
        waitFor("opened by the user", hasText("Glaze"))
    }

    /** A room may be reported while declining, with or without a reason. The inviter is not ignored. */
    @Test
    fun decliningAndReportingAnInvitation() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val me = register("ira$run", "ira-secret-1")
        register("lev$run", "lev-secret-1")
        val lev = peer("lev$run", "lev-secret-1")
        signIn("ira$run", "ira-secret-1", server = proxy!!)
        waitFor("the empty list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val rooms = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = mine.subscribeRooms(object : RoomListListener {
            override fun onUpdate(list: RoomList) = rooms.set(list.rooms)
        }).kept()
        val access = token(mine)
        val report = "/rooms/[^/]+/report(?:[?]|$)"
        val leave = "/rooms/[^/]+/leave(?:[?]|$)"
        fun query(endpoint: String) = JSONObject().put("token", access).put("method", "POST").put("path", endpoint)
        fun requests(endpoint: String) =
            JSONArray(send("POST", "/_proxy/log", query(endpoint).put("bodies", true), null, to = proxy))
        fun refusing(endpoint: String, check: () -> Unit) {
            // The SDK treats a forbidden leave as already out of the room.
            val rule = query(endpoint).put("action", "answer").put("status", 400)
                .put("json", JSONObject().put("errcode", "M_UNKNOWN").put("error", "Refused in the lab"))
            val id = JSONObject(send("POST", "/_proxy/rules", rule, null, to = proxy)).getInt("id")
            try {
                check()
            } finally {
                send("DELETE", "/_proxy/rules/$id", "", null, to = proxy)
            }
        }
        fun invited(id: String) = rooms.get().any { it.id == id && it.membership == Membership.INVITED }
        fun invite(name: String): String {
            val id = runBlocking { lev.createRoom(name, listOf(me), false, null) }
            waitUntil("$name invited") { invited(id) }
            invitationsShown(name)
            return id
        }
        val confirm = hasTestTag("report-room-confirm")
        fun others(name: String) {
            val more = hasTestTag("row-invitation-more") and hasContentDescription(t("More about {name}", "name" to name))
            waitFor("the dots under the row of $name", more)
            app.onNode(more).performClick()
        }
        fun ask(name: String, opened: Boolean = false) {
            if (opened) {
                app.onNode(hasText(name) and hasClickAction()).performClick()
                waitFor("the invitation opened", hasTestTag("decline-report"))
                app.onNodeWithTag("decline-report").performScrollTo().performClick()
            } else {
                others(name)
                waitFor("the report action", hasTestTag("row-decline-report") and hasText(t("Decline and report")))
                app.onNodeWithTag("row-decline-report").performClick()
            }
            waitFor("the target of the report", hasText(t("Decline and report {name}?", "name" to name)))
            waitFor("who gets the report", hasText(t("It is reported to those who run your server. Nobody in it is told.")))
            val reason = app.onNodeWithTag("report-room-reason").fetchSemanticsNode()
            assertEquals("a fresh reason", "", reason.config[SemanticsProperties.EditableText].text)
        }
        fun gone(id: String) {
            waitUntil("the invitation gone") { rooms.get().none { it.id == id } }
            waitFor("the list again", hasText(t("No conversations yet.")))
            assertTrue("the inviter is not ignored", runBlocking { mine.ignoredPeople() }.isEmpty())
        }
        try {
            val first = invite("Rota")
            ask("Rota")
            app.onNodeWithTag("report-room-reason").performTextReplacement("cancelled")
            app.onNodeWithText(t("Cancel")).performClick()
            waitUntil("the question closed") { app.onAllNodes(confirm).fetchSemanticsNodes().isEmpty() }
            assertTrue("still invited", invited(first))
            assertEquals(0, requests(report).length())
            refusing(report) {
                ask("Rota")
                app.onNode(confirm).performClick()
                waitFor("the report failed", hasTestTag("decline-report-error"))
                assertTrue("still invited", invited(first))
                assertEquals(0, requests(leave).length())
            }
            ask("Rota")
            app.onNodeWithTag("report-room-reason").performTextReplacement("  unsolicited  ")
            shotInEach("invitation-report")
            app.onNode(confirm).performClick()
            gone(first)
            val reports = requests(report)
            assertEquals(2, reports.length())
            val posted = reports.getJSONObject(1)
            assertTrue("the selected room", Uri.decode(posted.getString("path").substringBefore('?')).endsWith("/rooms/$first/report"))
            assertEquals("unsolicited", JSONObject(posted.getString("body")).getString("reason"))
            assertEquals(1, requests(leave).length())

            val second = invite("Notice")
            ask("Notice", opened = true)
            app.onNode(confirm).performClick()
            gone(second)
            assertEquals(3, requests(report).length())
            assertEquals(2, requests(leave).length())

            val third = invite("Rounds")
            refusing(leave) {
                ask("Rounds")
                app.onNode(confirm).performClick()
                waitFor("only declining failed", hasText(t("The room was reported. The invitation may still be open.")))
                others("Rounds")
                waitFor("ignoring who sent it, still offered", hasTestTag("row-decline-ignore"))
                app.onNodeWithTag("row-decline-report").assertDoesNotExist()
                back()
                waitUntil("the menu closed") { app.onAllNodesWithTag("row-decline-ignore").fetchSemanticsNodes().isEmpty() }
                assertTrue("still invited", invited(third))
            }
            app.onNodeWithTag("row-decline").performClick()
            gone(third)
            assertEquals("no second report", 4, requests(report).length())

            val last = invite("Shelves")
            ask("Shelves")
            runBlocking { mine.joinRoom(last) }
            waitUntil("joining closed the question") { app.onAllNodes(confirm).fetchSemanticsNodes().isEmpty() }
            assertEquals("no report of the joined room", 4, requests(report).length())
        } finally {
            watching.cancel()
        }
    }

    @Test
    fun theListMarksAndAnswersAsElementXDoes() {
        val ula = register("ula$run", "ula-secret-1")
        val vic = register("vic$run", "vic-secret-1")
        val wim = register("wim$run", "wim-secret-1")
        val vics = peer("vic$run", "vic-secret-1")
        val wims = peer("wim$run", "wim-secret-1")
        runBlocking { vics.setDisplayName("Vic Kiln") }
        val vicToken = token(vics)
        signIn("ula$run", "ula-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val rooms = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = mine.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = rooms.set(list.rooms)
            },
        ).kept()
        val ulaToken = token(mine)

        // Two rooms of her own and one of Vic's she is in, where she is then named.
        val (studio, notes) = runBlocking { listOf("Studio", "Notes").map { mine.createRoom(it, emptyList(), false, null) } }
        val talk = runBlocking { vics.createRoom("Glaze talk", listOf(ula), false, null) }
        waitUntil("the invitation to Glaze talk at ula") { rooms.get().any { it.id == talk && it.membership == Membership.INVITED } }
        runBlocking { mine.joinRoom(talk) }
        waitUntil("Glaze talk joined at ula") { rooms.get().any { it.id == talk && it.membership == Membership.JOINED } }
        waitFor("her rooms in the list", hasText("Studio"))
        waitFor("her rooms in the list", hasText("Notes"))

        // L4: a count with a mention in it has an "@", and says so.
        val body = JSONObject().put("msgtype", "m.text").put("body", "ula$run, the kiln is hot")
            .put("m.mentions", JSONObject().put("user_ids", JSONArray().put(ula)))
        send("PUT", "/_matrix/client/v3/rooms/${path(talk)}/send/m.room.message/extras-$run-1", body, vicToken)
        waitFor(
            "the mention's badge",
            hasText("Glaze talk") and hasContentDescription(t("{unread} unread, with a mention of you", "unread" to 1)),
        )
        waitFor("an @ before the count", hasText("Glaze talk") and hasText("@1"))
        shot("extras-mention")

        // L3: muted from the room's sheet, the row is marked; heard of again from another
        // device, the mark goes.
        holdRow("Studio")
        expandSheet()
        app.onNodeWithText(t("Mute")).performClick()
        waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
        waitFor("the muted mark on Studio", hasText("Studio") and hasContentDescription(t("Muted")))
        assertTrue(
            "only the muted room is marked",
            app.onAllNodes(hasText("Notes") and hasContentDescription(t("Muted"))).fetchSemanticsNodes().isEmpty(),
        )
        shot("extras-muted")
        send("DELETE", "/_matrix/client/v3/pushrules/global/override/${path(studio)}", "", ulaToken)
        waitUntil("the muted mark gone, as heard of again elsewhere") {
            app.onAllNodes(hasText("Studio") and hasContentDescription(t("Muted"))).fetchSemanticsNodes().isEmpty()
        }

        // L5, L6: an invitation to a room with a topic and two in it.
        val rota = runBlocking { vics.createRoom("Kiln rota", listOf(wim), false, null) }
        runBlocking { vics.setRoomTopic(rota, "Who fires the kiln on which day") }
        runBlocking { wims.joinRoom(rota) }
        runBlocking { vics.invite(rota, ula) }
        waitUntil("the invitation to Kiln rota at ula") { rooms.get().any { it.id == rota && it.membership == Membership.INVITED } }
        invitationsShown("Kiln rota")
        // Its row: who sent it, by name and by Matrix ID, and the answers, each saying
        // which room it answers.
        val row = hasAnyAncestor(hasTestTag("invitation $rota"))
        waitFor("who sent it", hasText(t("Invitation from {name}", "name" to "Vic Kiln")) and hasText(vic))
        waitFor("accepting it there", row and hasTestTag("row-accept") and hasContentDescription(t("Accept: {name}", "name" to "Kiln rota")))
        waitFor("declining it there", row and hasTestTag("row-decline") and hasContentDescription(t("Decline: {name}", "name" to "Kiln rota")))
        shot("extras-invitation-row")
        // The dots, Decline and Accept on one line, in that order; the other answers in the
        // dots' menu.
        fun bounds(tag: String) = app.onNode(hasTestTag(tag) and row).fetchSemanticsNode().boundsInRoot
        val decline = bounds("row-decline")
        val accept = bounds("row-accept")
        val dots = bounds("row-invitation-more")
        assertTrue("Decline and Accept side by side: $decline $accept", abs(decline.center.y - accept.center.y) < 1f && decline.right <= accept.left)
        assertTrue("the dots before them: $dots $decline", abs(dots.center.y - decline.center.y) < 1f && dots.right <= decline.left)
        app.onNode(hasTestTag("row-invitation-more") and row).performClick()
        waitFor("declining and ignoring, in the menu", hasTestTag("row-decline-ignore") and hasText(t("Decline and ignore")))
        waitFor("declining and reporting, in the menu", hasTestTag("row-decline-report") and hasText(t("Decline and report")))
        shot("extras-invitation-menu")
        app.onNodeWithTag("row-decline-ignore").performClick()
        waitFor("the question", hasText(t("Decline and ignore {name}?", "name" to "Vic Kiln")))
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodesWithTag("decline-ignore-confirm").fetchSemanticsNodes().isEmpty() }

        // Opened: what the room is, and who invited.
        app.onNode(hasText("Kiln rota") and hasClickAction() and row).performClick()
        waitFor("the invitation opened", hasTestTag("invitation"))
        val acceptAt = app.onNodeWithTag("accept").fetchSemanticsNode().boundsInRoot.top
        waitFor("how many are in it", hasTestTag("invitation-members") and hasText(t("{n} people", "n" to 2)))
        // (Its line was kept free: a finger on its way to an answer still finds it there.)
        assertEquals("the answers where they were", acceptAt, app.onNodeWithTag("accept").fetchSemanticsNode().boundsInRoot.top, 1f)
        waitFor("what it is about", hasTestTag("invitation-topic") and hasText("Who fires the kiln on which day"))
        waitFor("who invited", hasText(t("Invited by")))
        waitFor("who invited, by name and Matrix ID", hasTestTag("invited-by") and hasText("Vic Kiln") and hasText(vic))
        waitFor("the answers", hasTestTag("accept"))
        shot("extras-invitation-opened")
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list again", hasTestTag("conversation-filter"))

        // Accepted from its row: joined, and the conversation opens.
        invitationsShown("Kiln rota")
        app.onNode(hasTestTag("row-accept") and row).performClick()
        waitFor("the conversation opened", hasTestTag("composer"))
        waitUntil("Kiln rota joined at ula") { rooms.get().any { it.id == rota && it.membership == Membership.JOINED } }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list again", hasTestTag("conversation-filter"))

        // Declined from its row: it goes.
        val old = runBlocking { vics.createRoom("Old kiln", listOf(ula), false, null) }
        waitUntil("the invitation to Old kiln at ula") { rooms.get().any { it.id == old && it.membership == Membership.INVITED } }
        invitationsShown("Old kiln")
        app.onNode(hasTestTag("row-decline") and hasAnyAncestor(hasTestTag("invitation $old"))).performClick()
        waitUntil("Old kiln declined at ula") { rooms.get().none { it.id == old } }
        waitUntil("Old kiln gone from the list") { app.onAllNodes(hasText("Old kiln")).fetchSemanticsNodes().isEmpty() }

        // L2: a filter that leaves nothing says so, and "Show all" brings the whole list back.
        toggleConversationFilter("Favourites")
        waitFor("nothing among the favourites", hasText(t("No conversations match this filter.")))
        waitFor("the way back", hasText(t("Show all")) and hasClickAction())
        shot("extras-filter-empty")
        app.onNode(hasText(t("Show all")) and hasClickAction()).performClick()
        waitUntil("Show all clears the filters") {
            app.onAllNodes(hasTestTag("conversation-filter-clear")).fetchSemanticsNodes().isEmpty()
        }
        waitFor("the rooms again", hasText("Notes"))
        waitFor("the rooms again", hasText("Kiln rota"))
        watching.cancel()
    }
}
