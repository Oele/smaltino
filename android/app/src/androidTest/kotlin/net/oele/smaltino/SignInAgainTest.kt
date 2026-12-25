package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A sign-in the server no longer takes (a tester, 7 December 2026: the web app went on asking
 * with it, and showed errors, until the browser's storage was cleared by hand). The server
 * says which of two it is: signed out, the device gone, and the account is let go of here; or
 * a "soft logout", the device kept, and the user signs in again as that device, which keeps
 * its keys and what it holds. Nothing more is asked with the refused sign-in either way. As
 * the web's tests of the same (chat.spec.ts) and iOS's SignInAgainTests.
 *
 * Neither lab server ends a password sign-in softly, so the lab proxy answers for it (401
 * M_UNKNOWN_TOKEN with `soft_logout`): `scripts/test-android.sh` starts one and names it in
 * `smaltinoProxy`; without it the test is skipped.
 */
@RunWith(AndroidJUnit4::class)
class SignInAgainTest : AppTest() {
    private val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
    override val lab get() = proxy ?: super.lab

    @After
    fun noMoreRules() {
        if (proxy != null) send("DELETE", "/_proxy/rules", "", null)
        // An account left waiting to sign in again by a test that failed: gone, for the next.
        val signedIn = account.everyone().map { it.userId() }.toSet()
        for (userId in account.accounts.value - signedIn) runBlocking { account.forgetWaiting(userId) }
    }

    /** Tells the lab proxy a rule; gives its number. */
    private fun rule(rule: JSONObject): Int = JSONObject(post("/_proxy/rules", rule)).getInt("id")

    /**
     * Has every request with `token` from now on get `answer`, and cuts off those under way
     * (the sync's long polls), which the app asks again at once: so it hears it now.
     */
    private fun answerNow(token: String, answer: JSONObject) {
        rule(JSONObject().put("action", "answer").put("token", token).put("status", 401).put("json", answer))
        val cut = rule(JSONObject().put("action", "fail").put("token", token))
        Thread.sleep(1_500)
        send("DELETE", "/_proxy/rules/$cut", "", null)
    }

    private fun softLogout() = JSONObject().put("errcode", "M_UNKNOWN_TOKEN").put("error", "Token expired").put("soft_logout", true)

    /** How many requests went through the proxy with `token`. */
    private fun asked(token: String): Int = JSONArray(post("/_proxy/log", JSONObject().put("token", token))).length()

    /** Waits a while, and fails if a request with `token` went out meanwhile. */
    private fun asksNothingMore(token: String, what: String) {
        Thread.sleep(1_000)
        val before = asked(token)
        Thread.sleep(5_000)
        assertEquals("$what: requests with the refused sign-in", before, asked(token))
    }

    /** An access token of `name`'s, of a sign-in of its own at the server. */
    private fun login(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password").put("password", password)
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name)),
        ),
    ).getString("access_token")

    /** The signing key of `userId`'s device, as the server gives it to `looker`. */
    private fun key(userId: String, deviceId: String, looker: String): String? {
        val answer = JSONObject(
            send(
                "POST", "/_matrix/client/v3/keys/query",
                JSONObject().put("device_keys", JSONObject().put(userId, JSONArray().put(deviceId))), looker,
            ),
        )
        return answer.optJSONObject("device_keys")?.optJSONObject(userId)?.optJSONObject(deviceId)
            ?.optJSONObject("keys")?.optString("ed25519:$deviceId")?.takeIf(String::isNotEmpty)
    }

    /** The session the app keeps of its one account, as the core wrote it. */
    private fun session() = JSONObject(account.everyone().single().session())

    private fun shown(words: String) = app.onAllNodes(hasText(words, substring = true)).fetchSemanticsNodes().isNotEmpty()

    /** What the app said in Android's log under its name, in order, since the line `mark` the test wrote there. */
    private fun saidSince(mark: String): List<String> {
        val command = "logcat -d -v raw -s smaltino:I --pid=${android.os.Process.myPid()}"
        val lines = ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
            .use { it.readBytes() }.decodeToString().lines().map(String::trim)
        val from = lines.lastIndexOf(mark)
        assertTrue("the test's mark in the log", from >= 0)
        return lines.drop(from + 1)
    }

    @Test
    fun aSoftLogoutAsksForThePasswordAndSignsInAgainAsTheSameDevice() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val me = register("sol$run", "sol-secret-1")
        signIn("sol$run", "sol-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val before = session()
        val (refused, deviceId, store) = Triple(before.getString("access_token"), before.getString("device_id"), before.getString("store"))
        val looker = login("sol$run", "sol-secret-1")
        waitUntil("the device's keys at the server") { key(me, deviceId, looker) != null }
        val signingKey = key(me, deviceId, looker)

        val mark = "a test ends the sign-in softly ($run)"
        android.util.Log.i("smaltino", mark)
        answerNow(refused, softLogout())
        waitFor("the form, to sign in again", hasText(t("Sign in again to go on. This device keeps its messages and keys."), substring = true))
        val server = app.onNodeWithTag("server").fetchSemanticsNode()
        assertEquals("the account's own server", before.getString("homeserver"), server.config.getOrNull(SemanticsProperties.EditableText)?.text)
        assertEquals("the server, as it is", false, server.config.getOrNull(SemanticsProperties.IsEditable))
        val username = app.onNodeWithTag("username").fetchSemanticsNode()
        assertEquals(me, username.config.getOrNull(SemanticsProperties.EditableText)?.text)
        assertTrue("the account's name, as it is", username.config.getOrNull(SemanticsProperties.IsEditable) == false)
        assertTrue("the account is still here", me in account.accounts.value)
        assertTrue("its store is kept", File(store).isDirectory)
        assertFalse("a kept device cannot create an account", shown("Create account"))
        shot("sign-in-again")
        asksNothingMore(refused, "on the form")

        // As at the next start of the app: the form again, and nothing asked.
        val started = Account(instrumentation.targetContext, (instrumentation.targetContext.applicationContext as SmaltinoApplication).notifier)
        waitUntil("the app started again") { started.stage.value !is Stage.Starting }
        val form = started.stage.value as? Stage.SignedOut
        assertEquals("the form to sign in again, after a start", me, form?.again?.userId)
        assertEquals(listOf(me), started.accounts.value)
        assertTrue("nobody brought back", started.everyone().isEmpty())
        asksNothingMore(refused, "after a start")

        // A wrong password first: said, and the form stays.
        app.onNodeWithTag("password").performTextReplacement("not the password")
        app.onNodeWithText(t("Sign in")).performClick()
        // (The form's words go as it asks the server; the button says "Sign in" again once that answered.)
        waitUntil("the server asked") { !shown(t("Sign in again to go on. This device keeps its messages and keys.")) }
        waitFor("what the server said of the password", hasText(t("Sign in")) and isEnabled())
        app.onNodeWithTag("username").assertIsDisplayed()
        app.onNodeWithTag("password").performTextReplacement("sol-secret-1")
        app.onNodeWithText(t("Sign in")).performClick()
        waitFor("the room list", hasText(t("No conversations yet.")))
        val after = session()
        assertEquals("the same device", deviceId, after.getString("device_id"))
        assertEquals("the same store", store, after.getString("store"))
        assertNotEquals("a new sign-in", refused, after.getString("access_token"))
        assertEquals("the device's keys, as they were", signingKey, key(me, deviceId, looker))
        assertTrue("no longer to sign in again", account.accounts.value == listOf(me))
        // The client before was put away, its stores closed, before the device opened them
        // anew in this process to sign in again (Account.putAwayFirst; one client on a store
        // at a time, docs/ARCHITECTURE.md).
        val said = saidSince(mark)
        val putAway = said.indexOfFirst { "an account to sign in again was put away" in it }
        val opened = said.indexOfFirst { "is put away, its store free" in it }
        assertTrue("the client before, put away: $said", putAway >= 0)
        assertTrue("its store opened anew after that: $said", opened > putAway)
        shot("signed-in-again")
        asksNothingMore(refused, "signed in again")
    }

    @Test
    fun signOutInsteadLetsGoOfTheAccountAndItsStore() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val me = register("tam$run", "tam-secret-1")
        signIn("tam$run", "tam-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val before = session()
        val (refused, store) = before.getString("access_token") to before.getString("store")
        answerNow(refused, softLogout())
        waitFor("the form, to sign in again", hasText(t("Sign in again to go on. This device keeps its messages and keys."), substring = true))
        app.onNodeWithTag("sign-out-instead").performClick()
        waitUntil("the form for signing in again, gone") { !shown(t("Sign in again to go on. This device keeps its messages and keys.")) }
        waitUntil("the account, gone") { account.accounts.value.isEmpty() }
        waitUntil("its store, gone") { !File(store).exists() }
        assertFalse("no account to sign out of", app.onAllNodes(hasTestTag("sign-out-instead")).fetchSemanticsNodes().isNotEmpty())
        val username = app.onNodeWithTag("username").fetchSemanticsNode()
        assertNotEquals("the sign-in form, for anyone", false, username.config.getOrNull(SemanticsProperties.IsEditable))
        assertFalse(me in account.accounts.value)
        asksNothingMore(refused, "signed out")
    }

    /**
     * An account whose server is gone, behind a proxy that still answers for it, can leave this
     * device all the same: it is let go of here, with its store, without waiting for long.
     */
    @Test
    fun anAccountWhoseServerIsGoneCanBeSignedOutOfHere() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        val me = register("uma$run", "uma-secret-1")
        signIn("uma$run", "uma-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val before = session()
        val (token, store) = before.getString("access_token") to before.getString("store")
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        rule(JSONObject().put("action", "answer").put("token", token).put("status", 502).put("json", JSONObject()))
        signOutHere()
        waitUntil("the account, gone") { account.accounts.value.isEmpty() }
        waitUntil("its store, gone") { !File(store).exists() }
        val username = app.onNodeWithTag("username").fetchSemanticsNode()
        assertNotEquals("the sign-in form, for anyone", false, username.config.getOrNull(SemanticsProperties.IsEditable))
        assertFalse(me in account.accounts.value)
        asksNothingMore(token, "signed out")
    }

    @Test
    fun aDeletedDeviceLeadsToTheSignInFormAndAsksNothingMore() {
        assumeTrue("run through the lab proxy, named in smaltinoProxy", proxy != null)
        register("ula$run", "ula-secret-1")
        signIn("ula$run", "ula-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val before = session()
        val (gone, deviceId, store) = Triple(before.getString("access_token"), before.getString("device_id"), before.getString("store"))

        // Deleted from another sign-in of hers, with the password.
        val other = login("ula$run", "ula-secret-1")
        val path = "/_matrix/client/v3/devices/$deviceId"
        val password = JSONObject().put("type", "m.login.password").put("password", "ula-secret-1")
            .put("identifier", JSONObject().put("type", "m.id.user").put("user", "ula$run"))
            .put("session", uiaSession(path, other))
        send("DELETE", path, JSONObject().put("auth", password), other)
        // (The sync's long polls under way are cut off, and asked again at once.)
        val cut = rule(JSONObject().put("action", "fail").put("token", gone))
        Thread.sleep(1_500)
        send("DELETE", "/_proxy/rules/$cut", "", null)
        waitFor("the form, saying why", hasText(t("This device was signed out. Sign in again to go on."), substring = true))
        waitUntil("the account, gone") { account.accounts.value.isEmpty() }
        waitUntil("its store, gone") { !File(store).exists() }
        assertNotNull(app.onNodeWithTag("username").fetchSemanticsNode())
        shot("signed-out")
        asksNothingMore(gone, "signed out")
    }

    /** The session of the password question a deletion of `path` is asked, as `token`. */
    private fun uiaSession(path: String, token: String): String {
        val server = java.net.URL(lab)
        val answer = java.net.Socket(server.host, server.port).use { socket ->
            val body = "{}".toByteArray()
            val head = "DELETE $path HTTP/1.0\r\nHost: ${server.host}:${server.port}\r\n" +
                "Authorization: Bearer $token\r\nContent-Type: application/json\r\nContent-Length: ${body.size}\r\n\r\n"
            socket.getOutputStream().apply {
                write(head.toByteArray())
                write(body)
                flush()
            }
            socket.getInputStream().readBytes().decodeToString()
        }
        return JSONObject(answer.substringAfter("\r\n\r\n")).getString("session")
    }
}
