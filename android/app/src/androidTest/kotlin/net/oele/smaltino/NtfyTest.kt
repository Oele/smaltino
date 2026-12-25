package net.oele.smaltino

import android.Manifest
import android.app.NotificationManager
import android.content.Context
import android.os.Build
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.core.app.NotificationCompat
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.URL
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.SyncState
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.unifiedpush.android.connector.UnifiedPush

/**
 * Being woken through a real UnifiedPush distributor: the ntfy app, on a device that has it
 * (the emulator ex2, where scripts/ex-peer.py installs its released APK), whose server is the
 * lab's ntfy server on this machine, which is also the Matrix push gateway. Everything between
 * them is the real thing, where UnifiedPushTest has a stand-in: the app asks ntfy through the
 * UnifiedPush connector, ntfy gives it an endpoint at its server, the app finds the gateway
 * there and tells the homeserver, the homeserver pushes to the gateway, ntfy passes the push
 * to the device, and the app, at rest out of sight, is woken and announces the message. Off,
 * the homeserver forgets the pusher; on again, it is told anew; Google's way chosen instead,
 * the homeserver forgets it again.
 *
 * Two things of the lab stand in between. The lab asaroton calls no address of this machine
 * but 127.0.0.2 (scripts/lab.sh), so the pusher's gateway, which the device knows as
 * localhost, is said to it at that address (`smaltinoNtfyGateway`), with the endpoint as the
 * app told it. The lab Synapse reaches nothing on this machine at all: for it the test posts
 * to the gateway what Synapse would (the event, in the pusher's format), and the rest is as
 * with asaroton.
 *
 * Run by scripts/test-android.sh where the lab's ntfy server answers (`smaltinoNtfy`, the
 * address the device reaches it at); skipped without it, or without the ntfy app.
 */
@RunWith(AndroidJUnit4::class)
class NtfyTest : AppTest() {
    private val arguments = InstrumentationRegistry.getArguments()

    /** The lab's ntfy server, as the device reaches it. */
    private val ntfy = arguments.getString("smaltinoNtfy")

    /** Its gateway as the homeserver reaches it; none where the homeserver reaches nothing here. */
    private val gateway = arguments.getString("smaltinoNtfyGateway")

    private val context get() = instrumentation.targetContext
    private val notifier get() = (context.applicationContext as SmaltinoApplication).notifier
    private val settings get() = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)
    private val manager get() = context.getSystemService(NotificationManager::class.java)

    @Before
    fun ntfyHere() {
        assumeTrue("the lab's ntfy server, named in smaltinoNtfy", ntfy != null)
        assumeTrue("the ntfy app on the device", NTFY in UnifiedPush.getDistributors(context))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        forget()
        notifier.want(true)
        Built.staying?.want(context, false)
        manager.cancelAll()
    }

    @After
    fun lettingGoOfNtfy() {
        // (ntfy would keep listening for an app that is gone.)
        if (ntfy != null && UnifiedPushing.chosen(context) != null) UnifiedPushing.stop(context)
        Resting.after = 30_000
        forget()
        UnifiedPushing.registered.value = false
        // Not left on for the tests that follow: syncing would never rest in them.
        Built.staying?.want(context, false)
        notifier.changes.value += 1
    }

    /** What the app keeps of notifications and push, as after a fresh install. */
    private fun forget() {
        settings.edit().apply { for (key in KEPT) remove(key) }.commit()
    }

    /** The pushers the homeserver holds for the distributor's way, of the account `token` is of. */
    private fun distributors(token: String): List<JSONObject> {
        val all = JSONObject(send("GET", "/_matrix/client/v3/pushers", "", token)).getJSONArray("pushers")
        return (0 until all.length()).map(all::getJSONObject).filter { it.getString("app_id") == UnifiedPushing.APP_ID }
    }

    /** Waits until the homeserver holds what is wanted: asked four times a second. */
    private fun waitForPushers(what: String, token: String, wanted: (List<JSONObject>) -> Boolean) =
        waitUntil(what) { wanted(distributors(token)).also { if (!it) Thread.sleep(250) } }

    /** Whether a notification shows the conversation `room` with `text` from `sender` last. */
    private fun holds(room: String, sender: String, text: String): Boolean = manager.activeNotifications.any { shown ->
        val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(shown.notification) ?: return@any false
        val last = style.messages.lastOrNull() ?: return@any false
        style.conversationTitle?.toString() == room && last.person?.name?.toString() == sender && last.text.toString() == text
    }

    @Test
    fun aMessageComesThroughNtfyAndOffTheHomeserverForgetsThePusher() {
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bobs = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "bob$run"))
                    .put("password", "bob-secret-1"),
            ),
        ).getString("access_token")
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Pipe").put("invite", JSONArray().put(ann)), bobs),
        ).getString("room_id")
        signIn("ann$run", "ann-secret-1")
        waitFor("the invitation", hasText("Pipe"))
        val client = account.everyone().single()
        waitUntil("ann in Pipe") { runBlocking { runCatching { client.joinRoom(room) }.isSuccess } }
        val token = JSONObject(client.session()).getString("access_token")

        // ntfy chosen in the settings: it gives an endpoint at its server, where the gateway is
        // found, and the homeserver is told of both.
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        app.onNodeWithTag("woken-$NTFY").performScrollTo().performClick()
        waitForPushers("ntfy's endpoint told to the homeserver", token) { it.size == 1 }
        val pusher = distributors(token).single()
        val endpoint = pusher.getString("pushkey")
        assertTrue("an endpoint at the lab's ntfy server: $endpoint", endpoint.startsWith("$ntfy/"))
        assertEquals("the gateway, found at the endpoint's server", "$ntfy/_matrix/push/v1/notify", pusher.getJSONObject("data").getString("url"))
        assertEquals("event_id_only", pusher.getJSONObject("data").getString("format"))
        val name = UnifiedPushing.name(context, NTFY)
        val works = if (Built.staying == null) {
            t("Push works: the homeserver wakes Smaltino through {name} when something arrives.", "name" to name)
        } else {
            t("Push works: the homeserver wakes Smaltino through {name} when something arrives. Staying connected is not needed.", "name" to name)
        }
        waitFor("push said to work through ntfy", hasText(works) and hasAnyAncestor(hasTestTag("push")))

        // (The lab asaroton reaches the same ntfy server at another address.)
        if (gateway != null) {
            val moved = JSONObject(pusher.toString()).put("append", true)
            moved.getJSONObject("data").put("url", gateway)
            send("POST", "/_matrix/client/v3/pushers/set", moved, token)
        }

        // The app out of sight, and its syncing at rest.
        Resting.after = 1_000
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        fun resting() = account.sync.value.let { it is SyncState.Stopped || it is SyncState.Idle }
        waitUntil("syncing at rest") { resting() }
        if (gateway != null) {
            assertEquals("the gateway as the homeserver reaches it", gateway, distributors(token).single().getJSONObject("data").getString("url"))
        }
        val pushed = UnifiedPushing.pushes.get()

        // Bob writes: the push comes through ntfy, wakes the app, and the message is announced.
        val said = "through ntfy $run"
        val inRoom = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"
        val event = JSONObject(
            send("PUT", "$inRoom/send/m.room.message/ntfy$run", JSONObject().put("msgtype", "m.text").put("body", said), bobs),
        ).getString("event_id")
        if (gateway == null) {
            // What the homeserver would post to the gateway (the lab Synapse cannot reach it).
            val device = JSONObject().put("app_id", UnifiedPushing.APP_ID).put("pushkey", endpoint).put("pushkey_ts", 0)
                .put("data", JSONObject().put("format", "event_id_only"))
            val notification = JSONObject().put("event_id", event).put("room_id", room).put("prio", "high")
                .put("counts", JSONObject().put("unread", 1)).put("devices", JSONArray().put(device))
            send("POST", "/_matrix/push/v1/notify", JSONObject().put("notification", notification), null, ntfy!!)
        }
        waitUntil("the message announced, out of sight") { holds("Pipe", "bob$run", said) }
        assertTrue("woken through ntfy", UnifiedPushing.pushes.get() > pushed)
        // And ntfy's server had it, for the endpoint's topic.
        val topic = URL(endpoint).path
        val kept = send("GET", "$topic/json?poll=1&since=all", "", null, ntfy!!)
        assertTrue("the push at ntfy's server, for $topic:\n$kept", kept.contains(event))

        // Notifications off: the homeserver forgets the pusher, and ntfy lets go of the app.
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        app.onNodeWithTag("notify-off").performScrollTo().performClick()
        waitFor("notifications, off", hasTestTag("notify-on"))
        waitForPushers("no pusher through ntfy", token) { it.isEmpty() }
        waitUntil("ntfy let go of the app") { UnifiedPush.getSavedDistributor(context) == null }
        assertEquals("ntfy still the one chosen", NTFY, UnifiedPushing.chosen(context))

        // On again: ntfy is asked anew, and the homeserver told.
        app.onNodeWithTag("notify-on").performScrollTo().performClick()
        waitFor("notifications, on", hasTestTag("notify-off"))
        waitForPushers("ntfy's endpoint told again", token) { pushers -> pushers.singleOrNull()?.getString("pushkey")?.startsWith("$ntfy/") == true }

        // Google's way chosen instead of ntfy: the homeserver forgets the pusher again.
        app.onNodeWithTag("woken-google").performScrollTo().performClick()
        waitForPushers("no pusher through ntfy, Google's way chosen", token) { it.isEmpty() }
        assertNull("no distributor chosen", UnifiedPushing.chosen(context))
    }

    private companion object {
        /** The ntfy app. */
        const val NTFY = "io.heckel.ntfy"

        /** What the app keeps of notifications and push (Notifier.kt, Push.kt, UnifiedPushing.kt). */
        val KEPT = listOf("notify", "push-key", "push-key-left", "up-endpoint", "up-gateway", "up-distributor", "up-endpoint-left")
    }
}
