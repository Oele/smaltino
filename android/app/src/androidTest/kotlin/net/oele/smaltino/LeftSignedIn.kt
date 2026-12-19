package net.oele.smaltino

import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Not a test but a way to leave the app as a person would: signed in, in a conversation,
 * so that what Android does to an app nobody looks at can be watched from outside. A test
 * cannot show that: while one runs, Android never stops the app or cuts it off.
 *
 * It runs only when asked for, `-e smaltinoLeave 1`, or `-e smaltinoLeave stay` to turn "Stay
 * connected" on as well. The app has to be installed by hand for this (Gradle removes it
 * with everything it kept after a run). The conversation is not encrypted, so that a line
 * of `curl` can speak in it; who to speak as is left in `cache/left.json`:
 *
 *     adb exec-out run-as net.oele.smaltino cat cache/left.json
 */
@RunWith(AndroidJUnit4::class)
class LeftSignedIn : AppTest() {
    @Test
    fun leaveSignedIn() {
        val asked = InstrumentationRegistry.getArguments().getString("smaltinoLeave")
        assumeTrue("asked for with -e smaltinoLeave 1", asked != null)
        val password = "left-secret-1"
        // Whatever an earlier run left it at. (Only the website build can stay connected.)
        val staying = Built.staying
        assumeTrue("staying connected is in this build", asked != "stay" || staying != null)
        staying?.want(instrumentation.targetContext, false)
        val user = register("stay$run", password)
        register("peer$run", password)
        val other = peer("peer$run", password)
        signIn("stay$run", password)
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { other.createRoom("Harbour", listOf(user), false, null) }
        waitFor("the invitation in the list", hasText("Harbour"))
        if (asked == "stay") {
            app.onNodeWithContentDescription(t("Account")).performClick()
            accountTab("settings")
            waitFor("the choice", hasTestTag("stay-on"))
            app.onNodeWithTag("stay-on").performScrollTo().performClick()
            waitUntil("the service") { staying?.running?.value == true }
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the invitation in the list", hasText("Harbour"))
        }
        app.onNodeWithText("Harbour").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        File(instrumentation.targetContext.cacheDir, "left.json").writeText(
            JSONObject().put("room", room).put("peer", "peer$run").put("password", password).put("server", lab).toString(),
        )
    }
}
