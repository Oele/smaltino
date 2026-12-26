package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.android.apps.common.testing.accessibility.framework.uielement.ViewHierarchyElement
import java.io.File
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Joining
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A space looked at closely, from the chips above the list (ui/SpaceInfo.kt): its rooms and
 * the spaces inside it, its people, how it is run, the rooms put in it and taken out; and
 * leaving it, with the rooms chosen (ui/LeaveSpace.kt). As the web's spaces.spec.ts and iOS's
 * SpacesTests.
 */
@RunWith(AndroidJUnit4::class)
class SpacesTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() {
        Intents.release()
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
    }

    private val mine get() = account.everyone().single()
    private val token get() = JSONObject(mine.session()).getString("access_token")
    private fun encoded(id: String) = URLEncoder.encode(id, "UTF-8")
    private fun gone(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isEmpty()
    private fun joined(): Set<String> {
        val ids = JSONObject(send("GET", "/_matrix/client/v3/joined_rooms", "", token)).getJSONArray("joined_rooms")
        return (0 until ids.length()).map { ids.getString(it) }.toSet()
    }

    private fun state(room: String, type: String, key: String = "", content: JSONObject? = null, by: String = token): JSONObject =
        JSONObject(send(if (content == null) "GET" else "PUT", "/_matrix/client/v3/rooms/${encoded(room)}/state/$type/${encoded(key)}", content ?: "", by))

    private fun tokenOf(client: Client) = JSONObject(client.session()).getString("access_token")

    /** Refuses the app's requests whose path matches [path], in the server's [words]; gives the rule's number. */
    private fun refuse(path: String, words: String): Int = JSONObject(
        post(
            "/_proxy/rules",
            JSONObject().put("action", "answer").put("status", 403).put("token", token).put("path", path)
                .put("json", JSONObject().put("errcode", "M_FORBIDDEN").put("error", words)),
        ),
    ).getInt("id")

    /** The question's own way back (the arrow behind it can have its name shown beside it). */
    private val wayBack = hasText("Back") and hasClickAction()

    /** (A room to join lies at the list's foot under the +, and is scrolled out from under it.) */
    override fun passedOverHere(check: String, item: ViewHierarchyElement): Boolean =
        check == "TouchTargetSizeCheck" && generateSequence(item) { it.parentView }.any { it.testTag?.toString() == "conversation-list" }

    /** Goes to where [matcher] is in the list [list], and touches it. */
    private fun choose(list: String, matcher: SemanticsMatcher) {
        waitFor("the page $list", hasTestTag(list))
        waitUntil("in $list what is to be touched") {
            runCatching { app.onNodeWithTag(list).performScrollToNode(matcher) }.isSuccess
        }
        app.onNode(matcher).performClick()
    }

    /** Goes on to the end of what the last question is about: only there it can be answered. */
    private fun toTheAnswer() = waitUntil("the answer, after all it is about") {
        val there = !gone(hasTestTag("leave-space-confirm") and isEnabled())
        if (!there) runCatching { app.onNodeWithTag("leave-space-more").performClick() }
        there
    }

    private fun answer() {
        toTheAnswer()
        app.onNodeWithTag("leave-space-confirm").performClick()
    }

    private fun openSpace(name: String) {
        val chip = hasText(name) and hasAnyAncestor(hasContentDescription(t("Spaces")))
        waitFor("$name above the list", chip)
        app.onNode(chip).performClick()
        waitFor("the way to $name", hasTestTag("space-info"))
        // (The chip again; the button beside the chips does the same.)
        app.onNode(chip).performClick()
        waitFor("the page of $name", hasTestTag("space-title") and hasText(name))
    }

    @Test
    fun aSpacesPageHoldsItsRoomsAndTheSpacesInsideIt() {
        val me = register("ira$run", "ira-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText("No conversations yet."))
        val server = me.substringAfter(':')
        val studio = runBlocking { ben.createSpace("Studio", listOf(me)) }
        val kiln = runBlocking { ben.createSpace("Kiln", emptyList()) }
        val (wheel, glaze) = runBlocking {
            ben.setJoining(kiln, Joining.ANYONE)
            val wheel = ben.createRoom("Wheel", listOf(me), false, studio)
            val glaze = ben.createRoom("Glaze", emptyList(), false, kiln, true, "glaze-$run")
            mine.joinRoom(studio)
            mine.joinRoom(wheel)
            wheel to glaze
        }
        // The two spaces hold each other: there is no going round.
        for ((holds, held) in listOf(studio to kiln, kiln to studio)) {
            state(holds, "m.space.child", held, JSONObject().put("via", JSONArray().put(server)), tokenOf(ben))
        }
        openSpace("Studio")
        waitFor("its room", hasTestTag("space-room") and hasText("Wheel"))
        assertTrue("not the room of the space inside it", gone(hasTestTag("space-room") and hasText("Glaze")))
        shotInEach("space-page")
        choose("space-home", hasTestTag("space-inside") and hasText("Kiln"))
        waitFor("the page of the space inside it", hasTestTag("space-title") and hasText("Kiln"))
        waitFor("the way into it", hasTestTag("join-space"))
        waitFor("its room", hasTestTag("space-room") and hasText("Glaze"))
        assertTrue("not the way round", gone(hasTestTag("space-inside")))
        assertTrue("nothing of how it is run", gone(hasTestTag("space-settings") or hasTestTag("leave-space") or hasTestTag("people-row")))
        shotInEach("space-inside")
        app.onNodeWithTag("join-space").performClick()
        waitFor("the way out of it, once joined", hasTestTag("leave-space"))
        assertTrue(kiln in joined())
        // One step back at a time; the space above the list is still Studio.
        back()
        waitFor("Studio's page again", hasTestTag("space-title") and hasText("Studio"))
        choose("space-home", hasTestTag("space-open"))
        waitFor("the conversation", hasTestTag("messages"))
        back()
        waitFor("the list, with Studio chosen", hasTestTag("space-info"))
        app.onNodeWithTag("space-info").performClick()
        choose("space-home", hasTestTag("space-inside") and hasText("Kiln"))
        choose("space-home", hasTestTag("space-join"))
        waitUntil("joined") { glaze in joined() }
        waitFor("the conversation joined", hasTestTag("messages"))
        assertEquals(setOf(studio, kiln, wheel, glaze), joined())
    }

    @Test
    fun aSpaceIsLeftWithTheRoomsTicked() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val me = register("ira$run", "ira-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText("No conversations yet."))
        val space = runBlocking { ben.createSpace("Studio", listOf(me)) }
        fun room(name: String) = runBlocking { ben.createRoom(name, listOf(me), false, space) }
        val (clay, glaze, kiln) = listOf(room("Clay"), room("Glaze"), room("Kiln"))
        room("Invited")
        val other = runBlocking { ben.createRoom("Elsewhere", listOf(me), false, null) }
        runBlocking { for (id in listOf(space, clay, glaze, kiln, other)) mine.joinRoom(id) }
        val all = setOf(space, clay, glaze, kiln, other)

        openSpace("Studio")
        fun box(name: String) = hasTestTag("leave-room-too") and hasText(name)
        fun ask() {
            choose("space-home", hasTestTag("leave-space"))
            waitFor("the question", hasText("Leave Studio?"))
            for (name in listOf("Clay", "Glaze", "Kiln")) waitFor("$name, not ticked", box(name) and isOff())
        }
        ask()
        assertTrue("no invitation, nor a room elsewhere", gone(box("Invited") or box("Elsewhere")))
        shotInEach("leave-space-rooms")
        for (name in listOf("Clay", "Kiln")) app.onNode(box(name)).performClick()
        waitFor("Kiln ticked", box("Kiln") and isOn())
        app.onNodeWithTag("leave-space-next").performClick()
        waitFor("the last question", hasText("Leave Studio and 2 rooms?"))
        waitFor("what cannot be undone", hasText("Only an invitation brings you back", substring = true))
        shotInEach("leave-space-asked")
        // The way back, and out: nothing was left.
        app.onNode(wayBack).performClick()
        waitFor("still ticked", box("Clay") and isOn())
        app.onNodeWithText("Cancel").performClick()
        waitUntil("the question gone") { gone(hasTestTag("leave-space-rooms")) }
        assertEquals(all, joined())

        // One is refused: it is named, the other is left, and the space is not.
        ask()
        for (name in listOf("Clay", "Kiln")) app.onNode(box(name)).performClick()
        waitFor("Kiln ticked", box("Kiln") and isOn())
        val refused = refuse("/rooms/[^/]*${clay.drop(1).substringBefore(':')}[^/]*/leave", "Stay here.")
        app.onNodeWithTag("leave-space-next").performClick()
        waitFor("the last question", hasText("Leave Studio and 2 rooms?"))
        answer()
        waitFor("that the space was not left", hasText("You are still in Studio"))
        waitFor("which was not", hasTestTag("not-left"))
        waitFor("why", hasText("Stay here.", substring = true))
        waitFor("how many were", hasText("You left 1 room."))
        shotInEach("leave-space-stuck")
        assertEquals(all - kiln, joined())
        // Again: only that one is ticked; now it goes, and the space with it.
        send("DELETE", "/_proxy/rules/$refused", "", null)
        app.onNodeWithTag("leave-space-again").performClick()
        waitFor("Clay still ticked", box("Clay") and isOn())
        waitFor("Glaze not", box("Glaze") and isOff())
        app.onNodeWithTag("leave-space-next").performClick()
        waitFor("the last question", hasText("Leave Studio and 1 room?"))
        answer()
        waitFor("that it was left", hasText("You left Studio."))
        waitUntil("the list, without the space") { gone(hasTestTag("space-title") or hasContentDescription("Spaces")) }
        waitFor("still in Glaze", hasText("Glaze"))
        waitFor("and elsewhere", hasText("Elsewhere"))
        assertEquals(setOf(glaze, other), joined())
    }

    @Test
    fun aSpaceIsRunFromItsPage() {
        val me = register("ira$run", "ira-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val other = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText("No conversations yet."))
        val studio = runBlocking { mine.createSpace("Studio", listOf(ben)) }
        runBlocking { other.joinRoom(studio) }
        // Levels between two roles, set elsewhere: they stay as they are.
        val levels = state(studio, "m.room.power_levels").put("kick", 75).put("redact", 65)
        val events = (levels.optJSONObject("events") ?: JSONObject()).put("m.room.topic", 70)
        state(studio, "m.room.power_levels", content = levels.put("events", events))
        openSpace("Studio")
        choose("space-home", hasTestTag("space-settings"))
        choose("space-settings-page", hasTestTag("space-edit"))
        waitFor("the space's name", hasTestTag("room-name"))
        waitFor("called so", hasText("Space name"))
        app.onNodeWithTag("room-topic").performTextReplacement("Ceramics classes")
        // Renamed on another device meanwhile: saving the topic leaves that as it is.
        state(studio, "m.room.name", content = JSONObject().put("name", "Atelier"))
        waitFor("the new name, under the dialog", hasTestTag("space-title") and hasText("Atelier"))
        app.onNodeWithText("Save").performClick()
        waitFor("the new topic", hasTestTag("info-topic") and hasText("Ceramics classes"))
        assertEquals("Atelier", state(studio, "m.room.name").getString("name"))
        val file = File(instrumentation.targetContext.cacheDir, "studio.png")
        file.outputStream().use {
            Bitmap.createBitmap(200, 200, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(190, 80, 30)) }
                .compress(Bitmap.CompressFormat.PNG, 100, it)
        }
        intending(hasAction(Intent.ACTION_GET_CONTENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(Uri.fromFile(file))))
        app.onNodeWithTag("space-picture").performClick()
        waitFor("the new picture", hasContentDescription("Picture of Atelier"))
        shotInEach("space-settings")

        choose("space-settings-page", hasTestTag("space-security"))
        waitFor("only who is invited", hasTestTag("joining-invited") and isSelected())
        assertTrue("nothing about messages", gone(hasTestTag("history-joined") or hasText("Switch encryption on…") or hasTestTag("upgrade-room")))
        app.onNodeWithTag("joining-anyone").performScrollTo().performClick()
        waitFor("open to anyone", hasTestTag("joining-anyone") and isSelected() and isEnabled())
        assertEquals("public", state(studio, "m.room.join_rules").getString("join_rule"))
        shot("space-security")
        back()
        choose("space-settings-page", hasTestTag("space-roles"))
        waitFor("who may invite", hasTestTag("level-invite") and isEnabled())
        assertTrue("nothing about messages", gone(hasTestTag("level-say") or hasTestTag("level-delete")))
        app.onNodeWithTag("level-invite").performScrollTo().performClick()
        waitFor("the option for admins", hasTestTag("level-invite-admin"))
        app.onNodeWithTag("level-invite-admin").performClick()
        waitFor("only admins may invite", hasTestTag("level-invite") and hasText("Admins only") and isEnabled())
        val after = state(studio, "m.room.power_levels")
        assertEquals(
            listOf(100, 75, 65, 70),
            listOf(after.getInt("invite"), after.getInt("kick"), after.getInt("redact"), after.getJSONObject("events").getInt("m.room.topic")),
        )
        shot("space-roles")
        back()
        back()

        // Its people, as a room's: a role given, then taken out.
        choose("space-home", hasTestTag("people-row"))
        val person = hasTestTag("room-person") and hasText(ben)
        waitFor("Ben", person)
        shot("space-people")
        app.onNode(person).performClick()
        waitFor("Ben's role", hasTestTag("role-moderator"))
        app.onNodeWithTag("role-moderator").performClick()
        // (Nobody named there before: a room's maker is above its power levels from version 12 on.)
        waitUntil("the new moderator") { state(studio, "m.room.power_levels").optJSONObject("users")?.optInt(ben) == 50 }
        assertTrue("nobody is slapped in a space", gone(hasTestTag("slap")))
        app.onNodeWithText("Remove from space").performScrollTo().performClick()
        app.onNodeWithTag("remove-person-confirm").performScrollTo().performClick()
        waitUntil("Ben out") { gone(person) }
        assertFalse(state(studio, "m.room.member", ben).getString("membership") == "join")
        back()
        // Its address and the link to it.
        val address = "#atelier-$run:${me.substringAfter(':')}"
        runBlocking { mine.setAddress(studio, address) }
        waitFor("its address", hasTestTag("info-address") and hasText(address))
        app.onNodeWithTag("info-address").performClick()
        waitFor("that it was copied", hasText("Address copied."))
        app.runOnUiThread {
            assertEquals(address, app.activity.getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.text.toString())
        }
        intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, null))
        app.onNodeWithTag("head-share").performClick()
        waitUntil("the link shared") { Intents.getIntents().any { it.action == Intent.ACTION_CHOOSER } }
        @Suppress("DEPRECATION")
        val shared = Intents.getIntents().last { it.action == Intent.ACTION_CHOOSER }.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
        assertTrue(shared?.getStringExtra(Intent.EXTRA_TEXT).orEmpty().contains("atelier-$run"))
    }

    @Test
    fun whatAMemberMayNotDoInASpaceIsNotOffered() {
        val me = register("ira$run", "ira-secret-1")
        register("ben$run", "ben-secret-1")
        val ben = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText("No conversations yet."))
        val studio = runBlocking { ben.createSpace("Studio", listOf(me)) }
        state(studio, "m.room.power_levels", content = state(studio, "m.room.power_levels", by = tokenOf(ben)).put("invite", 50), by = tokenOf(ben))
        runBlocking { mine.joinRoom(studio) }
        openSpace("Studio")
        waitFor("sharing it", hasTestTag("head-share"))
        waitFor("its people", hasTestTag("people-row") and hasText("People (2)"))
        assertTrue("no inviting, no adding", gone(hasTestTag("head-invite") or hasTestTag("head-add")))
        choose("space-home", hasTestTag("space-settings"))
        waitFor("its settings", hasTestTag("space-security"))
        assertTrue("no editing", gone(hasTestTag("space-edit") or hasTestTag("space-picture") or hasTestTag("space-rooms-row")))
        app.onNodeWithTag("space-roles").performClick()
        waitFor("who may invite, to look at", hasTestTag("level-invite"))
        assertTrue("not to change", gone(hasTestTag("level-invite") and isEnabled()))
        // Left on another device: its pages close, and the list has it no more.
        send("POST", "/_matrix/client/v3/rooms/${encoded(studio)}/leave", JSONObject(), token)
        waitUntil("the list again") { gone(hasTestTag("level-invite") or hasTestTag("space-title") or hasTestTag("space-settings-page")) }
        waitFor("the list", hasTestTag("me"))
    }

    @Test
    fun aRoomIsPutInASpaceAndTakenOutAgain() {
        register("ira$run", "ira-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText("No conversations yet."))
        val studio = runBlocking { mine.createSpace("Studio", emptyList()) }
        val clay = runBlocking {
            mine.createRoom("Wheel", emptyList(), false, studio)
            mine.createRoom("Clay", emptyList(), false, null)
        }
        fun held() = runCatching { state(studio, "m.space.child", clay).has("via") }.getOrDefault(false)
        val rule = state(clay, "m.room.join_rules").toString()
        openSpace("Studio")
        waitFor("adding a room", hasTestTag("head-add"))
        app.onNodeWithTag("head-add").performClick()
        val choice = hasTestTag("space-add-choice")
        waitFor("the room it does not hold", choice and hasText("Clay"))
        assertTrue("not the one it holds, nor a space", gone(choice and (hasText("Wheel") or hasText("Studio"))))
        app.onNodeWithTag("space-add-search").performTextReplacement("nothing like it")
        waitFor("that there is none", hasText("No room with that name."))
        app.onNodeWithTag("space-add-search").performTextReplacement("cla")
        waitFor("found", choice and hasText("Clay"))
        keyboardSettled()
        shot("space-add-room")
        app.onNode(choice and hasText("Clay")).performClick()
        waitFor("the question", hasText("Add Clay to Studio?"))
        app.onNodeWithText("Cancel").performClick()
        waitUntil("the question gone") { gone(hasTestTag("space-add-confirm")) }
        assertFalse(held())
        app.onNode(choice and hasText("Clay")).performClick()
        waitFor("the question", hasTestTag("space-add-confirm"))
        app.onNodeWithTag("space-add-confirm").performClick()
        // Back on the space's page, which has it now.
        waitFor("said", hasText("Room added."))
        waitFor("the space's page", hasTestTag("space-title"))
        waitFor("the room on it", hasTestTag("space-room") and hasText("Clay"))
        assertTrue(held())
        choose("space-home", hasTestTag("space-settings"))
        choose("space-settings-page", hasTestTag("space-rooms-row"))
        val takes = hasContentDescription("Take out: Clay")
        waitFor("the way to take it out", takes)
        shot("space-rooms")
        app.onNode(takes).performClick()
        waitFor("the question", hasText("Take Clay out of Studio?"))
        app.onNodeWithTag("space-take-out-confirm").performClick()
        waitUntil("taken out") { gone(hasTestTag("space-held") and hasText("Clay")) && !held() }
        waitFor("the other one stays", hasTestTag("space-held") and hasText("Wheel"))
        assertEquals(rule, state(clay, "m.room.join_rules").toString())
        assertTrue(clay in joined())
        repeat(3) { back() }
        waitUntil("the list without it") { !gone(hasTestTag("space-info")) && gone(hasText("Clay")) }
    }

    /** At Android's largest text: nothing of the page or the question is out of reach. */
    @Test
    fun aSpaceAtTheLargestText() {
        register("ira$run", "ira-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val other = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("the empty list", hasText("No conversations yet."))
        val name = "Studio for hand-built pottery"
        runBlocking {
            val studio = mine.createSpace(name, listOf(ben))
            other.joinRoom(studio)
            for (room in listOf("Wheel throwing on Thursday evenings", "Clay", "Glaze", "Kiln", "Shop floor", "Tools", "Bookings")) other.joinRoom(mine.createRoom(room, listOf(ben), false, studio))
        }
        // At the usual size first, the last question about all of them.
        openSpace(name)
        choose("space-home", hasTestTag("leave-space"))
        waitFor("the rooms to tick", hasTestTag("leave-all"))
        shotInEach("leave-space-many")
        choose("leave-space-rooms", hasTestTag("leave-all"))
        app.onNodeWithTag("leave-space-next").performClick()
        waitFor("the last question", hasTestTag("leave-named"))
        shotInEach("leave-space-asked-many")
        toTheAnswer()
        shot("leave-space-answer-many")
        try {
            fontScale(2f)
            startAgain()
            openSpace(name)
            waitFor("its people", hasTestTag("people-row"))
            shotInEach("space-page-large")
            choose("space-home", hasTestTag("leave-space"))
            waitFor("the rooms to tick", hasTestTag("leave-all"))
            shotInEach("leave-space-large")
            choose("leave-space-rooms", hasTestTag("leave-room-too") and hasText("Glaze"))
            choose("leave-space-rooms", hasTestTag("leave-all"))
            app.onNodeWithTag("leave-space-next").performClick()
            waitFor("the last question", hasTestTag("leave-named"))
            waitFor("the way on to the rest of it", hasTestTag("leave-space-more"))
            assertTrue("no answer beside only a part of it", gone(hasTestTag("leave-space-confirm")))
            shotInEach("leave-space-asked-large")
            toTheAnswer()
            waitFor("the last of them", hasTestTag("leave-named") and hasText("Wheel throwing on Thursday evenings"))
            shot("leave-space-answer-large")
            app.onNode(wayBack).performClick()
            waitFor("the rooms again", hasTestTag("leave-space-next"))
            app.onNodeWithText("Cancel").performClick()
            waitUntil("the question gone") { gone(hasTestTag("leave-space-rooms")) }
            app.onNodeWithContentDescription("Back").performClick()
            waitFor("the list", hasTestTag("space-info"))
        } finally {
            usualFontScale()
        }
    }
}
