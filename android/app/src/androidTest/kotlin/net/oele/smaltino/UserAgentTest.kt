package net.oele.smaltino

import android.os.Build
import androidx.compose.ui.test.hasText
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Every request of the app names the app, its versionCode and the system, as in
 * `smaltino/1351 (Android 15)`, not the SDK the core is built on: a server's log tells it
 * from the other apps (docs/PRODLOG.md). The lab proxy (`scripts/lab-proxy.py`) keeps the
 * User-Agent of each request it passes on; `scripts/test-android.sh` starts one and names
 * it in `smaltinoProxy`, and without it the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class UserAgentTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    /** The requests the proxy passed on after the one numbered [since] that `query` selects. */
    private fun passed(query: JSONObject, since: Int): List<JSONObject> {
        val found = JSONArray(post("/_proxy/log", query.put("since", since)))
        return (0 until found.length()).map { found.getJSONObject(it) }
    }

    private fun JSONObject.agent(): String? = if (isNull("agent")) null else getString("agent")

    @Test
    fun everyRequestNamesTheAppItsVersionAndTheSystem() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val since = passed(JSONObject(), 0).lastOrNull()?.getInt("id") ?: 0
        // (Made at the lab server itself, not through the proxy: making it agrees to the community
        // rules for it, with a token of its own, which is the test's and not the app's.)
        register("ugo$run", "ugo-secret-1", server = super.lab)
        signIn("ugo$run", "ugo-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))

        val named = Regex("""smaltino/(\d+) \(Android ([0-9A-Za-z][0-9A-Za-z.+_-]*)\)""")
        // The sign-in, which names the account in its body.
        val signedIn = passed(JSONObject().put("path", "/login$").put("body", "ugo$run"), since)
        assertTrue("the sign-in went through the proxy", signedIn.isNotEmpty())
        // And everything the app asked as that account: the test itself asks nothing with a token.
        var asAccount = emptyList<JSONObject>()
        waitUntil("a sync went through the proxy") {
            asAccount = passed(JSONObject(), since).filter { !it.isNull("token") }
            asAccount.any { "sync" in it.getString("path") }
        }
        for (request in signedIn + asAccount) {
            val agent = request.agent()
            val match = agent?.let { named.matchEntire(it) }
            assertTrue("${request.getString("path")} came with \"$agent\"", match != null)
            assertEquals("the build", BuildConfig.VERSION_CODE.toString(), match!!.groupValues[1])
            assertEquals("the system", Build.VERSION.RELEASE, match.groupValues[2])
            assertEquals("as the app says it", Platform.userAgent, agent)
        }
    }
}
