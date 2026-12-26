package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.IdentityReset
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.ui.pictureId
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.core.Verification
import net.oele.smaltino.ui.personIn
import net.oele.smaltino.ui.personLink
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.performTextReplacement
import net.oele.smaltino.core.EventBody

/**
 * The head of a room's info, as Element X has it: round buttons under the room's name (Mute
 * or Unmute, the room's call, Invite, Share), editing and the link in the bar; and in a
 * conversation of two, inviting a third and verifying the other person from there.
 */
@RunWith(AndroidJUnit4::class)
class RoomHeadTest : AppTest() {
    // The system's sheet for sharing is stood in for.
    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() = Intents.release()

    private val heads = listOf("head-mute", "head-unmute", "head-call", "head-voice-call", "head-video-call", "head-invite", "head-share")

    /** The round buttons shown now, in their order from the start of the line. */
    private fun shownHeads(): List<String> = heads
        .flatMap { tag -> app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().map { tag to it.boundsInWindow.left } }
        .sortedBy { it.second }
        .map { it.first }

    private fun openInfo(room: String) {
        app.onNodeWithTag("room-title").performClick()
        waitFor("the info of $room", hasText(t("Room info")))
        waitFor("its head", hasTestTag("head-share"))
    }

    private fun checkInvitation(room: String, name: String, userId: String) {
        waitFor("the invitation's title", hasAnyAncestor(hasTestTag("invitation")) and isHeading() and hasText(room))
        waitFor("who invited, by name and Matrix ID", hasTestTag("invited-by") and hasText(name) and hasText(userId))
    }

    /** A profile shares only the ID in a Matrix link. The chooser always cancels here. */
    @Test
    fun sharingAPersonOffersOnlyTheirMatrixLink() {
        val special = "@a+b/c%2F.d_~-=é:example.org:8448"
        val escaped = "https://matrix.to/#/@a%2Bb%2Fc%252F.d_~-%3D%C3%A9:example.org:8448"
        assertEquals(escaped, personLink(special))
        assertEquals(special, personIn("$escaped?via=example.org"))

        val cancelled = Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null)
        intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(cancelled)
        intending(hasAction(Intent.ACTION_SEND)).respondWith(cancelled)
        val clipboard = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)!!
        fun copied(): String? {
            var value: String? = null
            instrumentation.runOnMainSync { value = clipboard.primaryClip?.getItemAt(0)?.text?.toString() }
            return value
        }
        fun sheets() = Intents.getIntents().filter { it.action == Intent.ACTION_CHOOSER }
        fun share(userId: String, profile: String) {
            val link = "https://matrix.to/#/$userId"
            val before = sheets().size
            instrumentation.runOnMainSync { clipboard.setPrimaryClip(ClipData.newPlainText("test", "before")) }
            app.onNodeWithTag("person-share").performClick()
            waitUntil("one Android share sheet") { sheets().size == before + 1 }
            @Suppress("DEPRECATION")
            val offered = sheets().last().getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
            assertEquals(Intent.ACTION_SEND, offered.action)
            assertEquals("text/plain", offered.type)
            assertEquals(setOf(Intent.EXTRA_TEXT), offered.extras!!.keySet())
            assertEquals(link, offered.getStringExtra(Intent.EXTRA_TEXT))
            assertEquals(null, offered.data)
            offered.clipData?.let {
                assertEquals(1, it.itemCount)
                assertEquals(link, it.getItemAt(0).text?.toString())
                assertEquals(null, it.getItemAt(0).uri)
            }
            waitFor("the same profile after cancelling", hasTestTag(profile) and hasText(userId))
            assertEquals("before", copied())
            app.onNodeWithTag("person-copy-link").performClick()
            waitFor("copy confirmed", hasText("Link copied.") and hasAnyAncestor(hasTestTag("toast")))
            assertEquals(link, copied())
            assertEquals(before + 1, sheets().size)
        }
        fun controls() {
            waitFor("share this person", hasTestTag("person-share") and hasContentDescription("Share"))
            waitFor("copy their link", hasTestTag("person-copy-link") and hasContentDescription("Copy link"))
        }
        val ann = register("ann$run", "ann-secret-1")
        val bobId = register("bob$run", "bob-secret-1")
        val cor = register("cor$run", "cor-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Workshop", listOf(ann, cor), false, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Workshop"))
        app.onNodeWithText("Workshop").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val timeline = runBlocking {
            bob.openTimeline(room, object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = Unit
            })
        }.kept()
        try {
            runBlocking { timeline.sendText("the kiln is hot") }
            waitFor("Bob's message", hasText("the kiln is hot"))
            waitFor("Bob's name", hasText("bob$run"))
            app.onNodeWithText("bob$run").performClick()
            waitFor("Bob's profile", hasTestTag("person-id") and hasText(bobId))
            waitFor("voice call", hasTestTag("person-voice-call"))
            waitFor("video call", hasTestTag("person-video-call"))
            controls()
            shot("person-share")
            share(bobId, "person-id")

            // A tap delivered after Close in the same frame cannot share the old profile.
            fun action(tag: String) = app.onNodeWithTag(tag).fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
            val close = action("person-close")
            val late = action("person-share")
            instrumentation.runOnMainSync { close(); late() }
            waitUntil("profile closed") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
            assertEquals(1, sheets().size)
            openInfo("Workshop")
            app.onNodeWithTag("people-row").performScrollTo().performClick()
            val me = hasTestTag("room-person") and hasText(ann)
            waitFor("Ann among the members", me)
            app.onNode(me).performClick()
            waitFor("Ann's profile", hasTestTag("person-id") and hasText(ann))
            controls()
            app.onNodeWithTag("person-voice-call").assertDoesNotExist()
            app.onNodeWithTag("person-video-call").assertDoesNotExist()
            share(ann, "person-id")
            app.onNodeWithTag("person-close").performScrollTo().performClick()
            waitUntil("profile closed") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
            OutsideLinks.waiting.value = "matrix:u/${cor.removePrefix("@")}?action=chat"
            waitFor("Cor's linked profile", hasTestTag("linked-person-id") and hasText(cor))
            controls()
            shot("linked-person-share")
            share(cor, "linked-person-id")
            app.onNodeWithText("Close").performClick()
            waitUntil("linked profile closed") { app.onAllNodes(hasTestTag("linked-person")).fetchSemanticsNodes().isEmpty() }
            assertEquals(3, sheets().size)
            assertTrue("nothing sent directly", Intents.getIntents().none { it.action == Intent.ACTION_SEND })
            assertEquals(null, Calls.state.value)
        } finally {
            timeline.close()
        }
    }

    @Test
    fun theHeadMutesCallsInvitesAndShares() {
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jons = peer("jon$run", "jon-secret-1")
        val room = runBlocking { jons.createRoom("Glaze lab", listOf(ida), true, null) }
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "ida$run"))
                    .put("password", "ida-secret-1"),
            ),
        ).getString("access_token")
        /** Whether the server keeps the room muted for ida: its own override rule. */
        fun muted(): Boolean = runCatching {
            send("GET", "/_matrix/client/v3/pushrules/global/override/${URLEncoder.encode(room, "UTF-8")}", "", token).contains("\"rule_id\"")
        }.getOrDefault(false)

        signIn("ida$run", "ida-secret-1")
        waitFor("the invitation", hasText("Glaze lab"))
        app.onNodeWithText("Glaze lab").performClick()
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        openInfo("Glaze lab")
        waitFor("inviting, at her power", hasTestTag("head-invite"))
        assertEquals("the head's buttons, in Element X's order", listOf("head-mute", "head-call", "head-invite", "head-share"), shownHeads())
        // On one line, under the name, each its name under its round.
        val tops = listOf("head-mute", "head-call", "head-invite", "head-share").map { app.onNodeWithTag(it).fetchSemanticsNode().boundsInWindow.top }
        assertTrue("one line: $tops", tops.distinct().size == 1)
        // The link, in the bar; editing too, for who may change the room's name or topic, which
        // ida, a member, may not (PagesLookTest and RoomsTest edit from there).
        waitFor("the link, in the bar", hasTestTag("copy-link") and hasContentDescription(t("Copy link")))
        assertTrue("no editing for a member", app.onAllNodes(hasTestTag("edit-room")).fetchSemanticsNodes().isEmpty())
        shot("room-head")

        // Jon keeps calls to the moderators: none is offered any more, and it says why. Then
        // everybody may again.
        val his = JSONObject(jons.session()).getString("access_token")
        val levelsAt = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/m.room.power_levels/"
        fun takesToCall(level: Int) {
            val now = JSONObject(send("GET", levelsAt, "", his))
            now.getJSONObject("events").put("org.matrix.msc3401.call.member", level)
            send("PUT", levelsAt, now, his)
        }
        takesToCall(50)
        waitFor("why there is no call", hasTestTag("no-call") and hasText(t("You don’t have permission to start a call in this room.")))
        assertEquals("no call in the head", listOf("head-mute", "head-invite", "head-share"), shownHeads())
        shot("room-head-no-call")
        takesToCall(0)
        waitFor("the call offered again", hasTestTag("head-call"))
        app.onNodeWithTag("no-call").assertDoesNotExist()

        // Muted from the head: the choice under it follows, and the server keeps it; the
        // button becomes Unmute.
        app.onNodeWithTag("head-mute").performClick()
        waitFor("Unmute, in the head", hasTestTag("head-unmute"))
        app.onNodeWithTag("hear-mute").performScrollTo()
        waitFor("muted, in the choice under it", hasTestTag("hear-mute") and isSelected())
        waitUntil("muted, at the server") { muted() }
        // Unmuted: as the account has a room of its kind (every message, as it began).
        app.onNodeWithTag("head-unmute").performScrollTo().performClick()
        waitFor("Mute again, in the head", hasTestTag("head-mute"))
        app.onNodeWithTag("hear-default").performScrollTo()
        waitFor("every message heard again by default", hasTestTag("hear-default") and hasText(t("Default ({mode})", "mode" to t("All messages"))) and isSelected())
        waitUntil("unmuted, at the server") { !muted() }
        // Muted from the choice: the head follows.
        app.onNodeWithTag("hear-mute").performScrollTo().performClick()
        waitFor("Unmute, in the head, after the choice", hasTestTag("head-unmute"))
        app.onNodeWithTag("head-unmute").performScrollTo().performClick()
        waitFor("Mute, in the head", hasTestTag("head-mute"))

        // Shared through the system's sheet: the room's link, with its name.
        intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, null))
        app.onNodeWithTag("head-share").performScrollTo().performClick()
        waitUntil("the sheet asked for") { Intents.getIntents().any { it.action == Intent.ACTION_CHOOSER } }
        val shared = Intents.getIntents().last { it.action == Intent.ACTION_CHOOSER }.let {
            @Suppress("DEPRECATION")
            it.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        }
        assertEquals(Intent.ACTION_SEND, shared.action)
        assertTrue("the room's link: ${shared.getStringExtra(Intent.EXTRA_TEXT)}", shared.getStringExtra(Intent.EXTRA_TEXT)!!.startsWith("https://matrix.to/#/!"))
        assertEquals("Glaze lab", shared.getStringExtra(Intent.EXTRA_TITLE))
        // The link copied, from the bar.
        app.onNodeWithTag("copy-link").performClick()
        waitFor("word that it was copied", hasText(t("Link copied.")) and hasAnyAncestor(hasTestTag("toast")))
        // Invite leads to the invitation.
        app.onNodeWithTag("head-invite").performScrollTo().performClick()
        waitFor("the invitation's title", hasText(t("Invite to {name}", "name" to "Glaze lab")))
        back()

        // The call, begun from here as from the conversation: ida is in it (or told why not,
        // where the homeserver has no SFU).
        app.onNodeWithTag("head-call").performScrollTo()
        waitFor("Call, there being none", hasTestTag("head-call") and hasText(t("Call")))
        app.onNodeWithTag("head-call").performClick()
        waitUntil("ida in the call, or told why not") { Calls.state.value?.roomId == room }
        instrumentation.runOnMainSync { Calls.leave() }
        waitUntil("ida out of the call") { Calls.state.value?.let { it.over } ?: true }
        instrumentation.runOnMainSync {
            Calls.dismiss()
            Calls.showScreen(false)
        }
    }

    /**
     * A conversation of two invites a third from its info, as a room does: the round Invite
     * under the name. The third finds the invitation.
     */
    @Test
    fun aThirdIsInvitedFromAConversationOfTwo() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val kim = register("kim$run", "kim-secret-1")
        val jons = peer("jon$run", "jon-secret-1")
        val kims = peer("kim$run", "kim-secret-1")
        val atKim = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = kims.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = atKim.set(list.rooms)
            },
        ).kept()
        val talk = runBlocking { jons.startDirectChat(ida) }
        signIn("ida$run", "ida-secret-1")
        waitFor("the invitation", hasText(t("Invitation from {name}", "name" to "jon$run"), substring = true))
        app.onNode(hasText(t("Invitation from {name}", "name" to "jon$run"), substring = true)).performClick()
        checkInvitation("jon$run", "jon$run", jons.userId())
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        openInfo("the conversation")
        waitFor("the row about jon", hasTestTag("direct-person"))
        waitFor("voice in a conversation of two", hasTestTag("head-voice-call"))
        waitFor("video in a conversation of two", hasTestTag("head-video-call"))
        app.onNodeWithTag("head-call").assertDoesNotExist()
        waitFor("inviting, in a conversation of two", hasTestTag("head-invite"))
        app.onNodeWithTag("head-invite").performClick()
        waitFor("the field for finding someone", hasTestTag("people"))
        typeAtOnce("people", kim)
        waitFor("kim, found", hasText("kim$run"))
        app.onNodeWithText("kim$run").performClick()
        waitFor("word that kim was invited", hasText(t("Invited {who}.", "who" to "kim$run"), substring = true) and hasAnyAncestor(hasTestTag("toast")))
        waitUntil("the invitation, at kim") { atKim.get().any { it.id == talk && it.membership == Membership.INVITED } }
        watching.cancel()
    }

    /**
     * The other person of a conversation of two is verified from its info, as from Element X's
     * profile: a row under the one about them while they are not; the emoji compared on the
     * account's screen, as from their page; afterwards "Verified" under the name, and no row.
     */
    @Test
    fun theOtherPersonIsVerifiedFromAConversationOfTwo() {
        instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, Manifest.permission.RECORD_AUDIO)
        val ida = register("ida$run", "ida-secret-1")
        register("jan$run", "jan-secret-1")
        val jan = peer("jan$run", "jan-secret-1")
        val hisSecurity = AtomicReference<Security?>(null)
        val hisVerification = AtomicReference<Verification>(Verification.Idle)
        val subscriptions = listOf(
            jan.subscribeSecurity(
                object : SecurityListener {
                    override fun onChange(security: Security) = hisSecurity.set(security)
                },
            ),
            jan.subscribeVerification(
                object : VerificationListener {
                    override fun onChange(verification: Verification) = hisVerification.set(verification)
                },
            ),
        ).kept()
        waitUntil("jan's device to vouch for itself") { hisSecurity.get()?.device == DeviceTrust.VERIFIED }
        val talk = runBlocking { jan.startDirectChat(ida) }
        val atJan = AtomicReference<List<TimelineItem>>(emptyList())
        val looking = runBlocking {
            jan.openTimeline(
                talk,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = atJan.set(items)
                },
            )
        }.kept()
        signIn("ida$run", "ida-secret-1")
        waitFor("this device vouching for itself", hasText(t("If you lose this device now, your message history is lost with it.")))
        waitFor("the invitation", hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true))
        app.onNode(hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true)).performClick()
        checkInvitation("jan$run", "jan$run", jan.userId())
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        openInfo("the conversation")
        waitFor("the way to verify jan", hasTestTag("verify-direct") and hasText(t("Verify {name}", "name" to "jan$run")))
        assertTrue("not verified yet, under the name", app.onAllNodes(hasTestTag("mark-verified")).fetchSemanticsNodes().isEmpty())
        // Under the row about him.
        val about = app.onNodeWithTag("direct-person").fetchSemanticsNode().boundsInWindow
        val verify = app.onNodeWithTag("verify-direct").fetchSemanticsNode().boundsInWindow
        assertTrue("under the row about him: $about, $verify", verify.top >= about.bottom - 1f)
        shot("direct-verify")
        app.onNodeWithTag("verify-direct").performClick()
        waitFor("word that jan is asked", hasText(t("Waiting for {name} to accept. The request shows in their Matrix app, in the conversation with you.", "name" to "jan$run"), substring = true))
        waitUntil("the request at jan") { hisVerification.get() is Verification.Requested }
        runBlocking { jan.acceptVerification() }
        toTheEmoji()
        waitFor("the emoji", hasText(t("Do you and {name} see these, in the same order? Compare over a call, or in person.", "name" to "jan$run"), substring = true))
        waitUntil("the emoji at jan") { hisVerification.get() is Verification.Comparing }
        app.onNodeWithText(t("They match")).performScrollTo().performClick()
        runBlocking { jan.confirmVerification() }
        waitFor("the outcome", hasText(t("Done: you and {name} have verified each other.", "name" to "jan$run")))
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()

        // Back in the conversation by itself, which says in a line of its own who asked; its info
        // says that jan is verified, with nothing to ask.
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the line that says who asked", hasText(t("You asked to verify")))
        openInfo("the conversation")
        waitFor("Verified, under the name", hasTestTag("mark-verified"))
        waitFor("Verified, in the row about him", hasTestTag("direct-person") and hasText(t("Verified"), substring = true))
        assertTrue("nothing left to ask", app.onAllNodes(hasTestTag("verify-direct")).fetchSemanticsNodes().isEmpty())
        // On the page about him, in a mark as here.
        app.onNodeWithTag("direct-person").performClick()
        waitFor("Verified, on the page about him", hasTestTag("person-verified") and hasText(t("Verified")))
        shot("person-verified-mark")
        back()
        waitUntil("the page about him gone") { app.onAllNodesWithTag("person-verified").fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("a check beside his name in the bar", hasTestTag("room-title") and hasContentDescription(t("Verified")))
        shot("verified-in-the-bar")

        // A reaction of both of them, given by a touch on his.
        runBlocking { looking.sendText("the glaze has come") }
        waitFor("his message", hasText("the glaze has come"))
        fun his() = atJan.get().filterIsInstance<TimelineItem.Event>().firstOrNull { (it.body as? EventBody.Text)?.text == "the glaze has come" }
        waitUntil("it with the server") { his()?.actionable == true }
        runBlocking { looking.toggleReaction(his()!!.id, "👍") }
        fun chip(count: Int) = hasTestTag("reaction") and hasText("👍 $count")
        waitFor("his reaction", chip(1))
        app.onNode(chip(1)).performClick()
        waitFor("the reaction of both", chip(2))
        waitUntil("the reaction of both at jan") { his()?.reactions?.singleOrNull()?.count?.toInt() == 2 }

        // He starts over with a new identity: what is said of that takes the place of the box, with
        // what was being written kept behind it, offers to verify him again, and goes with it.
        app.onNodeWithTag("composer").performTextReplacement("half a thought")
        runBlocking { if (jan.resetIdentity() == IdentityReset.Password) jan.confirmIdentityReset("jan-secret-1") }
        waitFor("the notice", hasText(t("{name}'s identity has changed since you verified them.", "name" to "jan$run"), substring = true))
        waitFor("that nothing is sent until then", hasTestTag("identity-notice") and
            (hasText(t("Until you verify them again or withdraw the verification, nothing is sent here."), substring = true) or
                hasAnyDescendant(hasText(t("Until you verify them again or withdraw the verification, nothing is sent here."), substring = true))))
        waitUntil("no box to write in") { app.onAllNodesWithTag("composer").fetchSemanticsNodes().isEmpty() }
        waitFor("the way to withdraw it", hasText(t("Withdraw verification")))
        waitUntil("no check any more") { app.onAllNodes(hasTestTag("room-title") and hasContentDescription(t("Verified"))).fetchSemanticsNodes().isEmpty() }
        shot("identity-notice-verified")
        // One's own reaction is taken back, which is a deletion; given again, it is refused, with
        // the reason.
        app.onNode(chip(2)).performClick()
        waitFor("his alone", chip(1))
        waitUntil("his alone at jan") { his()?.reactions?.singleOrNull()?.count?.toInt() == 1 }
        assertTrue("nothing refused", app.onAllNodesWithTag("toast").fetchSemanticsNodes().isEmpty())
        app.onNode(chip(1)).performClick()
        waitFor("why it is not given again", hasAnyAncestor(hasTestTag("toast")) and
            hasText(t("Until you verify them again or withdraw the verification, nothing is sent here.")))
        app.onNode(chip(1)).assertExists()
        // A call is not begun, which is what is said of it, and not that one ended.
        app.onNodeWithTag("voice-call").performClick()
        waitFor("that the call was not started", hasTestTag("call-told") and hasText(t(
            "The call was not started, because {name}'s identity has changed since you verified them. Verify them again or withdraw the verification first.",
            "name" to "jan$run",
        )))
        shot("identity-notice-call")
        app.onNodeWithContentDescription(t("Close")).performClick()
        waitUntil("the word of the call gone") { app.onAllNodesWithTag("call-told").fetchSemanticsNodes().isEmpty() }
        waitFor("the notice still", hasTestTag("identity-notice"))
        // Said in the info too, whose row asks to verify him again, and on the page about him.
        openInfo("the conversation")
        waitFor("the changed identity, under the name", hasTestTag("mark-lost") and hasText(t("Identity changed")))
        waitFor("the row to verify him again", hasTestTag("verify-direct") and hasText(t("Verify again"), substring = true))
        shot("identity-changed-info")
        app.onNodeWithTag("direct-person").performClick()
        waitFor("the changed identity, on the page about him", hasTestTag("person-lost") and hasText(t("Identity changed")))
        shot("identity-changed-person")
        back()
        waitUntil("the page about him gone") { app.onAllNodesWithTag("person-lost").fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the notice again", hasTestTag("identity-verify"))
        app.onNodeWithTag("identity-verify").performClick()
        waitUntil("the second request at jan") { hisVerification.get() is Verification.Requested }
        runBlocking { jan.acceptVerification() }
        toTheEmoji()
        waitUntil("the emoji at jan, again") { hisVerification.get() is Verification.Comparing }
        app.onNodeWithText(t("They match")).performScrollTo().performClick()
        waitFor("the wait for him, and the way out of it", hasText(t("Cancel")))
        runBlocking { jan.confirmVerification() }
        waitFor("the outcome, again", hasText(t("Done: you and {name} have verified each other.", "name" to "jan$run")))
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()
        waitFor("the check again", hasTestTag("room-title") and hasContentDescription(t("Verified")))
        waitUntil("the notice gone") { app.onAllNodesWithTag("identity-notice").fetchSemanticsNodes().isEmpty() }
        waitFor("the box again, with what was being written", hasTestTag("composer") and hasText("half a thought"))
        send()
        waitUntil("it at jan") {
            atJan.get().any { ((it as? TimelineItem.Event)?.body as? EventBody.Text)?.text == "half a thought" }
        }

        // In the list his words without his name before them, which the row has already, and the
        // letter of his picture in his own colour, as by his messages.
        runBlocking { looking.sendText("the clay is wedged") }
        waitFor("his words", hasText("the clay is wedged"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("his words in the list, without his name", hasText("the clay is wedged") and hasText("jan$run") and hasClickAction())
        assertTrue("his name before them", app.onAllNodes(hasText("jan$run: ", substring = true)).fetchSemanticsNodes().isEmpty())
        shot("list-conversation-of-two")
        val room = AtomicReference<RoomSummary?>(null)
        val listed = account.everyone().single().subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = room.set(list.rooms.find { it.id == talk })
            },
        ).kept()
        waitUntil("the conversation in the list") { room.get() != null }
        assertEquals("whose colour its letter has", jan.userId(), room.get()?.pictureId)
        listed.cancel()
        looking.close()
        subscriptions.forEach { it.cancel() }
    }

    /**
     * Who asks to verify is answered from the conversation that is open, where the list, and what
     * it says over itself, is out of sight; afterwards that conversation shows again, with a line
     * that says who asked.
     */
    @Test
    fun whoAsksToVerifyIsAnsweredFromTheConversation() {
        val ida = register("ida$run", "ida-secret-1")
        register("jan$run", "jan-secret-1")
        val jan = peer("jan$run", "jan-secret-1")
        val hisSecurity = AtomicReference<Security?>(null)
        val hisVerification = AtomicReference<Verification>(Verification.Idle)
        val hisRooms = AtomicReference<List<RoomSummary>>(emptyList())
        val subscriptions = listOf(
            jan.subscribeSecurity(
                object : SecurityListener {
                    override fun onChange(security: Security) = hisSecurity.set(security)
                },
            ),
            jan.subscribeVerification(
                object : VerificationListener {
                    override fun onChange(verification: Verification) = hisVerification.set(verification)
                },
            ),
        ).kept()
        val watching = jan.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = hisRooms.set(list.rooms)
            },
        ).kept()
        waitUntil("jan's device to vouch for itself") { hisSecurity.get()?.device == DeviceTrust.VERIFIED }
        val talk = runBlocking { jan.startDirectChat(ida) }
        signIn("ida$run", "ida-secret-1")
        waitFor("this device vouching for itself", hasText(t("If you lose this device now, your message history is lost with it.")))
        waitFor("the invitation", hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true))
        app.onNode(hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true)).performClick()
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))

        runBlocking { jan.requestVerificationOfPerson(ida) }
        waitFor("word over the conversation that jan asks", hasText(t("{name} asks to verify with you.", "name" to "jan$run")))
        assertTrue("the conversation, not the list", app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isNotEmpty())
        shot("verify-asked-in-conversation")
        app.onNodeWithText(t("Respond")).performClick()
        waitFor("the request", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performScrollTo().performClick()
        toTheEmoji()
        waitFor("the emoji", hasText(t("Do you and {name} see these, in the same order? Compare over a call, or in person.", "name" to "jan$run"), substring = true))
        waitUntil("the emoji at jan") { hisVerification.get() is Verification.Comparing }
        app.onNodeWithText(t("They match")).performScrollTo().performClick()
        runBlocking { jan.confirmVerification() }
        waitFor("the outcome", hasText(t("Done: you and {name} have verified each other.", "name" to "jan$run")))
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("the line that says who asked", hasText(t("{who} asked to verify", "who" to "jan$run")))
        assertTrue("no unsupported message", app.onAllNodes(hasText(t("Unsupported message"))).fetchSemanticsNodes().isEmpty())
        shot("verify-line-in-conversation")
        waitUntil("the request in jan's list") { hisRooms.get().any { it.id == talk && it.latest?.text == "Verification request" } }
        subscriptions.forEach { it.cancel() }
        watching.cancel()
    }

    /** Signs in over the API as another device of `name`'s: its access token. */
    private fun tokenOf(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    /**
     * The room's own emoji and stickers (MSC2545), from its info: a row with how many packs,
     * only where it holds any; behind it each pack under its name, how many pictures and whom
     * they are owed to, the switch that takes it along to every room, and its pictures with
     * their names as they are written.
     */
    @Test
    fun theRoomsEmojiAndStickersFromItsInfo() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(0, 71, 171)) }
        val png = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        val url = runBlocking { jon.uploadForPack("picture", png).url }
        val room = runBlocking { jon.createRoom("Glaze packs", listOf(ida), false, null) }
        val bare = runBlocking { jon.createRoom("Bare", listOf(ida), false, null) }
        val info = JSONObject().put("mimetype", "image/png").put("w", 96).put("h", 96)
        val pack = JSONObject()
            .put("pack", JSONObject().put("display_name", "Kiln faces").put("attribution", "Drawn by the club"))
            .put(
                "images",
                JSONObject()
                    .put("blob_glaze", JSONObject().put("url", url).put("body", "a glaze blob").put("info", info).put("usage", org.json.JSONArray().put("emoticon")))
                    .put("cone", JSONObject().put("url", url).put("body", "a cone").put("info", info)),
            )
        val jons = tokenOf("jon$run", "jon-secret-1")
        send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/m.room.image_pack/", pack, jons)

        signIn("ida$run", "ida-secret-1")
        // A room that holds none: no row.
        waitFor("the invitation to the bare room", hasText("Bare"))
        app.onNodeWithText("Bare").performClick()
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        openInfo("Bare")
        waitFor("its threads' row", hasTestTag("threads-row"))
        assertTrue("no way to packs it does not hold", app.onAllNodes(hasTestTag("packs-row")).fetchSemanticsNodes().isEmpty())
        back()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        waitFor("the invitation", hasText("Glaze packs"))
        app.onNodeWithText("Glaze packs").performClick()
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        openInfo("Glaze packs")
        waitFor("the way to its emoji and stickers, with how many packs", hasTestTag("packs-row") and hasText(t("Emoji and stickers")))
        waitFor("how many packs", hasTestTag("packs-row") and hasText("1", substring = true))
        app.onNodeWithTag("packs-row").performScrollTo().performClick()
        waitFor("the pack, under its name", hasText("Kiln faces") and hasAnyAncestor(hasTestTag("room-pack")))
        waitFor("how many pictures, and whom they are owed to", hasText(t("{n} pictures", "n" to 2) + " · Drawn by the club"))
        waitUntil("its two pictures") { app.onAllNodes(hasTestTag("pack-picture")).fetchSemanticsNodes().size == 2 }
        waitFor("a picture's name, as it is written", hasText(":blob_glaze:"))
        waitFor("the other's", hasText(":cone:"))
        waitFor("the picture itself", hasContentDescription("a glaze blob"))
        shot("room-packs")
        // Taken along to every room, and back: the account keeps it.
        val idas = tokenOf("ida$run", "ida-secret-1")
        fun keptAlong(): Boolean = runCatching {
            JSONObject(send("GET", "/_matrix/client/v3/user/${URLEncoder.encode(ida, "UTF-8")}/account_data/m.image_pack.rooms", "", idas))
                .optJSONObject("rooms")?.has(room) == true
        }.getOrDefault(false)
        waitFor("not taken along yet", hasTestTag("pack-everywhere") and isOff())
        app.onNodeWithTag("pack-everywhere").performClick()
        waitFor("taken along", hasTestTag("pack-everywhere") and isOn())
        waitUntil("taken along, as the account has it") { keptAlong() }
        app.onNodeWithTag("pack-everywhere").performClick()
        waitFor("left again", hasTestTag("pack-everywhere") and isOff())
        waitUntil("left again, as the account has it") { !keptAlong() }
        back()
        waitFor("the info again", hasTestTag("packs-row"))
    }

    /**
     * MSC4268, as Element X shows it: an encrypted room whose members read all of its history
     * says so under its name; one asked in later reads what was said before, and each such
     * message is marked beside its time, by whom it was shared, which its sheet says in full.
     * What is said after she came carries no mark.
     */
    @Test
    fun sharedHistoryIsSaidOfTheRoomAndMarkedOnTheMessages() {
        val ida = register("ida$run", "ida-secret-1")
        register("ann$run", "ann-secret-1")
        val ann = peer("ann$run", "ann-secret-1")
        val herSecurity = AtomicReference<Security?>(null)
        val watching = ann.subscribeSecurity(
            object : SecurityListener {
                override fun onChange(security: Security) = herSecurity.set(security)
            },
        ).kept()
        waitUntil("ann's device to vouch for itself") { herSecurity.get()?.device == DeviceTrust.VERIFIED }
        runBlocking { ann.setDisplayName("Ann Kiln") }
        // Ida signs in first: the keys are handed to the devices she has when she is asked in.
        signIn("ida$run", "ida-secret-1")
        waitFor("this device vouching for itself", hasText(t("If you lose this device now, your message history is lost with it.")))
        val room = runBlocking { ann.createRoom("Kiln log", emptyList(), true, null) }
        val looking = runBlocking {
            ann.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        runBlocking { looking.sendText("fired at cone 6") }
        // (Sent before she is asked in: else the key would come to her as to any member.)
        val anns = tokenOf("ann$run", "ann-secret-1")
        waitUntil("the message with the server") {
            send("GET", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/messages?dir=b&limit=20", "", anns).contains("m.room.encrypted")
        }
        runBlocking { ann.invite(room, ida) }
        waitFor("the invitation", hasText("Kiln log"))
        app.onNodeWithText("Kiln log").performClick()
        checkInvitation("Kiln log", "Ann Kiln", ann.userId())
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        // What was said before she came: read, and marked as shared by Ann.
        waitFor("the message from before", hasText("fired at cone 6"))
        val words = t("{who} shared this message since you were not in the room when it was sent.", "who" to "Ann Kiln (${ann.userId()})")
        // Said with the message, which is one thing to a screen reader; the mark itself drawn
        // beside its time.
        waitFor("its mark, said with the message", hasText("fired at cone 6", substring = true) and hasContentDescription(words))
        assertTrue(
            "the mark beside its time",
            app.onAllNodes(hasTestTag("shared-history"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty(),
        )
        shot("shared-history")
        app.onNode(hasText("fired at cone 6", substring = true)).performTouchInput { longClick() }
        waitFor("who shared it, at the top of its sheet", hasText(words) and hasAnyAncestor(hasTestTag("shared-why")))
        back()
        // What is said after she came: no mark.
        runBlocking { looking.sendText("and glazed after") }
        waitFor("the message after", hasText("and glazed after"))
        assertEquals(
            "one mark, on the message from before",
            1,
            app.onAllNodes(hasTestTag("shared-history"), useUnmergedTree = true).fetchSemanticsNodes().size,
        )
        // The room's info says so under its name.
        openInfo("Kiln log")
        waitFor("what the room shares, under its name", hasTestTag("mark-history") and hasText(t("New members see history")))
        looking.close()
        watching.cancel()
    }
}
