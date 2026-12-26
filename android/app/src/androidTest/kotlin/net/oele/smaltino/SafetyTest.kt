package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeFalse
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What both app stores ask of an app where people write to each other, as the web's and
 * iOS's tests have it: in Google Play's build, the community rules agreed to once per account
 * before the rooms (the website build does not ask, as the web app does not: run with
 * SMALTINO_ANDROID_FLAVOR=play for those, scripts/test-android.sh); in both, where to write and
 * where help is, and the rules, under About; and the server's room directory without the rooms
 * marked as for adults unless asked. (Reporting messages, people and rooms, and ignoring
 * people: RoomsTest, PersonMenuTest, ConversationLookTest.)
 */
@RunWith(AndroidJUnit4::class)
class SafetyTest : AppTest() {
    /** Google Play's build, which asks for the community rules (Distribution.kt's `asksRules`). */
    private val storeBuild = Built.name == "play"

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password").put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    private fun accountData(userId: String, token: String, type: String): JSONObject =
        JSONObject(send("GET", "/_matrix/client/v3/user/${path(userId)}/account_data/$type", JSONObject(), token))

    private fun none(tag: String) = app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty()

    /** Google Play's build: after the first sign-in, before the rooms; agreed, kept with the account and not asked again. */
    @Test
    fun theCommunityRulesComeOncePerAccountBeforeTheRooms() {
        assumeTrue("only Google Play's build asks for the community rules", storeBuild)
        val name = "ann$run"
        val ann = register(name, "ann-secret-1", agreed = false)
        signIn(name, "ann-secret-1")
        waitFor("the community rules", hasTestTag("community-rules"))
        for (words in listOf(
            t("Community rules"),
            t("Be kind"),
            "•  " + t("Smaltino has no tolerance for objectionable content or abusive users."),
            "•  " + t("You can report messages, people and rooms, and ignore people: you then no longer see what they write."),
            "•  " + t("Reports go to the moderators of your server, who decide what to do."),
            t("Read the full community rules"),
        )) {
            waitFor(words, hasText(words))
        }
        assertTrue("no rooms before the rules are agreed to", none("me"))
        shot("community-rules")
        app.onNodeWithTag("rules-agree").performClick()
        waitFor("the rooms", hasTestTag("me"))
        assertEquals(1, accountData(ann, token(name, "ann-secret-1"), "net.oele.smaltino.rules").getInt("version"))
        // Not asked again after a new start.
        startAgain()
        waitFor("the rooms again", hasTestTag("me"))
        assertTrue("the rules not asked again", none("community-rules"))
    }

    /** Google Play's build, not agreed to: the way back is signing out, asked first, to the form. */
    @Test
    fun theCommunityRulesCanBeLeftBySigningOut() {
        assumeTrue("only Google Play's build asks for the community rules", storeBuild)
        val name = "bea$run"
        val bea = register(name, "bea-secret-1", agreed = false)
        signIn(name, "bea-secret-1")
        waitFor("the community rules", hasTestTag("community-rules"))
        app.onNodeWithTag("rules-sign-out").performClick()
        waitFor("the question", hasTestTag("rules-sign-out-question"))
        waitFor("of which account", hasText(t("You are signing out of {account} on this device.", "account" to bea)))
        app.onNodeWithTag("rules-sign-out-confirm").performClick()
        waitFor("the sign-in form", hasTestTag("server"))
        assertTrue("no rooms", none("me"))
    }

    /**
     * The website build does not ask for the community rules: an account that never agreed to
     * them goes to the rooms at once, after a new start too, and nothing is written to its
     * data; the rules are still under About.
     */
    @Test
    fun theWebsiteBuildDoesNotAskForTheCommunityRules() {
        assumeFalse("Google Play's build asks for the community rules", storeBuild)
        assertFalse("the website build asks for no rules", Built.asksRules)
        val name = "fay$run"
        val fay = register(name, "fay-secret-1", agreed = false)
        signIn(name, "fay-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        assertTrue("no community rules before the rooms", none("community-rules"))
        startAgain()
        waitFor("the rooms again", hasTestTag("me"))
        assertTrue("no community rules after a new start", none("community-rules"))
        val token = token(name, "fay-secret-1")
        val kept = runCatching { accountData(fay, token, RULES_TYPE) }
        assertTrue("nothing agreed in the account's data: $kept", kept.exceptionOrNull()?.message.orEmpty().contains(" 404"))
        app.onNodeWithTag("me").performClick()
        waitFor("the account's tabs", hasTestTag("tab-profile"))
        app.onNodeWithTag("tab-profile").performClick()
        app.onNodeWithTag("about-rules").performScrollTo()
        waitFor("the rules under About", hasTestTag("about-rules") and hasText(t("Community rules")) and hasText("smaltino.org/terms"))
    }

    /** The preview and the clipboard contain only the version and the core's bounded list of sync transitions. */
    @Test
    fun reportingAProblemCopiesOnlyThePreview() {
        val name = "log$run"
        register(name, "log-secret-1")
        signIn(name, "log-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("about-report").performScrollTo()
        waitFor("the way to report", hasTestTag("about-report") and hasText(t("Report a problem")))
        shot("diagnostic-entry")

        val clipboard = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)!!
        fun copied(): String? {
            var value: String? = null
            instrumentation.runOnMainSync { value = clipboard.primaryClip?.getItemAt(0)?.text?.toString() }
            return value
        }
        instrumentation.runOnMainSync { clipboard.setPrimaryClip(ClipData.newPlainText("test", "before")) }
        fun open(): String {
            app.onNodeWithTag("about-report").performClick()
            waitFor("what is included", hasText(t("Only the app version and recent sync status changes are included. Nothing is sent automatically.")))
            waitFor("explicit copy", hasTestTag("diagnostic-copy") and hasText(t("Copy log")))
            waitFor("close", hasTestTag("diagnostic-close") and hasText(t("Close")))
            val log = app.onNodeWithTag("diagnostic-preview").fetchSemanticsNode().config[SemanticsProperties.Text].single().text
            val lines = log.lines()
            assertEquals("Smaltino Android ${BuildConfig.VERSION_NAME}", lines.first())
            assertEquals("Sync log", lines[1])
            val entries = lines.drop(2)
            assertTrue(entries.size in 1..32)
            val allowed = Regex("[0-9]+s (idle|running|offline|stopped|error|signed-out|sign-in-again)")
            assertTrue(entries.all { it.matches(allowed) })
            val times = entries.map { it.substringBefore("s ").toLong() }
            assertEquals(0L, times.first())
            assertTrue(times.zipWithNext().all { (a, b) -> a <= b })
            assertEquals("before", copied())
            return log
        }
        open()
        back()
        waitUntil("the preview closed without copying") { none("diagnostic-preview") }
        assertEquals("before", copied())
        val preview = open()
        shotInEach("diagnostic-preview")
        app.onNodeWithTag("diagnostic-copy").performClick()
        waitFor("copy feedback", hasTestTag("diagnostic-copy") and hasText(t("Copied")))
        assertEquals(preview, copied())
        shot("diagnostic-copied")
        // Shared: what is shown and nothing else, through the device's own sheet, where the user picks with whom.
        Intents.init()
        try {
            Intents.intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
            app.onNode(hasTestTag("diagnostic-share") and hasText(t("Share"))).performClick()
            app.waitForIdle()
            val send = Intents.getIntents().single().let { @Suppress("DEPRECATION") it.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!! }
            assertEquals(Intent.ACTION_SEND, send.action)
            assertEquals(preview, send.getStringExtra(Intent.EXTRA_TEXT))
            assertEquals("only the text", setOf(Intent.EXTRA_TEXT), send.extras!!.keySet())
        } finally {
            Intents.release()
        }
        app.onNodeWithTag("diagnostic-close").performClick()
        waitUntil("the preview closed") { none("diagnostic-preview") }
        waitFor("back in About", hasTestTag("about-report"))
    }

    /** Under About in the account's profile: a mail to the project, its help, the rules, the version. */
    @Test
    fun aboutSaysWhereToWriteAndWhereHelpIs() {
        val name = "cas$run"
        register(name, "cas-secret-1")
        signIn(name, "cas-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        waitFor("the account's tabs", hasTestTag("tab-profile"))
        app.onNodeWithTag("tab-profile").performClick()
        app.onNodeWithTag("about-contact").performScrollTo()
        waitFor("the contact", hasTestTag("about-contact") and hasText(t("Contact")) and hasText("hello@smaltino.org"))
        waitFor("the help", hasTestTag("about-help") and hasText(t("Help")) and hasText("smaltino.org/help"))
        waitFor("the rules", hasTestTag("about-rules") and hasText(t("Community rules")) and hasText("smaltino.org/terms"))
        val version = BuildConfig.VERSION_NAME
        if (BuildConfig.VERSION_CODE == 1) {
            assertEquals("dev", version)
        } else {
            assertTrue("the build number followed by the revision", version.startsWith("${BuildConfig.VERSION_CODE} (") && version.endsWith(")"))
        }
        waitFor("the installed version", hasText(t("Version")) and hasText(version))
        shot("about")
    }

    /**
     * The server's room directory leaves out rooms whose name, topic or address marks them as
     * for adults, until they are asked for in the settings (kept with the account). Only where
     * the server lists the rooms made here (not the lab's Synapse, which lists only its
     * admins' rooms).
     */
    @Test
    fun theRoomDirectoryLeavesOutRoomsMarkedAsAdultUnlessAsked() {
        register("dot$run", "dot-secret-1")
        val eli = register("eli$run", "eli-secret-1")
        val token = token("dot$run", "dot-secret-1")
        fun publicRoom(name: String, alias: String, topic: String) = send(
            "POST",
            "/_matrix/client/v3/createRoom",
            JSONObject().put("name", name).put("room_alias_name", alias).put("topic", topic).put("preset", "public_chat").put("visibility", "public"),
            token,
        )
        publicRoom("Glaze $run NSFW", "glaze-nsfw-$run", "Glazes")
        publicRoom("Glaze $run night", "glaze-night-$run", "Chat 18+")
        publicRoom("Glaze $run club", "glaze-club-$run", "Buckets of glaze")
        val listed = (1..10).any {
            val body = JSONObject().put("limit", 5).put("filter", JSONObject().put("generic_search_term", "Glaze $run club"))
            val found = runCatching { JSONObject(send("POST", "/_matrix/client/v3/publicRooms", body, token)).getJSONArray("chunk").length() }
            (found.getOrDefault(0) > 0).also { if (!it) Thread.sleep(300) }
        }
        assumeTrue("this server lists no public rooms made by others than its admins", listed)

        signIn("eli$run", "eli-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        fun search() {
            app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
            waitFor("what the + starts", hasTestTag("start-join"))
            expandSheet()
            app.onNodeWithTag("start-join").performClick()
            waitFor("the field for a room to join", hasTestTag("join-sought"))
            typeAtOnce("join-sought", "Glaze $run")
            waitFor("the room for all", hasText("Glaze $run club"))
        }
        search()
        assertTrue("the room marked NSFW left out", app.onAllNodes(hasText("Glaze $run NSFW")).fetchSemanticsNodes().isEmpty())
        assertTrue("the room marked 18+ left out", app.onAllNodes(hasText("Glaze $run night")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        app.onNodeWithTag("me").performClick()
        waitFor("the account's tabs", hasTestTag("tab-settings"))
        app.onNodeWithTag("tab-settings").performClick()
        app.onNodeWithTag("adult-rooms-on").performScrollTo()
        waitFor(
            "the setting, off",
            hasTestTag("adult-rooms-on") and hasText(t("Show rooms marked as adult in the directory")) and
                hasText(t("Off: rooms with NSFW, 18+ or the like in their name, topic or address are left out of the server's room directory.")),
        )
        app.onNodeWithTag("adult-rooms-on").performClick()
        waitFor("the setting, on", hasTestTag("adult-rooms-off") and hasText(t("On: the server's room directory also shows rooms marked as for adults.")))
        val eliToken = token("eli$run", "eli-secret-1")
        waitUntil("kept with the account") {
            runCatching { accountData(eli, eliToken, "net.oele.smaltino.directory").getBoolean("adult_rooms") }.getOrDefault(false)
        }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the rooms", hasContentDescription(t("New chat, room or space")))
        search()
        waitFor("the room marked NSFW", hasText("Glaze $run NSFW"))
        waitFor("the room marked 18+", hasText("Glaze $run night"))
    }
}
