package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.net.Uri
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertFalse
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The sign-in form follows what the server offers. Against the lab server that leaves
 * sign-ins to an authentication service (scripts/lab-mas.sh), where it runs. What happens
 * in the browser in between is not this test's: the web client's tests go through it.
 */
@RunWith(AndroidJUnit4::class)
class SignInTest : AppTest() {
    @Test
    fun theAppHasTheSameNameInAndroidAndAtSignIn() {
        val context = instrumentation.targetContext
        assertEquals("Smaltino", context.packageManager.getApplicationLabel(context.applicationInfo).toString())
        waitFor("the app's name", hasText("Smaltino"))
        assertEquals("Smaltino on ${android.os.Build.MODEL}", account.deviceName())
    }

    @Test
    fun aServerWithItsOwnSignInPageIsSignedInToInTheBrowser() {
        val mas = InstrumentationRegistry.getArguments().getString("smaltinoMas")
        assumeTrue("no lab server with an authentication service", mas != null)

        // A server that takes a password: the form as it always was.
        app.onNodeWithTag("server").performTextReplacement(lab)
        waitFor("the field for the password", hasTestTag("password"))

        // One with its own page: no name and password here, and a button that says where.
        app.onNodeWithTag("server").performTextReplacement(mas!!)
        waitFor("the way in through the server's page", hasText(t("Sign in at {server}", "server" to mas)))
        assertTrue("no password is asked for here", app.onAllNodes(hasTestTag("password")).fetchSemanticsNodes().isEmpty())

        // Begun, the app has the address of the server's page, which says where to come
        // back to: an address that only this app opens.
        val page = android.net.Uri.parse(runBlocking { account.signInInBrowser(mas) })
        assertEquals("${BuildConfig.OAUTH_SCHEME}:/oauth", page.getQueryParameter("redirect_uri"))
        assertEquals("code", page.getQueryParameter("response_type"))
        val verified = Uri.parse(runBlocking { account.signInInBrowser(mas, callback = BrowserCallback.appLink) })
        assertEquals(BrowserCallback.appLink.redirect, verified.getQueryParameter("redirect_uri"))

        // And back to a server that takes a password, the fields are there again.
        app.onNodeWithTag("server").performTextReplacement(lab)
        waitFor("the field for the password again", hasTestTag("password"))
    }

    /**
     * As released, a server typed as a plain http:// address elsewhere is refused before
     * anything is asked of it, in plain words, and the lab server on this device is taken
     * (decided 22 December 2026). The debug build, as the tests run, takes plain HTTP from
     * anywhere: `allowPlainHttp(false)` has it take servers as a release build does.
     */
    @Test
    fun asReleasedAServerOnPlainHttpElsewhereIsRefusedInPlainWords() {
        register("https$run", "https-secret-1")
        allowPlainHttp(false)
        try {
            // The lab server by the emulator's address for this computer, which is not the
            // device's own: what a debug build would sign in at.
            signIn("https$run", "https-secret-1", server = "http://10.0.2.2:${Uri.parse(lab).port}")
            waitFor("the refusal", hasText(t("This server doesn't use a secure connection")))
            signIn("https$run", "https-secret-1")
            waitFor("an empty room list", hasText(t("No conversations yet.")))
        } finally {
            allowPlainHttp(BuildConfig.TESTED)
        }
    }

    /** "Create account" is there for a server that makes accounts at its own page, and opens that. (The browser is kept from opening: no account is made.) */
    @Test
    fun onlyAServerOfferingRegistrationCanOpenItsCreateAccountPage() {
        val args = InstrumentationRegistry.getArguments()
        val mas = args.getString("smaltinoMas")
        val oauth = args.getString("smaltinoOauthLab")
        assumeTrue("no lab servers with sign-in pages of their own", mas != null && oauth != null)
        val create = hasTestTag("create-account")
        fun noCreation() = assertTrue("no account creation", app.onAllNodes(create).fetchSemanticsNodes().isEmpty())
        fun server(address: String) = app.onNodeWithTag("server").performTextReplacement(address)
        fun pages() = Intents.getIntents().filter { it.action == Intent.ACTION_VIEW }
        fun page(number: Int): Uri {
            waitUntil("the browser request") { pages().size == number }
            val uri = pages().last().data!!
            assertEquals("http://localhost:38011/authorize", uri.buildUpon().clearQuery().build().toString())
            assertEquals(BrowserCallback.privateScheme.redirect, uri.getQueryParameter("redirect_uri"))
            assertEquals("code", uri.getQueryParameter("response_type"))
            assertEquals("S256", uri.getQueryParameter("code_challenge_method"))
            assertTrue(uri.getQueryParameter("code_challenge")!!.isNotEmpty())
            assertTrue(uri.getQueryParameter("state")!!.isNotEmpty())
            return uri
        }

        Intents.init()
        try {
            intending(hasAction(Intent.ACTION_VIEW)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
            server(mas!!)
            waitFor("account creation", create and hasText("Create account"))
            waitFor("ordinary sign-in", hasText("Sign in at $mas"))
            waitFor("QR sign-in", hasTestTag("sign-in-qr"))
            app.onNodeWithTag("create-account").performScrollTo()
            shot("signup-available")
            app.onNodeWithTag("create-account").performClick()
            val signup = page(1)
            assertEquals(listOf("create"), signup.getQueryParameters("prompt"))
            waitFor("the form after cancellation", hasText("Sign in at $mas"))
            app.onNodeWithText("Sign in at $mas").performScrollTo().performClick()
            val login = page(2)
            assertFalse("create" in login.getQueryParameters("prompt"))
            assertFalse(signup.getQueryParameter("state") == login.getQueryParameter("state"))
            waitFor("the form again", hasText("Sign in at $mas"))
            assertTrue(account.stage.value is Stage.SignedOut)

            // A server change hides the previous offer immediately, even before discovery finishes.
            server(oauth!!)
            noCreation()
            waitFor("OAuth without registration", hasText("Sign in at $oauth") or hasText("Sign in at the server's own page instead"))
            noCreation()
            shot("signup-unavailable")
            server(lab)
            waitFor("password sign-in", hasTestTag("password"))
            noCreation()
            assertEquals(2, pages().size)
        } finally {
            Intents.release()
        }
    }

    @Test
    fun accountCreationNeverUsesSingleSignOnOrAKeptDevice() {
        val again = Again("@fixture:example.org", lab, oauth = true)
        val sso = runCatching { runBlocking { account.signInInBrowser(lab, sso = true, signup = true) } }
        val kept = runCatching { runBlocking { account.signInInBrowser(lab, again = again, signup = true) } }
        assertTrue(sso.exceptionOrNull() is IllegalArgumentException)
        assertTrue(kept.exceptionOrNull() is IllegalArgumentException)
    }

    @Test
    fun onlyTheExactCallbackOfThisAttemptIsAccepted() {
        val link = BrowserCallback.appLink
        assertEquals("https://smaltino.org/", link.clientUri)
        assertEquals("https://links.smaltino.org/oauth", link.redirect)
        assertTrue(link.matches(link.redirect + "?code=fixture&state=state"))
        assertTrue(link.matches(link.redirect + "?code=fixture&state=state#"))
        assertFalse(link.matches(link.redirect + "?code=fixture&state=state##"))
        for (different in listOf(
            "https://links.smaltino.org/oauth/", "https://links.smaltino.org:443/oauth",
            "http://links.smaltino.org/oauth", "https://smaltino.org/oauth",
            "https://links.smaltino.org/%6fauth", link.redirect + "?code=fixture#fragment",
            BrowserCallback.privateScheme.redirect,
        )) assertFalse(link.matches(different + "?state=state"))
        assertEquals(BrowserCallback.privateScheme, BrowserCallback.forDevice(instrumentation.targetContext))
    }

    /** Exercise registration, PKCE exchange and the session saved by the official Android flow
     * against the local OAuth homeserver. The lab browser returns the Location without opening it. */
    @Test
    fun bothCallbackTypesCompleteTheirOwnOAuthAttempt() {
        val server = InstrumentationRegistry.getArguments().getString("smaltinoOauthLab")
        assumeTrue("no local OAuth server", server != null)
        val name = "browser$run"
        val password = "browser-secret-1"
        val user = register(name, password, server!!)
        for ((callback, other) in listOf(
            BrowserCallback.appLink to BrowserCallback.privateScheme,
            BrowserCallback.privateScheme to BrowserCallback.appLink,
        )) {
            val page = Uri.parse(runBlocking { account.signInInBrowser(server, callback = callback) })
            assertEquals(callback.redirect, page.getQueryParameter("redirect_uri"))
            assertEquals("S256", page.getQueryParameter("code_challenge_method"))
            assertTrue(page.getQueryParameter("code_challenge")!!.isNotEmpty())
            val response = approveInBrowser(page.toString(), name, password, callback)
            val state = Uri.parse(response).getQueryParameter("state")!!
            assertEquals(page.getQueryParameter("state"), state)

            // A response delivered to the other route must leave the real attempt pending.
            comeBack(other.redirect + "?error=access_denied&state=" + Uri.encode(state))
            instrumentation.waitForIdleSync()
            // MAS appends an empty fragment even when the response values are in the query.
            comeBack(response.removeSuffix("#") + "#")
            waitUntil("signed in through the expected callback") { account.stage.value is Stage.SignedIn }
            val saved = JSONObject(runBlocking { account.clientOf(user) }!!.session())
            assertEquals(page.getQueryParameter("client_id"), saved.getString("oauth_client"))
            runBlocking { account.signOut() }
        }
    }

    @Test
    fun restoredSessionsRenewWithTheirOriginalClientRegistration() {
        val server = InstrumentationRegistry.getArguments().getString("smaltinoOauthLab")
        assumeTrue("no local OAuth server", server != null)
        val name = "renew$run"
        val password = "renew-secret-1"
        register(name, password, server!!)
        val stores = File(instrumentation.targetContext.cacheDir, "browser-$run").apply { mkdirs() }
        for (callback in listOf(BrowserCallback.privateScheme, BrowserCallback.appLink)) {
            val begun = runBlocking { beginOauth(stores.path, null, server, callback.redirect, callback.clientUri) }
            val page = begun.url()
            val id = Uri.parse(page).getQueryParameter("client_id")!!
            val back = approveInBrowser(page, name, password, callback)
            val saved = runBlocking { begun.finish(back) }.use { JSONObject(it.session()) }
            assertEquals(id, saved.getString("oauth_client"))

            // After restart the stored access token has expired. The authenticated request
            // can only succeed if the core uses the original registration to renew it.
            saved.put("access_token", "expired-test-token")
            runBlocking { Client.restore(saved.toString(), null, stores.path) }.use { restored ->
                val renewed = AtomicReference<JSONObject>()
                val watch = restored.subscribeSession(object : SessionListener {
                    override fun onChange(session: String) = renewed.set(JSONObject(session))
                }).kept()
                try {
                    runBlocking { restored.setDisplayName(name) }
                    waitUntil("renewed session saved") { renewed.get() != null }
                    assertEquals(id, renewed.get().getString("oauth_client"))
                    assertTrue(renewed.get().getString("refresh_token") != saved.getString("refresh_token"))
                } finally {
                    watch.cancel()
                }
                runBlocking { restored.logout() }
            }
        }
    }

    @Test
    fun singleSignOnUsesTheHttpsCallbackAndItsOwnNonce() {
        app.onNodeWithTag("server").performTextReplacement(lab)
        val link = BrowserCallback.appLink
        val page = Uri.parse(runBlocking { account.signInInBrowser(lab, sso = true, callback = link) })
        val back = page.getQueryParameter("redirectUrl")!!
        assertEquals(link.redirect, back.substringBefore('?'))
        assertTrue(Uri.parse(back).getQueryParameter("smaltino_sso")!!.isNotEmpty())
        val before = said()
        comeBack(link.redirect + "?loginToken=no-nonce")
        comeBack(BrowserCallback.privateScheme.redirect + "?" + back.substringAfter('?') + "&loginToken=wrong-route")
        instrumentation.waitForIdleSync()
        assertEquals(before, said())
        comeBack(back)
        waitUntil("the expected return reached SSO token validation") {
            said()?.contains(t("the server sent no token back")) == true
        }
        val failure = hasText(checkNotNull(said()))
        waitFor("the browser error at its own server", failure)
        val mas = InstrumentationRegistry.getArguments().getString("smaltinoMas")
        app.onNodeWithTag("server").performTextReplacement(mas.orEmpty())
        waitUntil("the old server's error dismissed") { said() == null }
        if (mas != null) waitFor("the new server's own sign-in page", hasText("Sign in at $mas"))
        assertTrue("no old error on a different server", app.onAllNodes(failure).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("server").performTextReplacement(lab)
        waitFor("password sign-in again", hasTestTag("password"))
        assertTrue("the old error stays dismissed", app.onAllNodes(failure).fetchSemanticsNodes().isEmpty())
    }

    /** Opens `address` as the browser does, coming back to the app: any app or page can. */
    private fun comeBack(address: String) {
        instrumentation.targetContext.startActivity(
            Intent(Intent.ACTION_VIEW, Uri.parse(address))
                .setClassName(instrumentation.targetContext, MainActivity::class.java.name)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    /** What the sign-in form says went wrong, if anything. */
    private fun said(): String? = (account.stage.value as? Stage.SignedOut)?.notice

    /**
     * Signing in the older way through a browser (single sign-on) takes only the answer to
     * the sign-in that was begun here: the address the server sends the browser back to
     * carries a word of this sign-in's own, and an address without it is let be. Any app or
     * page can open that address: with a login token of an account of theirs, the user was
     * signed in to it without knowing (and wrote there what was meant for their own).
     */
    @Test
    fun aSingleSignOnAnswerFromElsewhereIsLetBe() {
        app.onNodeWithTag("server").performTextReplacement(lab)
        app.waitForIdle()
        val page = Uri.parse(runBlocking { account.signInInBrowser(lab, sso = true) })
        val comesBack = page.getQueryParameter("redirectUrl")!!
        val before = said()
        // From elsewhere: a token, but not this sign-in's word.
        comeBack("${BuildConfig.OAUTH_SCHEME}:/oauth?loginToken=someone-elses")
        comeBack(BrowserCallback.appLink.redirect + "?" + comesBack.substringAfter('?') + "&loginToken=wrong-route")
        Thread.sleep(3_000)
        instrumentation.waitForIdleSync()
        assertEquals("nothing done with an answer from elsewhere", before, said())
        // The server's answer, with the word (its token is no good here: the lab server has
        // no single sign-on, so the server says so, which shows the answer was taken).
        comeBack("$comesBack${if ('?' in comesBack) '&' else '?'}loginToken=not-a-real-token")
        waitUntil("the answer taken, and the server's word on its token") { said().let { it != null && it != before } }
    }

    /**
     * Signing in at the server's own page (OAuth 2.0) takes only the answer to the sign-in
     * that was begun: one that is not (another `state`) is let be, and the sign-in goes on.
     * Any app or page can open the address the browser comes back to, and so ended the
     * sign-in, which then had to be begun again.
     */
    @Test
    fun anOAuthAnswerFromElsewhereEndsNothing() {
        val mas = InstrumentationRegistry.getArguments().getString("smaltinoMas")
        assumeTrue("no lab server with an authentication service", mas != null)
        app.onNodeWithTag("server").performTextReplacement(mas!!)
        waitFor("the server's own sign-in page", hasText("Sign in at $mas"))
        val page = Uri.parse(runBlocking { account.signInInBrowser(mas) })
        val state = page.getQueryParameter("state")!!
        val before = said()
        comeBack("${BuildConfig.OAUTH_SCHEME}:/oauth?code=from-elsewhere&state=not-this-one")
        Thread.sleep(3_000)
        instrumentation.waitForIdleSync()
        assertEquals("nothing done with an answer from elsewhere", before, said())
        // This sign-in's answer (with a code that is no good: the server says so).
        comeBack("${BuildConfig.OAUTH_SCHEME}:/oauth?code=not-a-real-code&state=$state")
        waitUntil("this sign-in's answer taken, and the server's word on its code") { said().let { it != null && it != before } }
    }
}
