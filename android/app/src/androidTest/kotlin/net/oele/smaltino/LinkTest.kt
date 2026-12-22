package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipboardManager
import android.content.Intent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.After
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A link in a message is shown with what its page says of itself, which the homeserver
 * fetches; in an encrypted room only once the user has switched that on.
 *
 * The lab's servers fetch no pages, so this test reaches its server through the lab proxy
 * (`scripts/lab-proxy.py`), which answers for it and tells what it was asked.
 * `scripts/test-android.sh` starts one and names it in `smaltinoProxy`; without it the test
 * is skipped.
 */
@RunWith(AndroidJUnit4::class)
class LinkTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /**
     * The proxy answers for a test's own pages alone (`pages`, searched for in the request's
     * path), and the test counts the requests for those alone: of two rules that match, the
     * proxy applies the one added first, and SteadyTest and ConversationLookTest answer for
     * pages of their own, which may be asked for through the same proxy at the same time.
     */
    private val rules = mutableListOf<Int>()

    private fun answer(pages: String, page: JSONObject) {
        val rule = JSONObject().put("action", "answer").put("path", pages).put("json", page)
        rules += JSONObject(post("/_proxy/rules", rule)).getInt("id")
    }

    /** How often the server was asked for a preview of these pages. */
    private fun asked(pages: String) = JSONArray(post("/_proxy/log", JSONObject().put("path", pages))).length()

    /** Each test's answers go with it, and no other test's. */
    @After
    fun forgetAnswers() {
        if (proxy != null) rules.forEach { send("DELETE", "/_proxy/rules/$it", "", null) }
    }

    private fun join(room: String) {
        waitFor("the invitation in the list", hasText(room))
        app.onNodeWithText(room).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    private fun say(words: String) {
        app.onNodeWithTag("composer").performTextReplacement(words)
        send()
    }

    /** A long menu leaves the conversation in sight until its handle is dragged up. */
    @Test
    fun severalLinksCanBeCopiedFromAResizableSheet() {
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        runBlocking { sem.createRoom("Links", listOf(rik), true, null) }
        join("Links")
        val links = (1..4).map { "https://glass.example.org/$it" }
        val text = links.joinToString(" ")
        say(text)
        waitFor("the links", hasText(text))
        app.onNode(hasText(text)).performTouchInput { longClick() }
        val last = t("Copy link: {link}", "link" to "glass.example.org/4")
        waitFor("the fourth link", hasText(last))
        val window = app.activity.window.decorView.height.toFloat()
        val list = SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange) and hasAnyDescendant(hasText(last))
        // On very tall screens all rows can fit below halfway without a second stop.
        if (app.onNode(list).fetchSemanticsNode().size.height > window / 2) resizeLinkActions(window)
        expandSheet()
        app.onNodeWithText(last).performScrollTo().performClick()
        instrumentation.runOnMainSync {
            val clipboard = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
            assertEquals(links.last(), clipboard.primaryClip?.getItemAt(0)?.text?.toString())
        }
    }

    private fun resizeLinkActions(window: Float) {
        val handle = SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss)
        val smaller = app.onNode(handle and SemanticsMatcher.keyIsDefined(SemanticsActions.Expand))
        val larger = app.onNode(handle and SemanticsMatcher.keyIsDefined(SemanticsActions.Collapse))
        val opening = smaller.fetchSemanticsNode().boundsInWindow.top
        assertEquals("actions open halfway up", window / 2, opening, window * 0.06f)
        shot("link-actions")

        smaller.performTouchInput { swipe(center, center - Offset(0f, window * 0.35f), durationMillis = 600) }
        val raised = larger.fetchSemanticsNode().boundsInWindow.top
        assertTrue("the handle moved up from $opening to $raised", raised < opening)
        shot("link-actions-expanded")

        larger.performTouchInput { swipe(center, center + Offset(0f, opening - raised), durationMillis = 600) }
        assertEquals("the handle returns to its first height", opening, smaller.fetchSemanticsNode().boundsInWindow.top, 2f)
    }

    @Test
    fun aLinkGetsAPreviewInAnEncryptedRoomOnlyWhenSwitchedOn() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])(smaltino|cobalt)(&|$)"
        answer(
            pages,
            JSONObject()
                .put("og:title", "Smaltino, the pigment")
                .put("og:description", "Potash glass coloured with cobalt oxide.")
                .put("og:site_name", "Glass Notes"),
        )
        val before = asked(pages)
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        rules += previewsSaid(null)

        // A room the server can read: the link gets its preview.
        runBlocking { sem.createRoom("Open shelf", listOf(rik), false, null) }
        join("Open shelf")
        val address = "https://glass.example.org/smaltino"
        val written = "it is all on $address, have a look"
        say(written)
        waitFor("the preview of the page", hasTestTag("link-card"))
        waitFor("the page's title", hasText("Smaltino, the pigment"))
        waitFor("the site's name, beside the host the link leads to", hasText("Glass Notes · glass.example.org"))
        shot("link")
        assertEquals("asked once", before + 1, asked(pages))

        // A tap on the address opens it. Holding the same spot offers the message's actions.
        val message = app.onNode(hasText(written), useUnmergedTree = true)
        val laidOut = mutableListOf<TextLayoutResult>()
        message.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laidOut)
        val onTheLink = laidOut.first().getBoundingBox(written.indexOf("glass")).center
        Intents.init()
        try {
            Intents.intending(hasAction(Intent.ACTION_VIEW))
                .respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
            message.performTouchInput { longClick(onTheLink) }
            waitFor("the offer to copy the link", hasText(t("Copy link")))
            assertTrue("holding the link opened it", Intents.getIntents().none { it.action == Intent.ACTION_VIEW })
            expandSheet()
            app.onNodeWithText(t("Copy link")).performScrollTo().performClick()
            var copied: String? = null
            instrumentation.runOnMainSync {
                val clipboard = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
                copied = clipboard.primaryClip?.getItemAt(0)?.text?.toString()
            }
            assertEquals(address, copied)

            message.performTouchInput { click(onTheLink) }
            app.waitForIdle()
            val opened = Intents.getIntents().filter { it.action == Intent.ACTION_VIEW }.map { it.dataString }
            assertEquals("tapping the address opens it once", listOf(address), opened)
        } finally {
            Intents.release()
        }
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()

        // An encrypted room: no preview, and the server is not asked.
        runBlocking { sem.createRoom("Locked shelf", listOf(rik), true, null) }
        join("Locked shelf")
        say("and more on https://glass.example.org/cobalt")
        waitFor("the message", hasText("and more on https://glass.example.org/cobalt"))
        Thread.sleep(2000)
        assertEquals("a link from an encrypted room was shown to the server", before + 1, asked(pages))
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()

        // Switched on by the user, the encrypted room gets previews too.
        app.onNode(hasContentDescription(t("Account"))).performClick()
        accountTab("settings")
        waitFor("the switch", hasTestTag("previews-on"))
        shot("account")
        app.onNodeWithTag("previews-on").performScrollTo().performClick()
        waitFor("the switch, turned", hasTestTag("previews-off"))
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        app.onNodeWithText("Locked shelf").performClick()
        waitFor("the preview of the page", hasTestTag("link-card"))
        assertEquals("asked for the second link", before + 2, asked(pages))
        // As it was, for whatever runs next.
        app.onNode(hasContentDescription(t("Back to rooms"))).performClick()
        app.onNode(hasContentDescription(t("Account"))).performClick()
        accountTab("settings")
        waitFor("the switch, as it was turned", hasTestTag("previews-off"))
        app.onNodeWithTag("previews-off").performScrollTo().performClick()
    }

    /**
     * A preview is of the link the message shows (its formatted words), and says the host
     * that link leads to beside the name the page gives itself. It was of the first address
     * in the message's plain words, which the formatted ones need not show, and named only
     * as the page names itself: words that showed one bank's address, linked to another
     * site, came with a card of the first bank's, or one that called itself so.
     */
    @Test
    fun aPreviewIsOfTheLinkShownAndSaysWhereItLeads() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        // Both addresses in the message: a preview asked for the wrong one is answered and
        // counted too, and so shows as such.
        val pages = "/media/preview_url.*(bank\\.example\\.org|elsewhere\\.example\\.net)"
        answer(
            pages,
            JSONObject()
                .put("og:title", "Sign in to your bank")
                .put("og:site_name", "Your Bank"),
        )
        val since = JSONArray(post("/_proxy/log", JSONObject().put("path", pages))).let { if (it.length() == 0) 0 else it.getJSONObject(it.length() - 1).getInt("id") }
        val tom = register("tom$run", "tom-secret-1")
        register("una$run", "una-secret-1")
        val una = peer("una$run", "una-secret-1")
        signIn("tom$run", "tom-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        rules += previewsSaid(null)
        val room = runBlocking { una.createRoom("Counter", listOf(tom), false, null) }
        join("Counter")
        // Plain words that name the bank; formatted ones whose link leads elsewhere.
        val content = JSONObject()
            .put("msgtype", "m.text")
            .put("body", "log in at https://bank.example.org/login today")
            .put("format", "org.matrix.custom.html")
            .put("formatted_body", "log in at <a href=\"https://elsewhere.example.net/login\">your bank</a> today")
        val token = JSONObject(una.session()).getString("access_token")
        send("PUT", "/_matrix/client/v3/rooms/${java.net.URLEncoder.encode(room, "UTF-8")}/send/m.room.message/link-$run", content, token)
        waitFor("the message", hasText("log in at your bank today", substring = true))
        waitFor("the preview", hasTestTag("link-card"))
        waitFor("the page's name for itself, beside where it leads", hasText("Your Bank · elsewhere.example.net"))
        val asked = JSONArray(post("/_proxy/log", JSONObject().put("path", pages).put("since", since)))
        val of = (0 until asked.length()).map { asked.getJSONObject(it).getString("path") }
        assertTrue("asked for the link shown, not the address in the plain words: $of", of.isNotEmpty() && of.all { "elsewhere.example.net" in it })
    }
}
