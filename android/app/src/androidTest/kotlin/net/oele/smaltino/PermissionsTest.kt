package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Levels
import net.oele.smaltino.core.Role
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** What it takes to do each thing in a room: put back, and set apart for what describes it. */
@RunWith(AndroidJUnit4::class)
class PermissionsTest : AppTest() {
    private val moderators = t("Moderators and admins")
    private val admins = t("Admins only")
    private val everyone = t("Everyone")
    private val mine get() = account.everyone().single()

    private fun gone(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isEmpty()

    /** The power levels of [room], as the server has them. */
    private fun kept(room: String): JSONObject {
        val token = JSONObject(mine.session()).getString("access_token")
        return JSONObject(send("GET", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/m.room.power_levels/", "", token))
    }

    /** Opens the permissions of the room called [name], from the list. */
    private fun open(name: String) {
        waitFor(name, hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the conversation", hasTestTag("room-title"))
        app.onNodeWithTag("room-title").performClick()
        permissions()
    }

    /** The permissions, from the room's info. */
    private fun permissions() {
        waitFor("the way to its roles", hasTestTag("room-roles"))
        app.onNodeWithTag("room-roles").performScrollTo().performClick()
        waitFor("the permissions", hasTestTag("levels-advanced"))
        assertTrue("\"Advanced\" is folded", gone(hasTestTag("level-topic")))
    }

    private fun advanced(open: Boolean) {
        app.onNodeWithTag("levels-advanced").performScrollTo().performClick()
        waitUntil("the roles under it") { gone(hasTestTag("level-avatar")) != open }
    }

    private fun shows(field: String, role: String) = waitFor("$field: $role", hasTestTag("level-$field") and hasText(role) and isEnabled())

    private fun choose(field: String, role: Role, words: String) {
        app.onNodeWithTag("level-$field").performScrollTo().performClick()
        val choice = "level-$field-${role.name.lowercase()}"
        waitFor("the role to choose", hasTestTag(choice))
        app.onNodeWithTag(choice).performClick()
        shows(field, words)
    }

    /** No one role for the name, the topic and the picture: said so, and not to be chosen there. */
    private fun differ() {
        waitFor("roles that differ", hasTestTag("level-describe") and hasText(t("Different roles")))
        app.onNodeWithTag("level-describe").assertIsNotEnabled()
    }

    private fun reset() {
        app.onNodeWithTag("reset-levels").performScrollTo().performClick()
        waitFor("the question", hasText(t("Reset permissions?")))
        waitFor("its answer", hasTestTag("reset-levels-confirm"))
    }

    /** Asked first; people keep their roles. Who may not change the permissions is offered no reset. */
    @Test
    fun permissionsAreResetAndPeopleKeepTheirRoles() {
        val me = register("ira$run", "ira-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val other = peer("ben$run", "ben-secret-1")
        signIn("ira$run", "ira-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val kiln = runBlocking { mine.createRoom("Kiln", listOf(ben), false, null) }
        val strict = Levels(
            say = Role.ADMIN, invite = Role.ADMIN, remove = Role.ADMIN, ban = Role.ADMIN, delete = Role.ADMIN,
            name = Role.ADMIN, topic = Role.ADMIN, avatar = Role.ADMIN, settings = Role.ADMIN,
        )
        runBlocking {
            other.joinRoom(kiln)
            mine.setRole(kiln, ben, Role.MODERATOR)
            mine.setLevels(kiln, mine.roomSettings(kiln).levels, strict)
        }
        fun atBen() = runBlocking { other.roomSettings(kiln).levels }
        waitUntil("only admins may do anything, at Ben too") { atBen() == strict }
        open("Kiln")
        shows("say", admins)
        reset()
        shot("room-permissions-reset")
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { gone(hasText(t("Reset permissions?"))) }
        assertEquals("left alone after Cancel", 100, kept(kiln).getInt("events_default"))
        reset()
        app.onNodeWithTag("reset-levels-confirm").performClick()
        for (field in listOf("say", "invite")) shows(field, everyone)
        for (field in listOf("remove", "ban", "delete", "describe", "settings")) shows(field, moderators)
        val usual = Levels(
            say = Role.MEMBER, invite = Role.MEMBER, remove = Role.MODERATOR, ban = Role.MODERATOR, delete = Role.MODERATOR,
            name = Role.MODERATOR, topic = Role.MODERATOR, avatar = Role.MODERATOR, settings = Role.MODERATOR,
        )
        waitUntil("the same at Ben") { atBen() == usual }
        assertEquals("Ben is a moderator still", 50, kept(kiln).getJSONObject("users").getInt(ben))

        // In Ben's room all of it is there to look at, and none of it to change.
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the info again", hasTestTag("room-roles"))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        runBlocking { mine.joinRoom(other.createRoom("Glaze", listOf(me), false, null)) }
        open("Glaze")
        advanced(open = true)
        for (field in listOf("describe", "name", "topic", "avatar")) app.onNodeWithTag("level-$field").assertIsNotEnabled()
        assertTrue("no reset", gone(hasTestTag("reset-levels")))
        app.onNodeWithTag("level-avatar").performScrollTo()
        shot("room-permissions-read-only")
    }

    /** One role for the name, the topic and the picture, or for each its own, under "Advanced". */
    @Test
    fun nameTopicAndPictureTakeARoleEach() {
        register("ivy$run", "ivy-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val kiln = runBlocking { mine.createRoom("Kiln", emptyList(), false, null) }
        fun each(): List<Int> {
            val levels = kept(kiln)
            val events = levels.optJSONObject("events") ?: JSONObject()
            return listOf("m.room.name", "m.room.topic", "m.room.avatar").map { events.optInt(it, levels.optInt("state_default", 50)) }
        }
        open("Kiln")
        shows("describe", moderators)
        app.onNodeWithTag("levels-advanced").performScrollTo()
        shot("room-permissions")
        advanced(open = true)
        choose("topic", Role.ADMIN, admins)
        differ()
        assertEquals("only the topic", listOf(50, 100, 50), each())
        app.onNodeWithTag("level-avatar").performScrollTo()
        shot("room-permissions-advanced")
        advanced(open = false)
        differ()

        // Folded, and saying so, when looked at anew; then one choice for all three again.
        app.onNodeWithContentDescription(t("Back")).performClick()
        permissions()
        differ()
        advanced(open = true)
        shows("topic", admins)
        choose("topic", Role.MODERATOR, moderators)
        shows("describe", moderators)
        choose("describe", Role.ADMIN, admins)
        assertEquals(listOf(100, 100, 100), each())
        choose("avatar", Role.MEMBER, everyone)
        differ()
        reset()
        app.onNodeWithTag("reset-levels-confirm").performClick()
        shows("describe", moderators)
        assertEquals(listOf(50, 50, 50), each())
        val folds = app.onNodeWithTag("levels-advanced").fetchSemanticsNode().config
        assertTrue("a heading to a screen reader", folds.getOrNull(SemanticsProperties.Heading) != null)
    }
}
