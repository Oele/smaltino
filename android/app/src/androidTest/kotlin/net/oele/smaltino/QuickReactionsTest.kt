package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import net.oele.smaltino.ui.Emojis
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The reactions one touch away, in what can be done with a message: the emoji picked most
 * often (of those picked as often, the latest first), then the usual ones; six, each once. A
 * reaction from them counts as picked, as one from all the emoji does. As iOS's
 * QuickReactionTests and the web's chat.spec.ts have it.
 */
@RunWith(AndroidJUnit4::class)
class QuickReactionsTest : AppTest() {
    @Test
    fun theReactionsOneTouchAwayAreThosePickedMostOftenThenTheUsualOnes() {
        val ria = register("ria$run", "ria-secret-1")
        register("sol$run", "sol-secret-1")
        // Another device of Ria's, over the API, for what the account keeps; and Sol's.
        val elsewhere = token("ria$run", "ria-secret-1")
        val sol = token("sol$run", "sol-secret-1")
        signIn("ria$run", "ria-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Glazes").put("preset", "private_chat").put("invite", JSONArray().put(ria)),
                sol,
            ),
        ).getString("room_id")
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/celadon-$run",
            JSONObject().put("msgtype", "m.text").put("body", "the celadon came out well"),
            sol,
        )
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "sol$run")))
        app.onNodeWithText("Glazes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the message", hasText("the celadon came out well"))

        // Nothing picked yet: the usual six, as they always were.
        val usual = listOf("👍", "❤️", "😂", "🎉", "😮", "😢")
        open()
        offering(usual, "the usual ones")
        shot("quick-reactions-usual")
        back()

        // Picked twice on another device: the account keeps it, and it comes first here.
        setRecent(elsewhere, ria, "io.element.recent_emoji", JSONArray().put(JSONArray().put("🦊").put(2)))
        afterSync(listOf("🦊", "👍", "❤️", "😂", "🎉", "😮"), "the fox that another device picked, first")

        // Picked once from all the emoji, just now: after the one picked twice, which stays
        // first, and before the usual ones, the last of which makes way.
        waitUntil("EmojiCompat settled") { Emojis.Compat.now().settled }
        pick("rocket", crossFirst = true)
        waitFor("the rocket under the message", hasText("🚀 1"))
        open()
        offering(listOf("🦊", "🚀", "👍", "❤️", "😂", "🎉"), "the fox picked twice first, then the rocket")
        shot("quick-reactions-picked")
        back()

        // One of the usual ones, picked once: as often as the rocket and later, so before
        // it; and not twice.
        pick("red heart")
        waitFor("the heart under the message", hasText("❤️ 1"))
        open()
        offering(listOf("🦊", "❤️", "🚀", "👍", "😂", "🎉"), "the heart before the rocket, and once")
        back()

        // One of the reactions one touch away counts as picked too, at once: the heart a
        // second time (which takes the reaction back), as often as the fox now and later, so
        // first.
        open()
        app.onNode(hasContentDescription(t("React with {key}", "key" to "❤️"))).performClick()
        waitUntil("the heart taken back") { app.onAllNodes(hasText("❤️ 1")).fetchSemanticsNodes().isEmpty() }
        open()
        offering(listOf("❤️", "🦊", "🚀", "👍", "😂", "🎉"), "the heart picked twice, and last, first")
        back()
        // The Element list carries over to Matrix. Both copies keep the latest first
        // and count each pick once.
        val newestFirst = listOf("❤️" to 2, "🚀" to 1, "🦊" to 2)
        waitUntil("all three kept with the account, the latest first, counted") {
            recent(elsewhere, ria, "io.element.recent_emoji") == newestFirst
        }
        waitUntil("all three kept as Matrix emoji and totals, latest first") {
            recent(elsewhere, ria, "m.recent_emoji") == newestFirst
        }

        // Another device cleared just the Matrix list. Neither the local list nor
        // Element's copy should bring the old reactions back.
        setRecent(elsewhere, ria, "m.recent_emoji", JSONArray())
        afterSync(usual, "the usual six again after the Matrix list was cleared")
    }

    /**
     * The device's own list of the emoji picked, which stands in for the account's, is each
     * account's by itself: another account here starts from the usual six, not from what the
     * first one picked; and an account signed out takes its list along. One list kept for the
     * whole device, as before, is let go of: whose it was is not known. As iOS's
     * AccountsTests and the web's chat.spec.ts have it.
     */
    @Test
    fun eachAccountHereHasItsOwnPickedAndSignedOutTakesThemAlong() {
        val context = instrumentation.targetContext
        // As a build before kept them, for the whole device.
        context.getSharedPreferences("emoji", android.content.Context.MODE_PRIVATE).edit().putString("lately", "😀").commit()
        val ann = register("ann$run", "ann-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val benElsewhere = token("ben$run", "ben-secret-1")
        register("sol$run", "sol-secret-1")
        val sol = token("sol$run", "sol-secret-1")
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Glazes").put("preset", "private_chat").put("invite", JSONArray().put(ann).put(ben)),
                sol,
            ),
        ).getString("room_id")
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/celadon-$run",
            JSONObject().put("msgtype", "m.text").put("body", "the celadon came out well"),
            sol,
        )
        val usual = listOf("👍", "❤️", "😂", "🎉", "😮", "😢")

        // Ann, the first here: the usual six, not what the device kept for everyone.
        signIn("ann$run", "ann-secret-1")
        join()
        open()
        offering(usual, "ann's, at first: the usual ones")
        back()
        check(!context.getSharedPreferences("emoji", android.content.Context.MODE_PRIVATE).contains("lately")) {
            "the device's one list from before, gone"
        }
        // Ann picks one: hers, here, at once.
        waitUntil("EmojiCompat settled") { Emojis.Compat.now().settled }
        pick("rocket")
        waitFor("the rocket under the message", hasText("🚀 1"))
        check(Emojis.ownList(context, ann).firstOrNull() == "🚀") { "ann's own list here: ${Emojis.ownList(context, ann)}" }
        toTheList()

        // Ben, added beside her: the usual six, for all that Ann picked here; and among all
        // the emoji, none picked.
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("add-account").performScrollTo().performClick()
        waitFor("the form", hasTestTag("server"))
        signIn("ben$run", "ben-secret-1")
        join()
        open()
        // (What the account keeps comes a moment after the row is there: it stays.)
        Thread.sleep(2000)
        offering(usual, "ben's: the usual ones")
        app.onNode(hasContentDescription(t("More reactions"))).performClick()
        waitFor("the picker with its emoji", hasContentDescription("grinning face"))
        check(app.onAllNodes(hasContentDescription(Emojis.MOST_OFTEN)).fetchSemanticsNodes().isEmpty()) {
            "no emoji picked most often among ben's"
        }
        back()
        waitUntil("the picker gone") { app.onAllNodes(hasContentDescription("grinning face")).fetchSemanticsNodes().isEmpty() }
        check(Emojis.ownList(context, ben).isEmpty()) { "ben's own list here: ${Emojis.ownList(context, ben)}" }

        // A Matrix-only list from Ben's other device, most recent first on the wire
        // and most often first on screen.
        val recent = JSONArray()
            .put(JSONObject().put("emoji", "🐶").put("total", 1))
            .put(JSONObject().put("emoji", "🐱").put("total", 3))
        setRecent(benElsewhere, ben, "m.recent_emoji", recent)
        afterSync(listOf("🐱", "🐶", "👍", "❤️", "😂", "🎉"), "Ben's most frequent reactions from Matrix")
        toTheList()

        // Ann signed out: her list goes with her; Ben is on screen, with his.
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        waitFor("ann among the accounts", hasText(ann))
        app.onNodeWithTag("switch-account").performScrollTo().performClick()
        waitUntil("ann on screen") { (account.stage.value as? Stage.SignedIn)?.client?.userId() == ann }
        waitFor("ann's room", hasText("Glazes"))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        signOutHere()
        waitUntil("ben on screen") { (account.stage.value as? Stage.SignedIn)?.client?.userId() == ben }
        assertEquals(listOf(ben), account.accounts.value)
        waitUntil("ann's own list here, gone") { Emojis.ownList(context, ann).isEmpty() }
    }

    /** From the conversation back to the list of rooms. */
    private fun toTheList() {
        keyboardSettled()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasTestTag("me"))
    }

    /** Joins the room the invitation in the list is to, and waits for its message. */
    private fun join() {
        waitFor("the invitation in the list", hasText("Glazes"))
        app.onNodeWithText("Glazes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the message", hasText("the celadon came out well"))
    }

    /** Opens what can be done with the message, with its reactions one touch away. */
    private fun open() {
        app.onNode(hasText("the celadon came out well")).performTouchInput { longClick() }
        waitFor("the reactions one touch away", hasContentDescription(reactWith, substring = true))
    }

    /** What a reaction one touch away is called before its emoji, in the app's language. */
    private val reactWith = t("React with {key}", "key" to "")

    /** The reactions one touch away, as they stand now, in order. */
    private fun offered(): List<String> =
        app.onAllNodes(hasContentDescription(reactWith, substring = true)).fetchSemanticsNodes().map { node ->
            node.config[SemanticsProperties.ContentDescription].single().removePrefix(reactWith)
        }

    /** Waits until the reactions one touch away are `keys`. */
    private fun offering(keys: List<String>, what: String) {
        try {
            waitUntil("$what: $keys") { offered() == keys }
        } catch (e: AssertionError) {
            throw AssertionError("$what: $keys, not ${offered()}", e)
        }
    }

    /** A change on another device appears the next time the sheet opens after sync. */
    private fun afterSync(keys: List<String>, what: String) {
        var seen = emptyList<String>()
        for (attempt in 1..30) {
            open()
            // Those picked come from the account a moment after the sheet is there.
            Thread.sleep(500)
            seen = offered()
            back()
            if (seen == keys) return
            Thread.sleep(1000)
        }
        throw AssertionError("$what: $keys, not $seen")
    }

    /**
     * Reacts to the message with the emoji of that name, from all of them; first, where
     * [crossFirst], with a search the cross of the picker's search box empties again, which
     * brings all of them back.
     */
    private fun pick(name: String, crossFirst: Boolean = false) {
        open()
        app.onNode(hasContentDescription(t("More reactions"))).performClick()
        waitFor("the picker with its emoji", hasContentDescription("grinning face"))
        if (crossFirst) {
            assertTrue("no cross while the search is empty", app.onAllNodes(hasTestTag("emoji-search-clear")).fetchSemanticsNodes().isEmpty())
            app.onNodeWithTag("emoji-search").performTextReplacement("no emoji is called this")
            waitUntil("nothing found") { app.onAllNodes(hasContentDescription("grinning face")).fetchSemanticsNodes().isEmpty() }
            app.onNodeWithTag("emoji-search-clear").performClick()
            waitFor("all of them again", hasContentDescription("grinning face"))
            waitUntil("the cross gone with the words") { app.onAllNodes(hasTestTag("emoji-search-clear")).fetchSemanticsNodes().isEmpty() }
        }
        app.onNodeWithTag("emoji-search").performTextReplacement(name)
        waitFor("$name, found", hasContentDescription(name))
        app.onNode(hasContentDescription(name)).performClick()
        keyboardSettled() // it was up for the search in the picker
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

    /** Has the account keep `recent` as the emoji picked, as another device would. */
    private fun setRecent(token: String, me: String, type: String, recent: JSONArray) {
        send("PUT", "/_matrix/client/v3/user/${path(me)}/account_data/$type", JSONObject().put("recent_emoji", recent), token)
    }

    /** The emoji picked, each with how often, as the account keeps them at the server, in its order. */
    private fun recent(token: String, me: String, type: String): List<Pair<String, Int>> {
        val kept = JSONObject(send("GET", "/_matrix/client/v3/user/${path(me)}/account_data/$type", "", token))
            .optJSONArray("recent_emoji") ?: return emptyList()
        if (type == "m.recent_emoji") {
            return (0 until kept.length()).map {
                val entry = kept.getJSONObject(it)
                (entry.get("emoji") as String) to (entry.get("total") as Int)
            }
        }
        return (0 until kept.length()).map { kept.getJSONArray(it).let { entry -> entry.getString(0) to entry.getInt(1) } }
    }

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")
}
