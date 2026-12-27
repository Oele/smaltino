package net.oele.smaltino

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Device
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.IdentityReset
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.core.Verification
import net.oele.smaltino.ui.SettingsPage
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A new sign-in to an account that has a device already: it proves it is the same person,
 * with the account's recovery key or by comparing emoji with the other device.
 */
@RunWith(AndroidJUnit4::class)
class TrustTest : AppTest() {
    /** The account's first device, which vouches for itself: the core alone, with what it reports. */
    private class First(val client: Client) {
        val security = AtomicReference<Security?>(null)
        val verification = AtomicReference<Verification>(Verification.Idle)
        private val subscriptions = listOf(
            client.subscribeSecurity(
                object : SecurityListener {
                    override fun onChange(security: Security) = this@First.security.set(security)
                },
            ),
            client.subscribeVerification(
                object : VerificationListener {
                    override fun onChange(verification: Verification) = this@First.verification.set(verification)
                },
            ),
        )
    }

    private fun firstDevice(name: String, password: String): First {
        register(name, password)
        val first = First(peer(name, password))
        waitUntil("the first device to vouch for itself") { first.security.get()?.device == DeviceTrust.VERIFIED }
        return first
    }

    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /** That what `under` finds stands `wanted` dp under what `over` finds (each laid out by itself). */
    private fun apart(what: String, over: SemanticsMatcher, under: SemanticsMatcher, wanted: Float) {
        fun at(matcher: SemanticsMatcher) = app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().first().boundsInWindow
        val found = (at(under).top - at(over).bottom) / dp
        assertTrue("$what: $found dp apart, not $wanted", abs(found - wanted) < 1f)
    }

    /** Whether the group of devices with this tag (current, verified, unverified) holds such a node. */
    private fun inGroup(group: String, matcher: SemanticsMatcher) =
        app.onAllNodes(matcher and hasAnyAncestor(hasTestTag("devices $group"))).fetchSemanticsNodes().isNotEmpty()

    /**
     * The account's devices in three groups: this one, those the account vouches for, and the
     * others, each marked so; all that are not verified are chosen at once and signed out
     * together, with the account's password.
     */
    @Test
    fun devicesAreGroupedAndSeveralSignedOutAtOnce() {
        firstDevice("eva$run", "eva-secret-1")
        signInUnverified("eva$run", "eva-secret-1")
        // Two more sign-ins, which nothing vouches for.
        val more = List(2) { peer("eva$run", "eva-secret-1") }
        openSettings(SettingsPage.DEVICES)
        waitFor("the three groups") {
            inGroup("current", hasText(t("Not verified"))) &&
                inGroup("verified", hasText("test peer")) &&
                more.all { inGroup("unverified", hasTestTag("device ${it.deviceId()}")) }
        }
        app.onNodeWithTag("select all").performScrollTo().performClick()
        waitFor("both chosen", hasText(t("{n} devices selected", "n" to 2)))
        shot("devices")
        // The password is asked in a dialog.
        app.onNodeWithTag("sign out chosen").performScrollTo().performClick()
        waitFor("the password asked for", hasText(t("Your password, to sign these devices out")))
        app.onNodeWithTag("sign-out password").performTextReplacement("not the password")
        app.onNodeWithTag("sign out confirm").performClick()
        waitFor("the password refused", hasText(t("that is not this account's password"), substring = true))
        app.onNodeWithTag("sign-out password").performTextReplacement("eva-secret-1")
        app.onNodeWithTag("sign out confirm").performClick()
        // The two are gone; the one that vouches for itself, and this one, are left.
        waitFor("the two gone") { !inGroup("unverified", hasText("test peer")) && app.onAllNodes(hasTestTag("signing out")).fetchSemanticsNodes().isEmpty() }
        waitFor("the first still there") { inGroup("verified", hasText("test peer")) && inGroup("current", hasText(t("Not verified"))) }
    }

    /** Signs in on the app as a second device, and goes where it is told it is not verified. */
    private fun signInUnverified(name: String, password: String) {
        signInAnotherDevice(name, password)
        waitFor("word that this device is not verified", hasText(t("Confirm it is you to read your message history on this device.")))
        shotInEach("banner-verify")
        app.onNodeWithText(t("Verify")).performClick()
        waitFor("the account", hasText(t("This device is not verified yet. Until it is, it cannot read your earlier messages, and other people see a warning next to what you send from it.").substringBefore(". ") + ".", substring = true))
    }

    /** An account's first device has nothing to be confirmed with: its conversations show at once. */
    @Test
    fun aFirstDeviceNeedsNoConfirmation() {
        register("mia$run", "mia-secret-1")
        signIn("mia$run", "mia-secret-1")
        waitFor("the conversation list", hasText(t("No conversations yet.")))
        waitFor("the offer of recovery", hasText(t("If you lose this device now, your message history is lost with it.")))
        app.onAllNodesWithTag("device-check").assertCountEquals(0)
        shot("signin-first-device")
    }

    /** The recovery key confirms a new device before its conversations show, which say nothing of it any more. */
    @Test
    fun theRecoveryKeyConfirmsADeviceAsItSignsIn() {
        val first = firstDevice("lea$run", "lea-secret-1")
        val key = runBlocking { first.client.newRecoveryKey() }
        waitUntil("recovery enabled") { first.security.get()?.recovery == RecoveryStatus.ENABLED }
        runBlocking { first.client.createRoom("Kiln", emptyList(), true, null) }

        signIn("lea$run", "lea-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        app.onAllNodesWithTag("me").assertCountEquals(0)
        app.onAllNodesWithText("Kiln").assertCountEquals(0)
        app.onAllNodesWithTag("reset-identity").assertCountEquals(0)
        shotInEach("signin-device-check")
        // A key that is not the account's is refused, and the step stays.
        app.onNodeWithTag("recovery-key-entry").performTextReplacement("not a key at all")
        app.onNode(hasText(t("Verify this device")) and hasClickAction()).performScrollTo().performClick()
        waitFor("the key refused", hasText(t("that is not this account's recovery key"), substring = true))
        app.onAllNodesWithTag("me").assertCountEquals(0)
        app.onNodeWithTag("recovery-key-entry").performTextReplacement(key)
        app.onNode(hasText(t("Verify this device")) and hasClickAction()).performScrollTo().performClick()
        // It says so before it goes on.
        waitFor("word that this device is verified", hasTestTag("device-check-continue"))
        shot("signin-device-confirmed")
        app.onNodeWithTag("device-check-continue").performClick()
        waitFor("the encrypted room", hasText("Kiln"))
        app.onAllNodesWithTag("device-check").assertCountEquals(0)
        openSettings(SettingsPage.DEVICES)
        waitFor("this device verified") { inGroup("current", hasText(t("Verified"))) }
    }

    /**
     * Who cannot confirm a new device goes on without: told first what that means, and by the
     * conversations that it is still to be done, also after a start of the app.
     */
    @Test
    fun aNewDeviceCanBeConfirmedLater() {
        val first = firstDevice("liv$run", "liv-secret-1")
        val room = runBlocking { first.client.createRoom("Glazes", emptyList(), true, null) }
        signIn("liv$run", "liv-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        val client = (account.stage.value as Stage.SignedIn).client
        val rooms = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = client.subscribeRooms(object : RoomListListener {
            override fun onUpdate(list: RoomList) = rooms.set(list.rooms)
        }).kept()
        try {
            waitUntil("the encrypted room heard of") { rooms.get().any { it.id == room } }
        } finally {
            watching.cancel()
        }
        app.onAllNodesWithText("Glazes").assertCountEquals(0)
        // The account has no recovery key, and is not asked for one.
        waitFor("that there is no recovery key", hasTestTag("no-recovery-key"))
        app.onNodeWithTag("verify-with-device").assertExists()
        app.onNodeWithTag("recovery-key-entry").assertDoesNotExist()
        shotInEach("signin-device-no-key")
        // Signing out from here asks what it asks from the account.
        app.onNodeWithTag("device-check-sign-out").performScrollTo().performClick()
        waitFor("the question", hasTestTag("sign-out-question"))
        app.onNodeWithTag("sign-out-cancel").performClick()
        waitUntil("the question gone") { app.onAllNodesWithTag("sign-out-question").fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("cannot-confirm").performScrollTo().performClick()
        waitFor("what going on without means", hasText(t("Some messages may be unreadable. You can verify this device later in your account.")))
        waitFor("the choice", hasText(t("Continue without confirming")))
        shotInEach("signin-device-help")
        // Android's "back" leads back to the step, never past it.
        back()
        waitFor("the step again", hasTestTag("cannot-confirm"))
        app.onAllNodesWithText("Glazes").assertCountEquals(0)
        confirmLater()
        waitFor("the room", hasText("Glazes"))
        waitFor("what is left to do", hasText(t("Confirm it is you to read your message history on this device.")))
        startAgain()
        waitFor("the conversations after a start", hasText("Glazes"))
        openSettings(SettingsPage.DEVICES)
        waitFor("this device not verified yet") { inGroup("current", hasText(t("Not verified"))) }
    }

    /**
     * Where no recovery key and no other device is left, the step says so and lets go on; the
     * account's Security page then has starting over, and nothing that cannot work.
     */
    @Test
    fun withNothingToConfirmWithTheStepSaysSo() {
        val first = firstDevice("uno$run", "uno-secret-1")
        runBlocking { first.client.logout() }
        val useless = listOf("recovery-key-entry", "verify-with-device", "cannot-confirm")
        fun nothingUseless() = useless.forEach { app.onNodeWithTag(it).assertDoesNotExist() }
        signIn("uno$run", "uno-secret-1")
        waitFor("that nothing can confirm this device", hasTestTag("nothing-confirms"))
        nothingUseless()
        shotInEach("signin-device-nothing")
        app.onNodeWithTag("continue-unconfirmed").performScrollTo().performClick()
        waitFor("the same over the list", hasText(t("This account has no recovery key, and no other device that can confirm this one.")))
        app.onNodeWithText(t("Verify")).assertDoesNotExist()
        app.onNodeWithText(t("Start over")).performClick()
        waitFor("the same in the account", hasTestTag("nothing-confirms"))
        app.onNodeWithTag("reset-identity").assertExists()
        nothingUseless()
        shotInEach("security-nothing")
    }

    @Test
    fun theRecoveryKeyVerifiesANewSignIn() {
        val first = firstDevice("cas$run", "cas-secret-1")
        val key = runBlocking { first.client.newRecoveryKey() }
        waitUntil("recovery to be set up") { first.security.get()?.recovery == RecoveryStatus.ENABLED }

        signInUnverified("cas$run", "cas-secret-1")
        shot("unverified")
        app.onNodeWithTag("recovery-key-entry").performTextReplacement(key)
        app.onNodeWithText(t("Verify this device")).performScrollTo().performClick()
        waitFor("this device verified", hasText(t("This device is verified.").removeSuffix("."), substring = true))
        // Both devices are listed, and both are vouched for now.
        openSettings(SettingsPage.DEVICES)
        waitFor("both devices verified in the list") {
            inGroup("current", hasText(t("Verified"))) && inGroup("verified", hasText("test peer"))
        }
        shot("verified")

        signOutHere()
        waitFor("the sign-in form", hasText(t("Sign in")))
    }

    /** Signs in through the form, with an encrypted room of the account's made on this device. */
    private fun signInWithEncryptedRoom(name: String, password: String, room: String, another: Boolean = false) {
        if (another) signInAnotherDevice(name, password) else signIn(name, password)
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        runBlocking { (account.stage.value as Stage.SignedIn).client.createRoom(room, emptyList(), true, null) }
        waitFor("the room in the list", hasText(room))
    }

    /** Opens the settings and touches "Sign out", at the foot of their list. */
    private fun askToSignOut() {
        openSettings()
        app.onNodeWithTag("sign-out").performScrollTo().performClick()
    }

    /**
     * Signing out is always asked first, also where nothing can be lost: a short question with the
     * account's name. "Cancel" and "back" keep the session, "Sign out" signs out.
     */
    @Test
    fun signingOutIsAskedFirstWhereNothingCanBeLost() {
        val nell = register("nell$run", "nell-secret-1")
        signIn("nell$run", "nell-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        askToSignOut()
        waitFor("the question", hasTestTag("sign-out-question"))
        app.onNodeWithText(t("Sign out?")).assertExists()
        app.onNodeWithText(t("You are signing out of {account} on this device.", "account" to nell)).assertExists()
        themedShots("signout-nothing-lost")
        app.onNodeWithTag("sign-out-cancel").performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("sign-out-question")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("sign-out").performScrollTo().performClick()
        waitFor("the question again", hasTestTag("sign-out-question"))
        back()
        waitUntil("the question gone again") { app.onAllNodes(hasTestTag("sign-out-question")).fetchSemanticsNodes().isEmpty() }
        assertTrue(account.stage.value is Stage.SignedIn)
        app.onNodeWithTag("sign-out").performScrollTo().performClick()
        waitFor("the way out", hasTestTag("sign-out-confirm"))
        app.onNodeWithTag("sign-out-confirm").performClick()
        waitFor("the sign-in form", hasText(t("Sign in")))
        assertTrue(account.stage.value is Stage.SignedOut)
    }

    /**
     * Signing out asks first what it would cost, as on the web and iOS. The account's only
     * device without recovery: the messages are lost for good, unless recovery is set up
     * first, which leads back to the question. With a recovery key: whether the user has it,
     * which is checked in the dialog itself, a mistyped one refused. "Cancel" keeps the
     * session; "Sign out" signs out.
     */
    @Test
    fun signingOutAsksAboutTheRecoveryKey() {
        register("tove$run", "tove-secret-1")
        signInWithEncryptedRoom("tove$run", "tove-secret-1", "Kiln")
        askToSignOut()
        waitFor("the strongest warning", hasText(t("Sign out without recovery?")))
        waitFor("what it costs", hasText(t("This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again."), substring = true))
        themedShots("signout-last-device")
        app.onNodeWithTag("sign-out-set-up").performClick()
        waitFor("the way to a recovery key", hasText(t("Create recovery key")))
        app.onNodeWithText(t("Create recovery key")).performScrollTo().performClick()
        waitFor("the key", hasTestTag("recovery-key"))
        val key = app.onNodeWithTag("recovery-key").fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("").trim()
        app.onNodeWithText(t("I have saved it")).performScrollTo().performClick()

        // Back at signing out, which now asks whether the user has the key.
        waitFor("the question about the key", hasText(t("Do you have your recovery key?")))
        themedShots("signout-key-needed")
        app.onNodeWithTag("sign-out-check").performClick()
        waitFor("the field for the key", hasTestTag("sign-out-key"))
        // Exercise the eye without showing any of the account's key.
        val sample = "example key"
        val field = app.onNodeWithTag("sign-out-key")
        field.performTextReplacement(sample)
        checkSecret("sign-out-key", sample, hidden = true)
        app.onNodeWithContentDescription(t("Show recovery key")).performClick()
        waitFor("the option to hide the key", hasContentDescription(t("Hide recovery key")))
        checkSecret("sign-out-key", sample, hidden = false)
        app.onNodeWithContentDescription(t("Hide recovery key")).performClick()
        waitFor("the option to show the key", hasContentDescription(t("Show recovery key")))
        checkSecret("sign-out-key", sample, hidden = true)

        val wrong = key.dropLast(1) + if (key.endsWith("a")) "b" else "a"
        field.performTextReplacement(wrong)
        checkSecret("sign-out-key", wrong, hidden = true)
        app.onNodeWithTag("sign-out-check").performClick()
        waitFor("a mistyped key refused", hasText(t("That is not your recovery key.")))
        checkSecret("sign-out-key", wrong, hidden = true)
        themedShots("signout-key-wrong")
        field.performTextReplacement(" $key ")
        checkSecret("sign-out-key", " $key ", hidden = true)
        app.onNodeWithTag("sign-out-check").performClick()
        waitFor("the right key taken", hasText(t("That is your recovery key.")))
        assertTrue("nothing left to check", app.onAllNodes(hasTestTag("sign-out-check")).fetchSemanticsNodes().isEmpty())
        checkSecret("sign-out-key", " $key ", hidden = true)
        themedShots("signout-key-right")

        // "Cancel" keeps the session, also over a new start.
        app.onNodeWithTag("sign-out-cancel").performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("sign-out-question")).fetchSemanticsNodes().isEmpty() }
        assertTrue(account.stage.value is Stage.SignedIn)
        back()
        startAgain()
        waitFor("the room after a new start", hasText("Kiln"))
        // Asked again, "Sign out" signs out.
        askToSignOut()
        waitFor("the question about the key again", hasText(t("Do you have your recovery key?")))
        app.onNodeWithTag("sign-out-confirm").performClick()
        waitFor("the sign-in form", hasText(t("Sign in")))
        assertTrue(account.stage.value is Stage.SignedOut)
    }

    /**
     * Another device of the account left, without recovery: the lighter question. Once that
     * device is gone too, this is the only one, and signing out "anyway" signs out.
     */
    @Test
    fun signingOutWarnsWhenEncryptedMessagesWouldBeLost() {
        register("ulla$run", "ulla-secret-1")
        val other = peer("ulla$run", "ulla-secret-1")
        signInWithEncryptedRoom("ulla$run", "ulla-secret-1", "Glazes", another = true)
        askToSignOut()
        waitFor("the lighter question", hasText(t("Sign out?")))
        waitFor("where the messages stay", hasText(t("There is no recovery key, so your encrypted messages stay readable on your other devices only."), substring = true))
        themedShots("signout-other-devices")
        app.onNodeWithTag("sign-out-cancel").performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("sign-out-question")).fetchSemanticsNodes().isEmpty() }
        assertTrue(account.stage.value is Stage.SignedIn)

        // The other device signs out; once this one has heard (a sync later), it is the last.
        runBlocking { other.logout() }
        val until = System.currentTimeMillis() + TIMEOUT
        while (true) {
            app.onNodeWithTag("sign-out").performScrollTo().performClick()
            waitFor("a question", hasTestTag("sign-out-question"))
            if (app.onAllNodes(hasText(t("Sign out without recovery?"))).fetchSemanticsNodes().isNotEmpty()) break
            check(System.currentTimeMillis() < until) { "still not the only device after the other signed out" }
            app.onNodeWithTag("sign-out-cancel").performClick()
            waitUntil("the lighter question gone") { app.onAllNodes(hasTestTag("sign-out-question")).fetchSemanticsNodes().isEmpty() }
            Thread.sleep(1000)
        }
        shot("signout-last-device-left")
        // Dismissed, nothing happens.
        back()
        waitUntil("the warning gone") { app.onAllNodes(hasTestTag("sign-out-question")).fetchSemanticsNodes().isEmpty() }
        assertTrue(account.stage.value is Stage.SignedIn)
        app.onNodeWithTag("sign-out").performScrollTo().performClick()
        waitFor("the strongest warning again", hasTestTag("sign-out-anyway"))
        app.onNodeWithTag("sign-out-anyway").performClick()
        waitFor("the sign-in form", hasText(t("Sign in")))
        assertTrue(account.stage.value is Stage.SignedOut)
    }

    /**
     * With the recovery key lost and no other device at hand, the new sign-in starts over with
     * a new identity: asked once more, then the password (a wrong one refused); it comes out
     * verified, and a new recovery key is offered. The first device is vouched for no more.
     */
    @Test
    fun startingOverWithANewIdentity() {
        val first = firstDevice("nia$run", "nia-secret-1")
        runBlocking { first.client.newRecoveryKey() }
        waitUntil("recovery to be set up") { first.security.get()?.recovery == RecoveryStatus.ENABLED }

        signInUnverified("nia$run", "nia-secret-1")
        app.onNodeWithTag("reset-identity").performScrollTo().performClick()
        waitFor("what starting over means", hasText(t("Only when your recovery key is lost and no other device of yours is signed in. Encrypted messages from before stay unreadable here, and people who verified you are told that your identity changed and asked to verify you again."), substring = true))
        shotInEach("reset-asked")
        app.onNodeWithTag("reset-start").performClick()
        waitFor("the password asked for", hasTestTag("reset-password"))
        keyboardSettled()
        shotInEach("reset-password")
        // A dialog's parts 16 apart, as the web's (design step 10, Q1).
        val asked = hasText(t("Your server asks for your password to allow this."))
        apart("the words over the password", asked, hasTestTag("reset-password"), 16f)
        app.onNodeWithTag("reset-password").performTextReplacement("not the password")
        app.onNodeWithTag("reset-confirm").performClick()
        waitFor("a wrong password refused", hasText(t("that is not this account's password"), substring = true))
        apart("the password over what was wrong with it", hasTestTag("reset-password"), hasText(t("that is not this account's password"), substring = true), 16f)
        app.onNodeWithTag("reset-password").performTextReplacement("nia-secret-1")
        app.onNodeWithTag("reset-confirm").performClick()
        waitFor("a new recovery key offered", hasText(t("Create recovery key")))
        waitUntil("the first device no longer vouched for") { first.security.get()?.device == DeviceTrust.UNVERIFIED }
    }

    /**
     * The account's identity is replaced on another device: this one, confirmed before, says so
     * and on which device, over the list and after a new start. "No" leads to what to do: that
     * device signed out, which stands first, then the password, and last starting over with a new
     * identity, which is asked about first; nothing is chosen or done by itself. "Yes" leads to
     * confirming this device again, after which nothing is said any more.
     */
    @Test
    fun aConfirmedDeviceSaysThatTheIdentityWasReplaced() {
        register("oda$run", "oda-secret-1")
        signIn("oda$run", "oda-secret-1")
        waitFor("this device confirmed", hasText(t("If you lose this device now, your message history is lost with it.")))
        app.onAllNodesWithTag("identity-replaced").assertCountEquals(0)
        val other = First(peer("oda$run", "oda-secret-1"))
        waitUntil("the other device not confirmed") { other.security.get()?.device == DeviceTrust.UNVERIFIED }
        val key = runBlocking {
            if (other.client.resetIdentity() != IdentityReset.Done) other.client.confirmIdentityReset("oda-secret-1")
            other.client.newRecoveryKey()
        }
        val question = hasText(t("Was that you, on “{name}”?", "name" to "test peer"))
        waitFor("word that the identity was replaced", question)
        app.onNodeWithText(t("Your account's identity was replaced")).assertExists()
        app.onAllNodesWithText(t("Confirm it is you to read your message history on this device.")).assertCountEquals(0)
        shotInEach("identity-replaced")
        // Still so after a new start, in Android's largest text and in its usual one.
        fontScale(2f)
        try {
            startAgain()
            waitFor("the question in large text", question)
            shot("identity-replaced-large")
        } finally {
            fontScale(1f)
        }
        startAgain()
        waitFor("the question after a new start", question)

        app.onNodeWithText(t("No")).performClick()
        waitFor("what to do", hasText(t("Select “{name}” below and sign it out, with every other device that is not yours.", "name" to "test peer")))
        app.onAllNodesWithTag("reset-identity").assertCountEquals(0)
        waitFor("that device by itself") { inGroup("suspect", hasTestTag("device ${other.client.deviceId()}")) }
        assertTrue("it is among the others no more", !inGroup("unverified", hasText("test peer")) && !inGroup("verified", hasText("test peer")))
        app.onAllNodesWithTag("signing out").assertCountEquals(0)
        shotInEach("identity-replaced-no")
        app.onNodeWithTag("not-me-password").performScrollTo().performClick()
        waitFor("the password to be changed", hasText(t("Current password")))
        app.onNodeWithText(t("Cancel")).performClick()
        app.onNodeWithTag("device ${other.client.deviceId()}").performScrollTo().performClick()
        waitFor("it chosen", hasText(t("1 device selected")))
        app.onNodeWithTag("sign out chosen").performScrollTo().performClick()
        waitFor("the password asked for", hasTestTag("sign-out password"))
        app.onNodeWithTag("sign-out password").performTextReplacement("oda-secret-1")
        app.onNodeWithTag("sign out confirm").performClick()
        waitFor("word that it is signed out", hasText(t("“{name}” is signed out. Sign out every other device that is not yours as well.", "name" to "test peer")))
        waitFor("the last step", hasText(t("Then start over with a new identity.")))
        app.onNodeWithTag("not-me-start-over").performScrollTo().performClick()
        waitFor("what starting over means here", hasText(t("Do this once nobody else is signed in to your account. Your other devices then have to be verified again, and people who verified you are told that your identity changed and asked to verify you again.")))
        app.onNodeWithTag("reset-start").assertExists()
        shotInEach("identity-replaced-start-over")
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("the Security page under it", hasTestTag("replaced-note"))

        // (Still asked: signing it out settles nothing by itself.)
        leaveSettings()
        waitFor("the question once more", question)
        app.onNodeWithText(t("Yes")).performClick()
        waitFor("what happened, in full", hasTestTag("replaced-note"))
        shotInEach("identity-replaced-yes")
        app.onNodeWithTag("recovery-key-entry").performScrollTo().performTextReplacement(key)
        app.onNodeWithText(t("Verify this device")).performScrollTo().performClick()
        waitFor("this device confirmed again", hasText(t("This device is verified.").removeSuffix("."), substring = true))
        back()
        waitUntil("nothing said any more") { app.onAllNodesWithTag("identity-replaced").fetchSemanticsNodes().isEmpty() }
    }

    /** A device that is verified offers to verify the new one, which takes that in the step after signing in. */
    @Test
    fun aNewDeviceCanAcceptAnOfferToVerify() {
        val first = firstDevice("luz$run", "luz-secret-1")
        signIn("luz$run", "luz-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        val id = (account.stage.value as Stage.SignedIn).client.deviceId()
        val seen = AtomicReference<List<Device>>(emptyList())
        val watching = first.client.subscribeDevices(object : DevicesListener {
            override fun onUpdate(devices: List<Device>) = seen.set(devices)
        }).kept()
        try {
            waitUntil("the new device at the first one") { seen.get().any { it.id == id && it.trust == DeviceTrust.UNVERIFIED } }
            runBlocking { first.client.requestVerificationOf(id) }
            waitFor("the offer from the first device", hasText(first.client.deviceId(), substring = true))
            app.onAllNodesWithTag("me").assertCountEquals(0)
            shot("signin-device-offer")
            app.onNodeWithText(t("Accept")).performScrollTo().performClick()
            toTheEmoji()
            waitUntil("the emoji at the first device") { first.verification.get() is Verification.Comparing }
            val theirs = (first.verification.get() as Verification.Comparing).emoji
            assertTrue("seven emoji", theirs.size == 7)
            for ((description, times) in theirs.groupingBy { it.description }.eachCount()) {
                app.onAllNodesWithText(description).assertCountEquals(times)
            }
            runBlocking { first.client.confirmVerification() }
            app.onNodeWithText(t("They match")).performScrollTo().performClick()
            waitFor("the outcome", hasText(t("Done: the two devices have verified each other.")))
            app.onNodeWithText(t("Continue")).performScrollTo().performClick()
            waitFor("the conversation list", hasText(t("No conversations yet.")))
            waitUntil("the new device vouched for") { seen.get().any { it.id == id && it.trust == DeviceTrust.VERIFIED } }
        } finally {
            watching.cancel()
        }
    }

    @Test
    fun comparingEmojiWithAnotherDeviceVerifiesANewSignIn() {
        val first = firstDevice("dee$run", "dee-secret-1")

        signIn("dee$run", "dee-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        app.onNodeWithText(t("Verify with another device")).performScrollTo().performClick()
        waitFor("word to accept on the other device", hasText(t("Open Smaltino, Element or another Matrix app on a device where you are signed in and verified, and accept the request that appears there."), substring = true))

        // The first device is asked, and accepts.
        waitUntil("the request at the first device") { first.verification.get() is Verification.Requested }
        runBlocking { first.client.acceptVerification() }
        toTheEmoji()

        // Both show the same emoji.
        waitFor("the emoji", hasText(t("Do both devices show these, in the same order?")))
        waitUntil("the emoji at the first device") { first.verification.get() is Verification.Comparing }
        val theirs = (first.verification.get() as Verification.Comparing).emoji
        check(theirs.size == 7) { "seven emoji expected, got $theirs" }
        // The same seven, of which one may come twice.
        for ((description, times) in theirs.groupingBy { it.description }.eachCount()) {
            app.onAllNodesWithText(description).assertCountEquals(times)
        }
        shotInEach("emoji")
        // Each emoji over its word, four to a line and as far from one another as the next, 12
        // apart down, as on iOS and the web: each one's place is that of its two lines, the
        // emoji and the word, in the middle of what a quarter of the line gives it. (Fewer to a
        // line, and wider, where a word needs more.)
        val lines = app.onAllNodes(
            hasAnyAncestor(hasTestTag("emoji")) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text),
            useUnmergedTree = true,
        ).fetchSemanticsNodes().map { it.boundsInWindow }
        check(lines.size == 14) { "seven emoji over seven words expected, found ${lines.size} lines" }
        val each = lines.chunked(2) { (emoji, word) -> Rect(minOf(emoji.left, word.left), emoji.top, maxOf(emoji.right, word.right), word.bottom) }
        val rows = each.groupBy { (it.top / dp).roundToInt() }.toSortedMap().values.map { row -> row.sortedBy { it.left } }
        val quarter = app.onNodeWithTag("emoji").fetchSemanticsNode().size.width / 4f
        assertTrue("${rows.map { it.size }} to a line, not four at the most", rows.size >= 2 && rows.all { it.size <= 4 })
        val narrow = each.all { it.width <= quarter }
        for (row in rows.takeIf { narrow }.orEmpty()) {
            for ((one, next) in row.zipWithNext()) {
                val across = (next.center.x - one.center.x) / dp
                assertTrue("emoji $across dp from the next, not ${quarter / dp}", abs(across - quarter / dp) < 1.5f)
            }
        }
        for ((one, next) in rows.zipWithNext()) {
            val down = (next.minOf { it.top } - one.maxOf { it.bottom }) / dp
            assertTrue("emoji $down dp apart down, not 12", abs(down - 12f) < 1f)
        }

        app.onNodeWithText(t("They match")).performScrollTo().performClick()
        runBlocking { first.client.confirmVerification() }
        waitFor("the outcome", hasText(t("Done: the two devices have verified each other.")))
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()
        waitFor("the conversations", hasTestTag("me"))
        // Vouched for now, as its line among the devices says. The account has no recovery
        // key, so what the screen offers next is to make one.
        openSettings(SettingsPage.DEVICES)
        waitFor("this device verified") { inGroup("current", hasText(t("Verified"))) }
        openSettings(SettingsPage.SECURITY)
        waitFor("the offer of a recovery key", hasText(t("Create recovery key")))
    }

    /**
     * Two people verify each other. The one in the app asks, from the other's details in a
     * room they share; the request travels in a conversation between the two, which the
     * other finds, joins and looks at.
     */
    @Test
    fun askingAnotherPersonToVerify() {
        val ida = register("ida$run", "ida-secret-1")
        val jan = firstDevice("jan$run", "jan-secret-1")
        val atJan = AtomicReference<List<RoomSummary>>(emptyList())
        val watching = jan.client.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = atJan.set(list.rooms)
            },
        ).kept()
        signIn("ida$run", "ida-secret-1")
        // An account's first device vouches for itself; what it lacks is a recovery key.
        waitFor("this device vouching for itself", hasText(t("If you lose this device now, your message history is lost with it.")))
        shotInEach("banner-recovery")

        runBlocking { jan.client.createRoom("Kiln", listOf(ida), true, null) }
        waitFor("the invitation in the list", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // Asked from the other's details, among the room's people: its name leads to the
        // room's info, and the people are a page of it.
        app.onNode(hasText("Kiln")).performClick()
        waitFor("the room's info", hasTestTag("people-row"))
        app.onNodeWithTag("people-row").performClick()
        waitFor("jan among the people", hasText("jan$run"))
        app.onNode(hasText("jan$run")).performClick()
        waitFor("the offer to verify", hasText(t("Verify")))
        app.onNodeWithText(t("Verify")).performClick()
        waitFor("word that jan is asked", hasText(t("Waiting for {name} to accept. The request shows in their Matrix app, in the conversation with you.", "name" to "jan$run"), substring = true))
        // Under a title that names jan, with jan's Matrix ID.
        waitFor("the title naming jan", hasText(t("Verify {name}", "name" to "jan$run")))
        waitFor("jan's Matrix ID", hasTestTag("verifying-id") and hasText("@jan$run:", substring = true))

        // Jan finds the conversation the request came in, joins it and looks at it.
        waitUntil("the invitation to talk, at jan") { atJan.get().any { it.isDirect && it.membership == Membership.INVITED } }
        val talk = atJan.get().first { it.isDirect && it.membership == Membership.INVITED }.id
        val looking = runBlocking {
            jan.client.joinRoom(talk)
            jan.client.openTimeline(
                talk,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()
        waitUntil("the request at jan") { jan.verification.get() is Verification.Requested }
        runBlocking { jan.client.acceptVerification() }
        toTheEmoji()

        // Both see the same emoji, and say so.
        waitFor("the emoji", hasText(t("Do you and {name} see these, in the same order? Compare over a call, or in person.", "name" to "jan$run"), substring = true))
        waitUntil("the emoji at jan") { jan.verification.get() is Verification.Comparing }
        val theirs = (jan.verification.get() as Verification.Comparing).emoji
        for ((description, times) in theirs.groupingBy { it.description }.eachCount()) {
            app.onAllNodesWithText(description).assertCountEquals(times)
        }
        app.onNodeWithText(t("They match")).performScrollTo().performClick()
        runBlocking { jan.client.confirmVerification() }
        waitFor("the outcome", hasText(t("Done: you and {name} have verified each other.", "name" to "jan$run")))
        shot("person-verified")
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()

        // Back in the room by itself; its details say that jan is verified.
        waitFor("the conversation", hasTestTag("composer"))
        app.onNode(hasText("Kiln")).performClick()
        waitFor("the room's info", hasTestTag("people-row"))
        app.onNodeWithTag("people-row").performClick()
        waitFor("jan, verified", hasText("jan$run") and hasText(t("Verified"), substring = true))
        looking.close()
        watching.cancel()
    }

    private fun waitFor(what: String, condition: () -> Boolean) = waitUntil(what, condition)

    /**
     * A message from a device its owner never verified carries a shield beside its time,
     * and its sheet says why; one from a verified device has none. Someone in the room who
     * starts over with a new identity is told of above the box, until the user takes note.
     */
    @Test
    fun shieldsAndAnIdentityThatChanged() {
        val vera = register("vera$run", "vera-secret-1")
        register("wout$run", "wout-secret-1")
        val wout = peer("wout$run", "wout-secret-1")
        signIn("vera$run", "vera-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { wout.createRoom("Glazes", listOf(vera), true, null) }
        waitFor("the invitation", hasText("Glazes"))
        app.onNodeWithText("Glazes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        // Vera speaks first, which has her look up Wout's devices.
        app.onNodeWithTag("composer").performTextReplacement("the kiln is hot")
        send()
        val timelineOf = { client: Client ->
            runBlocking {
                client.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) {}
                    },
                )
            }
        }
        runBlocking { timelineOf(wout).sendText("the glaze is ready") }
        waitFor("wout's message", hasText("the glaze is ready"))

        // A second device of Wout's, which he never verifies.
        val second = peer("wout$run", "wout-secret-1")
        // (Once its first sync has brought the room.)
        var seconds: Timeline? = null
        waitUntil("the room on the second device") {
            seconds = runCatching { timelineOf(second) }.getOrNull()
            seconds != null
        }
        runBlocking { seconds!!.sendText("from the new phone") }
        waitFor("the shield", hasContentDescription(t("Sent from a device its owner has not verified.")))
        app.onAllNodesWithTag("shield", useUnmergedTree = true).assertCountEquals(1)
        shot("shield")
        app.onNode(hasText("from the new phone")).performTouchInput { longClick() }
        waitFor("why, in the message's sheet", hasTestTag("shield-why"))
        waitFor("what it means", hasText(t("It may not be from who it says. If it matters, ask them some other way."), substring = true))
        shot("shield-why")
        back()
        waitUntil("the sheet gone") { app.onAllNodesWithTag("shield-why").fetchSemanticsNodes().isEmpty() }

        // That device starts over with a new identity: Vera is told, and takes note of it.
        runBlocking {
            if (second.resetIdentity() == IdentityReset.Password) second.confirmIdentityReset("wout-secret-1")
        }
        waitFor("the notice", hasText(t("{name}'s identity has changed.", "name" to "wout$run"), substring = true))
        shot("identity-notice")
        shotInEach("banner-identity")
        app.onNodeWithTag("identity-settle").performClick()
        waitUntil("the notice gone") { app.onAllNodesWithTag("identity-notice").fetchSemanticsNodes().isEmpty() }
    }
}
