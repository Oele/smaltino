package net.oele.smaltino

import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.net.URLEncoder

/**
 * A link's preview goes along with the message that has it (MSC4095, the core's bundled.rs):
 * the sender's app gets it once from its own homeserver, as a card above the box that can be
 * taken away, and a reader's app shows what came with the message without asking its server.
 * In an encrypted room the card is offered, and the server asked, only when the sender says so.
 *
 * The lab's servers fetch no pages, so this test reaches its server through the lab proxy
 * (`scripts/lab-proxy.py`), which answers for it and tells what it was asked, as in LinkTest;
 * without it the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class BundledPreviewTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** The proxy's answers for this test's own pages alone (see LinkTest). */
    private val rules = mutableListOf<Int>()

    private fun answer(pages: String, page: JSONObject) {
        val rule = JSONObject().put("action", "answer").put("path", pages).put("json", page)
        rules += JSONObject(post("/_proxy/rules", rule)).getInt("id")
    }

    /** How often a server was asked for a preview of these pages. */
    private fun asked(pages: String) = JSONArray(post("/_proxy/log", JSONObject().put("path", pages))).length()

    /**
     * Previews in encrypted rooms are off, as they start: the setting is the device's, and
     * LinkTest switches it on.
     */
    @Before
    fun sealedPreviewsOff() {
        instrumentation.targetContext.getSharedPreferences("previews", android.content.Context.MODE_PRIVATE)
            .edit().putBoolean("sealed", false).commit()
    }

    @After
    fun forgetAnswers() {
        if (proxy != null) rules.forEach { send("DELETE", "/_proxy/rules/$it", "", null) }
    }

    private fun join(room: String) {
        waitFor("the invitation in the list", hasText(room))
        app.onNodeWithText(room).performClick()
        waitFor("the offer to join", hasText("Accept"))
        app.onNodeWithText("Accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    private fun none(what: String, tag: String) =
        waitUntil(what) { app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty() }

    private fun path(room: String) = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"

    /** The content of the message in `room` that says `body`, as the server keeps it. */
    private fun sent(room: String, token: String, body: String): JSONObject {
        var found: JSONObject? = null
        waitUntil("\"$body\" on the server") {
            val chunk = JSONObject(send("GET", "${path(room)}/messages?dir=b&limit=30", "", token)).getJSONArray("chunk")
            found = (0 until chunk.length()).map { chunk.getJSONObject(it) }
                .firstOrNull { it.optJSONObject("content")?.optString("body") == body }?.getJSONObject("content")
            found != null
        }
        return found!!
    }

    /**
     * In a room the server can read, a link written gets its card above the box by itself,
     * asked of the server once. Taken away, the message goes with the word that none is
     * wanted; kept, the message carries it, under the proposal's name and Beeper's, and its
     * own card shows without the server being asked again.
     */
    @Test
    fun aLinkWrittenGetsACardThatGoesAlongOrIsTakenAway() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])bundled-$run"
        answer(
            pages,
            JSONObject()
                .put("og:title", "Smaltino, sent along")
                .put("og:description", "Potash glass coloured with cobalt oxide.")
                .put("og:site_name", "Glass Notes"),
        )
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        val token = JSONObject(sem.session()).getString("access_token")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val room = runBlocking { sem.createRoom("Open shelf", listOf(rik), false, null) }
        join("Open shelf")

        // Written, the link gets its card, and the server is asked once.
        val first = "no card for https://glass.example.org/bundled-$run/a please"
        app.onNodeWithTag("composer").performTextReplacement(first)
        waitFor("the card above the box", hasTestTag("outgoing-preview"))
        waitFor("the page's title on it", hasText("Smaltino, sent along"))
        waitFor("the site's name, beside the host", hasText("Glass Notes · glass.example.org"))
        shot("outgoing-preview")
        assertEquals("asked once", 1, asked(pages))
        // Taken away: the message says that none is wanted.
        app.onNodeWithTag("remove-preview").performClick()
        none("the card taken away", "outgoing-preview")
        send()
        val bare = sent(room, token, first)
        assertEquals("none wanted: $bare", 0, bare.getJSONArray("m.url_previews").length())
        assertEquals("none wanted, under Beeper's name too: $bare", 0, bare.getJSONArray("com.beeper.linkpreviews").length())
        waitFor("the message", hasText(first))
        Thread.sleep(2000)
        assertTrue("a card under a message that wanted none", app.onAllNodes(hasTestTag("link-card")).fetchSemanticsNodes().isEmpty())

        // Kept: it goes along, and the message's own card is what went.
        val second = "but one for https://glass.example.org/bundled-$run/b"
        app.onNodeWithTag("composer").performTextReplacement(second)
        waitFor("the card above the box", hasTestTag("outgoing-preview"))
        assertEquals("asked for the second link", 2, asked(pages))
        send()
        val content = sent(room, token, second)
        val along = content.getJSONArray("m.url_previews").getJSONObject(0)
        assertEquals("https://glass.example.org/bundled-$run/b", along.getString("matrix:matched_url"))
        assertEquals("Smaltino, sent along", along.getString("og:title"))
        assertEquals("Glass Notes", along.getString("og:site_name"))
        assertEquals(
            "https://glass.example.org/bundled-$run/b",
            content.getJSONArray("com.beeper.linkpreviews").getJSONObject(0).getString("matched_url"),
        )
        waitFor("the message's own card", hasTestTag("link-card"))
        assertEquals("the message's card asked the server nothing", 2, asked(pages))
    }

    /**
     * A preview another app sent along is shown as it came, without asking the server, with
     * the host the link really leads to beside the name the preview gives the site. One of a
     * link the message does not hold is not shown, and nothing is asked about it either.
     */
    @Test
    fun aPreviewSentAlongIsShownWithoutAskingTheServer() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*(kiln\\.example\\.net|bank\\.example\\.org)(/|%2[Ff])bundled-$run"
        val tom = register("tom$run", "tom-secret-1")
        register("una$run", "una-secret-1")
        val una = peer("una$run", "una-secret-1")
        val token = JSONObject(una.session()).getString("access_token")
        signIn("tom$run", "tom-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val room = runBlocking { una.createRoom("Kiln", listOf(tom), false, null) }
        join("Kiln")

        val link = "https://kiln.example.net/bundled-$run"
        val real = "the notes are at $link"
        send(
            "PUT",
            "${path(room)}/send/m.room.message/along-$run",
            JSONObject()
                .put("msgtype", "m.text")
                .put("body", real)
                .put(
                    "m.url_previews",
                    JSONArray().put(
                        JSONObject()
                            .put("matrix:matched_url", link)
                            .put("og:title", "Kiln notes")
                            .put("og:site_name", "Your Bank"),
                    ),
                ),
            token,
        )
        waitFor("the message", hasText(real))
        waitFor("the card that came with it", hasTestTag("link-card"))
        waitFor("its title", hasText("Kiln notes"))
        // Whatever the preview calls the site, the host the link leads to stands beside it.
        waitFor("the link's own host beside the name given", hasText("Your Bank · kiln.example.net"))
        shot("bundled-preview")

        // A preview of a link that is not in the message: no card.
        val words = "nothing to see at https://kiln.example.net/bundled-$run/other"
        send(
            "PUT",
            "${path(room)}/send/m.room.message/false-$run",
            JSONObject()
                .put("msgtype", "m.text")
                .put("body", words)
                .put(
                    "m.url_previews",
                    JSONArray().put(
                        JSONObject()
                            .put("matrix:matched_url", "https://bank.example.org/bundled-$run")
                            .put("og:title", "Sign in to your bank"),
                    ),
                ),
            token,
        )
        waitFor("the second message", hasText(words))
        Thread.sleep(2000)
        assertTrue("a preview of a link the message does not hold", app.onAllNodes(hasText("Sign in to your bank")).fetchSemanticsNodes().isEmpty())
        assertEquals("one card, the first message's", 1, app.onAllNodes(hasTestTag("link-card")).fetchSemanticsNodes().size)
        assertEquals("the server was asked about neither", 0, asked(pages))
    }

    /**
     * In an encrypted room the card is offered, and the server is asked nothing until the
     * user takes the offer: fetching it shows the link to their homeserver.
     */
    @Test
    fun anEncryptedRoomOffersAPreviewAndAsksOnlyWhenTold() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])sealed-$run"
        answer(
            pages,
            JSONObject()
                .put("og:title", "Sealed glass")
                .put("og:site_name", "Glass Notes"),
        )
        val ada = register("ada$run", "ada-secret-1")
        register("bo$run", "bo-secret-1")
        val bo = peer("bo$run", "bo-secret-1")
        signIn("ada$run", "ada-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        runBlocking { bo.createRoom("Locked shelf", listOf(ada), true, null) }
        join("Locked shelf")

        val written = "sealed: https://glass.example.org/sealed-$run"
        app.onNodeWithTag("composer").performTextReplacement(written)
        waitFor("the offer of a preview", hasTestTag("add-preview"))
        waitFor("what it costs", hasText("Your homeserver fetches it, and so learns this link."))
        shot("preview-offer")
        Thread.sleep(2000)
        assertEquals("the server was asked unasked", 0, asked(pages))
        assertTrue("a card unasked", app.onAllNodes(hasTestTag("outgoing-preview")).fetchSemanticsNodes().isEmpty())

        app.onNodeWithTag("add-preview").performClick()
        waitFor("the card above the box", hasTestTag("outgoing-preview"))
        waitFor("the page's title on it", hasText("Sealed glass"))
        assertEquals("asked once, when told", 1, asked(pages))
        send()
        waitFor("the message", hasText(written))
        waitFor("the message's own card, which went along", hasTestTag("link-card"))
        assertEquals("the message's card asked the server nothing", 1, asked(pages))
    }
}
