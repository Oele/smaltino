package net.oele.smaltino

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Several accounts in the one app: all signed in at once, one on screen. */
@RunWith(AndroidJUnit4::class)
class AccountsTest : AppTest() {
    /**
     * The account's password changed after the one it has (a wrong one refused), and the
     * account deleted after its password, asked once more: the app goes back to signing in.
     */
    @Test
    fun aPasswordChangedAndTheAccountDeleted() {
        register("olav$run", "olav-secret-1")
        signIn("olav$run", "olav-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("change-password").performScrollTo().performClick()
        // (The current one's field ready to type in, untouched, as the dialog opens.)
        typeAtOnce("password-old", "not the password")
        app.onNodeWithTag("password-new").performTextReplacement("olav-secret-2")
        app.onNodeWithTag("password-again").performTextReplacement("olav-secret-2")
        app.onNodeWithTag("password-change").performClick()
        waitFor("a wrong one refused", hasText(t("that is not this account's password"), substring = true))
        app.onNodeWithTag("password-old").performTextReplacement("olav-secret-1")
        app.onNodeWithTag("password-change").performClick()
        waitFor("said so", hasText(t("Password changed.")))

        app.onNodeWithTag("delete-account").performScrollTo().performClick()
        waitFor("the question", hasText(t("Delete your account?")))
        app.onNodeWithTag("delete-password").performTextReplacement("olav-secret-2")
        app.onNodeWithTag("delete-confirm").performClick()
        waitFor("the sign-in form again", hasTestTag("server"))
    }

    /**
     * The password's change and the account's deletion, where the connection breaks off under
     * the request (a lab server restarted under it, in the iOS nightly of 22 December 2026) or
     * the server refuses it: said in plain words, never as the core says it ("error sending
     * request for url (…/account/deactivate): … os error 54"), with the server's own words of
     * a refusal; asked again, it goes through. The lab proxy cuts the request off before the
     * server has it, or answers for the server; without one (`smaltinoProxy`) the test is
     * skipped. As the web's test of the same and iOS's AccountTests.
     */
    @Test
    fun aPasswordChangeOrDeletionCutOffOrRefusedIsSaidPlainlyAndGoesThroughAgain() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("with a lab proxy to cut the connection at", proxy != null)
        val rules = mutableListOf<Int>()
        fun rule(rule: JSONObject) {
            rules += JSONObject(send("POST", "/_proxy/rules", rule, null, proxy!!)).getInt("id")
        }
        // Once, where it goes with the password (after the server asked for that).
        fun cutOnce(path: String) =
            rule(JSONObject().put("action", "fail").put("method", "POST").put("path", path).put("body", "\"auth\"").put("times", 1))
        val unreached = t("Smaltino could not reach your server. Try again.")
        fun nothingRaw(what: String) {
            for (raw in listOf("error sending request", "os error", "/_matrix/", "M_WEAK_PASSWORD", "[400")) {
                assertTrue("$what: \"$raw\" shown", app.onAllNodes(hasText(raw, substring = true, ignoreCase = true)).fetchSemanticsNodes().isEmpty())
            }
        }
        try {
            register("rhoda$run", "rhoda-secret-1")
            signIn("rhoda$run", "rhoda-secret-1", server = proxy!!)
            waitFor("an empty list", hasText(t("No conversations yet.")))
            app.onNodeWithTag("me").performClick()
            accountTab("profile")

            cutOnce("/account/password$")
            app.onNodeWithTag("change-password").performScrollTo().performClick()
            typeAtOnce("password-old", "rhoda-secret-1")
            app.onNodeWithTag("password-new").performTextReplacement("rhoda-secret-2")
            app.onNodeWithTag("password-again").performTextReplacement("rhoda-secret-2")
            app.onNodeWithTag("password-change").performClick()
            waitFor("the password's change cut off, said plainly", hasText(unreached))
            nothingRaw("the password's change cut off")
            // Refused, for a reason the app has no words of its own for: the server's with it.
            val weak = JSONObject().put("errcode", "M_WEAK_PASSWORD").put("error", "Password is too short.")
            rule(JSONObject().put("action", "answer").put("method", "POST").put("path", "/account/password$").put("times", 1).put("status", 400).put("json", weak))
            app.onNodeWithTag("password-change").performClick()
            waitFor("the refusal, said plainly", hasText(t("Your server refused this. It said: {words}", "words" to "Password is too short.")))
            nothingRaw("the refusal")
            app.onNodeWithTag("password-change").performClick()
            waitFor("said so", hasText(t("Password changed.")))

            cutOnce("/account/deactivate$")
            app.onNodeWithTag("delete-account").performScrollTo().performClick()
            waitFor("the question", hasText(t("Delete your account?")))
            app.onNodeWithTag("delete-password").performTextReplacement("rhoda-secret-2")
            app.onNodeWithTag("delete-confirm").performClick()
            waitFor("the deletion cut off, said plainly", hasText(unreached))
            nothingRaw("the deletion cut off")
            app.onNodeWithTag("delete-confirm").performClick()
            waitFor("the sign-in form again", hasTestTag("server"))
        } finally {
            for (id in rules) runCatching { send("DELETE", "/_proxy/rules/$id", "", null, proxy!!) }
        }
    }

    /**
     * An email address on the account, as on the web: added with the code from its mail,
     * after the password (a wrong one refused, and the code not asked again), and taken off
     * again. The lab asaroton writes its mail to files, which the lab proxy reads out; the
     * lab Synapse sends none, and there the test is skipped.
     */
    @Test
    fun anEmailAddressAddedWithTheCodeFromItsMailAndTakenOff() {
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        assumeTrue("with a lab proxy to read the mail through", proxy != null)
        assumeTrue("this lab server sends mail", sendsMail(proxy!!))
        register("ezra$run", "ezra-secret-1")
        val address = "ezra$run@example.org"
        signIn("ezra$run", "ezra-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("add-email").performScrollTo().performClick()
        app.onNodeWithTag("email-address").performTextReplacement(address)
        app.onNodeWithTag("email-send").performClick()
        waitFor("the mail on its way", hasText(t("A mail is on its way to {address}. Give the code from it here, or open the link in it and leave the code empty.", "address" to address)))
        val code = Regex("The code is: (\\d+)").find(mailTo(proxy, address))!!.groupValues[1]
        app.onNodeWithTag("email-code").performTextReplacement(code)
        app.onNodeWithTag("email-password").performTextReplacement("not the password")
        app.onNodeWithTag("email-add").performClick()
        waitFor("a wrong one refused", hasText(t("that is not this account's password"), substring = true))
        app.onNodeWithTag("email-password").performTextReplacement("ezra-secret-1")
        app.onNodeWithTag("email-add").performClick()
        waitFor("said so", hasText(t("{address} is on your account now.", "address" to address)))
        app.onNodeWithTag("email-$address").performScrollTo()

        app.onNode(hasContentDescription(t("Remove {address}", "address" to address))).performClick()
        waitFor("the question", hasText(t("Remove this email address?")))
        app.onNodeWithTag("email-remove").performClick()
        waitFor("said so", hasText(t("{address} was removed.", "address" to address)))
        waitFor("none left", hasText(t("No email address is on your account yet.")))
    }

    /** What the lab proxy answers about the newest mail to `address`: its status, and the mail. */
    private fun askForMail(proxy: String, address: String): Pair<Int, String?> {
        val connection = URL("$proxy/_proxy/mail?to=${URLEncoder.encode(address, "UTF-8")}").openConnection() as HttpURLConnection
        try {
            val status = connection.responseCode
            return status to (if (status == 200) connection.inputStream.bufferedReader().readText() else null)
        } finally {
            connection.disconnect()
        }
    }

    /** Whether the lab server sends mail (the lab Synapse sends none). */
    private fun sendsMail(proxy: String) = askForMail(proxy, "nobody@example.org").first != 501

    /** The newest mail the lab server sent to `address`, read out by the lab proxy, once it is there. */
    private fun mailTo(proxy: String, address: String): String {
        val started = System.currentTimeMillis()
        while (true) {
            askForMail(proxy, address).second?.let { return it }
            check(System.currentTimeMillis() - started < 20_000) { "no mail to $address" }
            Thread.sleep(200)
        }
    }

    @Test
    fun addAnAccountSwitchAndSignOutOfOne() {
        val ann = register("ann$run", "ann-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        register("cas$run", "cas-secret-1")
        val cas = peer("cas$run", "cas-secret-1")

        signIn("ann$run", "ann-secret-1")
        waitFor("ann's empty list", hasText(t("No conversations yet.")))

        // A further account: the form, with a way back, taken once.
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("add-account").performScrollTo().performClick()
        waitFor("the way back to ann", hasText(t("Back to {name}", "name" to ann)))
        app.onNodeWithTag("back-to-account").performClick()
        waitFor("ann's list again", hasText(t("No conversations yet.")))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("add-account").performScrollTo().performClick()
        waitFor("the form", hasTestTag("server"))
        signIn("ben$run", "ben-secret-1")
        waitFor("ben's empty list", hasText(t("No conversations yet.")))
        assertEquals(listOf(ann, ben), account.accounts.value)
        assertEquals(ben, (account.stage.value as Stage.SignedIn).client.userId())

        // Both hear from the server: what arrived for the one that was not on screen is
        // there when it is put on screen.
        runBlocking { cas.createRoom("For Ann", listOf(ann), false, null) }
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        waitFor("ann among the accounts", hasText(ann))
        app.onNodeWithTag("switch-account").performScrollTo().performClick()
        waitFor("ann's invitation", hasText(t("Invitation from {name}", "name" to "cas$run")))
        assertEquals(ann, (account.stage.value as Stage.SignedIn).client.userId())

        // A new start of the window comes back as the account that was on screen.
        startAgain()
        waitFor("ann's invitation after a new start", hasText(t("Invitation from {name}", "name" to "cas$run")))

        // Signed out of ann, the app is ben's, and knows nobody else.
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        signOutHere()
        waitFor("ben's list", hasText(t("No conversations yet.")))
        assertEquals(listOf(ben), account.accounts.value)
        assertTrue(account.stage.value is Stage.SignedIn)
    }
}
