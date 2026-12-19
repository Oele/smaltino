package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.UUID
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A link into Matrix from another app or a page (OutsideLinks.kt), handed to the app by
 * Android as it hands any link: a `matrix:` URI, a matrix.to link, the project's own
 * links.smaltino.org (verified for the distributed build alone, so put where Android puts
 * the others here). Given before signing in, it is followed after; a room she is in opens at
 * once, also before the first sync brought it; one she is not in is asked about, with what
 * it is; a person shows who they are; anything else is said to lead nowhere. The settings say
 * how matrix.to's links come to the app. As the web's "a link from outside opens its room,
 * message or person" and iOS's OutsideLinkTests.
 */
@RunWith(AndroidJUnit4::class)
class OutsideLinkTest : AppTest() {
    private val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))

    @Test
    fun linksFromOutsideOpenTheirRoomMessageOrPerson() {
        val vera = register("verao$run", "vera-secret-1")
        val wim = register("wimo$run", "wim-secret-1")
        val server = vera.substringAfter(':')
        val veraToken = token("verao$run", "vera-secret-1")
        val wimToken = token("wimo$run", "wim-secret-1")
        val wheel = publicRoom(veraToken, "Wheel $run", "wheel-o-$run")
        val word = say(veraToken, wheel, "the clay is ready")
        for (n in 1..40) say(veraToken, wheel, "pot $n is thrown")
        publicRoom(wimToken, "Glaze $run", "glaze-o-$run")

        // Given before she signs in: after it, she is in the room, without being asked.
        waitFor("the sign-in form", hasTestTag("server"))
        view("matrix:r/wheel-o-$run:$server")
        signIn("verao$run", "vera-secret-1")
        waitFor("the room the link named", hasText("pot 40 is thrown"))
        waitFor("the room as it goes on", hasTestTag("composer"))
        assertTrue("not asked to join a room she is in", app.onAllNodes(hasText(t("Join this room?"))).fetchSemanticsNodes().isEmpty())

        // A room she is not in, by matrix.to's link: what it is, and the way in.
        view("https://matrix.to/#/%23glaze-o-$run:$server")
        waitFor("the question", hasText(t("Join this room?")))
        waitFor("what the room is", hasText("Glaze $run") and hasAnyAncestor(hasTestTag("room-preview")))
        shot("outside-link-join")
        app.onNodeWithText(t("Join")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasText(t("Join this room?"))).fetchSemanticsNodes().isEmpty() }
        waitFor("the joined room as it goes on", hasTestTag("composer"))
        waitFor("named as it is", hasText("Glaze $run"))

        // A message far back in a room she is in, by its `matrix:` URI: the room opens at it.
        view("matrix:roomid/${wheel.removePrefix("!")}/e/${word.removePrefix("$")}?via=$server&action=join")
        waitFor("the message, marked", hasText("the clay is ready") and linked)

        // The project's own link, as the distributed build is handed it.
        back()
        waitFor("the room list", hasTestTag("search-open"))
        OutsideLinks.waiting.value = "https://links.smaltino.org/#/%23wheel-o-$run:$server"
        waitFor("the room by the project's link", hasTestTag("composer"))
        waitFor("its latest", hasText("pot 40 is thrown"))

        // A person: who they are, and the way to write to them.
        view("matrix:u/${wim.removePrefix("@")}?action=chat")
        waitFor("who the link names", hasTestTag("linked-person"))
        waitFor("their address", hasTestTag("linked-person-id") and hasText(wim))
        shot("outside-link-person")
        app.onNodeWithTag("linked-person-message").performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("linked-person")).fetchSemanticsNodes().isEmpty() }
        waitFor("the conversation of two", hasTestTag("composer"))
        waitFor("named after him", hasText("wimo$run"))
        // Herself: nothing to write.
        view("https://matrix.to/#/$vera")
        waitFor("herself", hasTestTag("linked-person-id") and hasText(vera))
        assertTrue("no way to write to herself", app.onAllNodes(hasTestTag("linked-person-message")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithText(t("Close")).performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("linked-person")).fetchSemanticsNodes().isEmpty() }

        // A `matrix:` URI of a kind that leads nowhere: said, and not handed to another app.
        Intents.init()
        try {
            Intents.intending(hasAction(Intent.ACTION_VIEW)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
            OutsideLinks.waiting.value = "matrix:x/pottery:example.org"
            waitFor("what is said", hasText(t("This link does not lead to a room, a message or a person.")))
            app.onNodeWithText(t("Close")).performClick()
            app.waitForIdle()
            assertTrue("nothing handed on", Intents.getIntents().none { it.action == Intent.ACTION_VIEW })
        } finally {
            Intents.release()
        }
    }

    @Test
    fun androidHandsTheAppMatrixLinksAndMatrixToSAndTheSettingsSayHow() {
        val context = instrumentation.targetContext
        // What Android hands this app, by what its manifest says: `matrix:` and matrix.to's.
        for (link in listOf("matrix:r/pottery:example.org", "matrix:u/ada:example.org", "https://matrix.to/#/%23pottery:example.org")) {
            val view = Intent(Intent.ACTION_VIEW, Uri.parse(link)).addCategory(Intent.CATEGORY_BROWSABLE).setPackage(context.packageName)
            assertEquals("handled here: $link", listOf(MainActivity::class.java.name), context.packageManager.queryIntentActivities(view, 0).map { it.activityInfo.name })
        }
        // And told from the browser coming back from a sign-in.
        assertTrue(OutsideLinks.isOne(Uri.parse("https://links.smaltino.org/#/%23pottery:example.org")))
        assertTrue(!OutsideLinks.isOne(Uri.parse("https://links.smaltino.org/oauth?code=x&state=y")))
        assertTrue(!OutsideLinks.isOne(Uri.parse("${BuildConfig.OAUTH_SCHEME}:/oauth?code=x")))
        assertTrue(!OutsideLinks.isOne(Uri.parse("https://example.org/#/@ada:example.org")))

        register("ulao$run", "ula-secret-1")
        signIn("ulao$run", "ula-secret-1")
        waitFor("the room list", hasTestTag("search-open"))
        app.onNode(hasContentDescription(t("Account"))).performClick()
        accountTab("settings")
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            // Android asks which app opens such a link: nothing to set.
            assertTrue(app.onAllNodes(hasText(t("Matrix links"))).fetchSemanticsNodes().isEmpty())
            return
        }
        // Not allowed yet on a fresh install: what to do, and the way to Android's page for it.
        waitFor("the row", hasTestTag("matrix-links"))
        app.onNodeWithTag("matrix-links").performScrollTo()
        waitFor("what it says", hasText(t("Links to rooms, messages and people open in Smaltino. Those from matrix.to open in the browser until you allow them: in Android's settings for Smaltino, under “Open by default”, turn on “Open supported links” and add matrix.to.")))
        shot("matrix-links-setting")
        Intents.init()
        try {
            Intents.intending(hasAction(Settings.ACTION_APP_OPEN_BY_DEFAULT_SETTINGS))
                .respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
            app.onNodeWithTag("matrix-links-android").performScrollTo().performClick()
            app.waitForIdle()
            val opened = Intents.getIntents().filter { it.action == Settings.ACTION_APP_OPEN_BY_DEFAULT_SETTINGS }
            assertEquals("Android's page for links, once", 1, opened.size)
            assertEquals("package:${context.packageName}", opened.single().dataString)
        } finally {
            Intents.release()
        }
        // Allowed (as the user would in that page), the row says so, once back in front.
        instrumentation.uiAutomation.executeShellCommand("pm set-app-links-user-selection --user cur --package ${context.packageName} true matrix.to").close()
        try {
            startAgain()
            waitFor("the room list again", hasTestTag("search-open"))
            app.onNode(hasContentDescription(t("Account"))).performClick()
            accountTab("settings")
            waitFor("the row, allowed", hasTestTag("matrix-links-allowed"))
            app.onNodeWithTag("matrix-links-allowed").performScrollTo()
            waitFor("what it says", hasText(t("Links to rooms, messages and people open in Smaltino, those from matrix.to too.")))
            assertTrue("no way to Android's page needed", app.onAllNodes(hasTestTag("matrix-links-android")).fetchSemanticsNodes().isEmpty())
        } finally {
            instrumentation.uiAutomation.executeShellCommand("pm set-app-links-user-selection --user cur --package ${context.packageName} false matrix.to").close()
        }
    }

    /** Hands the app `link` as Android hands it one from another app. */
    private fun view(link: String) {
        val context = instrumentation.targetContext
        context.startActivity(
            Intent(Intent.ACTION_VIEW, Uri.parse(link))
                .addCategory(Intent.CATEGORY_BROWSABLE)
                .setPackage(context.packageName)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        app.waitForIdle()
    }

    private fun publicRoom(token: String, name: String, alias: String): String = JSONObject(
        send(
            "POST",
            "/_matrix/client/v3/createRoom",
            JSONObject().put("name", name).put("preset", "public_chat").put("visibility", "public").put("room_alias_name", alias),
            token,
        ),
    ).getString("room_id")

    private fun say(token: String, room: String, text: String): String = JSONObject(
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/${UUID.randomUUID()}",
            JSONObject().put("msgtype", "m.text").put("body", text),
            token,
        ),
    ).getString("event_id")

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
