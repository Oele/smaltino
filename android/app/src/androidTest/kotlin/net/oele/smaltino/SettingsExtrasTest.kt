package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.net.URLEncoder
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.DeviceTrust
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Settings that Element X has and Smaltino gained with them, as the web's settings.spec.ts and
 * iOS's SettingsExtrasTests have them: an eye on every secret field, the typing notifications
 * kept to oneself, the people one ignores (each to be let go again), and under About the
 * privacy policy and the open-source licences.
 */
@RunWith(AndroidJUnit4::class)
class SettingsExtrasTest : AppTest() {
    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password").put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    private fun accountData(userId: String, token: String, type: String): JSONObject =
        JSONObject(send("GET", "/_matrix/client/v3/user/${path(userId)}/account_data/$type", JSONObject(), token))

    // Compose can keep the Password flag while the eye is open. Check what it actually
    // lays out, including the masking dots before and after each reveal.
    private fun checkSecret(tag: String, typed: String, hidden: Boolean) {
        val field = app.onNodeWithTag(tag).fetchSemanticsNode().config
        val expected = if (hidden) "•".repeat(typed.length) else typed
        if (hidden) {
            assertTrue("$tag marked as a password", SemanticsProperties.Password in field)
            assertTrue("$tag masked for accessibility", field[SemanticsProperties.EditableText].text == expected)
        }
        val laid = mutableListOf<TextLayoutResult>()
        field[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        assertTrue("$tag drawn ${if (hidden) "as dots" else "as typed"}", laid.first().layoutInput.text.text == expected)
    }

    private fun none(tag: String) = app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty()

    /** The password at signing in, and the recovery key a second device asks for: hidden until their eye shows them. */
    @Test
    fun aSecretIsHiddenUntilItsEyeShowsIt() {
        val name = "eye$run"
        register(name, "eye-secret-1")
        // A first device that vouches for itself, and makes the recovery key.
        val first = peer(name, "eye-secret-1")
        val seen = AtomicReference<Security?>(null)
        kept += first.subscribeSecurity(
            object : SecurityListener {
                override fun onChange(security: Security) = seen.set(security)
            },
        )
        waitUntil("the first device to vouch for itself") { seen.get()?.device == DeviceTrust.VERIFIED }
        val key = runBlocking { first.newRecoveryKey() }
        waitUntil("recovery to be set up") { seen.get()?.recovery == RecoveryStatus.ENABLED }

        app.onNodeWithTag("server").performTextReplacement(lab)
        app.onNodeWithTag("username").performTextReplacement(name)
        app.onNodeWithTag("password").performTextReplacement("eye-secret-1")
        checkSecret("password", "eye-secret-1", hidden = true)
        app.onNodeWithContentDescription(t("Show password")).performClick()
        waitFor("the eye that hides it again", hasContentDescription(t("Hide password")))
        checkSecret("password", "eye-secret-1", hidden = false)
        app.onNodeWithContentDescription(t("Hide password")).performClick()
        waitFor("the eye that shows it", hasContentDescription(t("Show password")))
        checkSecret("password", "eye-secret-1", hidden = true)
        app.onNodeWithText(t("Sign in")).performClick()

        waitFor("word that this device is not verified", hasText(t("Confirm it is you to read your message history on this device.")))
        app.onNodeWithText(t("Verify")).performClick()
        waitFor("the field for the recovery key", hasTestTag("recovery-key-entry"))
        app.onNodeWithTag("recovery-key-entry").performTextReplacement(key)
        checkSecret("recovery-key-entry", key, hidden = true)
        app.onNodeWithContentDescription(t("Show recovery key")).performClick()
        waitFor("the eye that hides the key again", hasContentDescription(t("Hide recovery key")))
        checkSecret("recovery-key-entry", key, hidden = false)
        app.onNodeWithContentDescription(t("Hide recovery key")).performClick()
        waitFor("the eye that shows the key", hasContentDescription(t("Show recovery key")))
        checkSecret("recovery-key-entry", key, hidden = true)
        app.onNodeWithText(t("Verify this device")).performScrollTo().performClick()
        waitFor("this device verified", hasText(t("This device is verified.").removeSuffix("."), substring = true))
    }

    /** What the peers are told, for as long as the test runs. */
    private val kept = mutableListOf<Subscription>()

    /** Off, the other sees nothing however much is typed; kept with the account, and so after a new start too. */
    @Test
    fun typingKeptToOneselfIsNotSent() {
        val ann = register("tyann$run", "tyann-secret-1")
        register("tyben$run", "tyben-secret-1")
        val ben = peer("tyben$run", "tyben-secret-1")
        signIn("tyann$run", "tyann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { ben.createRoom("Quiet keys", listOf(ann), false, null) }
        val typing = AtomicReference<List<Person>>(emptyList())
        kept += ben.subscribeTyping(
            room,
            object : TypingListener {
                override fun onUpdate(people: List<Person>) = typing.set(people)
            },
        )
        waitFor("the invitation", hasText("Quiet keys"))
        app.onNodeWithText("Quiet keys").performClick()
        waitFor("the offer to join", hasText(t("Accept")))
        app.onNodeWithText(t("Accept")).performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // On at first: Ben sees Ann typing.
        app.onNodeWithTag("composer").performTextInput("hel")
        waitUntil("ben to see ann typing") { typing.get().any { it.userId == ann } }
        app.onNodeWithTag("composer").performTextReplacement("")
        waitUntil("ann no longer typing") { typing.get().isEmpty() }

        // Off: nothing reaches him.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        waitFor("the typing switch, on", hasTestTag("typing-notices-off"))
        app.onNodeWithTag("typing-notices-off").performScrollTo()
        waitFor("what it means, on", hasText(t("On: others in a room see when you are typing.")))
        app.onNodeWithTag("typing-notices-off").performClick()
        waitFor("the typing switch, off", hasTestTag("typing-notices-on"))
        waitFor("what it means, off", hasText(t("Off: others do not see when you are typing. You still see when they are.")))
        val token = token("tyann$run", "tyann-secret-1")
        waitUntil("the choice kept with the account") {
            runCatching { !accountData(ann, token, "net.oele.smaltino.privacy").getBoolean("typing_notices") }.getOrDefault(false)
        }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        app.onNodeWithText("Quiet keys").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        for (letter in "hello") {
            app.onNodeWithTag("composer").performTextInput(letter.toString())
            Thread.sleep(400)
        }
        Thread.sleep(2500)
        assertTrue("typing was sent while kept to oneself: ${typing.get()}", typing.get().isEmpty())
        app.onNodeWithTag("composer").performTextReplacement("")

        // After a new start, still off.
        startAgain()
        waitFor("the reopened conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the rooms", hasTestTag("me"))
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        waitFor("the typing switch, still off", hasTestTag("typing-notices-on"))
    }

    /** Ignored from another device, by name and by Matrix ID; each let go here, and so at the server. */
    @Test
    fun theIgnoredPeopleAreListedAndLetGo() {
        val ida = register("igida$run", "igida-secret-1")
        // An unregistered ID has no profile, even on a server that assigns a default display name.
        val ben = ida.replaceFirst("@igida", "@igben")
        val carl = register("igcarl$run", "igcarl-secret-1")
        send("PUT", "/_matrix/client/v3/profile/${path(carl)}/displayname", JSONObject().put("displayname", "Zeno Kiln"), token("igcarl$run", "igcarl-secret-1"))
        val token = token("igida$run", "igida-secret-1")
        send(
            "PUT",
            "/_matrix/client/v3/user/${path(ida)}/account_data/m.ignored_user_list",
            JSONObject().put("ignored_users", JSONObject().put(ben, JSONObject()).put(carl, JSONObject())),
            token,
        )
        signIn("igida$run", "igida-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        waitFor("the way to the ignored", hasTestTag("ignored-people"))
        app.onNodeWithTag("ignored-people").performScrollTo().performClick()
        waitFor("the page", hasTestTag("ignored-page"))
        waitFor("what it means", hasText(t("You do not see what the people you ignore write, and they cannot invite you. They are not told.")))
        waitFor("ben, by his Matrix ID", hasTestTag("ignored $ben") and hasText(ben))
        waitFor("carl, by his name over his ID", hasTestTag("ignored $carl") and hasText("Zeno Kiln") and hasText(carl))
        // In the order of their names.
        val top = { tag: String -> app.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot.top }
        assertTrue("ben (igben…) above Zeno Kiln", top("ignored $ben") < top("ignored $carl"))
        shot("ignored-people")

        app.onNodeWithContentDescription(t("Stop ignoring {name}", "name" to ben)).performClick()
        waitUntil("ben let go") { none("ignored $ben") }
        app.onNodeWithContentDescription(t("Stop ignoring {name}", "name" to "Zeno Kiln")).performClick()
        waitFor("nobody ignored", hasTestTag("ignored-none") and hasText(t("You are not ignoring anyone.")))
        waitUntil("nobody on the account's list") {
            accountData(ida, token, "m.ignored_user_list").optJSONObject("ignored_users")?.length() == 0
        }
    }

    /** Under About: the privacy policy, and the licences of what the app holds that others made. */
    @Test
    fun aboutHasThePrivacyPolicyAndTheLicences() {
        register("abo$run", "abo-secret-1")
        signIn("abo$run", "abo-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("about-privacy").performScrollTo()
        waitFor("the privacy policy", hasTestTag("about-privacy") and hasText(t("Privacy policy")) and hasText("smaltino.org/privacy"))
        app.onNodeWithTag("about-licences").performScrollTo().performClick()
        waitFor("the licences", hasTestTag("licences-page"))
        waitFor(
            "what they are",
            hasText(t("Smaltino is open source, under the Apache License 2.0. It is built with the work of others: what the app holds of it is listed here, each part with the licence it comes under. Their full texts come with the source code."), substring = true),
        )
        waitFor("the way to the source", hasTestTag("licences-source") and hasText("github.com/Oele/smaltino"))
        shot("licences")
        for ((part, licence) in listOf(
            "matrix-sdk" to "Apache-2.0",
            "com.squareup.okhttp3:okhttp" to "Apache-2.0",
            "OpenMoji (stickers)" to "CC-BY-SA-4.0",
        )) {
            app.onNodeWithTag("licences-page-list").performScrollToNode(hasTestTag("licence $part"))
            waitFor("$part with its licence", hasTestTag("licence $part") and hasText(licence, substring = true))
        }
    }
}
