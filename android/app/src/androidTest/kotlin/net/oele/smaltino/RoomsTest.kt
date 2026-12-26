package net.oele.smaltino

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import kotlinx.coroutines.runBlocking
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.File
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.Notifying
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import org.junit.After
import org.junit.Before
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Starting conversations and rooms, what a room's details are for, and its sheet in the list. */
@RunWith(AndroidJUnit4::class)
class RoomsTest : AppTest() {
    // The system's own screen for picking a file is stood in for.
    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() = Intents.release()

    /** What says something of this form, as it is read out. */
    private fun says(form: Regex) = SemanticsMatcher("says $form") { node ->
        node.config.getOrNull(SemanticsProperties.Text).orEmpty().any { form.containsMatchIn(it.text) }
    }

    /** The last choice of the "+" offers only the public link, even inside a filtered space. */
    @Test
    fun invitePeopleToSmaltinoFromTheList() {
        val cancelled = Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null)
        intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(cancelled)
        intending(hasAction(Intent.ACTION_SEND)).respondWith(cancelled)
        register("ivy$run", "ivy-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("the empty list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val studio = runBlocking { mine.createSpace("Studio", emptyList()) }
        runBlocking { mine.createRoom("Clay workshop", emptyList(), false, studio) }
        val chip = hasText("Studio") and hasAnyAncestor(hasContentDescription(t("Spaces")))
        waitFor("the space", chip)
        app.onNode(chip).performClick()
        waitFor("the space selected", hasTestTag("space-info"))
        waitFor("the room in it", hasText("Clay workshop"))
        toggleConversationFilter("Rooms")
        val filter = hasText(t("Rooms")) and hasAnyAncestor(hasTestTag("conversation-filter")) and isSelected()
        val button = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)
        val invite = hasTestTag("start-invite") and hasText(t("Invite people to Smaltino")) and button
        val copy = hasTestTag("start-invite-copy") and hasContentDescription(t("Copy link")) and button
        fun openMenu() {
            app.onNodeWithTag("new").performClick()
            waitFor("the invitation", invite)
            waitFor("a separate copy button", copy)
            expandSheet()
            app.onNode(invite).performScrollTo().assertIsDisplayed()
        }
        fun backInList() {
            waitUntil("the sheet closed") { app.onAllNodes(invite or copy).fetchSemanticsNodes().isEmpty() }
            waitFor("the same filter", filter)
            waitFor("the space still selected", hasTestTag("space-info"))
            waitFor("the room still there", hasText("Clay workshop"))
        }
        val clipboard = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)!!
        fun copied(): String? {
            var value: String? = null
            instrumentation.runOnMainSync { value = clipboard.primaryClip?.getItemAt(0)?.text?.toString() }
            return value
        }
        fun choosers() = Intents.getIntents().filter { it.action == Intent.ACTION_CHOOSER }
        openMenu()
        val order = listOf("person", "room", "space", "join", "invite").map {
            app.onNodeWithTag("start-$it").fetchSemanticsNode().boundsInWindow.top
        }
        assertTrue("the invitation follows all four existing choices", order.zipWithNext().all { (a, b) -> a < b })
        shotInEach("app-invite-menu")
        // (Only now: Android shows what was copied over the sheet's last row for a while.)
        instrumentation.runOnMainSync { clipboard.setPrimaryClip(ClipData.newPlainText("test", "before")) }
        back()
        backInList()
        assertTrue("dismissing does not share", choosers().isEmpty())
        assertEquals("before", copied())

        // Enter on the row, like a tap, opens Android's chooser. No recipient is selected.
        openMenu()
        instrumentation.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_TAB)
        app.onNode(invite).requestFocus()
        waitFor("the invitation focused", invite and isFocused())
        app.onNode(invite).performKeyInput { pressKey(Key.Enter) }
        waitUntil("Android's chooser") { choosers().size == 1 }
        @Suppress("DEPRECATION")
        val offered = choosers().single().getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        assertEquals(Intent.ACTION_SEND, offered.action)
        assertEquals("text/plain", offered.type)
        assertEquals(setOf(Intent.EXTRA_TEXT), offered.extras!!.keySet())
        assertEquals("https://smaltino.org/", offered.getStringExtra(Intent.EXTRA_TEXT))
        assertTrue("no recipient or attachment", offered.data == null && offered.component == null && offered.getPackage() == null)
        // Android can also put the text in ClipData while preparing a send intent.
        offered.clipData?.let { clip ->
            assertEquals(1, clip.itemCount)
            val item = clip.getItemAt(0)
            assertEquals("https://smaltino.org/", item.text.toString())
            assertTrue("plain text only", item.uri == null && item.intent == null && item.htmlText == null)
        }
        backInList()
        assertEquals("before", copied())
        shot("app-invite-cancelled")

        openMenu()
        app.onNode(copy).performClick()
        waitFor("copy confirmed", hasText(t("Link copied.")) and hasAnyAncestor(hasTestTag("toast")))
        backInList()
        assertEquals("https://smaltino.org/", copied())
        shot("app-invite-copied")
        openMenu()
        app.onNodeWithTag("start-join").performClick()
        waitFor("Join still opens the room search", hasTestTag("join-sought"))
        assertEquals("no further chooser", 1, choosers().size)
        assertTrue("no direct send", Intents.getIntents().none { it.action == Intent.ACTION_SEND })
    }

    @Test
    fun startAConversationAndRunARoom() {
        val eve = register("eve$run", "eve-secret-1")
        val fay = register("fay$run", "fay-secret-1")
        val gus = register("gus$run", "gus-secret-1")
        val fays = peer("fay$run", "fay-secret-1")
        val atFay = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = fays.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = atFay.set(list.rooms)
            },
        ).kept()

        signIn("eve$run", "eve-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))

        // A conversation with someone found by their address: it opens, and they are invited.
        // (Started from the "+" in the corner, from its sheet of what it starts.) Each way
        // from the "+" has its field ready to type in, untouched.
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-space"))
        app.onNodeWithTag("start-person").performClick()
        waitFor("the field for finding someone", hasTestTag("people"))
        typeAtOnce("people", fay)
        waitFor("fay, found", hasText("fay$run"))
        app.onNodeWithText("fay$run").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitUntil("the invitation to talk, at fay") {
            atFay.get().any { it.membership == Membership.INVITED && it.isDirect }
        }
        shot("direct")
        // Its name leads to the conversation's info, as a room's does:
        // who is in it and its files, without the settings of a room of more.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the conversation's info, from its name", hasText(t("Room info")))
        waitFor("the way to who is in it", hasTestTag("people-row"))
        assertTrue("no settings in a conversation of two", app.onAllNodes(hasTestTag("room-settings")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A room of one's own, with a name.
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        // A room that is there already is joined from the "+" too: one the server lists, or
        // any by its address. (That it is then joined is the core's own test and the web
        // client's; here, that the way to it is there.)
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-join"))
        app.onNodeWithTag("start-join").performClick()
        waitFor("the field for a room to join", hasTestTag("join-sought"))
        // The buttons of the rooms the server lists all say "Join"; to a screen reader each says
        // which room. (The lab's Synapse can list none.)
        val join = hasText(t("Join")) and hasClickAction()
        waitFor("public rooms or an empty directory", join or hasText(t("This server lists no public rooms.")))
        for (button in app.onAllNodes(join).fetchSemanticsNodes()) {
            val label = button.config[SemanticsProperties.ContentDescription].single()
            val start = t("Join: {name}", "name" to "")
            assertTrue("the room to join, not “$label”", label.startsWith(start) && label.length > start.length)
        }
        typeAtOnce("join-sought", "#pottery:example.org")
        waitFor("the offer to join it by its address", hasText(t("Join {address}", "address" to "#pottery:example.org")))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-room"))
        app.onNodeWithTag("start-room").performClick()
        waitFor("the field for the room's name", hasTestTag("room-name"))
        typeAtOnce("room-name", "Kiln rota")
        // Someone is invited as the room is made.
        app.onNodeWithTag("people").performTextReplacement(gus)
        waitFor("gus, found", hasText("gus$run"))
        app.onNodeWithText("gus$run").performClick()
        waitFor("gus among those to invite", hasContentDescription(t("Do not invite {name}", "name" to "gus$run")))
        keyboardSettled()
        app.onNodeWithTag("create-room").performScrollTo().performClick()
        waitFor("the new room", hasTestTag("composer"))

        // A message is pinned by who runs the room, found among the pinned ones, and unpinned.
        app.onNodeWithTag("composer").performTextReplacement("the rota hangs by the door")
        send()
        waitFor("the message", hasText("the rota hangs by the door"))
        waitFor("the mark that it was sent", hasContentDescription(t("Sent")))
        app.onNode(hasText("the rota hangs by the door")).performTouchInput { longClick() }
        waitFor("the way to pin it", hasText(t("Pin")))
        expandSheet()
        app.onNodeWithText(t("Pin")).performScrollTo().performClick()
        waitFor("the pinned ones, in the bar", hasContentDescription(t("1 pinned message")))
        waitUntil("the mark of it on the message") { app.onAllNodes(hasTestTag("pin-mark"), useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
        // The room's info has a row for what is pinned, how many before its chevron, as in
        // Element X: it opens the same list, over the conversation.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the way to what is pinned, in the room's info", hasTestTag("pinned-row") and hasText("1"))
        app.onNodeWithTag("pinned-row").performClick()
        waitFor("the pinned message, listed over the conversation", hasTestTag("pinned-message"))
        back()
        waitUntil("the sheet put away") { app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() }
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("1 pinned message")).performClick()
        waitFor("the pinned message, listed", hasTestTag("pinned-message"))
        shot("pinned")
        inASheet("the pinned messages", hasTestTag("pinned-list"))
        // (The words of a pinned message, and the mark, are read with it as one.)
        waitFor("when it was sent", hasTestTag("pinned-message") and says(Regex("[0-9]{1,2}:[0-9]{2}")))
        val corrected = hasTestTag("pinned-message") and hasText(t("(edited)"))
        assertTrue("not corrected", app.onAllNodes(corrected).fetchSemanticsNodes().isEmpty())
        // Corrected, it is listed as it reads now, marked as corrected as in the
        // conversation.
        back()
        waitUntil("the sheet put away") { app.onAllNodes(hasTestTag("pinned-list")).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText("the rota hangs by the door")).performTouchInput { longClick() }
        waitFor("what can be done with one's own message", hasText(t("Edit")))
        app.onNodeWithText(t("Edit")).performClick()
        waitFor("the card that says what is corrected", hasContentDescription(t("Editing your message")))
        app.onNodeWithTag("composer").performTextReplacement("the rota hangs by the back door")
        app.onNodeWithContentDescription(t("Save")).performClick()
        waitFor("the corrected message", hasText("the rota hangs by the back door"))
        app.onNodeWithContentDescription(t("1 pinned message")).performClick()
        waitFor("the pinned message, as it reads now", hasTestTag("pinned-message") and hasText("the rota hangs by the back door"))
        waitFor("the mark that it was corrected", corrected)
        shot("pinned-edited")
        app.onNodeWithText(t("Unpin")).performClick()
        waitFor("nothing pinned any more", hasText(t("Nothing is pinned here any more.")))
        // A sheet (as the other lists are): it goes with the back key.
        back()
        waitUntil("the pinned ones gone from the bar") {
            app.onAllNodes(hasContentDescription(t("1 pinned message"))).fetchSemanticsNodes().isEmpty()
        }

        // Its details are behind its name, picture and the line under them in the bar, one
        // button that says where it leads; there is no "i" beside them. A topic for it, and a guest.
        waitFor("the room's name above it", hasText("Kiln rota"))
        val toInfo = SemanticsMatcher("one button to the room's info") {
            it.config.getOrNull(SemanticsProperties.Role) == Role.Button &&
                it.config.getOrNull(SemanticsActions.OnClick)?.label == t("Show the room info")
        }
        waitFor("the room's name, a button to its info", hasTestTag("room-title") and hasText("Kiln rota", substring = true) and toInfo)
        assertTrue("no \"i\" in the bar", app.onAllNodes(hasContentDescription(t("Room info"))).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        waitFor("its maker and the one invited as it was made", hasText(t("People ({size})", "size" to 2)))
        app.onNodeWithTag("edit-room").performClick()
        waitFor("the field for the topic", hasTestTag("room-topic"))
        app.onNodeWithTag("room-topic").performTextReplacement("Who fires when")
        app.onNodeWithText(t("Save")).performClick()
        waitFor("the topic", hasText("Who fires when"))

        // How the room is run: who may join is changed, and is still so on a second look.
        app.onNodeWithTag("room-settings").performClick()
        waitFor("the room's settings", hasText(t("Security & privacy")))
        // (Rows with a radio each, all of them seen: as the room was made, invited only.)
        waitFor("who may join, as the room was made", hasTestTag("joining-invited") and isSelected())
        // (A room in no space: nothing for the members of one.)
        assertTrue("nothing for a space", app.onAllNodes(hasTestTag("joining-space-members")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("joining-anyone").performScrollTo().performClick()
        waitFor("the new choice, shown", hasTestTag("joining-anyone") and isSelected())
        // Held once the server has it: the others not chosen, and the rows to be touched again.
        waitUntil("the choice held") {
            app.onAllNodes(hasTestTag("joining-invited") and isSelected()).fetchSemanticsNodes().isEmpty() &&
                app.onAllNodes(hasTestTag("joining-anyone") and isSelected() and isEnabled()).fetchSemanticsNodes().isNotEmpty()
        }
        shot("room-settings")
        // A page of the info, as its people and files are: back leads there.
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the info again", hasTestTag("room-settings"))
        app.onNodeWithTag("room-settings").performClick()
        waitFor("the choice, kept", hasTestTag("joining-anyone") and isSelected())
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the info again", hasTestTag("room-roles"))
        // Its people are a page of the info: from the name, the info, then the people; back
        // leads to the info, and from there to the conversation.
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info, from its name", hasTestTag("people-row"))
        app.onNodeWithTag("people-row").performClick()
        waitFor("the room's people, from its info", hasTestTag("people-search"))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room's info again", hasTestTag("people-row"))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))

        // A picture for the room, picked from the device's files.
        val mine = AtomicReference<List<RoomSummary>>(emptyList())
        val own = (account.stage.value as Stage.SignedIn).client.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = mine.set(list.rooms)
            },
        ).kept()
        val picture = File(instrumentation.targetContext.cacheDir, "rota.png")
        picture.outputStream().use {
            Bitmap.createBitmap(300, 200, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(190, 80, 30)) }
                .compress(Bitmap.CompressFormat.PNG, 100, it)
        }
        intending(hasAction(Intent.ACTION_GET_CONTENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(Uri.fromFile(picture))))
        app.onNodeWithText(t("Change picture")).performClick()
        waitUntil("the room's picture") { mine.get().any { it.name == "Kiln rota" && it.avatarUrl != null } }
        own.cancel()
        // A touch on the room's picture shows it by itself.
        waitFor("the room's picture, to touch", hasContentDescription(t("Picture of {name}", "name" to "Kiln rota")))
        app.onNode(hasContentDescription(t("Picture of {name}", "name" to "Kiln rota"))).performClick()
        waitFor("the room's picture by itself", hasContentDescription(t("{name}, full size", "name" to "Kiln rota")))
        shot("room-picture")
        app.onNode(hasContentDescription(t("Back to {room}", "room" to "Kiln rota"))).performClick()
        waitUntil("the room's picture by itself gone") {
            app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "Kiln rota"))).fetchSemanticsNodes().isEmpty()
        }
        // (Its field ready to type in, untouched, as the dialog opens.)
        app.onNodeWithText(t("Invite")).performClick()
        waitFor("the invitation's title", hasText(t("Invite to {name}", "name" to "Kiln rota")))
        waitFor("the field for finding someone", hasTestTag("people"))
        typeAtOnce("people", fay)
        waitFor("fay, found", hasText("fay$run"))
        app.onNodeWithText("fay$run").performClick()
        // (Said in a toast at the foot of the room's info, over what is there.)
        waitFor("word that fay was invited", hasText(t("Invited {who}.", "who" to "fay$run"), substring = true) and hasAnyAncestor(hasTestTag("toast")))
        // The people have a screen of their own: in groups, and searched by name.
        waitFor("three people now", hasText(t("People ({size})", "size" to 3)))
        app.onNodeWithTag("people-row").performClick()
        waitFor("the search among the people", hasTestTag("people-search"))
        waitFor("the one who runs the room", hasText("${t("Admins")} (1)"))
        waitFor("fay among the people, invited as gus was", hasText("${t("Invited")} (2)"))
        app.onNodeWithTag("people-search").performTextReplacement("nobody at all")
        waitFor("nobody found", hasText(t("Nobody here by that name.")))
        app.onNodeWithTag("people-search").performTextReplacement("FAY")
        waitFor("fay, found", hasText("${t("Invited")} (1)"))
        waitUntil("the others left out") { app.onAllNodes(hasText("${t("Admins")} (1)")).fetchSemanticsNodes().isEmpty() }
        shot("people")
        waitUntil("the invitation to the room, at fay") {
            atFay.get().any { it.name == "Kiln rota" && it.membership == Membership.INVITED }
        }
        shot("details")

        // Someone's own details: the invitation can be taken back from there.
        app.onNode(hasText("fay$run")).performClick()
        waitFor("what can be done about fay", hasText(t("Take back invitation")))
        shot("person")
        app.onNodeWithText(t("Take back invitation")).performClick()
        waitFor("the question", hasText(t("Take back")))
        app.onNodeWithText(t("Take back")).performClick()
        waitUntil("fay gone from the people") { app.onAllNodes(hasText("fay$run")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("two people again", hasText(t("People ({size})", "size" to 2)))
        waitUntil("no invitation left at fay") { atFay.get().none { it.name == "Kiln rota" } }

        // The line in the conversation that says fay was invited leads to her as well, though
        // she is not in the room. From there she can be banned from it, and the ban lifted.
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        val line = hasText(t("You invited {who}", "who" to "fay$run"))
        revealRoomChange(line)
        waitFor("the line about fay's invitation", line)
        waitFor("the line about taking it back", hasText(t("You withdrew {who}'s invitation", "who" to "fay$run")))
        app.onNode(line).performClick()
        waitFor("fay, not in the room", hasText(t("Not in this room.")))
        waitFor("that she can be banned", hasText(t("Ban from room")))
        app.onNodeWithText(t("Ban from room")).performClick()
        waitFor("the question", hasText(t("Ban")))
        app.onNodeWithTag("ban-reason").performTextReplacement("glaze thief")
        app.onNodeWithText(t("Ban")).performClick()
        waitUntil("the closer look gone") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }
        waitFor("the line that says so, and why", hasText("${t("You banned {who}", "who" to "fay$run")}: glaze thief"))
        app.onNode(line).performClick()
        waitFor("fay, banned, and why", hasText(t("Banned from this room. Reason: {reason}", "reason" to "glaze thief")))
        shot("banned")
        app.onNodeWithText(t("Close")).performClick()
        // The room's details list her among the banned; from there the ban is lifted.
        app.onNodeWithTag("room-title").performClick()
        waitFor("word of the banned in the details", hasText(t("{n} banned", "n" to 1)))
        app.onNodeWithTag("people-row").performClick()
        waitFor("the banned, listed", hasText(t("Banned ({size})", "size" to 1)))
        app.onNode(hasText("glaze thief")).performClick()
        waitFor("fay, banned, from the list", hasText(t("Unban")))
        app.onNodeWithText(t("Unban")).performClick()
        waitUntil("nobody listed as banned") { app.onAllNodes(hasText(t("Banned ({size})", "size" to 1))).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room's info behind the people", hasText(t("Room info")))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the line that says the ban is lifted", hasText(t("You unbanned {who}", "who" to "fay$run")))
        // (Among the changes put in one line, which are put away again on the way back.)
        revealRoomChange(line)
        app.onNode(line).performClick()
        waitFor("that she can be banned again", hasText(t("Ban from room")))
        // Reported, with why: they are not told.
        app.onNodeWithTag("report-person").performClick()
        waitFor("the question", hasText(t("Report {name}?", "name" to "fay$run")))
        app.onNodeWithTag("report-reason").performTextReplacement("rings at midnight")
        app.onNodeWithTag("report-person-confirm").performClick()
        // The closer look closes, and the conversation says so in its toast.
        waitUntil("the closer look gone again") { app.onAllNodes(hasText(t("Close"))).fetchSemanticsNodes().isEmpty() }
        waitFor("said so", hasText(t("Reported.")) and hasAnyAncestor(hasTestTag("toast")))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info again", hasText(t("Room info")))

        // The whole room reported, with why, from its info.
        app.onNodeWithTag("report-room").performScrollTo().performClick()
        waitFor("the question", hasText(t("Report this room?")))
        app.onNodeWithTag("report-room-reason").performTextReplacement("nothing but noise")
        app.onNodeWithTag("report-room-confirm").performClick()
        waitFor("said so", hasText(t("Reported.")) and hasAnyAncestor(hasTestTag("toast")))
        // (Gone again before the row under it is touched: with how much is heard of the room
        // above them, the room's last rows are at the page's foot, where the toast stands.)
        waitUntil("the toast gone") { app.onAllNodes(hasTestTag("toast")).fetchSemanticsNodes().isEmpty() }

        // Leaving asks first, and leads back to the list, where the room is no more.
        app.onNodeWithTag("leave-room").performScrollTo().performClick()
        waitFor("the question", hasText(t("Leave {name}?", "name" to "Kiln rota")))
        app.onNodeWithText(t("Leave")).performClick()
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        waitUntil("the room gone from the list") {
            app.onAllNodes(hasText("Kiln rota")).fetchSemanticsNodes().isEmpty()
        }

        // An invitation from fay, declined with her ignored from then on: asked once more.
        runBlocking { fays.createRoom("Noise", listOf(eve), false, null) }
        waitFor("the invitation", hasText("Noise"))
        app.onNodeWithText("Noise").performClick()
        waitFor("the way to decline and ignore", hasTestTag("decline-ignore"))
        app.onNodeWithTag("decline-ignore").performClick()
        waitFor("the question", hasText(t("Decline and ignore {name}?", "name" to "fay$run")))
        app.onNodeWithTag("decline-ignore-confirm").performClick()
        waitUntil("the invitation gone") { app.onAllNodes(hasText("Noise")).fetchSemanticsNodes().isEmpty() }
        watching.cancel()
    }

    /**
     * A change to someone's place in a room that someone else made says who made it, by the
     * name the conversation knows them by, and why where they said so: Ida, who runs the room, bans Jon with a reason over two lines, shown as
     * one, and lifts the ban again. As on the web and iOS.
     */
    @Test
    fun aChangeSomeoneElseMadeSaysWhoMadeItAndWhy() {
        val hal = register("hal$run", "hal-secret-1")
        register("ida$run", "ida-secret-1")
        val jon = register("jon$run", "jon-secret-1")
        val idas = peer("ida$run", "ida-secret-1")
        val jons = peer("jon$run", "jon-secret-1")
        runBlocking { idas.setDisplayName("Ida Kiln") }
        signIn("hal$run", "hal-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val shed = runBlocking { idas.createRoom("Glaze shed", listOf(hal, jon), false, null) }
        runBlocking {
            jons.joinRoom(shed)
            account.everyone().single().joinRoom(shed)
        }
        waitFor("the room", hasText("Glaze shed"))
        app.onNodeWithText("Glaze shed").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        revealRoomChange(hasText(t("{actor} invited {who}", "actor" to "Ida Kiln", "who" to "hal$run")))
        waitFor("who invited the user, by her name", hasText(t("{actor} invited {who}", "actor" to "Ida Kiln", "who" to "hal$run")))
        revealRoomChange(hasText(t("{who} joined", "who" to "jon$run")))
        waitFor("what jon did himself", hasText(t("{who} joined", "who" to "jon$run")))
        runBlocking { idas.banMember(shed, jon, "glaze in\nthe sink") }
        waitFor("jon banned by Ida, and why", hasText("${t("{actor} removed and banned {who}", "actor" to "Ida Kiln", "who" to "jon$run")}: glaze in the sink"))
        shot("banned-by-someone-else")
        runBlocking { idas.unbanMember(shed, jon) }
        waitFor("the ban lifted by Ida", hasText(t("{actor} unbanned {who}", "actor" to "Ida Kiln", "who" to "jon$run")))
    }

    private val selectedHearing = isSelected() and (
        hasTestTag("hear-default") or hasTestTag("hear-all") or hasTestTag("hear-mentions") or hasTestTag("hear-mute")
    )

    /** The words of the choice to follow the account, which says what it has now. */
    private fun byDefault(mode: String) = t("Default ({mode})", "mode" to t(mode))

    @Test
    fun reportingARoomFromTheList() {
        register("ivy$run", "ivy-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val shelf = runBlocking {
            mine.createRoom("Kiln rota", emptyList(), false, null)
            mine.createRoom("Glaze shelf", emptyList(), false, null)
        }
        waitFor("both rooms", hasText("Kiln rota"))
        waitFor("both rooms", hasText("Glaze shelf"))

        fun ask(name: String, why: String) {
            app.onNodeWithText(name).performTouchInput { longClick() }
            waitFor("the sheet for $name", hasTestTag("room-menu-head") and hasText(name))
            expandSheet()
            waitFor("reporting offered for the joined room", hasTestTag("report-room-list"))
            val leave = app.onNodeWithText(t("Leave room")).performScrollTo().assertIsDisplayed().fetchSemanticsNode().boundsInRoot
            val report = app.onNode(hasTestTag("report-room-list") and hasText(t("Report room"))).assertIsDisplayed()
            assertEquals("Report immediately before Leave", leave.top, report.fetchSemanticsNode().boundsInRoot.bottom, 1f)
            report.performClick()
            waitFor("the question", hasText(t("Report this room?")))
            app.onNodeWithTag("room-menu-head").assertDoesNotExist()
            app.onNode(hasTestTag("report-room-target") and hasText(name)).assertIsDisplayed()
            val reason = app.onNodeWithTag("report-room-reason")
            assertEquals("a fresh reason", "", reason.fetchSemanticsNode().config[SemanticsProperties.EditableText].text)
            reason.performTextReplacement(why)
            waitFor("the reason for reporting $name", hasTestTag("report-room-reason") and hasText(why))
            app.onNodeWithTag("report-room-confirm").assertIsDisplayed()
        }

        // Cancelling restores the same sheet and must not carry a reason into another room.
        ask("Glaze shelf", "not meant for the other room")
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("report-room-reason")).fetchSemanticsNodes().isEmpty() }
        waitFor("the same sheet back", hasTestTag("room-menu-head") and hasText("Glaze shelf"))
        expandSheet()
        app.onNodeWithTag("report-room-list").performScrollTo().assertIsDisplayed()
        fun sheetGone() = app.onAllNodes(hasTestTag("room-menu-head")).fetchSemanticsNodes().isEmpty()
        back()
        // (Drawn all the way up, as here, Material's sheet comes down to halfway first.)
        if (runCatching { app.waitUntil(5_000) { sheetGone() } }.isFailure) back()
        waitUntil("the sheet gone") { sheetGone() }
        app.onNodeWithText(t("Reported.")).assertDoesNotExist()

        ask("Kiln rota", "nothing but noise")
        shotInEach("report-from-list")
        app.onNodeWithTag("report-room-confirm").performClick()
        waitFor("the server accepted the report", hasText(t("Reported.")) and hasAnyAncestor(hasTestTag("toast")))
        app.onNodeWithTag("room-menu-head").assertDoesNotExist()
        app.onNodeWithTag("report-room-confirm").assertDoesNotExist()
        app.onNodeWithText("Kiln rota").assertIsDisplayed()
        app.onNodeWithText("Glaze shelf").assertIsDisplayed()

        // Membership can change while the confirmation is open.
        ask("Glaze shelf", "never sent")
        runBlocking { mine.leaveRoom(shelf) }
        waitUntil("the sheet and question closed with the room") {
            app.onAllNodes(hasTestTag("room-menu-head") or hasTestTag("report-room-confirm") or hasText("Glaze shelf")).fetchSemanticsNodes().isEmpty()
        }
        app.onNodeWithText("Kiln rota").assertIsDisplayed()
    }

    /**
     * A room's sheet in the list follows how much is heard of the room while it is open: the
     * room muted on another device (through the server, as the SDK mutes: a rule of the
     * room's own, before all the others) shows there without the sheet being opened again.
     * As in the browser tests.
     */
    @Test
    fun aRoomsSheetFollowsHowMuchIsHeardOfIt() {
        register("ivy$run", "ivy-secret-1")
        val elsewhere = peer("ivy$run", "ivy-secret-1")
        val room = runBlocking { elsewhere.createRoom("Glaze shelf", emptyList(), false, null) }
        signInAnotherDevice("ivy$run", "ivy-secret-1")
        waitFor("the room in the list", hasText("Glaze shelf"))
        app.onNode(hasText("Glaze shelf")).performTouchInput { longClick() }
        waitFor("what can be done about the room", hasText(t("Notifications")))
        waitFor("every message by default", isSelected() and hasText(byDefault("All messages")))
        val rule = JSONObject()
            .put("conditions", JSONArray().put(JSONObject().put("kind", "event_match").put("key", "room_id").put("pattern", room)))
            .put("actions", JSONArray())
        val token = JSONObject(elsewhere.session()).getString("access_token")
        send("PUT", "/_matrix/client/v3/pushrules/global/override/${URLEncoder.encode(room, "UTF-8")}", rule, token)
        waitFor("the room muted, in the sheet that stayed open", isSelected() and hasText(t("Mute")))
        assertEquals("choices marked", 1, app.onAllNodes(selectedHearing).fetchSemanticsNodes().size)
        // The default changes, but the mute stays until the room is set back to Default.
        runBlocking { elsewhere.setDefaultHearing(true, Notifying.MENTIONS) }
        waitFor("the updated account setting", hasText(byDefault("Mentions only")))
        waitFor("still muted", isSelected() and hasText(t("Mute")))
        expandSheet()
        app.onNodeWithTag("hear-default").performScrollTo().performClick()
        waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasText("Glaze shelf")).performTouchInput { longClick() }
        waitFor("the room follows the account again", isSelected() and hasText(byDefault("Mentions only")))
        assertEquals("only Default marked", 1, app.onAllNodes(selectedHearing).fetchSemanticsNodes().size)
        back()
        waitUntil("the sheet gone again") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
    }

    /**
     * A room's sheet opens halfway, where the bottom edge of the screen cuts through one of its
     * rows: what shows of that row is not there to be touched by mistake, at the usual size of
     * text and at twice it. Every row of the sheet that can be touched shows at least 48dp of
     * itself; drawn up, the sheet has the lower rows to touch, and "Mute" mutes. The back key
     * lets a drawn-up sheet down to halfway first, as Material's does, and the row cut off
     * there is out of reach again. (On a 1080 by 2400 screen at 420dpi, 18dp of "Mute" stood
     * at the bottom edge, and could be touched.)
     */
    @Test
    fun aRoomsSheetOpenedHalfwayLeavesNoSliverOfARowToTouch() {
        register("una$run", "una-secret-1")
        val elsewhere = peer("una$run", "una-secret-1")
        runBlocking { elsewhere.createRoom("Slip trail", emptyList(), false, null) }
        signInAnotherDevice("una$run", "una-secret-1")
        waitFor("the room in the list", hasText("Slip trail"))
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        fun touchable(where: String) = noSliverToTouch(where, "Slip trail")
        try {
            for ((scale, size) in listOf(1f to "usual", 2f to "large")) {
                if (scale != 1f) {
                    fontScale(scale)
                    startAgain()
                    waitFor("the room in the list, at twice the size", hasText("Slip trail"))
                }
                app.onNode(hasText("Slip trail")).performTouchInput { longClick() }
                waitFor("what can be done about the room", hasText(t("Notifications")))
                waitFor("every message heard, as the room was made", isSelected() and hasText(byDefault("All messages")))
                app.waitForIdle()
                touchable("halfway, at the $size size")
                shot("room-sheet-halfway-$size")
                expandSheet()
                touchable("drawn up, at the $size size")
                val mute = app.onNodeWithText(t("Mute")).performScrollTo()
                assertTrue("“Mute” whole, at the $size size", mute.fetchSemanticsNode().boundsInWindow.height >= 48 * dp - 1)
                if (scale == 1f) {
                    back()
                    waitFor("the sheet halfway again", SemanticsMatcher.keyIsDefined(SemanticsActions.Expand))
                    touchable("halfway again, at the $size size")
                    back()
                    waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
                } else {
                    mute.performClick()
                    waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
                    waitFor("the muted mark on the room", hasText("Slip trail") and hasContentDescription(t("Muted")))
                }
            }
        } finally {
            usualFontScale()
        }
    }

    /**
     * How much to hear of a room is chosen in its info as well as from its sheet in the list,
     * as on the web and iOS: four rows under "Notifications", the one that holds chosen. The
     * server keeps what is chosen in either, and the other shows the same. The info follows a
     * choice made on another device while it is open. As in the browser tests.
     */
    @Test
    fun howMuchToHearOfARoomIsChosenInItsInfo() {
        val ida = register("ida$run", "ida-secret-1")
        val elsewhere = peer("ida$run", "ida-secret-1")
        val room = runBlocking { elsewhere.createRoom("Bell tower", emptyList(), false, null) }
        val token = JSONObject(elsewhere.session()).getString("access_token")
        /** What the server keeps for the room: its own rules, as the SDK writes them (mute an override, the others a room rule). */
        fun kept(): String {
            val rules = JSONObject(send("GET", "/_matrix/client/v3/pushrules/", "", token)).getJSONObject("global")
            fun own(kind: String): JSONObject? = rules.optJSONArray(kind)?.let { all ->
                (0 until all.length()).map { all.getJSONObject(it) }.firstOrNull { it.optString("rule_id") == room }
            }
            if (own("override") != null) return "mute"
            val actions = own("room")?.getJSONArray("actions") ?: return "default"
            return if ((0 until actions.length()).any { actions.opt(it) == "notify" }) "all" else "mentions"
        }
        fun openInfo() {
            app.onNodeWithText("Bell tower").performClick()
            waitFor("the way to the room's info", hasTestTag("room-title"))
            app.onNodeWithTag("room-title").performClick()
            waitFor("the room's info", hasText(t("Room info")))
            // (Its foot, where how much is heard of it stands before what can be done with it.)
            waitFor("the way to export it", hasTestTag("export-room"))
            app.onNodeWithTag("export-room").performScrollTo()
        }
        signInAnotherDevice("ida$run", "ida-secret-1")
        waitFor("the room in the list", hasText("Bell tower"))
        openInfo()
        waitFor("how much is heard of it", hasTestTag("notifications-head"))
        val following = hasTestTag("hear-default") and isSelected()
        waitFor("every message by default", following and hasText(byDefault("All messages")))
        app.onNodeWithTag("notifications-head").performScrollTo()
        shotInEach("room-notify-info")
        // A choice equal to the default is still a room rule. It survives the account changing.
        app.onNodeWithTag("hear-all").performScrollTo().performClick()
        waitFor("all messages explicitly", hasTestTag("hear-all") and isSelected())
        assertEquals("only All marked", 1, app.onAllNodes(selectedHearing).fetchSemanticsNodes().size)
        waitUntil("an explicit rule at the server") { kept() == "all" }
        runBlocking { elsewhere.setDefaultHearing(true, Notifying.MENTIONS) }
        waitFor("the changed default in the open info", hasText(byDefault("Mentions only")))
        waitFor("All still chosen", hasTestTag("hear-all") and isSelected())
        app.onNodeWithTag("hear-default").performScrollTo().performClick()
        waitFor("back to the default", following and hasText(byDefault("Mentions only")))
        waitUntil("the room rule gone at the server") { kept() == "default" }
        runBlocking { elsewhere.setDefaultHearing(true, Notifying.ALL) }
        waitFor("following the changed account setting", following and hasText(byDefault("All messages")))
        app.onNodeWithTag("hear-mentions").performScrollTo().performClick()
        waitFor("mentions only, chosen", hasTestTag("hear-mentions") and isSelected())
        assertEquals("choices marked", 1, app.onAllNodes(selectedHearing).fetchSemanticsNodes().size)
        waitUntil("mentions only, at the server") { kept() == "mentions" }
        shotInEach("room-notify")

        // The room's sheet in the list says the same; muted there, the info says so as it opens.
        back()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        app.onNode(hasText("Bell tower")).performTouchInput { longClick() }
        waitFor("mentions only, in the room's sheet", isSelected() and hasText(t("Mentions only")))
        expandSheet()
        app.onNodeWithText(t("Mute")).performClick()
        waitUntil("the sheet gone") { app.onAllNodes(hasText(t("Notifications"))).fetchSemanticsNodes().isEmpty() }
        waitUntil("muted, at the server") { kept() == "mute" }
        openInfo()
        waitFor("muted, in the info", hasTestTag("hear-mute") and isSelected())

        // Heard of again on another device while the info is open: it follows.
        send("DELETE", "/_matrix/client/v3/pushrules/global/override/${URLEncoder.encode(room, "UTF-8")}", "", token)
        waitFor("the other device restored the default in the open info", following and hasText(byDefault("All messages")))
        assertEquals("choices marked", 1, app.onAllNodes(selectedHearing).fetchSemanticsNodes().size)
        // Muted once more, from the info: the server has that too.
        app.onNodeWithTag("hear-mute").performScrollTo().performClick()
        waitFor("muted, chosen in the info", hasTestTag("hear-mute") and isSelected())
        waitUntil("muted, at the server, again") { kept() == "mute" }

        // Kept among the favourites from the info too, as in Element X: a switch, which the
        // server keeps as the room's tag; and off again.
        fun favourite() = JSONObject(
            send("GET", "/_matrix/client/v3/user/${URLEncoder.encode(ida, "UTF-8")}/rooms/${URLEncoder.encode(room, "UTF-8")}/tags", "", token),
        ).getJSONObject("tags").has("m.favourite")
        app.onNodeWithTag("favourite-room").performScrollTo()
        waitFor("not a favourite, as the room was made", hasTestTag("favourite-room") and isOff())
        app.onNodeWithTag("favourite-room").performClick()
        waitFor("a favourite, in the info", hasTestTag("favourite-room") and isOn())
        waitUntil("a favourite, at the server") { favourite() }
        app.onNodeWithTag("favourite-room").performClick()
        waitFor("not a favourite again, in the info", hasTestTag("favourite-room") and isOff())
        waitUntil("not a favourite, at the server") { !favourite() }
    }

    /**
     * A space, from the "+": once it is made it is chosen above the list, and a room made
     * then goes into it. The room's settings say that the space's members may join it, naming
     * the space; set to let them in and have anyone else ask, it is so on a second look.
     */
    @Test
    fun aSpaceIsMadeAndARoomInIt() {
        register("hal$run", "hal-secret-1")
        signIn("hal$run", "hal-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-space"))
        shot("new-sheet")
        app.onNodeWithTag("start-space").performClick()
        waitFor("the field for the space's name", hasTestTag("space-name"))
        app.onNodeWithTag("space-name").performTextReplacement("Pottery club")
        keyboardSettled()
        app.onNodeWithTag("create-space").performScrollTo().performClick()
        waitFor("the list, with the new space chosen above it and nothing in it yet", hasText(t("You are in none of this space's rooms yet.")))
        waitFor("the space above the list", hasText("Pottery club"))

        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-room"))
        app.onNodeWithTag("start-room").performClick()
        waitFor("the space to make it in, chosen", hasText(t("Members of the space can join it without being invited.")))
        shot("new-room-in-space")
        app.onNodeWithTag("room-name").performTextReplacement("Wheel")
        keyboardSettled()
        app.onNodeWithTag("create-room").performScrollTo().performClick()
        waitFor("the new room", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasTestTag("room-settings"))
        app.onNodeWithTag("room-settings").performClick()
        waitFor("the space's members may join", hasTestTag("joining-space-members") and isSelected())
        waitFor("the space, named", hasText(t("Members of {space}", "space" to "Pottery club")))
        shot("room-settings-space")
        app.onNodeWithTag("joining-asking-space-members").performScrollTo().performClick()
        waitUntil("the choice held") {
            app.onAllNodes(hasTestTag("joining-space-members") and isSelected()).fetchSemanticsNodes().isEmpty() &&
                app.onAllNodes(hasTestTag("joining-asking-space-members") and isSelected() and isEnabled()).fetchSemanticsNodes().isNotEmpty()
        }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the info again", hasTestTag("room-settings"))
        app.onNodeWithTag("room-settings").performClick()
        waitFor("the choice, kept", hasTestTag("joining-asking-space-members") and isSelected())
        waitFor("the space, named", hasText(t("Members of {space}; anyone else may ask", "space" to "Pottery club")))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the info again", hasTestTag("room-settings"))
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room, among the space's", hasText("Wheel"))
        assertTrue(
            "no longer empty",
            app.onAllNodes(hasText(t("You are in none of this space's rooms yet."))).fetchSemanticsNodes().isEmpty(),
        )
    }

    /**
     * A public room is offered an address made from its name, as Element X offers one: it
     * follows the name until it is written over, the server's part said after it. One that
     * another room has is said at the field, and what was filled in stays to be changed.
     */
    @Test
    fun aNewPublicRoomIsOfferedAnAddressFromItsName() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val server = ida.substringAfter(':')
        // An address another room has already.
        val jons = peer("jon$run", "jon-secret-1")
        runBlocking { jons.createRoom("Taken", emptyList(), false, null, true, "kiln-$run") }
        fun typed(tag: String) =
            app.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text
        signIn("ida$run", "ida-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-room"))
        app.onNodeWithTag("start-room").performClick()
        waitFor("the field for the room's name", hasTestTag("room-name"))
        app.onNodeWithTag("room-name").performTextReplacement("Raku Firing $run")
        // A private room has none to propose.
        assertTrue("no address for a private room", app.onAllNodes(hasTestTag("room-address")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("public-room").performScrollTo().performClick()
        waitFor("the address, proposed", hasTestTag("room-address"))
        waitUntil("the address made from the name") { typed("room-address") == "raku-firing-$run" }
        // The server's part is said after it, and not typed.
        waitFor("the server's part", hasText(":$server"))
        keyboardSettled()
        shot("new-room-public")
        // It follows the name.
        app.onNodeWithTag("room-name").performTextReplacement("Kiln $run")
        waitUntil("the address following the name") { typed("room-address") == "kiln-$run" }

        // Taken: said at the field; what was filled in stays.
        keyboardSettled()
        app.onNodeWithTag("create-room").performScrollTo().performClick()
        waitFor("that it is taken, at the field", hasText(t("Another room has this address. Choose another.")))
        assertEquals("Kiln $run", typed("room-name"))
        assertEquals("kiln-$run", typed("room-address"))
        shot("new-room-address-taken")

        // Written over, it is made an address as it is typed, and the name no longer leads it.
        app.onNodeWithTag("room-address").performScrollTo().performTextReplacement("Kiln Room $run!")
        waitUntil("the address as written, made one") { typed("room-address") == "kiln-room-$run" }
        assertTrue(
            "the error gone once the address is changed",
            app.onAllNodes(hasText(t("Another room has this address. Choose another."))).fetchSemanticsNodes().isEmpty(),
        )
        app.onNodeWithTag("room-name").performScrollTo().performTextReplacement("Kiln room $run")
        assertEquals("kiln-room-$run", typed("room-address"))
        keyboardSettled()
        app.onNodeWithTag("create-room").performScrollTo().performClick()
        waitFor("the new room", hasTestTag("composer"))

        // Its settings: anyone may join, by that address. (Read once, as the page opens: the room
        // is all there first, which its address in the info tells.)
        app.onNodeWithTag("room-title").performClick()
        waitFor("its address in the info", hasTestTag("info-address") and hasText("#kiln-room-$run:$server"))
        waitFor("the room's info", hasTestTag("room-settings"))
        app.onNodeWithTag("room-settings").performScrollTo().performClick()
        waitFor("anyone may join", hasTestTag("joining-anyone") and isSelected())
        waitUntil("its address") { typed("room-address") == "#kiln-room-$run:$server" }
    }
}
