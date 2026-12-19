package net.oele.smaltino

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Whether a room is encrypted, as a browser's address bar says whether a page's connection is
 * secure: a lock before the room's name, on its line and in its colour,
 * not among the buttons at the bar's end; a button named by what it says, whose sheet says what
 * that means. Encrypted: who can read it, who is verified, and the way to the people. Not
 * encrypted: an open lock, the server can read it, and the way to the settings where it can be
 * switched on, for whoever may. "Not encrypted" stands under the name, as "Not secure", in a
 * conversation of two and in a private room; in a public room only the open lock. With
 * `-e smaltinoShots 1`, each in light, dark and black (`lock-…`).
 */
@RunWith(AndroidJUnit4::class)
class RoomLockTest : AppTest() {
    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    private fun at(matcher: SemanticsMatcher): Rect =
        app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().first().boundsInWindow

    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** Opens the room called `name` from the list. */
    private fun open(name: String) {
        waitFor("$name in the list", hasText(name) and hasClickAction())
        app.onAllNodes(hasText(name) and hasClickAction()).onFirst().performClick()
        waitFor("the conversation of $name", hasTestTag("composer"))
        waitFor("its bar", hasTestTag("room-title") and hasText(name, substring = true))
    }

    @Test
    fun theLockBeforeARoomsNameSaysWhetherItIsEncrypted() {
        val ida = register("ida$run", "ida-secret-1")
        val jon = register("jon$run", "jon-secret-1")
        // Jon on a device of his own: his keys are there to be verified, or not.
        val jons = peer("jon$run", "jon-secret-1")
        signIn("ida$run", "ida-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val idas = token("ida$run", "ida-secret-1")
        // Her encrypted room with Jon in it; a conversation of the two that is not encrypted
        // (made elsewhere: smaltino's own are); and her public room.
        val kiln = "Kiln club $run"
        val talk = "Ida and Jon $run"
        val studio = "Open studio $run"
        runBlocking { jons.joinRoom(mine.createRoom(kiln, listOf(jon), true, null)) }
        val direct = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", talk).put("preset", "trusted_private_chat").put("is_direct", true).put("invite", JSONArray(listOf(jon))),
                idas,
            ),
        ).getString("room_id")
        runBlocking { jons.joinRoom(direct) }
        send("PUT", "/_matrix/client/v3/user/${path(ida)}/account_data/m.direct", JSONObject().put(jon, JSONArray(listOf(direct))), idas)
        send(
            "POST",
            "/_matrix/client/v3/createRoom",
            JSONObject().put("name", studio).put("preset", "public_chat").put("visibility", "public").put("room_alias_name", "studio$run"),
            idas,
        )

        // Encrypted: the lock before the name, on its line, 16 across; not among the buttons at
        // the bar's end; no word under the name.
        open(kiln)
        val lock = hasTestTag("room-lock")
        waitFor("the lock, named", lock and hasContentDescription(t("Encrypted")) and hasClickAction())
        val drawn = at(lock)
        val name = at(hasText(kiln) and hasAnyAncestor(hasTestTag("room-title")))
        assertTrue("the lock before the name: $drawn, $name", drawn.right <= name.left)
        assertTrue("the lock on the name's line: $drawn, $name", abs(drawn.center.y - name.center.y) < 2 * dp)
        assertTrue("the lock 16 across: ${drawn.width / dp}", abs(drawn.width / dp - 16f) < 1f)
        assertTrue(
            "no word under the name",
            app.onAllNodes(hasTestTag("room-title") and hasText(t("Not encrypted"), substring = true)).fetchSemanticsNodes().isEmpty(),
        )
        assertTrue(
            "nothing of encryption among the bar's buttons",
            app.onAllNodes(hasContentDescription(t("End-to-end encrypted"))).fetchSemanticsNodes().isEmpty(),
        )
        // A touch on the name's first letter, within the lock's reach, is the title's: the info.
        app.onNode(hasText(kiln) and hasAnyAncestor(hasTestTag("room-title")), useUnmergedTree = true)
            .performTouchInput { click(Offset(8 * dp, centerY)) }
        waitFor("the room's info, from its name", hasTestTag("people-row"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        // Its sheet: who can read it, and that Jon is not verified (yet).
        app.onNode(lock).performClick()
        waitFor("what it means", hasTestTag("lock-words") and hasText(t("Only the people in this room can read its messages.")))
        waitFor("who is verified", hasTestTag("lock-verified") and hasText(t("1 person here is not verified.")))
        shotInEach("lock-encrypted")
        // It leads to the room's people, in its info; back from there, to the info.
        app.onNodeWithTag("lock-people").performClick()
        waitFor("the room's people", hasTestTag("people-search"))
        back()
        waitFor("the room's info", hasTestTag("people-row"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A conversation of two that is not encrypted: the open lock, and "Not encrypted" under
        // the name; the sheet leads to the settings, where encryption is switched on, not here.
        open(talk)
        waitFor("the open lock", lock and hasContentDescription(t("Not encrypted")))
        waitFor("the word under the name", hasTestTag("room-title") and hasText(t("Not encrypted"), substring = true))
        shotInEach("lock-direct")
        app.onNode(lock).performClick()
        waitFor("what it means", hasTestTag("lock-words") and hasText(t("The server can read these messages.")))
        waitFor("the way to the settings", hasTestTag("lock-settings"))
        assertTrue("not switched on from here", app.onAllNodes(hasText(t("Switch encryption on…"))).fetchSemanticsNodes().isEmpty())
        shotInEach("lock-direct-sheet")
        app.onNodeWithTag("lock-settings").performClick()
        waitFor("the room's settings, with the way to switch encryption on", hasText(t("Switch encryption on…")))
        back()
        waitFor("the room's info", hasTestTag("people-row"))
        // Its info: not encrypted, in a mark under the name, and no more; under the name Jon's
        // Matrix ID, and a row to him first, as Element X's profile, which shows him.
        waitFor("the mark that it is not encrypted", hasTestTag("mark-not-encrypted") and hasText(t("Not encrypted")))
        assertTrue("no mark of a public room", app.onAllNodes(hasTestTag("mark-public")).fetchSemanticsNodes().isEmpty())
        waitFor("jon's Matrix ID under the name", hasTestTag("info-address") and hasText(jon))
        waitFor("the way to jon", hasTestTag("direct-person") and hasText(t("About {name}", "name" to "jon$run")))
        app.onNodeWithTag("direct-person").performClick()
        waitFor("jon, looked at closely", hasTestTag("person-id") and hasText(jon))
        back()
        waitFor("the room's info again", hasTestTag("people-row"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A public room: the open lock, and no word under the name.
        open(studio)
        waitFor("the open lock", lock and hasContentDescription(t("Not encrypted")))
        waitFor("the line under the name", hasTestTag("room-title") and hasText(t("Only you"), substring = true))
        assertTrue(
            "no word under the name",
            app.onAllNodes(hasTestTag("room-title") and hasText(t("Not encrypted"), substring = true)).fetchSemanticsNodes().isEmpty(),
        )
        app.onNode(lock).performClick()
        waitFor("what it means", hasTestTag("lock-words") and hasText(t("The server can read these messages.")))
        shotInEach("lock-public")
        back()
        waitUntil("the sheet put away") { app.onAllNodes(hasTestTag("lock-words")).fetchSemanticsNodes().isEmpty() }
        // Its info says so in marks under its name, as Element X's: not encrypted, and open to
        // anyone; and under its name the address it goes by.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("people-row"))
        waitFor("the address under the name", hasTestTag("info-address") and hasText("#studio$run:${ida.substringAfter(':')}"))
        waitFor("the mark that it is not encrypted", hasTestTag("mark-not-encrypted"))
        waitFor("the mark that anyone may join", hasTestTag("mark-public") and hasText(t("Public room")))
        shot("room-info-public")
    }
}
