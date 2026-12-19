package net.oele.smaltino

import androidx.compose.ui.test.hasText
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Being woken through a UnifiedPush distributor, without Google. There is no distributor
 * on the test device: the test hands the app an endpoint as a distributor would, at the
 * lab proxy (`scripts/lab-proxy.py`), which answers as the Matrix push gateway that the
 * endpoint's server says it is. So the app's part is tested: the gateway looked for at
 * the endpoint's server (or else UnifiedPush's public one), and the homeserver told of a
 * pusher with both. (That the homeserver then posts to the gateway is the core's test of
 * push, `lab.rs`: the lab's homeserver calls nothing on this machine but its stand-in.)
 */
@RunWith(AndroidJUnit4::class)
class UnifiedPushTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    @Test
    fun anEndpointFromADistributorIsToldToTheHomeserver() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        // The endpoint's server is a Matrix push gateway, as ntfy's is.
        post(
            "/_proxy/rules",
            JSONObject().put("action", "answer").put("method", "GET").put("path", "/_matrix/push/v1/notify$")
                .put("json", JSONObject().put("unifiedpush", JSONObject().put("gateway", "matrix"))),
        )
        register("kai$run", "kai-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val context = instrumentation.targetContext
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
}
