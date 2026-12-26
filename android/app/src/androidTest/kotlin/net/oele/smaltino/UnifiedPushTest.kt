package net.oele.smaltino

import android.Manifest
import android.content.Context
import android.os.Build
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.SettingsPage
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
 * Being woken through a UnifiedPush distributor, without Google. There is no distributor
 * on the test device: a stand-in takes its place, and the connector's ([UnifiedPushing.forTests]),
 * that gives an endpoint as a distributor would, at the lab proxy (`scripts/lab-proxy.py`),
 * which answers as the Matrix push gateway that the endpoint's server says it is. So the
 * app's part is tested: the gateway looked for at the endpoint's server (or else
 * UnifiedPush's public one), the homeserver told of a pusher with both, and that only while
 * notifications are on. (That the homeserver then posts to the gateway is the core's test
 * of push, `lab.rs`: the lab's homeserver calls nothing on this machine but its stand-in.)
 */
@RunWith(AndroidJUnit4::class)
class UnifiedPushTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab
    private val context get() = instrumentation.targetContext
    private val notifier get() = (context.applicationContext as SmaltinoApplication).notifier
    private val settings get() = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)
    private val distributor = Distributor()
    private val firebase = Firebase()

    /**
     * A distributor as the connector reaches it: for each registration an endpoint of its
     * own at the lab proxy, given a moment later, as through the connector's service. It
     * counts what it is asked; let go of, the connector forgets which distributor it was,
     * as it does when the app's one registration is gone.
     */
    private inner class Distributor : DistributorCalls {
        val registrations = AtomicInteger()
        val unregistrations = AtomicInteger()

        @Volatile var saved: String? = null

        /** The endpoint it gave last. */
        @Volatile var endpoint: String? = null

        override fun installed(context: Context) = listOf(DISTRIBUTOR)

        override fun saved(context: Context) = saved

        override fun save(context: Context, distributor: String) {
            saved = distributor
        }

        override fun register(context: Context) {
            if (saved == null) return
            val given = "$proxy/up/$run-${registrations.incrementAndGet()}?up=1"
            endpoint = given
            thread { runBlocking { UnifiedPushing.endpointArrived(context, given) } }
        }

        override fun unregister(context: Context) {
            unregistrations.incrementAndGet()
            saved = null
        }

        override fun remove(context: Context) {
            saved = null
        }
    }

    /** Google's Firebase, as GooglePushTest has it: a token of its own until it is told to forget it. */
    private inner class Firebase : FirebaseCalls {
        val asked = AtomicInteger()
        val forgotten = AtomicInteger()
        val deleted = AtomicInteger()

        @Volatile var token: String? = null

        override fun start(context: Context) = Unit

        override fun token(): Task<String> {
            val made = asked.incrementAndGet()
            return Tasks.forResult(token ?: "fcm-$run-$made".also { token = it })
        }

        override fun deleteToken(): Task<Void> {
            forgotten.incrementAndGet()
            token = null
            return Tasks.forResult<Void>(null)
        }

        override fun deleteInstallation(): Task<Void> {
            deleted.incrementAndGet()
            return Tasks.forResult<Void>(null)
        }
    }

    @Before
    fun withADistributorAndNotificationsOn() {
        // The endpoint's server is a Matrix push gateway, as ntfy's is.
        if (proxy != null) {
            post(
                "/_proxy/rules",
                JSONObject().put("action", "answer").put("method", "GET").put("path", "/_matrix/push/v1/notify$")
                    .put("json", JSONObject().put("unifiedpush", JSONObject().put("gateway", "matrix"))),
            )
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        notifier.allowedForTests = true
        forget()
        // (Said, so that the room list offers nothing.)
        notifier.want(true)
        UnifiedPushing.forTests = distributor
    }

    @After
    fun asItComes() {
        // (The proxy serves the run's other tests too: a server left failing would fail them.)
        for (id in rules.toList()) ruleOut(id)
        UnifiedPushing.forTests = null
        Push.forTests = null
        notifier.allowedForTests = null
        forget()
        UnifiedPushing.registered.value = false
        Push.registered.value = false
        Built.staying?.want(context, false)
        notifier.changes.value += 1
    }

    /** What the app keeps of notifications and push, as after a fresh install. */
    private fun forget() {
        settings.edit().apply { for (key in KEPT) remove(key) }.commit()
    }

    /** This device's pushers that the homeserver holds for the account of `client`: Google's and the distributor's. */
    private fun pushers(client: Client): List<Pair<String, String>> {
        val token = JSONObject(client.session()).getString("access_token")
        val all = JSONObject(send("GET", "/_matrix/client/v3/pushers", JSONObject(), token)).getJSONArray("pushers")
        return (0 until all.length()).map(all::getJSONObject)
            .filter { it.getString("app_id") == Push.APP_ID || it.getString("app_id") == UnifiedPushing.APP_ID }
            .map { it.getString("app_id") to it.getString("pushkey") }
    }

    /** Waits until what the homeserver holds for `client` is as wanted: asked four times a second. */
    private fun waitForPushers(what: String, client: Client, wanted: (List<Pair<String, String>>) -> Boolean) {
        var seen = emptyList<Pair<String, String>>()
        try {
            waitUntil(what) { wanted(pushers(client).also { seen = it }).also { if (!it) Thread.sleep(250) } }
        } catch (e: AssertionError) {
            throw AssertionError("${e.message}; the homeserver holds $seen", e)
        }
    }

    /** The distributor's pusher, with the endpoint it gave last, and no other of this device. */
    private fun distributorsOnly(pushers: List<Pair<String, String>>) =
        distributor.endpoint != null && pushers == listOf(UnifiedPushing.APP_ID to distributor.endpoint)

    /** The rules this test gave the lab proxy and has not taken out yet. */
    private val rules = mutableListOf<Int>()

    /** Gives the lab proxy a rule (scripts/lab-proxy.py); returns its number. */
    private fun rule(rule: JSONObject): Int = JSONObject(post("/_proxy/rules", rule)).getInt("id").also { rules += it }

    private fun ruleOut(id: Int) {
        send("DELETE", "/_proxy/rules/$id", JSONObject(), null)
        rules -= id
    }

    /** How many requests the proxy's rule `id` has been applied to. */
    private fun hits(id: Int): Int {
        val all = JSONArray(send("GET", "/_proxy/rules", JSONObject(), null))
        return (0 until all.length()).map(all::getJSONObject).single { it.getInt("id") == id }.getInt("hits")
    }

    /** A change of pushers the app asked the homeserver for: the endpoint, told (`told`) or taken away. */
    private data class Change(val id: Int, val pushkey: String, val told: Boolean)

    /** Every change of pushers that went through the proxy after the one numbered `since`, oldest first. */
    private fun changes(since: Int = 0): List<Change> {
        val query = JSONObject().put("method", "POST").put("path", "/pushers/set$").put("since", since).put("bodies", true)
        val all = JSONArray(post("/_proxy/log", query))
        return (0 until all.length()).map(all::getJSONObject).map { entry ->
            val body = JSONObject(entry.getString("body"))
            Change(entry.getInt("id"), body.getString("pushkey"), !body.isNull("kind"))
        }
    }

    /**
     * What the distributor gives one after another, a new endpoint each time, the next only
     * when the homeserver has been asked about the one before, as when its server moves the
     * app to a new address twice in a row. Returns them.
     */
    private fun givenInARow(count: Int): List<String> = (1..count).map {
        distributor.register(context)
        Thread.sleep(400)
        distributor.endpoint!!
    }

    /**
     * After several endpoints in a row, the server back: what the app asked of it from
     * then on (`changes`). The last endpoint told once, no other told, and none taken away
     * twice.
     */
    private fun onlyTheLastTold(changes: List<Change>, before: List<String>, last: String) {
        assertEquals(
            "endpoints told once the server was back, though a newer one had been given",
            emptyList<String>(),
            changes.filter { it.told && it.pushkey != last }.map { it.pushkey },
        )
        assertEquals("times the last endpoint was told once the server was back", 1, changes.count { it.told && it.pushkey == last })
        for (old in before) {
            assertTrue("$old taken away more than once", changes.count { !it.told && it.pushkey == old } <= 1)
        }
    }

    /** Time for what an account's start sets going. */
    private fun settled() {
        app.waitForIdle()
        Thread.sleep(3_000)
    }

    @Test
    fun anEndpointFromADistributorIsToldToTheHomeserver() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("kai$run", "kai-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val token = JSONObject(client.session()).getString("access_token")
        val endpoint = "$proxy/up/kai$run?up=1"
        try {
            runBlocking { UnifiedPushing.endpointArrived(context, endpoint) }
            assertTrue("the homeserver knows the pusher", runBlocking { client.hasPusher(UnifiedPushing.APP_ID, endpoint) })
            val pusher = JSONObject(send("GET", "/_matrix/client/v3/pushers", JSONObject(), token))
                .getJSONArray("pushers").let { all -> (0 until all.length()).map(all::getJSONObject) }
                .single { it.getString("pushkey") == endpoint }
            assertEquals("$proxy/_matrix/push/v1/notify", pusher.getJSONObject("data").getString("url"))
            assertEquals("event_id_only", pusher.getJSONObject("data").getString("format"))
            assertTrue("pushes are what is relied on", UnifiedPushing.registered.value)
            // A server that is no gateway itself leaves UnifiedPush's public one.
            assertEquals(
                "https://matrix.gateway.unifiedpush.org/_matrix/push/v1/notify",
                // (Nothing answers on port 1.)
                runBlocking { UnifiedPushing.gatewayFor("http://127.0.0.1:1/up/kai?up=1") },
            )
        } finally {
            runBlocking { UnifiedPushing.forget(context, client) }
            UnifiedPushing.stop(context)
        }
        assertFalse("the pusher is gone", runBlocking { client.hasPusher(UnifiedPushing.APP_ID, endpoint) })
    }

    /**
     * Notifications turned off in the settings, with a distributor chosen: the homeserver
     * forgets every pusher of this device, the distributor's and one of Google's from before
     * it, and the distributor and Google let go of it (Google of its token and installation). On again, the same distributor is
     * asked for an endpoint anew, and Google not.
     */
    @Test
    fun switchedOffNothingOfTheDeviceStaysWithTheHomeserverOrTheDistributor() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        // A build with Google's push, as the device was woken through before the distributor.
        Push.forTests = firebase to GATEWAY
        register("lio$run", "lio-secret-1")
        signIn("lio$run", "lio-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        waitForPushers("the device registered through Google", client) { it == listOf(Push.APP_ID to firebase.token) }

        // The distributor chosen in the settings: its pusher in the place of Google's.
        openSettings(SettingsPage.NOTIFICATIONS)
        app.onNodeWithTag("woken-$DISTRIBUTOR").performScrollTo().performClick()
        waitForPushers("the distributor's pusher", client, ::distributorsOnly)
        // (Only once Google's pusher is taken away too, after the homeserver has this one.)
        waitUntil("registered through the distributor") { UnifiedPushing.registered.value }

        // Turned off: no pusher of this device is left, and both let go of it.
        app.onNodeWithTag("notify-off").performScrollTo().performClick()
        waitFor("notifications, off", hasTestTag("notify-on"))
        waitForPushers("no pusher of this device", client) { it.isEmpty() }
        waitUntil("the distributor told to let go") { distributor.unregistrations.get() == 1 }
        waitUntil("Google told to forget the token") { firebase.forgotten.get() == 1 }
        waitUntil("Google told to forget the installation") { firebase.deleted.get() == 1 }
        assertFalse("registered through the distributor", UnifiedPushing.registered.value)
        assertEquals("the distributor still the one chosen", DISTRIBUTOR, UnifiedPushing.chosen(context))
        waitFor("push said to be off", hasText(t("Off: nothing is announced.")) and hasAnyAncestor(hasTestTag("push")))

        // Off, an account's next start registers nothing anywhere.
        val asked = firebase.asked.get()
        Push.register(context, client, account.deviceName())
        settled()
        assertEquals("pushers while off", emptyList<Pair<String, String>>(), pushers(client))
        assertEquals("registrations with the distributor while off", 1, distributor.registrations.get())

        // On again: the distributor is asked anew, and Google is not.
        app.onNodeWithTag("notify-on").performScrollTo().performClick()
        waitFor("notifications, on", hasTestTag("notify-off"))
        waitForPushers("the distributor's pusher again", client) { distributor.registrations.get() == 2 && distributorsOnly(it) }
        waitUntil("registered through the distributor again") { UnifiedPushing.registered.value }
        assertEquals("tokens asked of Google", asked, firebase.asked.get())
        // Woken through it again, the app does not stay connected besides.
        assertFalse("staying connected, unasked", Built.staying?.wanted(context) == true)
    }

    /**
     * Notifications refused in Android's settings, which stops the app: at its next start
     * the account comes back with them off, and the homeserver forgets the distributor's
     * pusher, and the distributor lets go of the device. Allowed again, it is asked anew.
     */
    @Test
    fun refusedInAndroidsSettingsTheDistributorsPusherGoesAtTheNextStart() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("mae$run", "mae-secret-1")
        signIn("mae$run", "mae-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        UnifiedPushing.use(context, DISTRIBUTOR)
        waitForPushers("the distributor's pusher", client, ::distributorsOnly)

        // Refused while the app was stopped: nothing heard it change. Its next start.
        notifier.allowedForTests = false
        Push.register(context, client, account.deviceName())
        waitForPushers("no pusher of this device", client) { it.isEmpty() }
        waitUntil("the distributor told to let go") { distributor.unregistrations.get() == 1 }
        assertEquals("registrations with the distributor", 1, distributor.registrations.get())
        assertEquals("the distributor still the one chosen", DISTRIBUTOR, UnifiedPushing.chosen(context))

        // Allowed again in Android's settings, and back in the app. (The app that started anew
        // had them off from the first; this one is told so first, as it heard nothing.)
        notifier.changes.value += 1
        instrumentation.waitForIdleSync()
        notifier.allowedForTests = true
        notifier.changes.value += 1
        waitForPushers("the distributor's pusher again", client) { distributor.registrations.get() == 2 && distributorsOnly(it) }
    }

    /**
     * New endpoints, one after another, while the homeserver answers every change of pushers
     * with an error that the core asks again after, and again. Once the server is back, the
     * last endpoint is told, once, and those before it are taken away; none of the others is
     * told: a change under way, or waiting its turn, that a newer endpoint has overtaken is
     * not made anymore. (Each made in turn, the last would still be told last; but the
     * homeserver would hear of every endpoint in between, and one that overtook another on
     * its way would leave that one told last.)
     */
    @Test
    fun endpointsGivenWhileTheServerFailsOnlyTheLastIsToldOnceItIsBack() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("nia$run", "nia-secret-1")
        signIn("nia$run", "nia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        UnifiedPushing.use(context, DISTRIBUTOR)
        waitForPushers("the distributor's pusher", client, ::distributorsOnly)
        val first = distributor.endpoint!!

        // Every change of pushers answered with "try again later".
        val down = rule(JSONObject().put("action", "fail").put("status", 503).put("method", "POST").put("path", "/pushers/set$"))
        val given = givenInARow(3)
        waitUntil("the server asked again while it fails") { hits(down) >= 5 }
        val since = changes().maxOf { it.id }
        ruleOut(down)

        val last = given.last()
        waitForPushers("the last endpoint alone", client) { it == listOf(UnifiedPushing.APP_ID to last) }
        settled()
        onlyTheLastTold(changes(since), listOf(first) + given.dropLast(1), last)
    }

    /**
     * New endpoints, one after another, while the homeserver cannot be reached (every change
     * of pushers cut off, which the core does not ask again). Every endpoint before the last
     * is kept to be taken away, not only the one just before it; at the account's next start,
     * with the server back, the last is told and all of those are taken away, each once, and
     * nothing is left to be asked again after that.
     */
    @Test
    fun endpointsLeftBehindWhileTheServerIsOutOfReachAreAllTakenAwayAtTheNextStart() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("oda$run", "oda-secret-1")
        signIn("oda$run", "oda-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        UnifiedPushing.use(context, DISTRIBUTOR)
        waitForPushers("the distributor's pusher", client, ::distributorsOnly)
        val first = distributor.endpoint!!

        val down = rule(JSONObject().put("action", "fail").put("method", "POST").put("path", "/pushers/set$"))
        val given = givenInARow(3)
        val last = given.last()
        waitUntil("the last endpoint tried while out of reach") { changes().any { it.told && it.pushkey == last } }
        settled()
        val since = changes().maxOf { it.id }
        ruleOut(down)

        // The account's next start, with the server back.
        Push.register(context, client, account.deviceName())
        waitForPushers("the last endpoint alone", client) { it == listOf(UnifiedPushing.APP_ID to last) }
        settled()
        onlyTheLastTold(changes(since), listOf(first) + given.dropLast(1), last)
        assertEquals("endpoints still to be taken away", null, settings.getString("up-endpoint-left", null))
    }

    private companion object {
        /** The stand-in distributor's package: no app on the device has it. */
        const val DISTRIBUTOR = "org.example.distributor"

        /** Where the homeserver is told Google's gateway is: nothing listens there, and nothing is pushed. */
        const val GATEWAY = "http://127.0.0.1:9/_matrix/push/v1/notify"

        /** What the app keeps of notifications and push (Notifier.kt, Push.kt, UnifiedPushing.kt). */
        val KEPT = listOf("notify", "push-key", "push-key-left", "up-endpoint", "up-gateway", "up-distributor", "up-endpoint-left")
    }
}
