package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.ShowMedia
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.ByteArrayOutputStream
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

    /** As [answer], with an error of the server's own instead: no preview to be had. */
    private fun fail(pages: String): Int {
        val rule = JSONObject().put("action", "answer").put("path", pages).put("status", 500)
            .put("json", JSONObject().put("errcode", "M_UNKNOWN").put("error", "lab proxy"))
        return JSONObject(post("/_proxy/rules", rule)).getInt("id").also { rules += it }
    }

    /** A small picture to stand for a page's own: a square of cobalt blue (as ConversationLookTest's). */
    private fun cobalt(): ByteArray = square(Color.rgb(0, 71, 171))

    /** Another page's picture: a square of ochre. */
    private fun ochre(): ByteArray = square(Color.rgb(204, 119, 34))

    private fun square(color: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(color) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** How many such are on the screen, merged into their parent or not. */
    private fun count(matcher: SemanticsMatcher) = app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().size

    /** In the card under a message whose preview has this title. */
    private fun onCard(title: String) = hasAnyAncestor(hasTestTag("link-card") and hasAnyDescendant(hasText(title)))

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
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    private fun none(what: String, tag: String) =
        waitUntil(what) { app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty() }

    /**
     * Fails if something tagged `tag` shows within a few seconds: the test's clock is moved on
     * as the time goes (as `waitUntil` does), so that the box's moment of standing still before
     * it asks for a preview passes, and the seconds leave time for an answer of the server's,
     * had it been asked.
     */
    private fun neverShows(what: String, tag: String) {
        val until = System.currentTimeMillis() + 3000
        while (System.currentTimeMillis() < until) {
            app.mainClock.advanceTimeBy(250)
            assertTrue(what, app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty())
            Thread.sleep(200)
        }
    }

    private fun path(room: String) = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"

    /** What the latest correction in `room` that makes a message say `body` made it, as the server keeps it. */
    private fun corrected(room: String, token: String, body: String): JSONObject {
        var found: JSONObject? = null
        waitUntil("the correction to \"$body\" on the server") {
            val chunk = JSONObject(send("GET", "${path(room)}/messages?dir=b&limit=30", "", token)).getJSONArray("chunk")
            found = (0 until chunk.length()).map { chunk.getJSONObject(it) }
                .mapNotNull { it.optJSONObject("content")?.optJSONObject("m.new_content") }
                .firstOrNull { it.optString("body") == body }
            found != null
        }
        return found!!
    }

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
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        rules += previewsSaid(null)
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
     * link the message does not hold is not shown, and nothing is asked about it either. Its
     * picture, from someone else, waits where the account hides pictures; asked for, it is one
     * of the account's list of pictures asked for, by where it is kept, as on the web and iOS:
     * it shows on every card that has it (the same link sent again), another card's picture
     * still waits, and so it stays when the conversation is left and opened again.
     */
    @Test
    fun aPreviewSentAlongIsShownWithoutAskingTheServer() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*(kiln\\.example\\.net|bank\\.example\\.org)(/|%2[Ff])bundled-$run"
        val tom = register("tom$run", "tom-secret-1")
        register("una$run", "una-secret-1")
        val una = peer("una$run", "una-secret-1")
        val token = JSONObject(una.session()).getString("access_token")
        val picture = runBlocking { una.uploadForPack("picture", cobalt()).url }
        val other = runBlocking { una.uploadForPack("picture", ochre()).url }
        // Tom's account shows no pictures by themselves: the one sent along waits too.
        runBlocking { peer("tom$run", "tom-secret-1").setMediaShown(ShowMedia.NEVER) }
        signInAnotherDevice("tom$run", "tom-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        rules += previewsSaid(null)
        val room = runBlocking { una.createRoom("Kiln", listOf(tom), false, null) }
        join("Kiln")

        val link = "https://kiln.example.net/bundled-$run"
        val real = "the notes are at $link"
        val again = "once more: $link"
        val shelf = "https://kiln.example.net/bundled-$run/shelf"
        val shelfWords = "the shelf: $shelf"
        fun along(id: String, words: String, preview: JSONObject) = send(
            "PUT",
            "${path(room)}/send/m.room.message/$id-$run",
            JSONObject().put("msgtype", "m.text").put("body", words).put("m.url_previews", JSONArray().put(preview)),
            token,
        )
        val notes = { JSONObject().put("matrix:matched_url", link).put("og:title", "Kiln notes").put("og:site_name", "Your Bank").put("og:image", picture) }
        along("along", real, notes())
        along("again", again, notes())
        along("shelf", shelfWords, JSONObject().put("matrix:matched_url", shelf).put("og:title", "The shelf").put("og:image", other))
        waitFor("the message", hasText(real))
        waitFor("the same link once more", hasText(again))
        waitFor("the shelf's message", hasText(shelfWords))
        waitUntil("the three cards that came with them") { app.onAllNodes(hasTestTag("link-card")).fetchSemanticsNodes().size == 3 }
        waitFor("its title", hasText("Kiln notes"))
        // Whatever the preview calls the site, the host the link leads to stands beside it.
        waitFor("the link's own host beside the name given", hasText("Your Bank · kiln.example.net"))
        // Their pictures, from someone else, wait as other pictures do.
        waitUntil("the pictures, waiting") { count(hasTestTag("link-picture-hidden")) == 3 }
        assertEquals("a picture shown that the account hides", 0, count(hasTestTag("link-picture")))
        shot("bundled-preview")
        // Asked for on one card, the picture shows on both cards that have it; the shelf's waits.
        app.onAllNodes(hasTestTag("link-picture-hidden") and onCard("Kiln notes"), useUnmergedTree = true)[0].performClick()
        waitUntil("the picture, asked for, on both cards") { count(hasTestTag("link-picture") and onCard("Kiln notes")) == 2 }
        assertEquals("the picture asked for, still waiting", 0, count(hasTestTag("link-picture-hidden") and onCard("Kiln notes")))
        assertEquals("the shelf's picture, waiting", 1, count(hasTestTag("link-picture-hidden") and onCard("The shelf")))
        // Kept while the app runs: the conversation left and opened again, the same.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("Account")))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitUntil("the picture asked for, still on both cards") { count(hasTestTag("link-picture") and onCard("Kiln notes")) == 2 }
        assertEquals("the picture asked for, waiting again", 0, count(hasTestTag("link-picture-hidden") and onCard("Kiln notes")))
        assertEquals("the shelf's picture, still waiting", 1, count(hasTestTag("link-picture-hidden") and onCard("The shelf")))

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
        assertEquals("three cards, of the messages that hold their links", 3, app.onAllNodes(hasTestTag("link-card")).fetchSemanticsNodes().size)
        assertEquals("the server was asked about neither", 0, asked(pages))
    }

    /**
     * A link in something its writer hid (a spoiler) is hidden as its words are: what can be
     * done with the message does not name it, there is no card of its page, also none that was
     * sent along, and the server is not asked about it. All of that once the reader opens what
     * hides it. A link in sight beside it is offered and has its card. As on the web and iOS.
     */
    @Test
    fun aLinkThatAMessageHidesHasNoCardUntilItIsOpened() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val at = { name: String -> "https://glass.example.org/covered-$run/$name" }
        val pages = { name: String -> "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])covered-$run(/|%2[Ff])$name" }
        for (name in listOf("alone", "seen", "beside", "along")) answer(pages(name), JSONObject().put("og:title", "Page of $name"))
        val eva = register("eva$run", "eva-secret-1")
        register("finn$run", "finn-secret-1")
        val finn = peer("finn$run", "finn-secret-1")
        val token = JSONObject(finn.session()).getString("access_token")
        signIn("eva$run", "eva-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        rules += previewsSaid(null)
        val room = runBlocking { finn.createRoom("Covers $run", listOf(eva), false, null) }
        join("Covers $run")
        fun say(id: String, body: String, html: String, preview: JSONObject? = null) {
            val content = JSONObject().put("msgtype", "m.text").put("body", body).put("format", "org.matrix.custom.html").put("formatted_body", html)
            if (preview != null) content.put("m.url_previews", JSONArray().put(preview))
            send("PUT", "${path(room)}/send/m.room.message/$id-$run", content, token)
        }
        say("alone", "alone: ${at("alone")}", "alone: <span data-mx-spoiler=\"why\">${at("alone")}</span>")
        say(
            "beside",
            "both: ${at("beside")} and ${at("seen")}",
            "both: <span data-mx-spoiler><a href=\"${at("beside")}\">this</a></span> and <a href=\"${at("seen")}\">that</a>",
        )
        say(
            "along",
            "along: ${at("along")}",
            "along: <span data-mx-spoiler><a href=\"${at("along")}\">there</a></span>",
            JSONObject().put("matrix:matched_url", at("along")).put("og:title", "Came along"),
        )
        val message = { words: String -> hasText(words, substring = true) and SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick) }
        waitFor("the last message", message("along: "))
        // Every fault there is, not only the first.
        val wrong = mutableListOf<String>()
        fun same(what: String, expected: Any, found: Any) {
            if (expected != found) wrong += "$what: $found, not $expected"
        }
        fun titles() = listOf("alone", "seen", "beside", "along").filter { count(hasText("Page of $it")) > 0 } +
            listOf("Came along").filter { count(hasText(it)) > 0 }
        /** How many links the list of what can be done with a message offers. */
        fun offered(words: String): Int {
            app.onNode(message(words)).performTouchInput { longClick() }
            waitFor("what can be done with $words", hasText(t("Copy text")))
            app.waitForIdle()
            val (before, after) = t("Copy link: {link}").split("{link}")
            val many = SemanticsMatcher("a link of several") { node ->
                node.config.getOrNull(SemanticsProperties.Text).orEmpty().any { it.text.startsWith(before) && it.text.endsWith(after) && "glass" in it.text }
            }
            val found = count(hasText(t("Copy link"))) + count(many)
            // (Copying puts the list away.)
            app.onNodeWithText(t("Copy text")).performClick()
            waitUntil("the list gone") { count(hasText(t("Copy text"))) == 0 }
            return found
        }
        fun open(words: String) {
            val action = app.onNode(message(words)).fetchSemanticsNode().config[SemanticsActions.CustomActions].single { it.label == t("Show hidden text") }
            app.runOnUiThread { action.action() }
        }

        waitFor("the card of the link in sight", hasText("Page of seen"))
        Thread.sleep(2000)
        app.waitForIdle()
        shot("hidden-links-covered")
        same("the cards while all is covered", listOf("seen"), titles())
        for (name in listOf("alone", "beside", "along")) same("the server asked about $name", 0, asked(pages(name)))
        same("why it is hidden", true, count(hasText("alone: (why) ", substring = true)) > 0)
        same("the links offered of the one alone", 0, offered("alone: "))
        same("the links offered of the two", 1, offered("both: "))
        same("the links offered of the one with a card sent along", 0, offered("along: "))
        assertEquals("what is told of what is hidden", emptyList<String>(), wrong)

        open("alone: ")
        waitFor("the card of the one alone, opened", hasText("Page of alone"))
        assertEquals("the links offered then", 1, offered("alone: "))
        open("along: ")
        waitFor("the card sent along, opened", hasText("Came along"))
        assertEquals("the links offered then", 1, offered("along: "))
        assertEquals("the server asked about the one with a card", 0, asked(pages("along")))
        open("both: ")
        waitFor("the card of the first of the two, opened", hasText("Page of beside"))
        assertEquals("the links offered then", 2, offered("both: "))
        shot("hidden-links-opened")
    }

    /**
     * A correction that keeps the link keeps the card its message had, picture and all,
     * without the server being asked again; one that changes it gets the new link's, fetched
     * for it. A preview that could not be had says so above the box, and is had when tried
     * again.
     */
    @Test
    fun aCorrectionKeepsItsCardOrGetsTheNewLinksAndAFailedOneIsTriedAgain() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])edit-$run"
        val rik = register("rik$run", "rik-secret-1")
        register("sem$run", "sem-secret-1")
        val sem = peer("sem$run", "sem-secret-1")
        val token = JSONObject(sem.session()).getString("access_token")
        val picture = runBlocking { sem.uploadForPack("picture", cobalt()).url }
        answer("$pages(/|%2[Ff])first", JSONObject().put("og:title", "The first page").put("og:image", picture))
        answer("$pages(/|%2[Ff])second", JSONObject().put("og:title", "The second page"))
        val broken = fail("$pages(/|%2[Ff])broken")
        signIn("rik$run", "rik-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        rules += previewsSaid(null)
        val room = runBlocking { sem.createRoom("Mended shelf", listOf(rik), false, null) }
        join("Mended shelf")
        val inTheBox = hasAnyAncestor(hasTestTag("outgoing-preview"))

        val first = "https://glass.example.org/edit-$run/first"
        val said = "the first: $first"
        app.onNodeWithTag("composer").performTextReplacement(said)
        waitFor("the card above the box", hasText("The first page") and inTheBox)
        send()
        waitFor("the message's own card", hasTestTag("link-card"))
        val image = sent(room, token, said).getJSONArray("m.url_previews").getJSONObject(0).getString("og:image")
        assertEquals("asked once", 1, asked(pages))

        // Corrected with the same link: the box has the message's card, and so has the
        // correction, as it was.
        app.onNode(hasText(said)).performTouchInput { longClick() }
        waitFor("what can be done with one's own message", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the message's card in the box", hasText("The first page") and inTheBox)
        val again = "the first, again: $first"
        app.onNodeWithTag("composer").performTextReplacement(again)
        Thread.sleep(1500)
        waitFor("the card still in the box", hasText("The first page") and inTheBox)
        shot("edit-preview")
        app.onNodeWithContentDescription(t("Save")).performClick()
        val kept = corrected(room, token, again).getJSONArray("m.url_previews").getJSONObject(0)
        assertEquals("The first page", kept.getString("og:title"))
        assertEquals("the picture as it was", image, kept.getString("og:image"))
        waitFor("the corrected message", hasText(again))
        waitFor("its card", hasText("The first page") and hasTestTag("link-card"))
        assertEquals("not asked again", 1, asked(pages))

        // Corrected to another link: that one's own card, fetched for it.
        app.onNode(hasText(again)).performTouchInput { longClick() }
        waitFor("what can be done with one's own message", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the message's card in the box", hasText("The first page") and inTheBox)
        val second = "https://glass.example.org/edit-$run/second"
        val now = "now the second: $second"
        app.onNodeWithTag("composer").performTextReplacement(now)
        waitFor("the new link's card in the box", hasText("The second page") and inTheBox)
        app.onNodeWithContentDescription(t("Save")).performClick()
        val renewed = corrected(room, token, now).getJSONArray("m.url_previews").getJSONObject(0)
        assertEquals("The second page", renewed.getString("og:title"))
        assertEquals(second, renewed.getString("matrix:matched_url"))
        waitFor("the corrected message", hasText(now))
        waitFor("its new card", hasText("The second page") and hasTestTag("link-card"))
        waitUntil("the first card gone") { app.onAllNodes(hasText("The first page")).fetchSemanticsNodes().isEmpty() }
        assertEquals("asked for the second link", 2, asked(pages))

        // One that could not be had says so, and is had when tried again.
        app.onNodeWithTag("composer").performTextReplacement("this one: https://glass.example.org/edit-$run/broken")
        waitFor("the word that none could be had", hasTestTag("preview-failed"))
        waitFor("what it says", hasText(t("Could not get a preview.")))
        shot("preview-failed")
        // (The core tries a failed request a few times before it gives up: counted from here.)
        val failedAsks = asked(pages)
        assertTrue("the broken page was asked for", failedAsks > 2)
        Thread.sleep(1500)
        assertEquals("not asked again by itself", failedAsks, asked(pages))
        send("DELETE", "/_proxy/rules/$broken", "", null)
        rules -= broken
        answer("$pages(/|%2[Ff])broken", JSONObject().put("og:title", "The mended page"))
        app.onNode(hasText(t("Try again")) and hasAnyAncestor(hasTestTag("preview-failed"))).performClick()
        waitFor("the card, had after all", hasText("The mended page") and inTheBox)
        none("the word gone", "preview-failed")
        assertEquals("asked again when told, once", failedAsks + 1, asked(pages))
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
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Whatever the server says of previews: the lab Synapse says it makes none.
        rules += previewsSaid(null)
        runBlocking { bo.createRoom("Locked shelf", listOf(ada), true, null) }
        join("Locked shelf")

        val written = "sealed: https://glass.example.org/sealed-$run"
        app.onNodeWithTag("composer").performTextReplacement(written)
        waitFor("the offer of a preview", hasTestTag("add-preview"))
        waitFor("what it costs", hasText(t("Your homeserver fetches it, and so learns this link.")))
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

    /**
     * A homeserver that says it makes no previews of links (`m.preview_url`, Matrix 1.20) is
     * asked for none, and the box offers none: in a room it can read no card comes and none is
     * said to have failed, and in an encrypted room there is no offer. A preview that came along
     * with someone else's message still shows. (Where the server says nothing of previews the
     * box offers one, as [anEncryptedRoomOffersAPreviewAndAsksOnlyWhenTold] shows.)
     */
    @Test
    fun whereTheServerMakesNoPreviewsNoneIsAskedForOrOffered() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val pages = "/media/preview_url.*glass\\.example\\.org(/|%2[Ff])unmade-$run"
        answer(pages, JSONObject().put("og:title", "Asked all the same"))
        val ada = register("ada$run", "ada-secret-1")
        register("bo$run", "bo-secret-1")
        val bo = peer("bo$run", "bo-secret-1")
        val token = JSONObject(bo.session()).getString("access_token")
        signIn("ada$run", "ada-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        rules += previewsSaid(false)
        val room = runBlocking { bo.createRoom("Open shelf", listOf(ada), false, null) }
        runBlocking { bo.createRoom("Locked shelf", listOf(ada), true, null) }
        // Bo's app sent this one's preview along, from his own server.
        val along = "https://glass.example.org/unmade-$run/along"
        send(
            "PUT",
            "${path(room)}/send/m.room.message/along-$run",
            JSONObject().put("msgtype", "m.text").put("body", "along: $along")
                .put("m.url_previews", JSONArray().put(JSONObject().put("matrix:matched_url", along).put("og:title", "Came along"))),
            token,
        )
        val bare = "bare: https://glass.example.org/unmade-$run/bare"
        send("PUT", "${path(room)}/send/m.room.message/bare-$run", JSONObject().put("msgtype", "m.text").put("body", bare), token)
        join("Open shelf")
        waitFor("the preview that came along", hasText("Came along"))
        waitFor("the message without one", hasText(bare))

        // Written in a room the server can read: no card comes, and none is said to have failed.
        val written = "see https://glass.example.org/unmade-$run/open"
        app.onNodeWithTag("composer").performTextReplacement(written)
        neverShows("said to have failed", "preview-failed")
        assertTrue("a card above the box", app.onAllNodes(hasTestTag("outgoing-preview")).fetchSemanticsNodes().isEmpty())
        send()
        waitFor("the message sent", hasText(written))
        Thread.sleep(1500)
        assertEquals("one card, the one that came along", 1, app.onAllNodes(hasTestTag("link-card")).fetchSemanticsNodes().size)

        // Written in an encrypted room: no offer.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        join("Locked shelf")
        app.onNodeWithTag("composer").performTextReplacement("sealed: https://glass.example.org/unmade-$run/sealed")
        neverShows("a preview offered", "add-preview")
        assertTrue("said to have failed", app.onAllNodes(hasTestTag("preview-failed")).fetchSemanticsNodes().isEmpty())
        shot("no-preview-offer")
        assertEquals("the server was asked for a preview", 0, asked(pages))
    }
}
