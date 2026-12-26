package net.oele.smaltino

import androidx.compose.ui.test.hasClickAction
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyChild
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.DarkColors
import net.oele.smaltino.ui.LightColors
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The lists of rooms, drawn as the lists of people are (ListRow, SectionHeader): the room
 * list with its sections (an invitation, a favourite, a conversation with someone, rooms,
 * one put aside), a section folded away, the list as one, a space's rooms with one still to
 * join, the rooms left, the search's conversations and the rooms a server lists. Each row is
 * as tall as its kind is, its words begin where a picture in line with the page's edge (or
 * the field's) leaves them, and each header is in line with the pictures. A room marked as
 * unread with nothing new in it has a dot where a count would be, until it is opened. An invitation
 * is answered "Decline" and "Accept", the main answer last; a room left is forgotten with red
 * words, not a button of its own (design step 6). With `-e smaltinoShots 1` each is kept as a
 * picture (`rooms-…`).
 */
@RunWith(AndroidJUnit4::class)
class RoomsLookTest : AppTest() {
    /**
     * What this test changes is kept for the app, not the account, until its data is cleared,
     * which is not between tests: folded sections, the preference from older versions, and
     * "Not now" to notifications. Taken back after it, also when it fails halfway: with the
     * rooms folded away, the tests after it found no room in the list (five of them, one
     * round on asaroton, 27 November).
     */
    @After
    fun listAsItCame() {
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit()
            .remove("rooms-folded").remove("rooms-grouped").remove("notify").apply()
    }

    /** A small picture for someone: a square of one colour. */
    private fun square(red: Int, green: Int, blue: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(red, green, blue)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** A picture of the screen once what moves has come to rest. */
    private fun still(name: String) {
        app.waitForIdle()
        Thread.sleep(800)
        shot("rooms-$name")
    }

    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /** That the row `row` finds is as tall as its kind of row is (ListRow.kt). */
    private fun row(what: String, row: SemanticsMatcher, high: Int) {
        val bounds = app.onAllNodes(row).onFirst().fetchSemanticsNode().boundsInWindow
        assertTrue("$what is ${bounds.height / dp} dp high, not $high", abs(bounds.height / dp - high) < 1f)
    }

    /**
     * That the words `text` begin `at` dp from the window's edge, or from the start of what
     * `edge` finds (a field, a dialog's title).
     */
    private fun words(what: String, text: String, at: Float, edge: SemanticsMatcher? = null, within: SemanticsMatcher? = null) {
        val label = if (within == null) hasText(text) else hasText(text) and hasAnyAncestor(within)
        val begins = app.onAllNodes(label, useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow.left
        val from = edge?.let { app.onAllNodes(it, useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow.left } ?: 0f
        assertTrue("$what: its words at ${(begins - from) / dp} dp, not $at", abs((begins - from) / dp - at) < 1f)
    }

    private val look by lazy { ButtonLook(app, dp) }

    /**
     * Where the ground of the badge that `count` finds (its figures) is drawn, in dp from the
     * window's edge: the pixels of the badge's colour (the primary, in light or dark) around
     * its figures in the row that `row` finds, read off the screen.
     */
    private fun ground(count: SemanticsMatcher, row: SemanticsMatcher): Rect {
        val figures = app.onAllNodes(count, useUnmergedTree = true).onFirst().fetchSemanticsNode().boundsInWindow
        val around = app.onAllNodes(row).onFirst().fetchSemanticsNode().boundsInWindow
        val shown = app.onAllNodes(row).onFirst().captureToImage().toPixelMap()
        val primaries = listOf(LightColors.primary, DarkColors.primary)
        fun badge(x: Int, y: Int): Boolean {
            if (x !in 0 until shown.width || y !in 0 until shown.height) return false
            val c = shown[x, y]
            return primaries.any { abs(it.red - c.red) + abs(it.green - c.green) + abs(it.blue - c.blue) < 0.06f }
        }
        val reach = (16 * dp).toInt()
        val xs = (figures.left - around.left).toInt() - reach..(figures.right - around.left).toInt() + reach
        val ys = (figures.top - around.top).toInt() - reach..(figures.bottom - around.top).toInt() + reach
        val lit = ys.flatMap { y -> xs.filter { x -> badge(x, y) }.map { x -> x to y } }
        check(lit.isNotEmpty()) { "no badge's colour around the count" }
        return Rect(
            (lit.minOf { it.first } + around.left) / dp,
            (lit.minOf { it.second } + around.top) / dp,
            (lit.maxOf { it.first } + 1 + around.left) / dp,
            (lit.maxOf { it.second } + 1 + around.top) / dp,
        )
    }

    /** That the words of the button `button` finds are in the error colour. */
    private fun red(what: String, button: SemanticsMatcher) {
        val laid = mutableListOf<TextLayoutResult>()
        app.onAllNodes(hasAnyAncestor(button) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text), useUnmergedTree = true)
            .onFirst().fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        val colour = laid.first().layoutInput.style.color
        assertTrue("$what in $colour, not the error colour", colour == LightColors.error || colour == DarkColors.error)
    }

    private fun token(client: Client): String = JSONObject(client.session()).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private var said = 0

    /** A message in `room`, as whoever `token` is; naming `mention`, as a client marks it. */
    private fun say(token: String, room: String, text: String, mention: String? = null) {
        val body = JSONObject().put("msgtype", "m.text").put("body", text)
        if (mention != null) body.put("m.mentions", JSONObject().put("user_ids", JSONArray().put(mention)))
        send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/look-$run-${said++}", body, token)
    }

    /** A room that anyone may find and join, listed by the server under `alias`. */
    private fun publicRoom(token: String, name: String, alias: String, topic: String?): String {
        val body = JSONObject().put("name", name).put("room_alias_name", alias).put("preset", "public_chat").put("visibility", "public")
        if (topic != null) body.put("topic", topic)
        return JSONObject(send("POST", "/_matrix/client/v3/createRoom", body, token)).getString("room_id")
    }

    /**
     * Whether the server lists the rooms that `sought` finds, as asked by `token`: a Synapse
     * lets nobody but its admins publish a room there unless it is told otherwise, and the
     * lab's is not. (Asked a few times: a server may take a moment to list a new room.)
     */
    private fun listsPublicRooms(token: String, sought: String): Boolean {
        repeat(10) {
            val body = JSONObject().put("limit", 5).put("filter", JSONObject().put("generic_search_term", sought))
            val found = runCatching { JSONObject(send("POST", "/_matrix/client/v3/publicRooms", body, token)).getJSONArray("chunk").length() }
            if (found.getOrDefault(0) > 0) return true
            Thread.sleep(300)
        }
        return false
    }

    /** Waits for `matcher`, and goes on without it when it does not come: for a picture, not a check. */
    private fun hopeFor(matcher: SemanticsMatcher) {
        try {
            app.waitUntil(20_000) { app.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }
        } catch (_: ComposeTimeoutException) {
        }
    }

    /** Counts and dots are two presentations of the same unread conversations. */
    @Test
    fun unreadCountsAndDotsInTheConversationList() {
        val pia = register("pia$run", "pia-secret-1")
        register("ada$run", "ada-secret-1")
        val ada = peer("ada$run", "ada-secret-1")
        val adaToken = token(ada)
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val notes = runBlocking { mine.createRoom("My notes", emptyList(), false, null) }
        say(token(mine), notes, "Buy more clay")
        val (kiln, wheel) = runBlocking {
            listOf("Kiln club", "Wheel room").map { name ->
                ada.createRoom(name, listOf(pia), false, null).also { mine.joinRoom(it) }
            }
        }
        val club = hasText("Kiln club") and hasClickAction()
        val named = hasText("Wheel room") and hasClickAction()
        val marked = hasText("My notes") and hasContentDescription(t("Marked as unread"))
        val two = hasContentDescription(t("{unread} unread", "unread" to 2))
        val mention = named and hasContentDescription(t("{unread} unread, with a mention of you", "unread" to 1))
        val folded = hasTestTag("section-Low priority") and hasText("${t("Low priority")} (1)")
        waitFor("the wheel room", named)
        waitFor("the kiln club", club)
        waitFor("my own note", hasText("${t("You")}: Buy more clay"))
        runBlocking { mine.markRoomUnread(notes, true) }
        waitFor("the marked room", marked)
        say(adaToken, kiln, "Firing on Friday")
        say(adaToken, kiln, "Bring your own glaze")
        say(adaToken, wheel, "Pia, the wheel is free", mention = pia)
        waitFor("the count by default", club and two and hasText("2"))
        waitFor("the mention and its count", mention and hasText("@1"))
        shot("unread-counts")

        val context = instrumentation.targetContext
        val preferences = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)
        fun showCounts(on: Boolean) {
            app.onNodeWithContentDescription("Account").performClick()
            accountTab("settings")
            val setting = hasText(t("Show unread counts")) and hasText(t("Turn off to show dots in the conversation list.")) and
                SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Switch)
            waitFor("the unread counts switch", setting)
            val row = app.onNode(setting).performScrollTo()
            if (on) row.assertIsOff() else row.assertIsOn()
            row.performClick()
            if (on) row.assertIsOn() else row.assertIsOff()
            assertTrue("kept on this device", preferences.getBoolean("unread-counts", !on) == on)
            if (!on) shot("unread-switch")
            app.onNodeWithContentDescription("Back to rooms").performClick()
            waitFor("the list again", hasTestTag("conversation-list"))
        }
        fun dots(where: SemanticsMatcher) {
            waitFor("the number still spoken", where and two)
            waitFor("the mention without its count", mention and hasText("@"))
            waitFor("the mark still distinct", marked)
            app.onNode(where and hasText("2")).assertDoesNotExist()
            app.onNode(named and hasText("@1")).assertDoesNotExist()
            app.onNode(hasTestTag("unread-dot") and two, useUnmergedTree = true).assertIsDisplayed()
            app.onNode(hasTestTag("marked-unread"), useUnmergedTree = true).assertIsDisplayed()
        }
        try {
            showCounts(false)
            dots(club)
            shotInEach("unread-dots")
            runBlocking { mine.setLowPriority(kiln, true) }
            dots(folded)
            shot("unread-folded")

            // A new activity keeps the process. Read the device preferences again as at startup.
            instrumentation.runOnMainSync { Appearance.load(context) }
            startAgain()
            dots(folded)
            shotInEach("unread-reopened")
            showCounts(true)
            waitFor("the total beside the number of rooms", folded and two and hasText("2"))
            waitFor("the mention counted again", mention and hasText("@1"))
            app.onNode(folded).performClick()
            waitFor("the room counted again", club and two and hasText("2"))
            shot("unread-restored")

            showCounts(false)
            dots(club)
            val rooms = AtomicReference<List<RoomSummary>>(emptyList())
            val watching = mine.subscribeRooms(object : RoomListListener {
                override fun onUpdate(list: RoomList) = rooms.set(list.rooms)
            }).kept()
            try {
                waitUntil("all three still unread at the core") {
                    val current = rooms.get()
                    current.any { it.id == kiln && (it.unreadMessages == 2uL || it.unreadNotifications == 2uL) } &&
                        current.any { it.id == wheel && it.unreadMentions > 0u } && current.any { it.id == notes && it.markedUnread }
                }
                for ((id, room) in listOf(kiln to club, wheel to named, notes to (hasText("My notes") and hasClickAction()))) {
                    app.onNode(room).performClick()
                    waitFor("the room open", hasTestTag("composer"))
                    waitUntil("the room read at the core") {
                        rooms.get().any {
                            it.id == id && it.unreadMessages == 0uL && it.unreadNotifications == 0uL &&
                                it.unreadMentions == 0uL && !it.markedUnread
                        }
                    }
                    app.onNodeWithContentDescription("Back to rooms").performClick()
                    waitFor("the room in the list again", room)
                }
            } finally {
                watching.cancel()
            }
            waitUntil("the unread, mention and marked indicators cleared") {
                app.onAllNodes(two or mention or marked or hasText("@")).fetchSemanticsNodes().isEmpty() &&
                    app.onAllNodes(hasTestTag("unread-dot") or hasTestTag("marked-unread"), useUnmergedTree = true)
                        .fetchSemanticsNodes().isEmpty()
            }
            shot("unread-cleared")
        } finally {
            preferences.edit().remove("unread-counts").apply()
            instrumentation.runOnMainSync { Appearance.load(context) }
        }
    }

    @Test
    fun recentConversationsAndIndependentFilters() {
        // An installation upgrading with its old grouped preference still stored.
        listAsItCame()
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit()
            .putBoolean("rooms-grouped", true).apply()
        val user = register("pia$run", "pia-secret-1")
        val friend = register("ada$run", "ada-secret-1")
        val peer = peer("ada$run", "ada-secret-1")
        runBlocking { peer.setDisplayName("Ada Bisque") }
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val space = runBlocking { mine.createSpace("Studio", emptyList()) }
        val channel = runBlocking { mine.createRoom("Workshop", emptyList(), false, space) }
        val direct = runBlocking { mine.startDirectChat(friend) }
        val chatName = "Ada Bisque"
        val token = token(mine)
        runBlocking {
            peer.joinRoom(direct)
            mine.setFavourite(direct, true)
            peer.createRoom("Invitation only", listOf(user), false, null)
        }
        say(token, channel, "Ready to open")
        waitFor("the channel's message before sending to the DM", hasText("${t("You")}: Ready to open"))
        say(token, direct, "On my way")
        runBlocking { mine.markRoomUnread(channel, true) }
        fun gone(label: String) = waitUntil("no $label in the list") {
            app.onAllNodes(hasText(label)).fetchSemanticsNodes().isEmpty()
        }
        fun select(label: String) = app.onNodeWithText(t(label)).performClick()
        val choices = listOf("Unread", "DMs", "Rooms", "Favourites", "Mentions", "Invitations")
        val options = hasAnyAncestor(hasTestTag("conversation-filter"))
        fun checkFilters(vararg active: String) {
            val names = choices + "New list" + if (active.isEmpty()) emptyList() else listOf("Clear")
            val items = app.onAllNodes(options and hasClickAction()).fetchSemanticsNodes()
            assertTrue("just the filter chips, a new list and Clear when needed", items.size == names.size)
            val bounds = choices.map { choice ->
                val item = app.onNode(options and hasText(t(choice)))
                if (choice in active) item.assertIsSelected() else item.assertIsNotSelected()
                item.getUnclippedBoundsInRoot()
            }
            assertTrue("the filters in order on one line", bounds.zipWithNext().all { (left, right) ->
                left.top == right.top && left.right <= right.left
            })
            if (active.isNotEmpty()) app.onNode(options and hasText(t("Clear"))).assertIsDisplayed()
        }
        // A sliver passes assertIsDisplayed. Check the whole selected chip
        // without moving the strip after the tap or after coming back.
        fun fullyVisible(label: String) {
            val chip = app.onNode(options and hasText(t(label)))
            chip.assertIsSelected()
            var bounds = "no measurements"
            try {
                waitUntil("all of $label visible beside Clear") {
                    val whole = chip.getUnclippedBoundsInRoot()
                    val visible = chip.fetchSemanticsNode().boundsInRoot
                    val clear = app.onNodeWithTag("conversation-filter-clear").fetchSemanticsNode().boundsInRoot
                    val width = (whole.right.value - whole.left.value) * dp
                    bounds = "whole=$whole, width=${width}px, visible=$visible, clear=$clear"
                    visible.width > 0 && abs(visible.width - width) <= 1f && visible.right <= clear.left + 1f
                }
            } catch (e: AssertionError) {
                throw AssertionError("${e.message} ($bounds)", e)
            }
        }
        checkFilters()
        app.onNodeWithText(t("List layout")).assertDoesNotExist()
        app.onNodeWithTag("section-Favourites").assertDoesNotExist()
        waitFor("the favourite DM in the combined list", hasText(chatName))
        waitFor("the DM's recent message", hasText("${t("You")}: On my way"))
        waitFor("the room's older message", hasText("${t("You")}: Ready to open"))
        waitUntil("the more recent DM moves above the channel") {
            app.onNodeWithText(chatName).fetchSemanticsNode().boundsInWindow.top <
                app.onNodeWithText("Workshop").fetchSemanticsNode().boundsInWindow.top
        }
        waitFor("a compact invitation", hasText("${t("Invites")} (1)"))
        gone("Invitation only")
        app.onNodeWithTag("section-Invites").performClick()
        waitFor("the invitation opens", hasText("Invitation only"))

        app.onNodeWithTag("section-Invites").performClick()
        gone("Invitation only")
        toggleConversationFilter("DMs")
        waitFor("the favourite in DMs", hasText(chatName))
        gone("Workshop")
        gone("Invitation only")
        checkFilters("DMs")
        toggleConversationFilter("Favourites")
        waitFor("the favourite DM", hasText(chatName))
        app.onNodeWithTag("section-Favourites").assertDoesNotExist()
        checkFilters("DMs", "Favourites")
        fullyVisible("Favourites")
        shotInEach("list-filters-combined")

        // Rooms replaces DMs but keeps Favourites. Each filter would find
        // a conversation on its own and none matches both.
        toggleConversationFilter("Rooms")
        checkFilters("Rooms", "Favourites")
        waitFor("no favourite rooms", hasText(t("No conversations match this filter.")))
        gone(chatName)
        gone("Workshop")
        toggleConversationFilter("Invitations")
        checkFilters("Invitations")
        waitFor("the invitation despite its folded section", hasText("Invitation only"))
        waitFor("accepting from the filtered list", hasTestTag("row-accept"))
        waitFor("declining from the filtered list", hasTestTag("row-decline"))
        fullyVisible("Invitations")
        shot("list-filters-invitations")
        app.onNodeWithTag("search-open").performClick()
        waitFor("the search", hasTestTag("search"))
        if (app.onAllNodes(hasTestTag("list-pane")).fetchSemanticsNodes().isEmpty()) {
            waitUntil("the list has given way to search") { app.onAllNodes(hasTestTag("search-open")).fetchSemanticsNodes().isEmpty() }
        }
        val field = hasTestTag("search") and SemanticsMatcher.keyIsDefined(SemanticsActions.SetText)
        val hint = hasContentDescription(t("Search chats and messages"))
        waitFor("the empty field is ready", field and hint and isFocused())
        app.onNode(field and hint).assertIsDisplayed()
        app.onNode(field).performTextReplacement("kiln")
        waitFor("the way to empty the search", hasTestTag("search-clear"))
        val typed = app.onNode(field).fetchSemanticsNode().config
        assertTrue(
            "the words are read without a hint",
            typed[SemanticsProperties.EditableText].text == "kiln" && SemanticsProperties.ContentDescription !in typed,
        )
        app.onNodeWithTag("search-clear").performClick()
        waitUntil("the cross is gone") { app.onAllNodes(hasTestTag("search-clear")).fetchSemanticsNodes().isEmpty() }
        app.onNode(field and hint).assertIsDisplayed().assertIsFocused()
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the invitation on returning from search", hasText("Invitation only"))
        checkFilters("Invitations")
        fullyVisible("Invitations")

        toggleConversationFilter("Unread")
        checkFilters("Unread")
        gone("Invitation only")
        waitFor("the manually marked room", hasText("Workshop"))
        gone(chatName)
        runBlocking { mine.setLowPriority(channel, true) }
        waitFor("a low-priority room stays in Unread", hasText("Workshop"))
        select("Studio")
        waitFor("Unread inside the Space", hasText("Workshop"))
        toggleConversationFilter("DMs")
        checkFilters("Unread", "DMs")
        waitFor("no unread DMs inside the Space", hasText(t("No conversations match this filter.")))
        toggleConversationFilter("Unread")
        checkFilters("DMs")
        waitFor("empty DMs inside the Space", hasText(t("No conversations match this filter.")))
        select("All spaces")
        waitFor("the same filter across Spaces", hasText(chatName))
        toggleConversationFilter("Rooms")
        waitFor("the room in Rooms", hasText("Workshop"))
        gone(chatName)
        toggleConversationFilter("Rooms")
        checkFilters()
        waitFor("deselecting the last filter restores the list", hasText(chatName))
        toggleConversationFilter("Mentions")
        waitFor("no mentions", hasText(t("No conversations match this filter.")))
        fullyVisible("Mentions")
        toggleConversationFilter("Unread")
        checkFilters("Unread", "Mentions")
        clearConversationFilters()
        checkFilters()
        waitFor("the whole list again", hasText(chatName))
        waitFor("the folded low-priority section", hasText("${t("Low priority")} (1)"))
        gone("Workshop")
    }

    @Test
    fun everyListOfRooms() {
        val pia = register("pia$run", "pia-secret-1")
        val ada = register("ada$run", "ada-secret-1")
        val adas = peer("ada$run", "ada-secret-1")
        runBlocking {
            adas.setDisplayName("Ada Vermeer")
            adas.setAvatar("image/png", square(0, 71, 171))
        }
        val adaToken = token(adas)
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val piaToken = token(mine)
        val rooms = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = mine.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = rooms.set(list.rooms)
            },
        ).kept()
        fun known(name: String) = waitUntil("$name at pia") { rooms.get().any { it.name == name } }
        runBlocking { mine.setDisplayName("Pia Vermeer") }

        // First an invitation, waited for as the list has it before anything else comes.
        runBlocking { adas.createRoom("Glaze swap", listOf(pia), false, null) }
        waitUntil("the invitation at pia") { rooms.get().any { it.name == "Glaze swap" && it.membership == Membership.INVITED } }
        waitFor("the invitation", hasText(t("Invitation from {name}", "name" to "Ada Vermeer")))

        // Her own rooms, one to leave, and one the server lists.
        val (notes, oldNews, oldStudio) = runBlocking { listOf("Notes", "Old news", "Old studio").map { mine.createRoom(it, emptyList(), false, null) } }
        publicRoom(piaToken, "Kiln share", "kiln-share-$run", null)
        // Ada's: rooms pia is invited to and joins, one she is then banned from, a space
        // with a room she is in and one she is not, a room the server lists, and a
        // conversation of the two of them.
        val (kiln, wheel, noisy) = runBlocking { listOf("Kiln club", "Wheel room", "Noisy corner").map { adas.createRoom(it, listOf(pia), false, null) } }
        val space = runBlocking { adas.createSpace("Pottery club", listOf(pia)) }
        val raku = runBlocking { adas.createRoom("Raku", listOf(pia), false, space) }
        runBlocking { adas.createRoom("Throwing", emptyList(), false, space) }
        publicRoom(adaToken, "Clay swap", "clay-swap-$run", "Buckets of leftover clay")
        val direct = runBlocking { adas.startDirectChat(pia) }
        runBlocking { for (room in listOf(kiln, wheel, noisy, space, raku, direct)) mine.joinRoom(room) }

        // Left, and banned.
        known("Old studio")
        known("Noisy corner")
        runBlocking {
            mine.leaveRoom(oldStudio)
            adas.banMember(noisy, pia, null)
        }
        // (Gone from the list before anything is counted in it.)
        waitUntil("the rooms left gone from the list") { rooms.get().none { it.name == "Old studio" || it.name == "Noisy corner" } }
        // A favourite, and one put aside.
        known("Kiln club")
        known("Old news")
        say(piaToken, oldNews, "The kiln is mended")
        runBlocking {
            mine.setFavourite(kiln, true)
            mine.setLowPriority(oldNews, true)
        }
        // What was said last, in each: by her, by ada, and pia named.
        say(piaToken, notes, "Buy more clay")
        say(adaToken, kiln, "Firing on Friday")
        say(adaToken, kiln, "Bring your own glaze")
        say(adaToken, wheel, "Pia Vermeer, the wheel is free", mention = pia)
        val talk = runBlocking {
            adas.openTimeline(
                direct,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        runBlocking { talk.sendText("See you at the wheel?") }

        // (Notifications not asked about now: the question would stand above the list in each
        // picture.) The offer is a banner: "Not now" first and "Turn on" last, at the end of its
        // line, both text buttons, as every notice over the list (design step 7). "Not now" puts
        // it away. (Only where no test before this one in the same run let notifications in:
        // NotifyTest and CallsTest do, and come before it in the whole suite.) Each button as
        // the merged tree has it, its words in it, and as ButtonLook measures it, in the
        // unmerged one, where its words are a node under it.
        if (app.onAllNodes(hasText(t("Not now"))).fetchSemanticsNodes().isNotEmpty()) {
            shotInEach("banner-notifications")
            fun button(words: String) = hasClickAction() and (hasText(t(words)) or hasAnyChild(hasText(t(words))))
            val notNow = button("Not now")
            val turnOn = button("Turn on")
            look.assertText("Not now", notNow)
            look.assertText("Turn on", turnOn)
            look.assertAnswers("the offer of notifications", notNow, turnOn, look.end(hasTestTag("notify-offer")) - 8f)
            app.onNodeWithText(t("Not now")).performClick()
            waitUntil("the offer put away") { app.onAllNodes(hasTestTag("notify-offer")).fetchSemanticsNodes().isEmpty() }
        }

        // The chronological list, with an invitation at its top. (Each step
        // acts on the list only while it is at its top: a row that is scrolled half under the
        // spaces' chips counts to the accessibility checks as lying over them, which is how
        // Compose reports the bounds of a row half out of its list.)
        waitFor("what waits in the favourite", hasText("Kiln club") and hasContentDescription(t("{unread} unread", "unread" to 2)))
        waitFor("her own last word", hasText("${t("You")}: Buy more clay"))
        // (Named there: an "@" before the count, said so to a screen reader.)
        waitFor("where she was named", hasText("Wheel room") and hasText("@1") and hasContentDescription(t("{unread} unread, with a mention of you", "unread" to 1)))
        waitFor("the conversation with ada", hasText("Ada Vermeer"))
        hopeFor(hasText("Ada Vermeer: See you at the wheel?"))
        waitFor("the space above the list", hasText("Pottery club"))
        still("list")
        // (Who sent it by their Matrix ID as well, a third line: 84, as ListRow has three lines;
        // its answers under it.)
        row("an invitation", hasText("Glaze swap"), 84)
        row("a favourite with something to read", hasText("Kiln club"), 72)
        row("a room of her own, read", hasText("Notes"), 72)
        // The pictures 16 from the edge, the words 16 after them; the headers' folds in line
        // with the pictures, their titles 8 after a fold of 20.
        words("a room", "Kiln club", 72f)
        words("an invitation", t("Invitation from {name}", "name" to "Ada Vermeer"), 72f)
        row("a header that folds its section", hasTestTag("section-Invites"), 48)
        words("a header", "${t("Invites")} (1)", 44f, within = hasTestTag("section-Invites"))

        // A conversation read, then marked as unread with nothing new in it: a dot where a
        // count would be, 10 dp, in the badge's colour (the primary), its end where a count's
        // ground ends, and named to a screen reader; the row keeps its height and its name is
        // in bold. Opened, it is read, and the dot goes with the mark. (Ada's conversation: a
        // row near the top, which the floating "+" does not cover, as it does Notes' end.)
        val dot = hasTestTag("marked-unread")
        val adaRow = hasText("Ada Vermeer") and hasClickAction()
        fun openAndBack(what: String) {
            app.onAllNodes(adaRow).onFirst().performClick()
            waitFor(what, hasTestTag("composer"))
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the list again", hasTestTag("conversation-filter"))
        }
        openAndBack("the conversation with ada, to read it")
        waitUntil("the conversation with ada read") { rooms.get().any { it.id == direct && it.unreadMessages == 0uL && it.unreadNotifications == 0uL } }
        waitUntil("its count gone from its row") { app.onAllNodes(adaRow and hasContentDescription(t("{unread} unread", "unread" to 1))).fetchSemanticsNodes().isEmpty() }
        repeat(3) {
            if (app.onAllNodes(hasText(t("Mark as unread"))).fetchSemanticsNodes().isEmpty()) {
                app.onAllNodes(adaRow).onFirst().performTouchInput { longClick() }
                try {
                    app.waitUntil(8_000) { app.onAllNodes(hasText(t("Mark as unread"))).fetchSemanticsNodes().isNotEmpty() }
                } catch (_: ComposeTimeoutException) {
                    // A long press lost in a loaded emulator: once more.
                }
            }
        }
        waitFor("the way to mark the conversation as unread", hasText(t("Mark as unread")))
        expandSheet()
        app.onNodeWithText(t("Mark as unread")).performClick()
        waitFor("the dot, named, in ada's row", adaRow and hasContentDescription(t("Marked as unread")))
        still("marked-unread")
        val (wide, high) = look.size(dot)
        assertTrue("the dot is $wide by $high dp, not 10 by 10", abs(wide - 10f) < 1f && abs(high - 10f) < 1f)
        // A count's ground, as it is drawn (its node is its figures, inside the ground): 20
        // high, 8 at either side of them, as on iOS and the web; it ends where the row's time
        // ends, 16 from the window's edge, and so does the dot.
        val edge = app.activity.window.decorView.width / dp
        assertTrue("the dot ends at ${look.end(dot)} dp, not 16 from the window's edge at $edge", abs(look.end(dot) - (edge - 16f)) < 1f)
        val count = hasContentDescription(t("{unread} unread", "unread" to 2))
        val countEnd = look.end(count)
        val ground = ground(count, hasText("Kiln club") and hasClickAction())
        assertTrue("a count's ground is ${ground.height} dp high, not 20", abs(ground.height - 20f) < 1f)
        assertTrue("a count's ground begins ${look.start(count) - ground.left} dp before its figures, not 8", abs(look.start(count) - ground.left - 8f) < 1f)
        assertTrue("a count's ground ends ${ground.right - look.end(count)} dp after its figures, not 8", abs(ground.right - look.end(count) - 8f) < 1f)
        assertTrue("a count's ground ends at ${ground.right} dp, not where the dot does, ${look.end(dot)}", abs(ground.right - look.end(dot)) < 1f)
        val drawn = app.onNode(dot, useUnmergedTree = true).captureToImage().toPixelMap().let { it[it.width / 2, it.height / 2] }
        assertTrue(
            "the dot in $drawn, not the primary",
            listOf(LightColors.primary, DarkColors.primary).any { abs(it.red - drawn.red) + abs(it.green - drawn.green) + abs(it.blue - drawn.blue) < 0.06f },
        )
        row("a conversation marked as unread", adaRow, 72)
        val name = mutableListOf<TextLayoutResult>()
        // (Its name, by itself: the words before her message in the line under it are longer.)
        app.onAllNodes(hasText("Ada Vermeer"), useUnmergedTree = true).onFirst().fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(name)
        assertTrue("the name of a conversation marked as unread in bold", (name.first().layoutInput.style.fontWeight ?: FontWeight.Normal) >= FontWeight.SemiBold)
        openAndBack("the conversation marked as unread, open")
        waitUntil("the dot gone once the conversation was read") {
            app.onAllNodes(dot, useUnmergedTree = true).fetchSemanticsNodes().isEmpty() &&
                app.onAllNodes(hasContentDescription(t("Marked as unread"))).fetchSemanticsNodes().isEmpty()
        }
        waitUntil("the mark gone at pia's core too") { rooms.get().none { it.id == direct && it.markedUnread } }

        // The invitation, opened: declined or accepted, the main answer last.
        app.onNodeWithText("Glaze swap").performClick()
        waitFor("the invitation's answers", hasTestTag("decline-ignore"))
        still("invitation")
        if (checking) {
            look.assertAnswers("the invitation's answers", hasTestTag("decline"), hasTestTag("accept"), look.end(hasTestTag("accept")))
            assertTrue("accepted, not joined", app.onAllNodes(hasTestTag("accept") and hasText(t("Accept"))).fetchSemanticsNodes().isNotEmpty())
            look.assertFilled("accepting", hasTestTag("accept"))
            look.assertText("declining", hasTestTag("decline"))
            red("declining and ignoring", hasTestTag("decline-ignore"))
        }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list again", hasTestTag("conversation-filter"))

        // A folded low-priority section shows the total and puts its unread badge at the
        // same horizontal position as a conversation's. It can expand to show the room.
        runBlocking { mine.markRoomUnread(oldNews, true) }
        val list = app.onNodeWithTag("conversation-list")
        val low = hasTestTag("section-Low priority")
        list.performScrollToNode(low)
        waitFor("one unread room put aside", low and hasText("${t("Low priority")} (1)") and hasContentDescription(t("{unread} unread", "unread" to 1)))
        row("a folded header", low, 48)
        assertTrue("the header's unread badge aligns with the row's",
            abs(look.end(hasContentDescription(t("{unread} unread", "unread" to 1)) and hasAnyAncestor(low)) - countEnd) < 1f)
        app.onNode(low).performClick()
        list.performScrollToNode(hasText("Old news"))
        row("a room put aside", hasText("Old news"), 72)
        list.performScrollToNode(hasTestTag("rooms-left"))
        still("put-aside")

        // The rooms left: each with what can be done about it, in a sheet as the other lists
        // are (ListSheet).
        app.onNodeWithTag("rooms-left").performClick()
        val sheet = hasAnyAncestor(hasTestTag("left-rooms"))
        waitFor("the rooms left", hasText("Old studio") and sheet)
        waitFor("the room she was banned from", hasText("Noisy corner") and sheet)
        still("left")
        inASheet("the rooms left", hasTestTag("left-rooms"))
        row("a room left, in a sheet", hasText("Old studio") and sheet, 48)
        // In line with the sheet's title: a picture of 36, then 16.
        words("a room left", "Old studio", 52f, hasText(t("Rooms you left")) and isHeading())
        // Forgetting one lets its history go: red words, not a button of its own.
        if (checking) {
            val forget = hasTestTag("forget-room")
            red("forgetting", forget)
            look.assertText("forgetting", forget)
        }
        back()
        waitUntil("the rooms left closed") { app.onAllNodes(hasTestTag("left-rooms")).fetchSemanticsNodes().isEmpty() }
        list.performScrollToIndex(0)
        waitFor("the rooms again", hasText("${t("You")}: Buy more clay"))
        toggleConversationFilter("Favourites")
        waitFor("the filtered favourite", hasText("Kiln club"))
        still("favourites")
        row("a favourite in the filtered list", hasText("Kiln club"), 72)
        clearConversationFilters()

        // The search's conversations, as the list has them; among them one in which nothing
        // was said yet, as tall as the others.
        app.onNodeWithTag("search-open").performClick()
        waitFor("the search", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("a")
        waitFor("a room found", hasTestTag("chat $raku"))
        waitFor("the conversation with ada found", hasTestTag("chat $direct"))
        waitFor("a room with nothing said in it", hasText("Kiln share") and hasAnyAncestor(hasTestTag("chats")))
        keyboardSettled()
        still("search")
        row("a conversation found", hasTestTag("chat $raku"), 72)
        row("a conversation found with nothing said in it", hasText("Kiln share") and hasAnyAncestor(hasTestTag("chats")), 72)
        words("a conversation found", "Raku", 56f, hasTestTag("search"))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))

        fun roomAction(button: String, name: String) {
            val action = hasText(t(button)) and hasContentDescription(t("$button: {name}", "name" to name)) and hasClickAction()
            val node = app.onNode(action)
            node.assertIsDisplayed().assertIsEnabled()
            assertTrue("$button for $name is a button", node.fetchSemanticsNode().config[SemanticsProperties.Role] == Role.Button)
        }

        // The rooms the server lists: one to join, one she is in. (Where the server lists them:
        // the lab's Synapse does not.)
        if (listsPublicRooms(piaToken, run)) {
            app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
            waitFor("what the + starts", hasTestTag("start-join"))
            expandSheet()
            app.onNodeWithTag("start-join").performClick()
            waitFor("the field for a room to join", hasTestTag("join-sought"))
            app.onNodeWithTag("join-sought").performTextReplacement(run)
            waitFor("a public room to join", hasText("Clay swap"))
            waitFor("a public room she is in", hasText("Kiln share"))
            keyboardSettled()
            still("directory")
            roomAction("Open", "Kiln share")
            roomAction("Join", "Clay swap")
            row("a public room without a topic", hasText("Kiln share"), 72)
            // (With its topic, a third line: 84, as ListRow has three lines.)
            row("a public room with a topic", hasText("Clay swap"), 84)
            words("a public room", "Clay swap", 56f, hasTestTag("join-sought"))
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        }

        // Last, a space with a joined room and one the user can still join.
        app.onNodeWithText("Pottery club").performClick()
        waitFor("the room of the space to join", hasText("Throwing"))
        waitFor("the space's room she is in", hasText("Raku"))
        still("space")
        roomAction("Join", "Throwing")
        row("a room of the space to join", hasText("Throwing"), 72)
        words("a room of the space to join", "Throwing", 72f)
        words("the header over them", t("More in this space"), 16f)
        app.onNodeWithText(t("All spaces")).performClick()
        waitFor("the whole list", hasText("Wheel room"))
        talk.close()
        watching.cancel()
    }

    /** Whether the buttons are checked as well as shown (false only to take pictures of the look before them). */
    private val checking = true
}
