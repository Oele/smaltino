package net.oele.smaltino

import android.Manifest
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.TimelineItem
import java.net.URLEncoder
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * An account that the server's admin suspends, and later locks (the core's `restricted.rs`,
 * ui/Restricted.kt; as the web's and iOS's tests of it). Suspended, an invitation that is
 * accepted is refused, and from then on the list, the invitation and the composer's place say
 * why; what would be refused is not offered, and reading goes on. Lifted, the app finds that
 * by itself. Locked, the app shows that and the way to sign out in place of everything else;
 * unlocked, it goes back to where it was with no new start.
 *
 * The lab's admin is reached through the lab proxy (`POST /_proxy/admin`, scripts/lab-admin.py),
 * which `scripts/test-android.sh` starts and names in `smaltinoProxy`. Without it, or where the
 * lab server cannot suspend an account (a build of asaroton's before 28 November), the test is
 * skipped.
 */
@RunWith(AndroidJUnit4::class)
class RestrictedTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")

    /** Has the lab server's admin suspend, unsuspend, lock or unlock `user`; false where it cannot. */
    private fun admin(what: String, user: String): Boolean = try {
        send("POST", "/_proxy/admin", JSONObject().put("do", what).put("user", user), null, to = proxy!!)
        true
    } catch (e: IllegalStateException) {
        android.util.Log.i("smaltino-test", "NOTED: the lab's admin could not $what $user: ${e.message}")
        false
    }

    private fun shown(tag: String) = app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()

    /** A call already on screen stays readable. None of its entry points survives suspension. */
    @Test
    fun suspensionWithdrawsEveryWayIntoTheCall() {
        assumeTrue("the lab proxy, named in smaltinoProxy", proxy != null)
        instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        val bobId = register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Workshop", listOf(ann), false, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Workshop"))
        app.onNodeWithText("Workshop").performClick()
        waitFor("the invitation open", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the room open", hasTestTag("composer"))
        val mine = account.everyone().single()
        val other = runBlocking { bob.createRoom("Kiln", listOf(ann), false, null) }
        val token = JSONObject(bob.session()).getString("access_token")
        val device = bob.deviceId()
        val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"
        val member = "$path/state/org.matrix.msc3401.call.member/" + URLEncoder.encode("_${bobId}_$device", "UTF-8")
        send(
            "PUT", member,
            JSONObject()
                .put("application", "m.call").put("call_id", "").put("scope", "m.room").put("device_id", device)
                .put("expires", 3_600_000)
                .put("focus_active", JSONObject().put("type", "livekit").put("focus_selection", "oldest_membership"))
                .put("foci_preferred", JSONArray().put(JSONObject().put("type", "livekit")
                    .put("livekit_service_url", "https://sfu.example").put("livekit_alias", room))),
            token,
        )
        send(
            "PUT", "$path/send/org.matrix.msc4075.rtc.notification/word$run",
            JSONObject().put("m.mentions", JSONObject().put("room", true)).put("notification_type", "notification")
                .put("m.call.intent", "audio").put("sender_ts", System.currentTimeMillis()).put("lifetime", 30_000),
            token,
        )
        val controls = listOf("call-start", "call-join", "call-item-join")
        val stale = controls.map { tag ->
            waitFor("$tag before suspension", hasTestTag(tag))
            app.onNodeWithTag(tag).fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        }
        assumeTrue("the lab server can suspend an account", admin("suspend", ann))
        try {
            // The same refusal as accepting the second invitation, staying on this screen.
            assertTrue("the second room refused", runCatching { runBlocking { mine.joinRoom(other) } }.isFailure)
            waitFor("word of the suspension", hasTestTag("account-suspended"))
            waitFor("the call still visible", hasTestTag("call-bar"))
            waitFor("the announcement still visible", hasText(t("{name} started a call", "name" to "bob$run")))
            waitUntil("all ways into it gone") { (controls + "ring-answer").none { shown(it) } }
            app.runOnIdle {
                // (Compose itself refuses a press on a button that is gone, with this exception: before
                // it comes to what the button does.)
                stale.forEach { press ->
                    try {
                        press()
                    } catch (_: IllegalStateException) {
                    }
                }
                assertTrue("a delayed action cannot join", Calls.state.value == null && Ringing.answered.value == null)
            }
            shot("suspended-call")
            app.onNodeWithTag("room-title").performClick()
            waitFor("the rest of the info is available", hasTestTag("head-share"))
            assertTrue("no call from the info", !shown("head-call"))
            back()
        } finally {
            assertTrue(admin("unsuspend", ann))
        }
        waitFor("the composer restored", hasTestTag("composer"))
        waitFor("join restored in the banner", hasTestTag("call-join"))
        send("PUT", member, JSONObject(), token)
        waitUntil("the call over") { !shown("call-join") }
    }

    @Test
    fun aSuspendedOrLockedAccountIsToldSoAndWhatStillWorksKeepsWorking() {
        assumeTrue("the lab proxy, named in smaltinoProxy", proxy != null)
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = "Glaze $run"
        val roomId = runBlocking { bob.createRoom(room, listOf(ann), false, null) }
        val bobs = runBlocking {
            bob.openTimeline(
                roomId,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        waitFor("the invitation in the list", hasText(room))
        app.onNodeWithText(room).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        back()
        waitFor("the list", hasText(room))

        // Suspended: accepting a second invitation is refused (joining is), and from then on
        // the list says why, and so does the invitation.
        val other = "Wheel $run"
        runBlocking { bob.createRoom(other, listOf(ann), false, null) }
        waitFor("the second invitation in the list", hasText(other))
        assumeTrue("the lab server can suspend an account", admin("suspend", ann))
        app.onNodeWithText(other).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the invitation saying why", hasTestTag("invitation-suspended"))
        app.onNodeWithTag("accept").assertIsNotEnabled()
        waitFor("the words", hasText(t("Your account is suspended: you can read, but not send")))
        back()
        waitFor("the banner over the list", hasTestTag("account-suspended"))
        assertTrue("nothing new to start while suspended", !shown("new"))
        shot("account-suspended-list-light")

        // In a conversation, the composer's place says so; reading goes on.
        app.onNodeWithText(room).performClick()
        waitFor("the composer's place saying the account is suspended", hasTestTag("account-suspended"))
        assertTrue("no composer while suspended", !shown("composer"))
        runBlocking { bobs.sendText("you can still read this") }
        waitFor("bob's message, read while suspended", hasText("you can still read this"))
        shot("account-suspended-room-light")

        // Lifted: the app finds that by itself.
        assertTrue(admin("unsuspend", ann))
        waitUntil("the suspension seen to be over") { !shown("account-suspended") }
        waitFor("the composer back", hasTestTag("composer"))

        // Locked: everything gives way to what happened, and the way to sign out. (Bob's
        // message ends the sync's request under way; the next one is refused.)
        assertTrue(admin("lock", ann))
        runBlocking { bobs.sendText("something for the sync") }
        waitFor("the account said to be locked", hasText(t("Your account is locked")))
        assertTrue("nothing of the conversation while locked", !shown("composer"))
        shot("account-locked-light")
        // Signing out is asked once more; not now.
        app.onNodeWithTag("locked-sign-out").performClick()
        waitFor("the question", hasText(t("Sign out?")))
        shot("account-locked-sign-out-light")
        app.onNodeWithText(t("Cancel")).performClick()

        // Unlocked: back to where it was, with no new start.
        assertTrue(admin("unlock", ann))
        waitFor("the conversation again", hasTestTag("composer"))
        runBlocking { bobs.sendText("after the lock") }
        waitFor("bob's message after the lock", hasText("after the lock"))
    }
}
