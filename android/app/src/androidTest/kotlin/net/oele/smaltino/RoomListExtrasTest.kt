package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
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
     * invitations' section unfolded where it is folded away (as it comes by default).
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
        )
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
        // Its row: who sent it, by name and by Matrix ID, and the three answers, each saying
        // which room it answers.
        val row = hasAnyAncestor(hasTestTag("invitation $rota"))
        waitFor("who sent it", hasText(t("Invitation from {name}", "name" to "Vic Kiln")) and hasText(vic))
        waitFor("accepting it there", row and hasTestTag("row-accept") and hasContentDescription(t("Accept: {name}", "name" to "Kiln rota")))
        waitFor("declining it there", row and hasTestTag("row-decline") and hasContentDescription(t("Decline: {name}", "name" to "Kiln rota")))
        waitFor("declining and ignoring there", row and hasTestTag("row-decline-ignore") and hasContentDescription(t("Decline and ignore: {name}", "name" to "Kiln rota")))
        shot("extras-invitation-row")
        // Decline and Accept together at the end of one line; Decline and ignore before them on
        // it where it fits, else under them.
        fun bounds(tag: String) = app.onNode(hasTestTag(tag) and row).fetchSemanticsNode().boundsInRoot
        val decline = bounds("row-decline")
        val accept = bounds("row-accept")
        val ignore = bounds("row-decline-ignore")
        assertTrue("Decline and Accept side by side: $decline $accept", abs(decline.center.y - accept.center.y) < 1f && decline.right <= accept.left)
        assertTrue(
            "Decline and ignore before them or under them: $ignore $decline",
            (abs(ignore.center.y - decline.center.y) < 1f && ignore.right <= decline.left) || ignore.top >= accept.bottom,
        )

        // Opened: what the room is, and who invited.
        app.onNode(hasText("Kiln rota") and hasClickAction() and row).performClick()
        waitFor("the invitation opened", hasTestTag("invitation"))
        waitFor("how many are in it", hasTestTag("invitation-members") and hasText(t("{n} people", "n" to 2)))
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
