package net.oele.smaltino

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What both app stores ask of an app where people write to each other, as the web's and
 * iOS's tests have it: the community rules agreed to once per account before the rooms; where
 * to write and where help is, under About; and the server's room directory without the rooms
 * marked as for adults unless asked. (Reporting messages, people and rooms, and ignoring
 * people: RoomsTest, PersonMenuTest, ConversationLookTest.)
 */
@RunWith(AndroidJUnit4::class)
class SafetyTest : AppTest() {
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

    /** After the first sign-in, before the rooms; agreed, kept with the account and not asked again. */
    @Test
    fun theCommunityRulesComeOncePerAccountBeforeTheRooms() {
        val name = "ann$run"
        val ann = register(name, "ann-secret-1", agreed = false)
        signIn(name, "ann-secret-1")
        waitFor("the community rules", hasTestTag("community-rules"))
        for (words in listOf(
            "Community rules",
            "Be kind",
            "•  smaltino has no tolerance for objectionable content or abusive users.",
            "•  You can report messages, people and rooms, and ignore people: you then no longer see what they write.",
            "•  Reports go to the moderators of your server, who decide what to do.",
            "Read the full community rules",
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

    /** Not agreed to: the way back is signing out, to the form. */
    @Test
    fun theCommunityRulesCanBeLeftBySigningOut() {
        val name = "bea$run"
        register(name, "bea-secret-1", agreed = false)
        signIn(name, "bea-secret-1")
        waitFor("the community rules", hasTestTag("community-rules"))
        app.onNodeWithTag("rules-sign-out").performClick()
        waitFor("the sign-in form", hasTestTag("server"))
        assertTrue("no rooms", none("me"))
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
        waitFor("the contact", hasTestTag("about-contact") and hasText("Contact") and hasText("hello@smaltino.org"))
        waitFor("the help", hasTestTag("about-help") and hasText("Help") and hasText("smaltino.org/help"))
        waitFor("the rules", hasTestTag("about-rules") and hasText("Community rules") and hasText("smaltino.org/terms"))
        waitFor("the version", hasText("Version"))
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
            app.onNodeWithContentDescription("New chat, room or space").performClick()
            waitFor("what the + starts", hasTestTag("start-join"))
            app.onNodeWithTag("start-join").performClick()
            waitFor("the field for a room to join", hasTestTag("join-sought"))
            typeAtOnce("join-sought", "Glaze $run")
            waitFor("the room for all", hasText("Glaze $run club"))
        }
        search()
        assertTrue("the room marked NSFW left out", app.onAllNodes(hasText("Glaze $run NSFW")).fetchSemanticsNodes().isEmpty())
        assertTrue("the room marked 18+ left out", app.onAllNodes(hasText("Glaze $run night")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithContentDescription("Back to rooms").performClick()

        app.onNodeWithTag("me").performClick()
        waitFor("the account's tabs", hasTestTag("tab-settings"))
        app.onNodeWithTag("tab-settings").performClick()
        app.onNodeWithTag("adult-rooms-on").performScrollTo()
        waitFor(
            "the setting, off",
            hasTestTag("adult-rooms-on") and hasText("Show rooms marked as adult in the directory") and
                hasText("Off: rooms with NSFW, 18+ or the like in their name, topic or address are left out of the server's room directory."),
        )
        app.onNodeWithTag("adult-rooms-on").performClick()
        waitFor("the setting, on", hasTestTag("adult-rooms-off") and hasText("On: the server's room directory also shows rooms marked as for adults."))
        val eliToken = token("eli$run", "eli-secret-1")
        waitUntil("kept with the account") {
            runCatching { accountData(eli, eliToken, "net.oele.smaltino.directory").getBoolean("adult_rooms") }.getOrDefault(false)
        }
        app.onNodeWithContentDescription("Back to rooms").performClick()
        waitFor("the rooms", hasContentDescription("New chat, room or space"))
        search()
        waitFor("the room marked NSFW", hasText("Glaze $run NSFW"))
        waitFor("the room marked 18+", hasText("Glaze $run night"))
    }
}
