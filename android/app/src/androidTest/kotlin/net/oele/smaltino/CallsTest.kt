package net.oele.smaltino

import androidx.test.platform.app.InstrumentationRegistry
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.IdentityReset
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.Verification
import net.oele.smaltino.ui.callPermissions
import org.junit.Assume.assumeTrue
import org.junit.Assert.assertTrue
import org.junit.Assert.assertEquals
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import io.livekit.android.room.track.Track
import kotlin.concurrent.thread
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import android.Manifest
import android.os.Build
import android.util.Log
import android.app.NotificationManager
import android.app.Notification
import android.content.Intent
import androidx.core.content.ContextCompat
import android.media.projection.MediaProjectionManager
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.Lifecycle
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import java.io.ByteArrayOutputStream
import java.util.regex.Pattern
import livekit.org.webrtc.VideoSink
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Test
import org.junit.runner.RunWith

/** Calls: seeing that one is going on and who is in it, and being in one. */
@RunWith(AndroidJUnit4::class)
class CallsTest : AppTest() {
    /** No timing assumptions about LiveKit. Hold an enable until after the next tap. */
    @Test
    fun aReconnectCannotUndoMuteOrCameraOff() = runBlocking {
        val microphone = CallInput(true)
        val camera = CallInput(false)
        camera.choose(true)
        for (input in listOf(microphone, camera)) {
            val release = CompletableDeferred<Unit>()
            val results = mutableListOf<Boolean>()
            val old = launch(start = CoroutineStart.UNDISPATCHED) {
                input.publish { on, current ->
                    assertTrue(on)
                    release.await()
                    if (current()) results.add(on)
                }
            }
            input.disconnected()
            input.choose(false)
            // The replacement connection must not wait for, or accept, the old result.
            val replacement = launch(start = CoroutineStart.UNDISPATCHED) {
                input.publish { on, current -> if (current()) results.add(on) }
            }
            assertTrue(replacement.isCompleted)
            release.complete(Unit)
            old.join()
            assertEquals(listOf(false), results)

            // When the connection survived, the actual disable must run after the pending
            // enable. A delayed result must not turn the button back on.
            val finish = CompletableDeferred<Unit>()
            val sent = mutableListOf<Boolean>()
            input.choose(true)
            launch(start = CoroutineStart.UNDISPATCHED) {
                input.publish { on, current ->
                    finish.await()
                    sent.add(on)
                    if (current()) results.add(on)
                }
            }
            input.choose(false)
            val disable = launch(start = CoroutineStart.UNDISPATCHED) {
                input.publish { on, current ->
                    sent.add(on)
                    if (current()) results.add(on)
                }
            }
            finish.complete(Unit)
            disable.join()
            assertEquals(listOf(true, false), sent)
            assertEquals(listOf(false, false), results)
            assertTrue(!input.wanted)
        }
    }

    /** Both choices start in the conversation on screen, including when a call cannot connect. */
    @Test
    fun voiceAndVideoCallOnlyTheOpenConversation() {
        assertEquals(listOf(Manifest.permission.RECORD_AUDIO), callPermissions(false).toList())
        assertEquals(listOf(Manifest.permission.RECORD_AUDIO, Manifest.permission.CAMERA), callPermissions(true).toList())
        val sfu = InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null
        val pkg = instrumentation.targetContext.packageName
        instrumentation.uiAutomation.grantRuntimePermission(pkg, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        val bobId = register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        signIn("ann$run", "ann-secret-1")
        waitFor("the empty list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        val room = runBlocking {
            bob.setDisplayName("Bob Potters")
            mine.startDirectChat(bobId).also { bob.joinRoom(it) }
        }
        waitFor("the conversation", hasText("Bob Potters"))
        app.onNodeWithText("Bob Potters").performClick()
        val voice = hasTestTag("voice-call") and hasContentDescription(t("Voice call"))
        val video = hasTestTag("video-call") and hasContentDescription(t("Video call"))
        waitFor("the phone", voice)
        waitFor("the camera", video)
        app.onNode(voice).assertIsDisplayed()
        app.onNode(video).assertIsDisplayed()
        app.onNodeWithTag("call-start").assertDoesNotExist()
        shot("dm-call-bar")

        fun checkCall(camera: Boolean) {
            waitFor("the whole call screen", hasTestTag("call-screen"))
            if (sfu) {
                waitUntil("connected with the requested media") {
                    val state = Calls.state.value
                    assertTrue("ended before connecting: ${state?.problem}", state?.over != true)
                    state?.connected == true && (!camera || state.camera)
                }
                if (camera) waitFor("our picture", hasTestTag("call-picture"))
            } else {
                waitUntil("the lab without a call service") { Calls.state.value?.over == true }
                assertEquals(noCallServer, Calls.state.value!!.problem)
                waitFor("the failure shown", hasTestTag("call-told") and hasText(t("The call ended: {problem}", "problem" to noCallServer)))
            }
            val state = Calls.state.value!!
            assertEquals("the signed-in account", ann, state.account)
            assertEquals("the exact open DM", room, state.roomId)
            assertEquals("connected only with a call service", sfu, state.connected)
            if (sfu) assertEquals("the camera on for a video call only", camera, state.camera)
            assertEquals("pictures only for explicit video", sfu && camera, state.pictures.isNotEmpty())
        }
        fun finish() {
            if (sfu) app.onNodeWithTag("call-leave").performClick()
            else app.onNode(hasContentDescription(t("Close")) and hasAnyAncestor(hasTestTag("in-call-bar"))).performClick()
            waitUntil("out of the call") { Calls.state.value == null && !Calls.screen.value }
        }
        try {
            app.onNode(voice).performClick()
            checkCall(camera = false)
            shot("dm-call-voice")
            finish()
            waitFor("the conversation again", voice)
            app.onNodeWithTag("room-title").performClick()
            waitFor("voice from the info", hasTestTag("head-voice-call") and hasText(t("Voice call")))
            waitFor("video from the info", hasTestTag("head-video-call") and hasText(t("Video call")))
            app.onNodeWithTag("head-call").assertDoesNotExist()
            shot("dm-call-info")
            instrumentation.uiAutomation.grantRuntimePermission(pkg, Manifest.permission.CAMERA)
            app.onNodeWithTag("head-video-call").performScrollTo().performClick()
            checkCall(camera = true)
            shot("dm-call-video")
            finish()
            waitFor("the info again", hasTestTag("head-video-call"))
            // With a third invited, Bob is not called from here any more: a call here is the
            // room's. (That the core refuses one asked for just before: tests/faults.rs.)
            val stale = app.onNodeWithTag("head-video-call").fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
            val cor = register("cor$run", "cor-secret-1")
            runBlocking { mine.invite(room, cor) }
            waitFor("a call of the room instead", hasTestTag("head-call") and hasText(t("Call")))
            app.onNodeWithTag("head-voice-call").assertDoesNotExist()
            app.onNodeWithTag("head-video-call").assertDoesNotExist()
            pressGone(stale)
            assertTrue("a button from before calls nobody", Calls.state.value == null)
        } finally {
            instrumentation.runOnMainSync {
                Calls.leave()
                Calls.dismiss()
            }
        }
    }

    /** Presses a button that has gone from the screen, by what a press on it did: Compose refuses that, or what it asks for is refused. */
    private fun pressGone(press: () -> Boolean) = instrumentation.runOnMainSync {
        try {
            press()
        } catch (_: IllegalStateException) {
        }
    }

    /** The same DM switches to one Join action in each place while a peer is in its call. */
    @Test
    fun aDirectCallInProgressCanOnlyBeJoined() {
        val ann = register("ann$run", "ann-secret-1")
        val bobId = register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.startDirectChat(ann) }
        signIn("ann$run", "ann-secret-1")
        val invitation = hasText(t("Invitation from {name}", "name" to "bob$run"), substring = true)
        waitFor("Bob's invitation", invitation)
        app.onNode(invitation).performClick()
        waitFor("the invitation open", hasTestTag("accept"))
        app.onNodeWithTag("voice-call").assertDoesNotExist()
        app.onNodeWithTag("video-call").assertDoesNotExist()
        app.onNodeWithTag("accept").performClick()
        waitFor("the choice before the call", hasTestTag("video-call"))
        val old = app.onNodeWithTag("video-call").fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        val token = JSONObject(bob.session()).getString("access_token")
        val device = bob.deviceId()
        val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/org.matrix.msc3401.call.member/" +
            URLEncoder.encode("_${bobId}_$device", "UTF-8")
        send(
            "PUT", path,
            JSONObject()
                .put("application", "m.call").put("call_id", "").put("scope", "m.room").put("device_id", device)
                .put("expires", 3_600_000)
                .put("focus_active", JSONObject().put("type", "livekit").put("focus_selection", "oldest_membership"))
                .put("foci_preferred", JSONArray().put(JSONObject().put("type", "livekit")
                    .put("livekit_service_url", "https://sfu.example").put("livekit_alias", room))),
            token,
        )
        waitFor("join from the bar", hasTestTag("call-start") and hasContentDescription(t("Join the call")))
        app.onNodeWithTag("voice-call").assertDoesNotExist()
        app.onNodeWithTag("video-call").assertDoesNotExist()
        pressGone(old)
        assertTrue("a stale button cannot start a second call", Calls.state.value == null)
        shot("dm-call-join")
        app.onNodeWithTag("room-title").performClick()
        waitFor("join from the info", hasTestTag("head-call") and hasText(t("Join")))
        app.onNodeWithTag("head-voice-call").assertDoesNotExist()
        app.onNodeWithTag("head-video-call").assertDoesNotExist()
        send("PUT", path, JSONObject(), token)
        waitFor("the voice choice returns", hasTestTag("head-voice-call"))
        waitFor("the video choice returns", hasTestTag("head-video-call"))
        app.onNodeWithTag("head-call").assertDoesNotExist()
    }

    private val noCallServer get() = t("This homeserver has no call server, so calls can't be made here.")

    /** Where there is no conversation with Bob yet, that he is invited to one is said, and asked, first. */
    private fun inviteAndCall() {
        waitFor("what comes before the call", hasTestTag("person-call-new") and hasText("bob$run", substring = true))
        assertTrue("no call before that is answered", Calls.state.value == null)
        shot("profile-call-new")
        app.onNodeWithTag("person-call-new-confirm").performScrollTo().performClick()
    }

    private fun fromBobsProfile(call: (ann: String, bob: Client, bobId: String, group: String) -> Unit) {
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        val bobId = register("bob$run", "bob-secret-1")
        val cor = register("cor$run", "cor-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val group = runBlocking { bob.createRoom("Workshop", listOf(ann, cor), false, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the Workshop invitation", hasText("Workshop"))
        app.onNodeWithText("Workshop").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val bobs = runBlocking {
            bob.openTimeline(group, object : TimelineListener {
                override fun onUpdate(items: List<net.oele.smaltino.core.TimelineItem>) = Unit
            })
        }.kept()
        try {
            runBlocking { bobs.sendText("the kiln is hot") }
            waitFor("Bob's message", hasText("the kiln is hot"))
            waitFor("Bob's name", hasText("bob$run"))
            app.onNodeWithText("bob$run").performClick()
            waitFor("Bob's profile", hasTestTag("person-id") and hasText(bobId))
            call(ann, bob, bobId, group)
        } finally {
            instrumentation.runOnMainSync {
                Calls.leave()
                Calls.dismiss()
            }
            bobs.close()
        }
    }

    @Test
    fun personCallsGoOnlyToTheChosenPerson() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, Manifest.permission.CAMERA)
        fromBobsProfile { _, bob, bobId, group ->
            fun assertCallingBob() {
                val screen = hasAnyAncestor(hasTestTag("call-screen"))
                app.onNode(screen and isHeading() and hasText("bob$run")).assertIsDisplayed()
                app.onNode(screen and hasTestTag("call-calling") and hasText(t("Calling {name}…", "name" to "bob$run"))).assertIsDisplayed()
            }

            // Tap and close in the same frame so the lookup cannot finish first.
            fun tap(tag: String) = app.onNodeWithTag(tag).fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
            val video = tap("person-video-call")
            val close = tap("person-close")
            instrumentation.runOnMainSync { video(); close() }
            waitUntil("Bob's profile closed") { app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty() }
            assertTrue("closing before joining abandoned the call", Calls.state.value == null)
            // From the message, a new encrypted conversation: what it does is said first. (The
            // group has two joined members too, but Cor is invited there.)
            app.onNodeWithText("bob$run").performClick()
            waitFor("Bob's profile", hasTestTag("person-id") and hasText(bobId))
            app.onNodeWithTag("person-voice-call").performScrollTo().performClick()
            inviteAndCall()
            waitUntil("a voice call connected") {
                val state = Calls.state.value
                assertTrue("voice call ended before connecting: ${state?.problem}", state?.over != true)
                state?.connected == true
            }
            val voice = Calls.state.value!!
            assertTrue("the group was not called", voice.roomId != group)
            assertTrue("a voice call keeps the camera off", !voice.camera && voice.pictures.isEmpty())
            waitFor("the whole call screen", hasTestTag("call-screen"))
            assertTrue("the profile closed", app.onAllNodes(hasTestTag("person-id")).fetchSemanticsNodes().isEmpty())
            assertEquals("no second call bar behind the full screen", 1, app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().size)
            assertCallingBob()
            shot("profile-voice")
            runBlocking { bob.joinRoom(voice.roomId) }
            app.onNodeWithTag("call-leave").performClick()
            waitUntil("the voice call over") { Calls.state.value == null }

            // From the group's members page this time. Reuse that conversation
            // and turn the camera on only for the explicit video request.
            waitFor("the Workshop behind the call", hasTestTag("room-title") and hasText("Workshop", substring = true))
            app.onNodeWithTag("room-title").performClick()
            // Wait for the complete list, including Cor's invitation, before opening it.
            waitFor("the group's people", hasTestTag("people-row") and hasText(t("People ({size})", "size" to 3)))
            app.onNodeWithTag("people-row").performScrollTo().performClick()
            waitFor("the group's people page", hasTestTag("people-search"))
            val bobRow = hasTestTag("room-person") and hasText(bobId)
            waitFor("Bob in the group", bobRow)
            app.onNode(bobRow).performClick()
            waitFor("a video call to Bob", hasTestTag("person-video-call"))
            app.onNodeWithTag("person-video-call").performScrollTo().performClick()
            waitUntil("camera on in the same direct room") {
                val state = Calls.state.value
                assertTrue("video call ended before publishing: ${state?.problem}", state?.over != true)
                state?.let { it.roomId == voice.roomId && it.connected && it.camera } == true
            }
            waitFor("our picture", hasTestTag("call-picture"))
            assertEquals("one hang-up button for the video call", 1, app.onAllNodes(hasTestTag("call-leave")).fetchSemanticsNodes().size)
            assertCallingBob()
            shot("profile-video")
            app.onNodeWithTag("call-leave").performClick()
            waitUntil("the video call over") { Calls.state.value == null }
        }
    }

    /** The lab Synapse has no call transport. The failure belongs to Bob's direct conversation. */
    @Test
    fun aPersonCallWithoutAnSfuFailsOnlyInTheDirectRoom() {
        assumeTrue("the lab without an SFU", InstrumentationRegistry.getArguments().getString("smaltinoSfu") == null)
        fromBobsProfile { ann, _, bobId, group ->
            app.onNodeWithTag("person-voice-call").performScrollTo().performClick()
            inviteAndCall()
            waitUntil("the call ended without an SFU") { Calls.state.value?.over == true }
            val failed = Calls.state.value!!
            assertEquals(ann, failed.account)
            assertTrue("the group was not called", failed.roomId != group)
            assertTrue("no active media", !failed.connected && !failed.camera && failed.pictures.isEmpty())
            assertEquals(noCallServer, failed.problem)

            // Check the destination independently on the server. Cor is invited to Workshop only.
            val token = JSONObject(account.everyone().single().session()).getString("access_token")
            fun path(id: String) = URLEncoder.encode(id, "UTF-8")
            fun get(resource: String) = JSONObject(send("GET", "/_matrix/client/v3/$resource", "", token))
            val direct = get("user/${path(ann)}/account_data/m.direct").getJSONArray(bobId)
            assertEquals(1, direct.length())
            assertEquals(direct.getString(0), failed.roomId)
            val room = "rooms/${path(failed.roomId)}"
            assertEquals("m.megolm.v1.aes-sha2", get("$room/state/m.room.encryption").getString("algorithm"))
            val members = get("$room/members").getJSONArray("chunk")
            val membership = (0 until members.length()).associate { i ->
                val event = members.getJSONObject(i)
                event.getString("state_key") to event.getJSONObject("content").getString("membership")
            }
            assertEquals(mapOf(ann to "join", bobId to "invite"), membership)

            val bar = hasTestTag("in-call-bar")
            val close = hasContentDescription(t("Close")) and hasAnyAncestor(bar)
            waitFor("why the call ended", hasTestTag("call-told") and hasText(t("The call ended: {problem}", "problem" to noCallServer)))
            app.onNodeWithTag("call-screen").assertIsDisplayed()
            app.onNode(hasText("bob$run", substring = true) and hasAnyAncestor(hasTestTag("call-screen"))).assertIsDisplayed()
            app.onNodeWithTag("call-told").assertIsDisplayed()
            app.onNodeWithTag("person-id").assertDoesNotExist()
            app.onNodeWithTag("call-leave").assertDoesNotExist()
            assertEquals("one call bar", 1, app.onAllNodes(bar).fetchSemanticsNodes().size)
            assertEquals("one way to dismiss the failure", 1, app.onAllNodes(close).fetchSemanticsNodes().size)
            shot("profile-call-failed")
            app.onNode(close).performClick()
            waitUntil("the call dismissed") { Calls.state.value == null && !Calls.screen.value }
            waitFor("back in Workshop", hasTestTag("room-title") and hasText("Workshop", substring = true))
            app.onNodeWithTag("composer").assertIsDisplayed()
            app.onNodeWithTag("call-screen").assertDoesNotExist()
            app.onNode(bar).assertDoesNotExist()
            shot("profile-call-dismissed")
        }
    }

    @Test
    fun aCallGoingOnShowsOnTheRoomAndInIt() {
        val ann = register("ann$run", "ann-secret-1")
        val cas = register("cas$run", "cas-secret-1")
        // Cas, over the API alone: a room with ann in it, and later a call in that room.
        val signedIn = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "cas$run"))
                    .put("password", "cas-secret-1"),
            ),
        )
        val token = signedIn.getString("access_token")
        val device = signedIn.getString("device_id")
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Firing").put("invite", JSONArray().put(ann)), token),
        ).getString("room_id")

        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Firing"))
        app.onNodeWithText("Firing").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Cas joins the room's call the way a call app does: an event of his own in the
        // room's state that says so, for his device.
        val his = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/org.matrix.msc3401.call.member/" +
            URLEncoder.encode("_${cas}_$device", "UTF-8")
        send(
            "PUT",
            his,
            JSONObject()
                .put("application", "m.call").put("call_id", "").put("scope", "m.room").put("device_id", device)
                .put("expires", 3_600_000)
                .put("focus_active", JSONObject().put("type", "livekit").put("focus_selection", "oldest_membership"))
                .put(
                    "foci_preferred",
                    JSONArray().put(JSONObject().put("type", "livekit").put("livekit_service_url", "https://sfu.example").put("livekit_alias", room)),
                ),
            token,
        )
        waitFor("who is in the call, in the room", hasText(t("{name} is in a call here.", "name" to "cas$run")))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        // (The row speaks as one thing; its mark is found among its parts.)
        waitUntil("the mark on the room in the list") {
            app.onAllNodes(hasTestTag("in-call"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }

        // He leaves it, and nothing says there is a call any more.
        send("PUT", his, JSONObject(), token)
        waitUntil("the mark gone") { app.onAllNodes(hasTestTag("in-call"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty() }
    }

    /**
     * As released, a call whose SFU the homeserver offers on plain HTTP elsewhere is refused
     * before it is joined, in plain words in the call's bar (the core's transport.rs, decided
     * 22 December 2026 for servers and 23 December for calls): no membership goes out, and no
     * token is asked for. The debug build, as the tests run, takes plain HTTP from anywhere:
     * `allowPlainHttp(false)` has it take them as a release build does. The lab proxy offers
     * the SFU at the route Matrix specifies, under a name that never resolves (RFC 2606). As
     * the web's test of the same (chat.spec.ts) and iOS's (CallTests).
     */
    @Test
    fun asReleasedACallThroughAnSfuOnPlainHttpElsewhereIsRefusedInPlainWords() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("through the lab proxy, named in smaltinoProxy", proxy != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        register("callplain$run", "call-secret-1")
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "callplain$run"))
                    .put("password", "call-secret-1"),
            ),
        ).getString("access_token")
        send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Kiln"), token)
        allowPlainHttp(false)
        var rule: Int? = null
        try {
            // (Through the proxy, on this device: taken as released too.)
            signIn("callplain$run", "call-secret-1", server = proxy!!)
            // (Signed in once the room list is there: the session's token is the app's then.)
            waitFor("the room", hasText("Kiln"))
            val mine = JSONObject(account.everyone().single().session()).getString("access_token")
            val sfu = JSONObject().put("type", "m.livekit").put("url", "ws://smaltino-lab.invalid:7880/livekit/sfu")
            rule = JSONObject(
                send(
                    "POST",
                    "/_proxy/rules",
                    JSONObject()
                        .put("action", "answer").put("path", "^/_matrix/client/v1/rtc/transports").put("token", mine)
                        .put("json", JSONObject().put("transports", JSONArray().put(sfu))),
                    null,
                    to = proxy,
                ),
            ).getInt("id")
            app.onNodeWithText("Kiln").performClick()
            waitFor("the way into a call", hasTestTag("call-start"))
            app.onNodeWithTag("call-start").performClick()
            val refused = t("The call ended: {problem}", "problem" to t("Calls on this server don't use a secure connection"))
            waitFor("the refusal", hasTestTag("call-told") and hasText(refused))
            val asked = JSONArray(
                send(
                    "POST",
                    "/_proxy/log",
                    JSONObject().put("token", mine).put("path", "call\\.member|rtc\\.member|delayed_event|get_token|openid"),
                    null,
                    to = proxy,
                ),
            )
            assertTrue("asked for the call: $asked", asked.length() == 0)
        } finally {
            rule?.let { runCatching { send("DELETE", "/_proxy/rules/$it", "", null, to = proxy!!) } }
            allowPlainHttp(BuildConfig.TESTED)
        }
    }

    /**
     * A homeserver that offers no SFU (call server) to publish a call on, as the lab Synapse:
     * the call ends at once, and its bar says why in plain words, in the app's language (the
     * core's words.rs). In the words of the library beneath, "no LiveKit transport to publish
     * on", until 23 December 2026. The lab proxy makes the lab server such a homeserver: its
     * route lists no SFU, and its well-known names none, as the core's test of the same has it
     * (faults.rs, SfuNamed::Nowhere). As the web's test of the same (chat.spec.ts) and iOS's
     * (CallTests).
     */
    @Test
    fun aCallAtAHomeserverWithoutACallServerEndsAtOnceInPlainWords() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("through the lab proxy, named in smaltinoProxy", proxy != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        register("callnone$run", "call-secret-1")
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "callnone$run"))
                    .put("password", "call-secret-1"),
            ),
        ).getString("access_token")
        send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Kiln"), token)
        val rules = mutableListOf<Int>()
        fun rule(rule: JSONObject) {
            rules += JSONObject(send("POST", "/_proxy/rules", rule, null, to = proxy!!)).getInt("id")
        }
        try {
            // The well-known for everyone who signs in through the proxy, before the app does (a
            // client keeps what it said); it is only asked where the route lists no SFU.
            rule(
                JSONObject()
                    .put("action", "strip").put("path", "^/\\.well-known/matrix/client")
                    .put("member", JSONArray().put("org.matrix.msc4143.rtc_foci")),
            )
            signIn("callnone$run", "call-secret-1", server = proxy!!)
            // (Signed in once the room list is there: the session's token is the app's then.)
            waitFor("the room", hasText("Kiln"))
            val mine = JSONObject(account.everyone().single().session()).getString("access_token")
            rule(
                JSONObject()
                    .put("action", "answer").put("path", "^/_matrix/client/v1/rtc/transports").put("token", mine)
                    .put("json", JSONObject().put("transports", JSONArray())),
            )
            app.onNodeWithText("Kiln").performClick()
            waitFor("the way into a call", hasTestTag("call-start"))
            app.onNodeWithTag("call-start").performClick()
            val ended = t("The call ended: {problem}", "problem" to t("This homeserver has no call server, so calls can't be made here."))
            waitFor("why the call ended, in plain words", hasTestTag("call-told") and hasText(ended))
            shot("call-no-call-server")
        } finally {
            for (id in rules) runCatching { send("DELETE", "/_proxy/rules/$id", "", null, to = proxy!!) }
        }
    }

    /**
     * As released, someone in a call whose SFU the app may not use (on plain HTTP elsewhere:
     * the core's transport.rs) cannot be heard or seen, and the call's screen says so, by
     * name, in plain words (the core's), rather than leave them out without a word (until 23
     * December 2026). It says so no more once their membership names an SFU that may be used,
     * and again when it names the other once more; and no more once they leave, while the call
     * goes on. Others in it are not named. Ben's and Cy's memberships are put in the room's
     * state as a call app keeps them, with no SFU behind them (Cy's names one on HTTPS, which
     * the core asks nothing of: the lab server does not vouch for it); Ann's call is a real
     * one, so only where there is an SFU. `allowPlainHttp(false)` has the debug build take
     * servers as a release build does (the lab server and its SFU are on the device, through
     * adb's reversed ports). As the web's test of the same (chat.spec.ts) and iOS's (CallTests).
     */
    @Test
    fun asReleasedSomeoneOnAnSfuOnPlainHttpElsewhereIsSaidToBeUnheardByName() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("unheardann$run", "ann-secret-1")
        val ben = register("unheardben$run", "ben-secret-1")
        val cy = register("unheardcy$run", "cy-secret-1")
        // Ben and Cy over the API alone: a token and a device each.
        fun login(name: String, password: String): Pair<String, String> {
            val signedIn = JSONObject(
                post(
                    "/_matrix/client/v3/login",
                    JSONObject()
                        .put("type", "m.login.password")
                        .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                        .put("password", password),
                ),
            )
            return signedIn.getString("access_token") to signedIn.getString("device_id")
        }
        val (benToken, benDevice) = login("unheardben$run", "ben-secret-1")
        val (cyToken, cyDevice) = login("unheardcy$run", "cy-secret-1")
        // A room in which everyone may say that they are in its call.
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject()
                    .put("name", "Kiln").put("preset", "private_chat").put("invite", JSONArray().put(ann).put(cy))
                    .put("power_level_content_override", JSONObject().put("events", JSONObject().put("org.matrix.msc3401.call.member", 0))),
                benToken,
            ),
        ).getString("room_id")
        send("POST", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/join", JSONObject(), cyToken)
        // A device of theirs in the call, its SFU's token service at `service`; out of it without one.
        fun inCall(who: String, token: String, device: String, service: String?) {
            val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/org.matrix.msc3401.call.member/" +
                URLEncoder.encode("_${who}_$device", "UTF-8")
            val membership = if (service == null) {
                JSONObject()
            } else {
                JSONObject()
                    .put("application", "m.call").put("call_id", "").put("scope", "m.room").put("device_id", device)
                    .put("expires", 3_600_000)
                    .put("focus_active", JSONObject().put("type", "livekit").put("focus_selection", "oldest_membership"))
                    .put(
                        "foci_preferred",
                        JSONArray().put(JSONObject().put("type", "livekit").put("livekit_service_url", service).put("livekit_alias", room)),
                    )
            }
            send("PUT", path, membership, token)
        }
        // Under a name that never resolves (RFC 2606).
        val plain = "http://smaltino-lab.invalid:8080/livekit/jwt"
        val secure = "https://sfu.example/livekit/jwt"
        val unheard = t("{name} can't be heard or seen: their call server isn't secure.", "name" to "unheardben$run")
        fun said() = app.onAllNodes(hasText(unheard), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        allowPlainHttp(false)
        try {
            signIn("unheardann$run", "ann-secret-1")
            waitFor("the invitation", hasText("Kiln"))
            app.onNodeWithText("Kiln").performClick()
            waitFor("the offer to join", hasTestTag("accept"))
            app.onNodeWithTag("accept").performClick()
            waitFor("the conversation", hasTestTag("composer"))
            app.onNodeWithTag("call-start").performClick()
            waitFor("the call, with nobody else in it", hasTestTag("call-told") and hasText(t("You are in the call. Nobody else is yet.")))

            // Ben on an SFU on plain HTTP elsewhere, Cy on one on HTTPS: Ben is said to be unheard.
            inCall(ben, benToken, benDevice, plain)
            inCall(cy, cyToken, cyDevice, secure)
            waitUntil("ben, said to be unheard") { said() }
            waitFor("on the call's screen, over the call", hasTestTag("call-unreachable"))
            shot("call-member-not-secure")
            // On HTTPS: not any more; elsewhere on plain HTTP again: again.
            inCall(ben, benToken, benDevice, secure)
            waitUntil("not said any more, on HTTPS") { !said() }
            inCall(ben, benToken, benDevice, plain)
            waitUntil("ben, said to be unheard again") { said() }
            // He leaves: not any more, and the call goes on, with Cy.
            inCall(ben, benToken, benDevice, null)
            waitUntil("not said any more, gone") { !said() }
            waitFor("the call, going on with cy", hasTestTag("call-told") and hasText(t("In the call with {name}.", "name" to "unheardcy$run")))
            assertTrue("nothing said of anyone", app.onAllNodes(hasTestTag("call-unreachable")).fetchSemanticsNodes().isEmpty())
            app.onNodeWithTag("call-leave").performClick()
        } finally {
            allowPlainHttp(BuildConfig.TESTED)
            runCatching { inCall(cy, cyToken, cyDevice, null) }
        }
    }

    /**
     * What a call's SFU may be reached at without TLS, as Android's own network code is told,
     * which LiveKit's library connects through (OkHttp): the device itself, by each of its
     * names, as the core takes such an SFU (transport.rs: `localhost`, `127.0.0.1`, `::1`), and
     * nothing elsewhere. A released build has rustls-platform-verifier's configuration with
     * these added (app/build.gradle.kts), a debug build its own (src/debug); this test is the
     * same for both, and was run against a release build too (signed with the debug key, in
     * this build's place, with this build's tests): before, Android refused the device there
     * ("CLEARTEXT communication to localhost not permitted by network security policy").
     */
    @Test
    fun anSfuOnThisDeviceIsReachedWithoutTlsAndNoneElsewhere() {
        val policy = android.security.NetworkSecurityPolicy.getInstance()
        // A server on the device that answers every request at once, by each of its names.
        val server = java.net.ServerSocket(0)
        val serving = thread(isDaemon = true) {
            while (!server.isClosed) {
                val socket = runCatching { server.accept() }.getOrNull() ?: break
                socket.use {
                    val reader = it.getInputStream().bufferedReader()
                    while (reader.readLine()?.isNotEmpty() == true) Unit
                    it.getOutputStream().write("HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".toByteArray())
                }
            }
        }
        val client = okhttp3.OkHttpClient()
        fun ask(url: String) = client.newCall(okhttp3.Request.Builder().url(url).build()).execute().use { it.code }
        try {
            for (host in listOf("localhost", "127.0.0.1", "[::1]")) {
                assertTrue("$host allowed", policy.isCleartextTrafficPermitted(host.trim('[', ']')))
                val answered = ask("http://$host:${server.localPort}/livekit/sfu")
                assertTrue("$host answered $answered", answered == 204)
            }
            // Elsewhere, refused before anything is sent: the machine the emulator runs on.
            assertTrue("elsewhere refused", !policy.isCleartextTrafficPermitted("sfu.example.org"))
            val elsewhere = runCatching { ask("http://10.0.2.2:${server.localPort}/livekit/sfu") }.exceptionOrNull()
            assertTrue("refused elsewhere: $elsewhere", elsewhere is java.net.UnknownServiceException)
        } finally {
            server.close()
            serving.join(5_000)
        }
    }

    /**
     * The call's service, started again while it is in the foreground (as [InCall.want] does
     * when the call comes to use the camera, which Android wants named), and the call over
     * before that start has reached it: the service is stopped, and the app goes on. Android
     * stops the whole app where a service started for the foreground is stopped before it got
     * there (ForegroundServiceDidNotStartInTimeException), but it does not ask that again of
     * one in the foreground already ("Service already foreground; no new timeout").
     */
    @Test
    fun aCallsServiceStartedAgainAndStoppedAtOnceLeavesTheAppRunning() {
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        instrumentation.runOnMainSync { InCall.want(context, true) }
        waitUntil("the call's service in the foreground") { callsService(context)?.foreground == true }
        instrumentation.runOnMainSync {
            ContextCompat.startForegroundService(context, Intent(context, InCall::class.java))
            InCall.want(context, false)
        }
        stoppedWithTheAppStillThere(context)
    }

    /**
     * A call over, and another that begins and is over at once (refused, say), before the
     * first one's service is gone: the second one's service, not yet in the foreground, is not
     * stopped from outside, which would stop the whole app
     * (ForegroundServiceDidNotStartInTimeException), but stops itself once it is. The service
     * said that it was in the foreground until it was gone, which a new one was not.
     */
    @Test
    fun aCallOverAtOnceRightAfterAnotherLeavesTheAppRunning() {
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        instrumentation.runOnMainSync { InCall.want(context, true) }
        waitUntil("the call's service in the foreground") { callsService(context)?.foreground == true }
        instrumentation.runOnMainSync {
            InCall.want(context, false)
            InCall.want(context, true)
            InCall.want(context, false)
        }
        stoppedWithTheAppStillThere(context)
    }

    /** The call's service as Android has it, while it runs. */
    @Suppress("DEPRECATION") // (Still told of the app's own services.)
    private fun callsService(context: android.content.Context) =
        context.getSystemService(android.app.ActivityManager::class.java).getRunningServices(Int.MAX_VALUE)
            .firstOrNull { it.service.className == InCall::class.java.name }

    /**
     * The call's service gone, and the app still there a while after: where Android stops it, it
     * does so as the service is stopped, and this test's process, the app's, goes with it.
     */
    private fun stoppedWithTheAppStillThere(context: android.content.Context) {
        waitUntil("the call's service gone") { callsService(context) == null }
        android.os.SystemClock.sleep(3_000)
        assertTrue("the call's service started again", callsService(context) == null)
        waitFor("the app still on screen", hasText(t("Sign in")))
    }

    /**
     * The word that someone started a call says how the call stands, as it goes on: while it
     * is on, who started it, with the way into it beside it; once it is over, that it ended
     * and how long it lasted; a ring nobody answered, missed. Before, it said for ever that
     * someone started a call, and nothing that it had stopped.
     * Cas's calls are made the way a call app keeps them, by an event in the room's state for
     * his device, with no SFU: so on any homeserver. Ann's own, joined from the word, is a
     * real one, which a homeserver without an SFU ends at once. (In a room where anyone may be
     * in its call: where only who runs it may, her join is refused.)
     */
    @Test
    fun theWordOfACallSaysHowTheCallStands() {
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        val cas = register("cas$run", "cas-secret-1")
        val signedIn = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "cas$run"))
                    .put("password", "cas-secret-1"),
            ),
        )
        val token = signedIn.getString("access_token")
        val device = signedIn.getString("device_id")
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject()
                    .put("name", "Bell").put("preset", "private_chat").put("invite", JSONArray().put(ann))
                    .put("power_level_content_override", JSONObject().put("events", JSONObject().put("org.matrix.msc3401.call.member", 0))),
                token,
            ),
        ).getString("room_id")
        val inRoom = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"
        val his = "$inRoom/state/org.matrix.msc3401.call.member/" + URLEncoder.encode("_${cas}_$device", "UTF-8")
        fun inCall(joined: Boolean) = send(
            "PUT",
            his,
            if (!joined) {
                JSONObject()
            } else {
                JSONObject()
                    .put("application", "m.call").put("call_id", "").put("scope", "m.room").put("device_id", device)
                    .put("expires", 3_600_000)
                    .put("focus_active", JSONObject().put("type", "livekit").put("focus_selection", "oldest_membership"))
                    .put(
                        "foci_preferred",
                        JSONArray().put(JSONObject().put("type", "livekit").put("livekit_service_url", "https://sfu.example").put("livekit_alias", room)),
                    )
            },
            token,
        )
        // The word that a call started (MSC4075), as a call app sends it once it is in the call.
        var words = 0
        fun tell(kind: String) = send(
            "PUT",
            "$inRoom/send/org.matrix.msc4075.rtc.notification/word${run}x${++words}",
            JSONObject()
                .put("m.mentions", JSONObject().put("room", true)).put("notification_type", kind)
                .put("m.call.intent", "audio").put("sender_ts", System.currentTimeMillis()).put("lifetime", 30_000),
            token,
        )
        fun joins() = app.onAllNodes(hasTestTag("call-item-join")).fetchSemanticsNodes().size

        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Bell"))
        app.onNodeWithText("Bell").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Cas's call, told of: on, with the way into it beside its word. Over once he has
        // left, and how long it lasted said; the way into it gone.
        inCall(true)
        tell("notification")
        waitFor("the call, on", hasText(t("{who} started a call", "who" to "cas$run")))
        waitFor("the way into it", hasTestTag("call-item-join"))
        shot("call-word-on")
        inCall(false)
        waitFor("the call, over, with how long it lasted", hasText(t("Call ended · {length}").substringBefore("{length}"), substring = true))
        waitUntil("the way into it gone") { joins() == 0 }
        // With when it was, as a message has; and nothing to call back.
        waitFor("when it was", hasTestTag("call-item-time"))
        fun backs() = app.onAllNodes(hasTestTag("call-item-back")).fetchSemanticsNodes().size
        assertEquals("a call that was had, called back", 0, backs())

        // He rings, and gives up before ann answers: a missed call, with the way to call back.
        inCall(true)
        tell("ring")
        waitUntil("the way into the ring") { joins() == 1 }
        inCall(false)
        waitFor("the ring, missed", hasText(t("Missed call")))
        waitUntil("the way into it gone") { joins() == 0 }
        waitFor("the way to call back", hasTestTag("call-item-back") and hasText(t("Call back")))
        shot("call-word-over")

        // Once more, and ann goes in by the word: she is in the call (or told why not, where
        // the homeserver has no SFU), and the way in is no longer offered.
        inCall(true)
        tell("notification")
        waitUntil("the way into the call") { joins() == 1 }
        waitUntil("nobody called back while a call goes on") { backs() == 0 }
        app.onNodeWithTag("call-item-join").performClick()
        waitUntil("ann in the call, or told why not") { Calls.state.value?.roomId == room }
        instrumentation.runOnMainSync { Calls.leave() }
        waitUntil("ann out of the call") { Calls.state.value?.let { it.over } ?: true }
        instrumentation.runOnMainSync {
            Calls.dismiss()
            Calls.showScreen(false)
        }
        inCall(false)
    }

    /**
     * A call begun in the app and joined by someone else: each is told of the other, and
     * each hears the other, which they only do if the keys for the sound reached them and
     * what is sent is encrypted with the key the other has. The other is this same app's
     * call, a second one, in the hands of the test.
     */
    @Test
    fun aCallIsBegunJoinedByAnotherAndLeft() {
        // Only where there is an SFU to talk through: scripts/test-android.sh says so.
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        // Allowed beforehand, as by a user who was asked: the question is Android's own.
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Wheel", listOf(ann), true, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Wheel"))
        app.onNodeWithText("Wheel").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Ann begins: in the call, alone, with the SFU reached. The call has the whole screen,
        // which says who is called.
        app.onNodeWithTag("call-start").performClick()
        waitFor("the call, with nobody else in it", hasTestTag("call-told") and hasText(t("You are in the call. Nobody else is yet.")))
        waitUntil("the SFU reached") { Calls.state.value?.connected == true }
        assertTrue("not offered twice", app.onAllNodes(hasTestTag("call-start")).fetchSemanticsNodes().isEmpty())
        waitFor("the call's own screen, calling", hasTestTag("call-calling") and hasText(t("Calling {name}…", "name" to "Wheel")))
        shot("call-calling")

        // Bob joins, and each is told of the other.
        val atBob = AtomicReference<CallState?>(null)
        val bobs = CallSession(context, bob, room, "Wheel", true) { atBob.set(it) }
        instrumentation.runOnMainSync {
            bobs.start()
            // Before the first connection, exactly as between connections, no local
            // participant can yet be told. The controls still take effect immediately.
            bobs.mute(true)
            bobs.film(true)
            assertTrue(atBob.get()?.let { !it.connected && it.muted && it.camera } == true)
            bobs.film(false)
            bobs.mute(false)
            assertTrue(atBob.get()?.let { !it.connected && !it.muted && !it.camera } == true)
        }
        waitFor("the call, with bob in it", hasTestTag("call-told") and hasText(t("In the call with {name}.", "name" to "bob$run")))
        waitUntil("no longer calling") { app.onAllNodes(hasTestTag("call-calling")).fetchSemanticsNodes().isEmpty() }
        waitUntil("ann in the call, at bob") { atBob.get()?.members?.size == 2 && atBob.get()?.connected == true }
        // Each hears the other: sound that came through and could be decrypted. For bob,
        // who came later, that is sound encrypted with the key ann made when he came.
        waitUntil("bob heard, at ann") { Calls.state.value?.heard?.isNotEmpty() == true }
        waitUntil("ann heard, at bob") { atBob.get()?.heard?.isNotEmpty() == true }
        shot("call")

        // The camera: hers is shown to herself and reaches bob, and is taken away again.
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.CAMERA)
        app.onNodeWithTag("call-camera").performClick()
        waitFor("her own camera, on screen", hasTestTag("call-picture") and hasContentDescription(t("Camera of {name}", "name" to t("You"))))
        waitUntil("her camera, at bob") { atBob.get()?.pictures?.size == 1 }
        // Once frames have come the picture has their shape, small in the corner of the
        // call's screen: not stretched over all of it.
        waitUntil("her picture in the shape of what is filmed, small in the corner") {
            val screen = app.onNodeWithTag("call-screen").fetchSemanticsNode().boundsInRoot
            val picture = app.onNodeWithTag("call-picture").fetchSemanticsNode().boundsInRoot
            val cornered = picture.center.x > screen.center.x && picture.center.y > screen.center.y && picture.width < screen.width / 2
            // What a camera films is 16 to 9 or 4 to 3, upright or lying; the room it is given is neither.
            val shape = picture.width / picture.height
            val shaped = listOf(16f / 9, 9f / 16, 4f / 3, 3f / 4).any { kotlin.math.abs(shape / it - 1) < 0.006f }
            cornered && shaped
        }
        shot("call-camera")
        waitUntil("the live camera and audio output, and a microphone to choose") {
            val now = Calls.state.value ?: return@waitUntil false
            now.cameras.count { it.selected } == 1 && now.outputs.count { it.selected } == 1 && now.microphones.isNotEmpty()
        }
        fun openDevices() {
            app.onNodeWithTag("call-devices").performClick()
            waitFor("the devices offered in the call", hasTestTag("call-devices-sheet"))
        }
        fun closeDevices() {
            UiDevice.getInstance(instrumentation).pressBack()
            waitUntil("the choices put away") { app.onAllNodes(hasTestTag("call-devices-sheet")).fetchSemanticsNodes().isEmpty() }
        }
        openDevices()
        val now = Calls.state.value!!
        val output = now.outputs.single { it.selected }
        waitFor("Android's current output", hasTestTag("call-output-${output.id}") and isSelected())
        val original = now.cameras.single { it.selected }
        waitFor("the current camera", hasTestTag("call-camera-${original.id}") and isSelected())
        shotInEach("call-devices")
        // Ask by name as well as using the shortcut below. Check the picture at the other end.
        now.cameras.firstOrNull { !it.selected }?.let { other ->
            for (device in listOf(other, original)) {
                val tag = "call-camera-${device.id}"
                app.onNodeWithTag(tag).performScrollTo().performClick()
                waitFor("the chosen camera active", hasTestTag(tag) and isSelected())
                waitUntil("her camera still at bob") { atBob.get()?.pictures?.size == 1 }
                framesOf("her chosen camera, at bob", atBob.get()!!.pictures.single())
            }
        }
        closeDevices()
        // The other camera, where the phone has two: the one on its back, and the front one
        // again; bob goes on seeing her camera.
        if (Calls.state.value?.cameraChoice == true) {
            app.onNodeWithTag("call-turn-camera").performClick()
            waitUntil("the back camera") { Calls.state.value?.backCamera == true }
            Thread.sleep(1000)
            waitUntil("her camera still at bob") { atBob.get()?.pictures?.size == 1 }
            app.onNodeWithTag("call-turn-camera").performClick()
            waitUntil("the front camera again") { Calls.state.value?.backCamera == false }
        } else {
            assertTrue("no other camera to turn to", app.onAllNodes(hasTestTag("call-turn-camera")).fetchSemanticsNodes().isEmpty())
        }
        app.onNodeWithTag("call-camera").performClick()
        waitUntil("her camera off") { app.onAllNodes(hasTestTag("call-picture")).fetchSemanticsNodes().isEmpty() }
        waitUntil("her camera gone, at bob") { atBob.get()?.pictures?.isEmpty() == true }

        // The microphone can be kept silent and let be heard again.
        app.onNodeWithTag("call-microphone").performClick()
        waitFor("the microphone, silent", hasContentDescription(t("Unmute the microphone")))
        openDevices()
        val input = Calls.state.value!!.microphones.first()
        val tag = "call-input-${input.id}"
        app.onNodeWithTag(tag).performScrollTo().performClick()
        waitFor("the microphone preference", hasTestTag(tag) and isSelected())
        closeDevices()
        assertTrue("choosing an input did not unmute the call or start the camera", Calls.state.value?.let { it.muted && !it.camera } == true)
        app.onNodeWithTag("call-microphone").performClick()
        waitFor("the microphone, heard again", hasContentDescription(t("Mute the microphone")))

        // The loudspeaker, on and off: Android's choice of where the sound goes follows. Where
        // there is nothing but the loudspeaker (the emulator has no earpiece), no such button.
        if (Calls.state.value?.speakerChoice == true) {
            val loud = Calls.state.value?.speaker == true
            app.onNodeWithTag("call-speaker").performClick()
            waitUntil("the loudspeaker switched") { Calls.state.value?.speaker == !loud }
            app.onNodeWithTag("call-speaker").performClick()
            waitUntil("the loudspeaker as it was") { Calls.state.value?.speaker == loud }
        } else {
            assertTrue("no loudspeaker button without a choice", app.onAllNodes(hasTestTag("call-speaker")).fetchSemanticsNodes().isEmpty())
        }

        // Back to the conversation: the call goes on in its bar there, which leads back.
        app.onNodeWithTag("call-back").performClick()
        waitUntil("the call's screen gone") { app.onAllNodes(hasTestTag("call-screen")).fetchSemanticsNodes().isEmpty() }
        waitFor("the conversation, with the call's bar", hasTestTag("composer"))
        app.onNodeWithTag("call-show").performClick()
        waitFor("the call's screen again", hasTestTag("call-screen"))

        // Leaving the app takes the call along, in Android's small window over other apps;
        // opened again, the app is as it was.
        // (The test's view of what is composed goes with the paused activity: Android's word,
        // and a picture of the screen, say what is shown there.)
        instrumentation.runOnMainSync { app.activity.intoSmallWindow() }
        waitUntil("the call in the small window") { app.activity.pip.value && app.activity.isInPictureInPictureMode }
        Thread.sleep(1000)
        shot("call-pip")
        // (Not a launch to wait for: the activity is there, and comes out of the small window.)
        context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT))
        waitUntil("out of the small window") { !app.activity.pip.value }
        waitFor("the call's screen, out of the small window", hasTestTag("call-screen"))

        // Ann leaves: her bar is gone, bob is alone in the call, and she is told he is in one.
        app.onNodeWithTag("call-leave").performClick()
        waitUntil("the call's bar gone") { app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().isEmpty() }
        waitUntil("bob alone in the call") { atBob.get()?.members?.size == 1 }
        waitFor("who is in the call, and the way into it", hasTestTag("call-join"))
        shotInEach("banner-call")
        // Bob leaves: the call is over for everyone.
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("bob out of the call") { atBob.get()?.over == true }
        waitUntil("no call any more") { app.onAllNodes(hasTestTag("call-bar")).fetchSemanticsNodes().isEmpty() }
    }

    /**
     * Showing one's screen in a call. Android asks first, in a dialog of its own, which the
     * test answers as a user would: yes, the whole screen. The screen reaches the other side
     * as a screen, in pictures that could be decrypted, and stops from the call's notification
     * (the call going on) and, shown again, from the call itself. The other's screen, shown
     * the other way round, is a screen in the app, large on the call's screen.
     */
    @Test
    fun aScreenIsShownToTheOthersAndStopped() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Glaze", listOf(ann), true, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Glaze"))
        app.onNodeWithText("Glaze").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("call-start").performClick()
        waitUntil("the SFU reached") { Calls.state.value?.connected == true }
        val atBob = AtomicReference<CallState?>(null)
        val bobs = CallSession(context, bob, room, "Glaze", true) { atBob.set(it) }
        instrumentation.runOnMainSync { bobs.start() }
        waitFor("the call, with bob in it", hasTestTag("call-told") and hasText(t("In the call with {name}.", "name" to "bob$run")))
        waitUntil("ann in the call, at bob") { atBob.get()?.members?.size == 2 && atBob.get()?.connected == true }
        val notifications = context.getSystemService(NotificationManager::class.java)
        fun callNotification() = notifications.activeNotifications.firstOrNull { it.id == InCall.NOTIFICATION }?.notification
        fun offers(what: String) = callNotification()?.actions.orEmpty().any { it.title?.toString() == what }

        // Ann shows her screen: Android asks, and she says yes. Bob gets it as a screen, and
        // frames of it come out of his decoder: they could be decrypted.
        app.onNodeWithTag("call-share-screen").performClick()
        allowScreenCapture()
        waitFor("her screen shown", hasTestTag("call-share-screen") and hasContentDescription(t("Stop showing your screen")))
        waitUntil("her screen, at bob") { atBob.get()?.pictures?.any { it.screen } == true }
        framesOf("her screen, at bob", atBob.get()!!.pictures.first { it.screen })
        // Not shown to herself: it would show itself showing itself.
        assertTrue("her own screen not among her pictures", Calls.state.value?.pictures.orEmpty().isEmpty())
        shot("call-screen-own")

        // Stopped from the call's notification: gone at bob, while the call goes on, with a
        // notification that no longer offers to stop it.
        waitUntil("the way to stop it, in the call's notification") { offers(t("Stop showing your screen")) }
        callNotification()!!.actions.first { it.title?.toString() == t("Stop showing your screen") }.actionIntent.send()
        waitFor("her screen no longer shown", hasTestTag("call-share-screen") and hasContentDescription(t("Show your screen")))
        waitUntil("her screen gone, at bob") { atBob.get()?.pictures?.none { it.screen } == true }
        waitUntil("the call's notification, with no screen to stop") { offers(t("Leave the call")) && !offers(t("Stop showing your screen")) }
        assertTrue("still in the call", Calls.state.value?.let { !it.over && it.connected } == true)

        // Bob shows his: on her call's screen it is his screen.
        val his = askForScreen()
        instrumentation.runOnMainSync { bobs.share(true, his) }
        waitUntil("his screen shown") { atBob.get()?.screen == true }
        waitFor("his screen, at ann", hasTestTag("call-picture") and hasContentDescription(t("Screen of {name}", "name" to "bob$run")))
        val shape = framesOf("his screen, at ann", Calls.state.value!!.pictures.first { it.screen })
        // Large, in the shape of the screen it is (here this device's own, upright).
        waitUntil("his screen in its shape, large") {
            val screen = app.onNodeWithTag("call-screen").fetchSemanticsNode().boundsInRoot
            val picture = app.onNodeWithTag("call-picture").fetchSemanticsNode().boundsInRoot
            kotlin.math.abs(picture.width / picture.height / shape - 1) < 0.01f && picture.height > screen.height / 2
        }
        shot("call-screen-theirs")
        // Over the conversation too, where the call goes on in its bar.
        app.onNodeWithTag("call-back").performClick()
        waitFor("his screen over the conversation", hasTestTag("call-picture") and hasContentDescription(t("Screen of {name}", "name" to "bob$run")))
        waitFor("the conversation", hasTestTag("composer"))
        shot("call-stage-theirs")
        app.onNodeWithTag("call-show").performClick()
        waitFor("the call's screen again", hasTestTag("call-screen"))
        instrumentation.runOnMainSync { bobs.share(false, null) }
        waitUntil("his screen gone, at ann") { app.onAllNodes(hasTestTag("call-picture")).fetchSemanticsNodes().isEmpty() }

        // Hers once more, asked anew, and stopped from the call itself.
        app.onNodeWithTag("call-share-screen").performClick()
        allowScreenCapture()
        waitUntil("her screen again, at bob") { atBob.get()?.pictures?.any { it.screen } == true }
        app.onNodeWithTag("call-share-screen").performClick()
        waitFor("her screen no longer shown, again", hasTestTag("call-share-screen") and hasContentDescription(t("Show your screen")))
        waitUntil("her screen gone again, at bob") { atBob.get()?.pictures?.none { it.screen } == true }

        // And once more, and she leaves the call while it is shown: it is gone at bob, and
        // nothing is left of the call, nor of the screen, in the notifications.
        app.onNodeWithTag("call-share-screen").performClick()
        allowScreenCapture()
        waitUntil("her screen a third time, at bob") { atBob.get()?.pictures?.any { it.screen } == true }
        app.onNodeWithTag("call-leave").performClick()
        waitUntil("the call's bar gone") { app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().isEmpty() }
        waitUntil("her screen gone with her, at bob") { atBob.get()?.pictures?.none { it.screen } == true }
        waitUntil("the call's notification gone") { callNotification() == null }
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("bob out of the call") { atBob.get()?.over == true }
    }

    /**
     * Ann in a call with bob, who has a name of his own, on the call's screen: the way into the
     * tests of the call in Android's small window. Gives bob's side of the call, and his name as
     * the call's screen says it.
     */
    private fun inACallWithBobLark(room: String, tell: (CallState) -> Unit = {}): Pair<CallSession, String> {
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        // The call's notification is what the user goes back and leaves by.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        runBlocking { bob.setDisplayName("Bob Lark") }
        val roomId = runBlocking { bob.createRoom(room, listOf(ann), true, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText(room))
        app.onNodeWithText(room).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("call-start").performClick()
        waitUntil("the SFU reached") { Calls.state.value?.connected == true }
        val atBob = AtomicReference<CallState?>(null)
        val bobs = CallSession(context, bob, roomId, room, true) {
            atBob.set(it)
            tell(it)
        }
        instrumentation.runOnMainSync { bobs.start() }
        val named = t("In the call with {name}.", "name" to "Bob Lark")
        waitFor("the call, with bob in it by his name", hasTestTag("call-told") and hasText(named))
        waitUntil("ann in the call, at bob") { atBob.get()?.members?.size == 2 && atBob.get()?.connected == true }
        return bobs to named
    }

    /**
     * Android gives a frame of the screen only where something on it changes. While ann's stands
     * still bob goes on getting frames of it all the same, a few in ten seconds: who comes into
     * the call then sees it by the next, and so does everybody where it stood still before the
     * SFU was ready for it.
     */
    @Test
    fun aScreenThatStandsStillGoesOnBeingSent() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val atBob = AtomicReference<CallState?>(null)
        val (bobs, _) = inACallWithBobLark("Kiln", atBob::set)
        app.onNodeWithTag("call-share-screen").performClick()
        allowScreenCapture()
        waitFor("her screen shown", hasTestTag("call-share-screen") and hasContentDescription(t("Stop showing your screen")))
        waitUntil("her screen, at bob") { atBob.get()?.pictures?.any { it.screen } == true }
        val picture = atBob.get()!!.pictures.first { it.screen }
        framesOf("her screen, at bob", picture)
        // What moves as it begins (the button's new face, Android's own mark in the bar over the
        // screen) comes to rest first.
        Thread.sleep(5_000)
        val frames = AtomicInteger()
        val counting = VideoSink { frames.incrementAndGet() }
        picture.track.addRenderer(counting)
        Thread.sleep(10_000)
        picture.track.removeRenderer(counting)
        assertTrue("frames of a screen that stands still, in ten seconds: ${frames.get()}", frames.get() >= 3)
        Log.i("smaltino-test", "frames of a screen that stands still, in ten seconds: ${frames.get()}")
        // And stopped, it is gone, and does not come back.
        app.onNodeWithTag("call-share-screen").performClick()
        waitUntil("her screen gone, at bob") { atBob.get()?.pictures?.none { it.screen } == true }
        Thread.sleep(3_000)
        assertTrue("still gone, and the call goes on", atBob.get()!!.let { bob -> !bob.over && bob.pictures.none { it.screen } })
        app.onNodeWithTag("call-leave").performClick()
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("bob out of the call") { atBob.get()?.over == true }
    }

    /**
     * A raised hand and an emoji, both ways: ours by the button of the call's screen, bob's at
     * his end; a hand until it is lowered, an emoji for a moment.
     */
    @Test
    fun handsAndEmojiAreSeenByEverybodyInTheCall() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val atBob = AtomicReference<CallState?>(null)
        val (bobs, _) = inACallWithBobLark("Applause", atBob::set)
        fun seen(words: String) = hasContentDescription(words) and hasAnyAncestor(hasTestTag("call-gestures"))
        fun gone(words: String) = app.onAllNodes(seen(words)).fetchSemanticsNodes(atLeastOneRootRequired = false).isEmpty()
        fun raisedAtBob() = atBob.get()!!.let { bob -> bob.hands.map { of -> bob.members.single { it.memberId == of }.own } }
        val mine = hasTestTag("call-reactions") and hasContentDescription(t("Reactions"))
        val raised = hasTestTag("call-reactions") and hasContentDescription(t("Reactions, your hand is up"))
        try {
            waitFor("the way to them", mine)
            app.onNode(mine).performClick()
            waitFor("the hand to raise", hasTestTag("call-hand") and hasText(t("Raise hand")))
            for ((emoji, label) in listOf(
                "👍" to "Thumbs up", "🎉" to "Party", "👏" to "Clapping", "🥰" to "Love", "😄" to "Laugh", "👎" to "Thumbs down",
            )) {
                app.onNode(hasTestTag("call-react-$emoji") and hasContentDescription(t(label))).assertIsDisplayed()
            }
            shot("call-reactions")
            app.onNodeWithTag("call-hand").performClick()
            waitFor("our hand up", raised)
            waitFor("our hand over the call", seen(t("{name} raised a hand", "name" to t("You"))))
            waitUntil("ann's hand at bob") { raisedAtBob() == listOf(false) }

            app.onNode(raised).performClick()
            waitFor("the emoji", hasTestTag("call-react-👏"))
            app.onNodeWithTag("call-react-👏").performClick()
            waitUntil("ann's applause at bob") { atBob.get()!!.emoji.any { it.emoji == "👏" } }
            waitUntil("it is over at both ends, and the hand is still up") {
                atBob.get()!!.emoji.isEmpty() && Calls.state.value!!.emoji.isEmpty() && raisedAtBob() == listOf(false)
            }

            instrumentation.runOnMainSync { bobs.gesture { it.setHand(true) } }
            val his = t("{name} raised a hand", "name" to "Bob Lark")
            waitFor("bob's hand", seen(his))
            instrumentation.runOnMainSync { bobs.gesture { it.react("🎉") } }
            waitFor("bob's emoji", seen(t("{name} reacted with {emoji}", "name" to "Bob Lark", "emoji" to "🎉")))
            shotNow("call-gestures")

            app.onNode(raised).performClick()
            waitFor("the hand to lower", hasTestTag("call-hand") and hasText(t("Lower hand")))
            app.onNodeWithTag("call-hand").performClick()
            waitFor("our hand down", mine)
            waitUntil("ann's hand down at bob") { raisedAtBob() == listOf(true) }
            // He leaves with his hand up: it goes with him.
            instrumentation.runOnMainSync { bobs.leave() }
            waitUntil("bob's hand gone with him") { gone(his) }
        } finally {
            instrumentation.runOnMainSync {
                Calls.leave()
                bobs.leave()
            }
        }
    }

    /**
     * In a call that goes on, a device of somebody the user had verified that comes in with
     * another identity gets no key to our sound (the core's held.rs). The call's screen says so,
     * by name, with the two ways to settle it that the notice in the conversation has. Verified
     * again, which is under Security with the call in its bar meanwhile, he hears at once, and it
     * is said no more. (Withdrawing it, and what is said of several: LargeTextTest.) As the web's
     * test of the same (chat.spec.ts) and iOS's (CallTests).
     */
    @Test
    fun someoneVerifiedWhoComesInWithAnotherIdentityIsSaidNotToHearUntilVerifiedAgain() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ida = register("ida$run", "ida-secret-1")
        register("jan$run", "jan-secret-1")
        val jan = peer("jan$run", "jan-secret-1")
        val hisSecurity = AtomicReference<Security?>(null)
        val hisVerification = AtomicReference<Verification>(Verification.Idle)
        listOf(
            jan.subscribeSecurity(object : SecurityListener {
                override fun onChange(security: Security) = hisSecurity.set(security)
            }),
            jan.subscribeVerification(object : VerificationListener {
                override fun onChange(verification: Verification) = hisVerification.set(verification)
            }),
        ).kept()
        waitUntil("jan's device to vouch for itself") { hisSecurity.get()?.device == DeviceTrust.VERIFIED }
        val talk = runBlocking { jan.startDirectChat(ida) }
        signIn("ida$run", "ida-secret-1")
        waitFor("this device vouching for itself", hasText(t("If you lose this device now, your message history is lost with it.")))
        val invitation = hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true)
        waitFor("the invitation", invitation)
        app.onNode(invitation).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // The two compare emoji, once from the conversation's info and once from the call.
        fun compare() {
            waitUntil("the request at jan") { hisVerification.get() is Verification.Requested }
            runBlocking { jan.acceptVerification() }
            toTheEmoji()
            waitUntil("the emoji at jan") { hisVerification.get() is Verification.Comparing }
            app.onNodeWithText(t("They match")).performScrollTo().performClick()
            runBlocking { jan.confirmVerification() }
            waitFor("the outcome", hasText(t("Done: you and {name} have verified each other.", "name" to "jan$run")))
            app.onNodeWithText(t("Continue")).performScrollTo().performClick()
        }
        app.onNodeWithTag("room-title").performClick()
        waitFor("the way to verify jan", hasTestTag("verify-direct"))
        app.onNodeWithTag("verify-direct").performClick()
        compare()
        waitFor("the conversation again", hasTestTag("voice-call"))

        // Ida calls; jan starts over, and then comes into the call.
        val atJan = AtomicReference<CallState?>(null)
        val jans = CallSession(context, jan, talk, "ida$run", true) { atJan.set(it) }
        try {
            app.onNodeWithTag("voice-call").performClick()
            waitUntil("the SFU reached") { Calls.state.value?.connected == true }
            runBlocking { if (jan.resetIdentity() == IdentityReset.Password) jan.confirmIdentityReset("jan-secret-1") }
            assertTrue("nothing said yet", app.onAllNodes(hasTestTag("call-unheard")).fetchSemanticsNodes().isEmpty())
            instrumentation.runOnMainSync { jans.start() }
            val words = t("{name} can't hear or see you: their identity changed.", "name" to "jan$run")
            waitFor("that jan hears nothing", hasText(words) and hasAnyAncestor(hasTestTag("call-unheard")))
            waitUntil("jan heard, at ida") { Calls.state.value?.heard?.isNotEmpty() == true }
            shot("call-unheard")
            assertTrue("ida not heard, at jan", atJan.get()?.heard?.isEmpty() == true)
            app.onNodeWithTag("call-identity-settle").assertIsDisplayed()

            app.onNodeWithTag("call-identity-verify").performClick()
            compare()
            waitUntil("ida heard, at jan") { atJan.get()?.heard?.isNotEmpty() == true }
            waitFor("the conversation, with the call in its bar", hasTestTag("call-show"))
            app.onNodeWithTag("call-show").performClick()
            waitFor("the call's screen", hasTestTag("call-screen"))
            assertTrue("said no more", app.onAllNodes(hasTestTag("call-unheard")).fetchSemanticsNodes().isEmpty())
        } finally {
            instrumentation.runOnMainSync {
                Calls.leave()
                jans.leave()
            }
        }
    }

    /** What the nodes [matcher] finds say, now. */
    private fun said(matcher: SemanticsMatcher): List<String> =
        app.onAllNodes(matcher).fetchSemanticsNodes(atLeastOneRootRequired = false)
            .mapNotNull { it.config.getOrNull(SemanticsProperties.Text)?.joinToString("") }

    /** What the call's bar says, and "Starting…" where that stands in the screen's place. */
    private fun callSaid(): List<String> = said(hasTestTag("call-told")) + said(hasText(t("Starting…")))

    /**
     * What [look] finds on the screen after [action], frame by frame until [done]: the test's
     * clock stands still in between, so that every step of the way is seen, however soon the
     * next comes. (Left to itself, the clock moves on as the test looks, and a screen that comes
     * and goes within a moment is missed.)
     */
    private fun saidFrameByFrame(
        what: String,
        action: () -> Unit,
        look: () -> List<String> = ::callSaid,
        done: (List<String>) -> Boolean,
    ): List<String> {
        val seen = mutableListOf<String>()
        val until = android.os.SystemClock.uptimeMillis() + TIMEOUT
        app.mainClock.autoAdvance = false
        try {
            action()
            // (What changed while the app was behind the others is composed with the first frame
            // of its window: before that, what was there last can be read, and nobody sees it.)
            app.mainClock.advanceTimeByFrame()
            while (true) {
                // (Nothing to see while the window is in the small one, or between two.)
                seen += runCatching(look).getOrDefault(emptyList())
                if (done(seen)) return seen
                if (android.os.SystemClock.uptimeMillis() > until) throw AssertionError("timed out waiting for $what; said: ${seen.distinct()}")
                app.mainClock.advanceTimeByFrame()
                Thread.sleep(16)
            }
        } finally {
            app.mainClock.autoAdvance = true
        }
    }

    /**
     * A second in the small window, as the app lives it. Under test the app's frames come from
     * the test's clock, which moves on by itself only while the test looks at the app's screen;
     * in the small window it does not look, so the clock is moved here, for the app to get as
     * far as showing there what it shows.
     */
    private fun inTheSmallWindowAWhile() = app.mainClock.advanceTimeBy(1_000)

    /** What [command] says, run as Android's shell. */
    private fun shell(command: String): String {
        val out = instrumentation.uiAutomation.executeShellCommand(command)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(out).use { it.readBytes().decodeToString() }
    }

    /** Whether the app has a window in Android's small window (picture in picture), as Android says. */
    private fun inSmallWindow(): Boolean {
        val ours = Regex("""A=\d+:${Regex.escape(instrumentation.targetContext.packageName)}[ }]""")
        return shell("dumpsys activity activities").lineSequence().any { "mode=pinned" in it && ours.containsMatchIn(it) }
    }

    /** Whether the task [taskId] is among the recent apps, as Android says. */
    private fun amongRecentApps(taskId: Int): Boolean =
        Regex("""Recent #\d+: Task\{\S+ #$taskId """).containsMatchIn(shell("dumpsys activity recents"))

    /**
     * Back from Android's small window by the call's notification, as from another app: the
     * call's screen as it was left, the same one, saying who the call is with by name from its
     * first moment. It was made anew from nothing (23 December 2026): Google Play's build said
     * "Starting…" first, and the screen named bob by his user ID until the list of rooms came.
     * And a window made anew all the same (Android does that, for one, when the user's light or
     * dark changes) says nobody's user ID while it does not know their name yet.
     */
    @Test
    fun theCallsNotificationBringsItsScreenBackAsItWas() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val (bobs, named) = inACallWithBobLark("Kiln")
        val userId = t("In the call with {name}.", "name" to "bob$run")
        val screen = app.onNodeWithTag("call-screen").fetchSemanticsNode().id
        val activity = app.activity

        // Home: Android takes the call into its small window by itself.
        val device = UiDevice.getInstance(instrumentation)
        device.pressHome()
        waitUntil("the call in the small window") { activity.pip.value && activity.isInPictureInPictureMode }
        inTheSmallWindowAWhile()
        // Back by the call's notification, touched where Android shows its notifications.
        device.openNotification()
        val title = t("Smaltino is in a call")
        assertTrue("the call's notification:\n${hierarchy(device)}", device.wait(Until.hasObject(By.text(title)), TIMEOUT_MS))
        val back = saidFrameByFrame("the call's screen, out of the small window", { device.findObject(By.text(title)).click() }) {
            !activity.isInPictureInPictureMode && it.lastOrNull() == named
        }
        assertTrue("from its first moment back, the call's screen said: ${back.distinct()}", back.all { it == named })
        assertTrue("the same window", app.activity === activity)
        assertTrue("the same call's screen, not one made anew", app.onNodeWithTag("call-screen").fetchSemanticsNode().id == screen)

        // The window made anew: until the rooms are known, nobody by their user ID.
        val anew = saidFrameByFrame("the call's screen in the new window, with bob's name", { app.activityRule.scenario.recreate() }) {
            it.lastOrNull() == named
        }
        assertTrue("bob named by his user ID: ${anew.distinct()}", userId !in anew)

        app.onNodeWithTag("call-leave").performClick()
        waitUntil("the call left") { Calls.state.value == null }
        instrumentation.runOnMainSync { bobs.leave() }
    }

    /**
     * Left from its notification while the call is in Android's small window, from another
     * app: the call ends, and the small window goes with it, and nothing of Smaltino stays
     * over the other apps. It stayed, with the conversation in it, and took touches meant for
     * the apps under it (23 December 2026). Smaltino goes behind the other apps as it was,
     * among the recent apps, and opened again it is there at once where it was: not the call's
     * screen, nor "Starting…" as in a start from nothing.
     */
    @Test
    fun aCallLeftFromItsNotificationTakesItsSmallWindowAlong() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val (bobs, _) = inACallWithBobLark("Slip")
        val activity = app.activity
        val device = UiDevice.getInstance(instrumentation)
        device.pressHome()
        waitUntil("the call in the small window") { activity.pip.value && activity.isInPictureInPictureMode && inSmallWindow() }
        inTheSmallWindowAWhile()
        // "Leave the call" on its notification, as Android sends it when it is touched.
        val notifications = instrumentation.targetContext.getSystemService(NotificationManager::class.java)
        val leave = notifications.activeNotifications.firstOrNull { it.id == InCall.NOTIFICATION }?.notification?.actions.orEmpty()
            .firstOrNull { it.title?.toString() == t("Leave the call") }
        assertTrue("the way to leave, on the call's notification", leave != null)
        leave!!.actionIntent.send()
        waitUntil("the call left") { Calls.state.value == null }
        waitUntil("the small window gone") { !inSmallWindow() }
        val ours = instrumentation.targetContext.packageName
        assertTrue("something of Smaltino still on the screen:\n${hierarchy(device)}", !device.hasObject(By.pkg(ours)))
        waitUntil("Smaltino behind the other apps") { !activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) }
        assertTrue("Smaltino among the recent apps:\n${shell("dumpsys activity recents")}", amongRecentApps(activity.taskId))

        // Opened again from its icon, as Android's home screen opens it.
        val icon = instrumentation.targetContext.packageManager.getLaunchIntentForPackage(ours)!!.component!!.flattenToShortString()
        val callScreen = "(the call's screen)"
        val opened = saidFrameByFrame(
            "the conversation, opened again",
            { shell("am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -f 0x10200000 -n $icon") },
            look = { callSaid() + listOfNotNull(callScreen.takeIf { app.onAllNodes(hasTestTag("call-screen")).fetchSemanticsNodes(false).isNotEmpty() }) },
        ) { activity.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) && app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes(false).isNotEmpty() }
        assertTrue("opened again, Smaltino showed: ${opened.distinct()}", opened.isEmpty())
        assertTrue("the same window, as it was", app.activity === activity)
        instrumentation.runOnMainSync { bobs.leave() }
    }

    /**
     * A camera that comes through the SFU before the core has told whose it is: the core lets
     * its list of who is in the call settle a moment, and a sync may come late, as from a
     * homeserver that restarted. Until the core tells of them it is someone's camera; from
     * then on it is theirs, by name. Here the app's syncs are held back at the lab proxy while
     * bob, in a call already, shows his camera, and ann comes into the call (starting it, for
     * all her core knows).
     */
    @Test
    fun aCameraThatComesBeforeTheCoreTellsOfItsMemberIsTheirsOnceItDoes() {
        val arguments = InstrumentationRegistry.getArguments()
        assumeTrue("asked for with -e smaltinoSfu PORT", arguments.getString("smaltinoSfu") != null)
        val proxy = arguments.getString("smaltinoProxy")
        assumeTrue("through the lab proxy, named in smaltinoProxy", proxy != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.CAMERA)
        val ann = register("picann$run", "ann-secret-1")
        register("picbob$run", "bob-secret-1")
        val bob = peer("picbob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Easel", listOf(ann), true, null) }
        signIn("picann$run", "ann-secret-1", server = proxy!!)
        waitFor("the invitation", hasText("Easel"))
        app.onNodeWithText("Easel").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the way into a call", hasTestTag("call-start"))

        // From here on the app's core hears nothing new: the proxy holds every answer to its
        // syncs, also one under way. The one sync that joining a call asks for by itself, of
        // the sticky events of the room (a GET of /v3/sync, which the call waits for), is
        // answered meanwhile, with nothing of the room. (The first rule that fits is applied.)
        val token = JSONObject(account.everyone().single().session()).getString("access_token")
        fun rule(rule: JSONObject) = JSONObject(send("POST", "/_proxy/rules", rule.put("token", token), null, to = proxy)).getInt("id")
        var held = listOf(
            rule(JSONObject().put("action", "answer").put("path", "/v3/sync\\?").put("json", JSONObject().put("next_batch", "held"))),
            rule(JSONObject().put("action", "hold").put("path", "/sync")),
        )
        fun letGo() {
            for (rule in held) runCatching { send("DELETE", "/_proxy/rules/$rule", "", null, to = proxy) }
            held = emptyList()
        }
        val atBob = AtomicReference<CallState?>(null)
        val bobs = CallSession(context, bob, room, "Easel", true) { atBob.set(it) }
        try {
            // Bob begins a call, and shows his camera.
            instrumentation.runOnMainSync { bobs.start() }
            waitUntil("bob in the call, his SFU reached") { atBob.get()?.connected == true }
            instrumentation.runOnMainSync { bobs.film(true) }
            waitUntil("bob's camera on") { atBob.get()?.camera == true }

            // Ann, told of no call, starts one: she is in bob's. His camera reaches her through
            // the SFU before her core has told of him: someone's.
            app.onNodeWithTag("call-start").performClick()
            waitFor("his camera, someone's", hasTestTag("call-picture") and hasContentDescription(t("Camera of {name}", "name" to t("Someone"))))
            assertTrue("bob not told of yet", Calls.state.value?.members.orEmpty().none { !it.own })

            // Her syncs let go: her core tells of bob, and the camera is his.
            letGo()
            waitFor("the call, with bob in it", hasTestTag("call-told") and hasText(t("In the call with {name}.", "name" to "picbob$run")))
            waitFor("his camera, his", hasTestTag("call-picture") and hasContentDescription(t("Camera of {name}", "name" to "picbob$run")))
            assertTrue("no camera of someone left", app.onAllNodes(hasContentDescription(t("Camera of {name}", "name" to t("Someone")))).fetchSemanticsNodes().isEmpty())
            // And it could be decrypted, once her core had his key.
            framesOf("his camera, at ann", Calls.state.value!!.pictures.single { it.of != CallPicture.OWN })

            app.onNodeWithTag("call-leave").performClick()
            waitUntil("the call's bar gone") { app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().isEmpty() }
        } finally {
            letGo()
            instrumentation.runOnMainSync { bobs.leave() }
        }
        waitUntil("bob out of the call") { atBob.get()?.over == true }
    }

    /**
     * A homeserver that does not hear from someone in a call for a while ends their membership of
     * it, though they talk on through the SFU. The other waits for them, and says so, rather than
     * taking them to have left; the call goes on at both ends, in Android's notification too, and
     * they are in it as before once their homeserver has them again. First bob's app is cut off,
     * then ann's. Hanging up still ends the call at once. As the web's and iOS's test of the same.
     */
    @Test
    fun aCallOfTwoOutlastsEitherLosingTheirHomeserverForAWhile() {
        val arguments = InstrumentationRegistry.getArguments()
        assumeTrue("asked for with -e smaltinoSfu PORT", arguments.getString("smaltinoSfu") != null)
        val proxy = arguments.getString("smaltinoProxy")
        assumeTrue("through the lab proxy, named in smaltinoProxy", proxy != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        val ann = register("awayann$run", "ann-secret-1")
        register("awaybob$run", "bob-secret-1")
        val bob = peer("awaybob$run", "bob-secret-1", server = proxy!!)
        runBlocking { bob.setDisplayName("Bob Lark") }
        val room = runBlocking { bob.createRoom("Glaze", listOf(ann), true, null) }
        signIn("awayann$run", "ann-secret-1", server = proxy)
        waitFor("the invitation", hasText("Glaze"))
        app.onNodeWithText("Glaze").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the way into a call", hasTestTag("call-start"))
        app.onNodeWithTag("call-start").performClick()
        waitUntil("the SFU reached") { Calls.state.value?.connected == true }

        // Everything bob's end of the call is told, from the first.
        val atBob = CopyOnWriteArrayList<CallState>()
        val bobs = CallSession(context, bob, room, "Glaze", true) { atBob += it }
        // Nothing the session of `whose` asks its homeserver arrives, until it is let go.
        var cut: Int? = null
        fun cutOff(whose: Client) {
            val token = JSONObject(whose.session()).getString("access_token")
            val rule = JSONObject().put("action", "fail").put("token", token)
            cut = JSONObject(send("POST", "/_proxy/rules", rule, null, to = proxy)).getInt("id")
        }
        fun letGo() {
            cut?.let { runCatching { send("DELETE", "/_proxy/rules/$it", "", null, to = proxy) } }
            cut = null
        }
        val named = hasTestTag("call-told") and hasText(t("In the call with {name}.", "name" to "Bob Lark"))
        val notifications = context.getSystemService(NotificationManager::class.java)
        fun inNotification() = notifications.activeNotifications.any { it.notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString() == t("Smaltino is in a call") }
        try {
            instrumentation.runOnMainSync { bobs.start() }
            waitFor("the call, with bob in it by his name", named)
            waitUntil("ann in the call, at bob") { atBob.lastOrNull()?.members?.size == 2 && atBob.last().connected }
            waitUntil("bob heard, at ann") { Calls.state.value?.heard?.isNotEmpty() == true }
            waitUntil("ann heard, at bob") { atBob.last().heard.isNotEmpty() }
            waitUntil("the call's notification") { inNotification() }

            // Ann's homeserver hears nothing of her: her call goes on, and bob waits for her. (Hers
            // first: just back herself, her app takes some seconds longer to hear that he hung up.)
            cutOff(account.everyone().single())
            app.waitUntil(60_000) { atBob.last().away.any { it.userId == ann } }
            Thread.sleep(5000)
            app.onNodeWithTag("call-screen").assertIsDisplayed()
            assertTrue("the call goes on for Android", inNotification())
            assertTrue("the call goes on for bob: ${atBob.last()}", !atBob.last().over && atBob.last().members.size == 2)
            letGo()
            waitUntil("ann back in it, at bob") { atBob.last().let { it.away.isEmpty() && it.members.size == 2 } }
            waitFor("and bob at ann's", named)

            // Now bob's of him: she waits for him, in the call still.
            cutOff(bob)
            val waiting = t("Waiting for {name}…", "name" to "Bob Lark")
            app.waitUntil(60_000) { app.onAllNodes(hasTestTag("call-waiting") and hasText(waiting)).fetchSemanticsNodes().isNotEmpty() }
            waitFor("the call's bar, saying the same", hasTestTag("call-told") and hasText(waiting))
            shotInEach("call-waiting")
            Thread.sleep(5000)
            app.onNodeWithTag("call-waiting").assertIsDisplayed()
            assertTrue("not said to have left", app.onAllNodes(hasTestTag("call-left")).fetchSemanticsNodes().isEmpty())
            assertTrue("the call goes on for Android", inNotification())
            assertTrue("bob heard still, at ann", Calls.state.value?.heard?.isNotEmpty() == true)
            letGo()
            waitFor("bob back in it", named)
            assertTrue("nobody said to have left, at bob", atBob.none { it.left != null })

            // He hangs up: she is told at once that he left, or her call is over with his already.
            instrumentation.runOnMainSync { bobs.leave() }
            app.waitUntil(5_000) { Calls.state.value?.let { it.left != null && it.away.isEmpty() } ?: true }
        } finally {
            letGo()
            instrumentation.runOnMainSync {
                bobs.leave()
                Calls.leave()
            }
        }
        waitUntil("bob out of the call") { atBob.last().over }
    }

    /**
     * Waits for frames of a picture to come out of the decoder (which they do only once they
     * could be decrypted), and gives back their shape, width to height.
     */
    private fun framesOf(what: String, picture: CallPicture): Float {
        val shape = AtomicReference<Float?>(null)
        val counting = VideoSink { frame ->
            // (As it is shown: turned, if it was sent lying.)
            if (frame.rotatedWidth > 0 && frame.rotatedHeight > 0) shape.set(frame.rotatedWidth.toFloat() / frame.rotatedHeight)
        }
        picture.track.addRenderer(counting)
        try {
            waitUntil("frames of $what") { shape.get() != null }
        } finally {
            picture.track.removeRenderer(counting)
        }
        return shape.get()!!
    }

    /**
     * Answers Android's question whether the app may capture the screen: yes. From Android 14
     * it first asks what, one app or the whole screen: the whole screen.
     */
    private fun allowScreenCapture() {
        val device = UiDevice.getInstance(instrumentation)
        val systemUi = "com.android.systemui"
        device.wait(Until.findObject(By.pkg(systemUi).res(ASKING)), TIMEOUT_MS)
            ?: throw AssertionError("Android did not ask whether the screen may be captured:\n${hierarchy(device)}")
        // (Android 15 says "Start recording or casting with Smaltino?", with "A single app" chosen.)
        device.findObject(By.pkg(systemUi).res(CHOICE))?.let { choice ->
            if (choice.findObject(By.text(WHOLE_SCREEN)) == null) {
                choice.click()
                val whole = device.wait(Until.findObject(By.text(WHOLE_SCREEN)), TIMEOUT_MS)
                    ?: throw AssertionError("no choice of the whole screen:\n${hierarchy(device)}")
                whole.click()
                device.wait(Until.gone(By.text(ONE_APP)), TIMEOUT_MS)
            }
        }
        val yes = device.wait(Until.findObject(By.res(systemUi, "button_start")), 2_000)
            ?: device.findObject(By.res("android", "button1"))
            ?: throw AssertionError("no way to say yes:\n${hierarchy(device)}")
        yes.click()
        device.wait(Until.gone(By.pkg(systemUi).res(ASKING)), TIMEOUT_MS)
    }

    /** Asks Android, through the app's window, for a screen to hand to the test's own call. */
    private fun askForScreen(): Intent {
        val answer = AtomicReference<Intent?>()
        var launcher: ActivityResultLauncher<Intent>? = null
        val projection = instrumentation.targetContext.getSystemService(MediaProjectionManager::class.java)
        instrumentation.runOnMainSync {
            launcher = app.activity.activityResultRegistry.register("screen-$run", ActivityResultContracts.StartActivityForResult()) {
                answer.set(it.data)
            }
            launcher!!.launch(projection.createScreenCaptureIntent())
        }
        allowScreenCapture()
        waitUntil("Android's yes") { answer.get() != null }
        instrumentation.runOnMainSync { launcher?.unregister() }
        return answer.get()!!
    }

    /** What is on the screen, Android's view of it, for a failure to say. */
    private fun hierarchy(device: UiDevice): String =
        ByteArrayOutputStream().also { device.dumpWindowHierarchy(it) }.toString()

    /**
     * Rung on a device that has just signed in and is still to be confirmed (ui/DeviceCheck.kt):
     * the ring stands above that step, and answering it goes past the step, into the call. The
     * conversations then say that the device is not verified.
     */
    @Test
    fun aCallIsAnsweredFromTheStepAfterSigningIn() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val una = register("una$run", "una-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val first = peer("una$run", "una-secret-1")
        waitUntil("a recovery key, by the account's first device") { runBlocking { runCatching { first.newRecoveryKey() }.isSuccess } }
        val room = runBlocking { bob.createRoom("Wheel", listOf(una), true, null) }
        waitUntil("una in the room") { runBlocking { runCatching { first.joinRoom(room) }.isSuccess } }

        signIn("una$run", "una-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        val atBob = AtomicReference<CallState?>(null)
        val bobs = CallSession(context, bob, room, "Wheel", true) { atBob.set(it) }
        instrumentation.runOnMainSync { bobs.start() }
        waitFor("the ring over the step", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "bob$run", "room" to "Wheel")))
        assertTrue("the step still open", app.onAllNodes(hasTestTag("device-check")).fetchSemanticsNodes().isNotEmpty())
        shot("ring-over-confirm")
        app.onNodeWithTag("ring-answer").performClick()
        waitFor("the call's own screen", hasTestTag("call-screen"))
        waitUntil("una in the call, at bob") { atBob.get()?.members?.size == 2 }
        assertTrue("past the step", app.onAllNodes(hasTestTag("device-check")).fetchSemanticsNodes().isEmpty())
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("her call over, after bob hung up") { app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().isEmpty() }
        assertTrue("the step does not come back", app.onAllNodes(hasTestTag("device-check")).fetchSemanticsNodes().isEmpty())
    }

    /**
     * Being rung: someone else starts a call in a conversation of two, and the app says so
     * over whatever is on screen. Declined, the ring is gone, and the one who called is told
     * and out of the call; answered, the app is in the call.
     */
    @Test
    fun aRingIsDeclinedAndAnotherAnswered() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Wheel", listOf(ann), true, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Wheel"))
        app.onNodeWithText("Wheel").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Bob calls: ann is rung, with who it is and where.
        val atBob = AtomicReference<CallState?>(null)
        var bobs = CallSession(context, bob, room, "Wheel", true) { atBob.set(it) }
        instrumentation.runOnMainSync { bobs.start() }
        waitFor("the ring", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "bob$run", "room" to "Wheel")))
        shot("ring")
        // Declined: gone, and she is in no call. He is told, and is out of his: there is
        // nobody left to wait for.
        app.onNodeWithTag("ring-decline").performClick()
        waitUntil("the ring gone") { app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().isEmpty() }
        assertTrue("in no call", app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().isEmpty())
        waitUntil("bob told, and out of the call") {
            atBob.get()?.let { it.over && it.problem == t("{name} declined the call.", "name" to "ann$run") } == true
        }
        waitUntil("no call any more") { app.onAllNodes(hasTestTag("call-bar")).fetchSemanticsNodes().isEmpty() }
        // He calls once more.
        bobs = CallSession(context, bob, room, "Wheel", true) { atBob.set(it) }
        instrumentation.runOnMainSync { bobs.start() }
        waitFor("the second ring", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "bob$run", "room" to "Wheel")))
        // Answered: the ring is gone and she is in the call with him.
        // A profile lookup finishing in this same frame must not start another call.
        val answer = app.onNodeWithTag("ring-answer").fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        val manual = app.onNodeWithTag("call-start").fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        app.runOnIdle {
            assertTrue(Calls.canCallPerson())
            answer()
            // The manual room action must leave the answer to its own handler.
            manual()
            assertEquals(room, Ringing.answered.value?.ring?.roomId)
            assertEquals(null, Calls.state.value)
            assertTrue(!Calls.canCallPerson())
        }
        waitUntil("the ring gone, answered") { app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().isEmpty() }
        waitFor("in the call with bob", hasTestTag("call-told") and hasText(t("In the call with {name}.", "name" to "bob$run")))
        waitUntil("ann in the call, at bob") { atBob.get()?.members?.size == 2 }
        waitFor("the call's own screen", hasTestTag("call-screen"))
        // He hangs up: in a room of two that rang, her call is over too, as a phone call is.
        // Until it ends here, it says that he left: not that it calls him, nor that nobody
        // has come yet (an iPhone said "Calling …" for two seconds, 4 December 2026).
        val waiting = mutableListOf<String>()
        val left = mutableListOf<String>()
        fun said(matcher: SemanticsMatcher) =
            app.onAllNodes(matcher).fetchSemanticsNodes().mapNotNull { it.config.getOrNull(SemanticsProperties.Text)?.joinToString("") }
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("her call over, after bob hung up") {
            waiting += said(hasTestTag("call-calling"))
            waiting += said(hasTestTag("call-told") and hasText(t("You are in the call. Nobody else is yet.").substringAfter(". ").removeSuffix("."), substring = true))
            left += said(hasTestTag("call-left"))
            app.onAllNodes(hasTestTag("in-call-bar")).fetchSemanticsNodes().isEmpty()
        }
        assertTrue("her call said it was calling after bob hung up: ${waiting.distinct()}", waiting.isEmpty())
        assertTrue("her call said bob left: ${left.distinct()}", t("{who} left", "who" to "bob$run") in left)
        waitUntil("bob out of the call again") { atBob.get()?.over == true }

        // A third time he gives up before she answers: a missed call, said in a notification.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        val notifications = context.getSystemService(NotificationManager::class.java)
        bobs = CallSession(context, bob, room, "Wheel", true) { atBob.set(it) }
        instrumentation.runOnMainSync { bobs.start() }
        waitFor("the third ring", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "bob$run", "room" to "Wheel")))
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("the ring gone, given up") { app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().isEmpty() }
        waitUntil("the missed call said") {
            notifications.activeNotifications.any {
                it.notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString() == t("Missed call") &&
                    it.notification.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString() == t("{name} in {room}", "name" to "bob$run", "room" to "Wheel")
            }
        }
    }

    /**
     * Another app that starts smaltino as its notification's "Answer" does, with the same
     * extras, answers nothing: the ring goes on, and nobody is in the call but who called.
     * (The extras alone answered it, with the microphone on, whatever app sent them.)
     */
    @Test
    fun anotherAppCannotAnswerARing() {
        assumeTrue("asked for with -e smaltinoSfu PORT", InstrumentationRegistry.getArguments().getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val gus = register("gus$run", "gus-secret-1")
        register("hal$run", "hal-secret-1")
        val hal = peer("hal$run", "hal-secret-1")
        val room = runBlocking { hal.createRoom("Shed", listOf(gus), true, null) }
        signIn("gus$run", "gus-secret-1")
        waitFor("the invitation", hasText("Shed"))
        app.onNodeWithText("Shed").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        val atHal = AtomicReference<CallState?>(null)
        val hals = CallSession(context, hal, room, "Shed", true) { atHal.set(it) }
        instrumentation.runOnMainSync { hals.start() }
        waitFor("the ring", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "hal$run", "room" to "Shed")))
        context.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, context.packageName)
                .putExtra(OtherApp.ACTIVITY, MainActivity::class.java.name)
                .putExtra(OtherApp.ANSWER_IN, room)
                .putExtra(OtherApp.ACCOUNT, gus)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
        // (Long enough for an answer to have joined: the ring bar's answer is in in a second or two.)
        goOnFor(8_000)
        instrumentation.waitForIdleSync()
        assertTrue("still rung", Ringing.rings.value.any { it.ring.roomId == room })
        assertTrue("no answer taken", Ringing.answered.value == null)
        assertTrue("in no call", Calls.state.value == null)
        assertTrue("hal alone in his call", (atHal.get()?.members?.size ?: 1) <= 1)
        instrumentation.runOnMainSync { hals.leave() }
        waitUntil("the ring gone, given up") { Ringing.rings.value.none { it.ring.roomId == room } }
    }

    /**
     * What a call does when the homeserver it goes through, with the SFU inside it (as in
     * production since 2026-11-15), goes away for a while: it stops answering while a
     * microphone is on its way to the SFU, and dies (on 2026-12-11 a homeserver restarted for
     * a deploy right as the web app joined a call, and its microphone stayed off for the rest
     * of the call); it restarts, as for an upgrade, sending everyone a leave with action
     * RECONNECT on its way out; it dies and comes straight back (LiveKit's library tries to
     * resume and is sent back to join again); it restarts and is gone for five seconds in
     * between. After each, what went out before goes out again, and a microphone that was
     * muted stays muted. The lab proxy restarts it (scripts/lab.sh restart-server). Every call
     * through the lab's SFU is cut by that, so scripts/test-android.sh runs this one last, by
     * itself, and says so with smaltinoRestarts.
     */
    @Test
    fun aCallComesBackAfterTheServerOrTheSfuRestarts() {
        val arguments = InstrumentationRegistry.getArguments()
        assumeTrue("asked for with -e smaltinoRestarts 1", arguments.getString("smaltinoRestarts") != null)
        val proxy = arguments.getString("smaltinoProxy")
        assumeTrue("with an SFU, and a lab proxy to restart it through", proxy != null && arguments.getString("smaltinoSfu") != null)
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.CAMERA)
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val room = runBlocking { bob.createRoom("Kiln", listOf(ann), true, null) }
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("call-start").performClick()
        waitUntil("the SFU reached") { Calls.state.value?.connected == true }
        // Bob comes into the call. Once his call has reached the SFU, and before his
        // microphone goes out (the next thing it does, on this thread), the server stops
        // answering (scripts/lab.sh restart-server freeze); a moment later it dies and comes
        // back. His microphone goes out all the same.
        val atBob = AtomicReference<CallState?>(null)
        val freezing = AtomicBoolean(false)
        val frozen = CountDownLatch(1)
        var freezeFailed: Throwable? = null
        val bobs = CallSession(context, bob, room, "Kiln", true) { state ->
            atBob.set(state)
            if (state.connected && freezing.compareAndSet(false, true)) {
                thread {
                    try {
                        restartLab(proxy!!, "restart-server", "freeze")
                    } catch (e: Throwable) {
                        freezeFailed = e
                    }
                    frozen.countDown()
                }
                frozen.await(60, TimeUnit.SECONDS)
            }
        }
        instrumentation.runOnMainSync { bobs.start() }
        fun atAnn() = Calls.state.value
        val reconnecting = t("Reconnecting to the call…")
        // Ann's microphone as Bob's SFU has it, read through the room her camera reaches him
        // by: on (published, unmuted and received), muted, or none; nothing without her camera.
        fun annsMicrophoneAtBob(): String? {
            val through = atBob.get()?.pictures?.firstOrNull()?.room ?: return null
            var said: String? = null
            instrumentation.runOnMainSync {
                val her = through.remoteParticipants.values.firstOrNull { it.getTrackPublication(Track.Source.CAMERA) != null }
                val microphone = her?.getTrackPublication(Track.Source.MICROPHONE)
                said = when {
                    her == null -> null
                    microphone == null -> "none"
                    microphone.muted -> "muted"
                    microphone.track != null -> "on"
                    else -> "not received"
                }
            }
            return said
        }
        // Each is in the call with the other, with the SFU reached and nothing wrong, and
        // hears them: what is heard is what came through the SFU since it was reached. All of
        // Bob that goes out is his microphone; Ann's, once her camera goes out as well, is
        // looked at as Bob's SFU has it. One who is muted stays muted.
        fun together(what: String, annMuted: Boolean = false) {
            waitUntil("$what: both in the call, nothing wrong") {
                listOf(atAnn(), atBob.get()).all { it?.connected == true && it.problem == null && it.members.size == 2 }
            }
            waitUntil("$what: bob heard, at ann") { atAnn()?.heard?.isNotEmpty() == true }
            waitUntil("$what: ann heard, at bob") { atBob.get()?.heard?.isNotEmpty() == true }
            assertTrue("$what: bob's microphone not muted", atBob.get()?.muted == false)
            assertTrue("$what: ann's microphone ${if (annMuted) "muted" else "not muted"}", atAnn()?.muted == annMuted)
            // (A muted microphone is not published again after a restart by LiveKit's library:
            // "Cannot publish muted tracks". Either way nothing of it goes out.)
            if (atAnn()?.camera == true) {
                val wanted = if (annMuted) listOf("muted", "none") else listOf("on")
                var seen: String? = null
                try {
                    waitUntil("$what: ann's microphone ${wanted.joinToString(" or ")}, at bob") {
                        seen = annsMicrophoneAtBob()
                        seen in wanted
                    }
                } catch (e: AssertionError) {
                    throw AssertionError("${e.message} (it is $seen)", e)
                }
            }
        }
        assertTrue("the server frozen", frozen.await(60, TimeUnit.SECONDS))
        freezeFailed?.let { throw it }
        Thread.sleep(2_000)
        restartLab(proxy!!, "restart-server", "kill")
        together("after the server died while bob's microphone was on its way")

        // The homeserver restarts. Right after, Ann turns her camera on (when LiveKit's
        // library may not have noticed yet that its connection went), and bob sees it.
        restartLab(proxy, "restart-server")
        app.onNodeWithTag("call-camera").performClick()
        waitUntil("her camera, at bob") { atBob.get()?.pictures?.size == 1 }
        together("after the homeserver restarted")
        waitUntil("a microphone to choose") { atAnn()?.microphones?.isNotEmpty() == true }
        val preferred = atAnn()!!.microphones.first().id
        instrumentation.runOnMainSync { Calls.preferMicrophone(preferred) }
        fun choicesBack() {
            var observed = "no call"
            try {
                waitUntil("output, preferred microphone and camera on the new connection") {
                    val now = atAnn()
                    if (now == null) {
                        observed = "no call"
                        return@waitUntil false
                    }
                    val output = now.outputs.any { it.selected }
                    val microphone = now.microphones.any { it.id == preferred && it.selected }
                    val camera = now.cameras.any { it.selected }
                    // Report the last check without exposing device names or IDs.
                    observed = "output=$output of ${now.outputs.size}, preferred mic=$microphone of ${now.microphones.size}, " +
                        "camera=$camera of ${now.cameras.size}, muted=${now.muted}"
                    output && microphone && camera
                }
            } catch (e: AssertionError) {
                throw AssertionError("${e.message} ($observed)", e)
            }
        }
        choicesBack()

        // Ann mutes. It dies and comes straight back: Ann is told, and both are back by
        // themselves, Ann muted still. She unmutes. Through the new SFU, her camera, turned
        // off and on again, reaches bob.
        app.onNodeWithTag("call-microphone").performClick()
        waitUntil("ann muted, at bob") { atAnn()?.muted == true && annsMicrophoneAtBob() == "muted" }
        restartLab(proxy, "restart-server", "kill")
        waitUntil("ann told") { atAnn()?.problem == reconnecting }
        together("after the SFU came straight back", annMuted = true)
        choicesBack()
        app.onNodeWithTag("call-microphone").performClick()
        waitUntil("ann unmuted") { atAnn()?.muted == false }
        together("after ann unmuted")
        app.onNodeWithTag("call-camera").performClick()
        waitUntil("her camera gone, at bob") { atBob.get()?.pictures?.isEmpty() == true }
        app.onNodeWithTag("call-camera").performClick()
        waitUntil("her camera again, at bob") { atBob.get()?.pictures?.size == 1 }

        // It stops and is gone for five seconds. Both are told, and both come back, her
        // camera on as it was.
        var failed: Throwable? = null
        val restarting = thread {
            try {
                restartLab(proxy, "restart-server", "stop", "5")
            } catch (e: Throwable) {
                failed = e
            }
        }
        waitUntil("ann told") { atAnn()?.problem == reconnecting }
        waitUntil("bob told") { atBob.get()?.problem == reconnecting }
        restarting.join()
        failed?.let { throw it }
        together("after the SFU was back")
        choicesBack()
        waitUntil("her camera on again, at bob") { atBob.get()?.pictures?.size == 1 }
        shot("call-back")

        app.onNodeWithTag("call-leave").performClick()
        instrumentation.runOnMainSync { bobs.leave() }
        waitUntil("bob out of the call") { atBob.get()?.over == true }
    }

    private companion object {
        const val TIMEOUT_MS = 15_000L

        /** How Android words the two choices of what to capture: "Entire screen", "Share entire screen"; "A single app". */
        val WHOLE_SCREEN: Pattern = Pattern.compile("(?i).*entire screen.*")
        val ONE_APP: Pattern = Pattern.compile("(?i).*(one|single) app.*")

        /** What Android's dialog that asks is made of: its choice of what, or its buttons. */
        val ASKING: Pattern = Pattern.compile(".*:id/(screen_share_mode_spinner|screen_share_mode_options|button_start|button1)")
        val CHOICE: Pattern = Pattern.compile(".*:id/screen_share_mode_(spinner|options)")
    }

    /** Has the lab proxy run scripts/lab.sh with these words: nothing on the device can. */
    private fun restartLab(proxy: String, vararg words: String) {
        send("POST", "/_proxy/lab", JSONObject().put("restart", JSONArray(words.toList())), null, to = proxy)
    }
}
