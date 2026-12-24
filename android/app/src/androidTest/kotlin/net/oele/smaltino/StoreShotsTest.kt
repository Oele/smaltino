package net.oele.smaltino

import android.content.Context
import android.os.ParcelFileDescriptor
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import org.junit.After
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The app's screenshots for Google Play and the website (scripts/store-shots/README.md): Maya's
 * account in the demo world of crates/smaltino-core/examples/store_shots.rs, in light and dark.
 * Runs only from scripts/store-shots/android.sh, which makes the world and passes it on
 * (`-e storeShotsUser`, `storeShotsPassword`, `storeShotsKey`), sets the status bar and size
 * of the screen, and fetches the pictures (`/sdcard/Download/smaltino-store-shots/`).
 *
 * The device signs in and is verified with the recovery key before anything is said: the world
 * is said only to verified devices, so that no message carries the shield of a key from the
 * backup. The script says when everything is said with a file on the device.
 */
@RunWith(AndroidJUnit4::class)
class StoreShotsTest : AppTest() {
    private val arguments = InstrumentationRegistry.getArguments()
    private val user = arguments.getString("storeShotsUser")
    private val password = arguments.getString("storeShotsPassword").orEmpty()
    private val key = arguments.getString("storeShotsKey").orEmpty()

    /** As it was: the look, and notifications not yet asked about (kept for the app, not the account). */
    @After
    fun asItWas() {
        instrumentation.runOnMainSync { Appearance.choose(instrumentation.targetContext, Brightness.SYSTEM) }
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit().remove("notify").apply()
    }

    /** Runs `command` as the shell of the device, and gives what it said. */
    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
            .use { it.readBytes().decodeToString() }

    /** The screen in light and dark, as `NAME-light.png` and `NAME-dark.png`. */
    private fun both(name: String) {
        shell("mkdir -p $FOLDER")
        for ((brightness, look) in listOf(Brightness.LIGHT to "light", Brightness.DARK to "dark")) {
            instrumentation.runOnMainSync { Appearance.choose(instrumentation.targetContext, brightness) }
            app.waitForIdle()
            // (The pictures in it load, and the colours come over.)
            Thread.sleep(1500)
            app.waitForIdle()
            shell("screencap -p $FOLDER/$name-$look.png")
        }
        instrumentation.runOnMainSync { Appearance.choose(instrumentation.targetContext, Brightness.LIGHT) }
        app.waitForIdle()
    }

    /**
     * Waits up to `minutes` for what [condition] says, looking every two seconds. If it never
     * comes: the screen as it was then, as `failed.png` among the pictures, and the words on it
     * in the failure.
     */
    private fun waitLong(what: String, minutes: Int, condition: () -> Boolean) {
        val until = System.currentTimeMillis() + minutes * 60_000L
        while (!condition()) {
            if (System.currentTimeMillis() > until) {
                shell("screencap -p $FOLDER/failed.png")
                val words = app.onAllNodes(hasText("", substring = true), useUnmergedTree = true).fetchSemanticsNodes()
                    .flatMap { it.config.getOrElseNullable(SemanticsProperties.Text) { null }.orEmpty() }
                    .joinToString(" | ")
                throw AssertionError("timed out waiting for $what; on the screen: $words")
            }
            Thread.sleep(2000)
        }
    }

    private fun shown(matcher: androidx.compose.ui.test.SemanticsMatcher) =
        app.onAllNodes(matcher, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun storeShots() {
        assumeTrue("made by scripts/store-shots/android.sh", user != null)
        instrumentation.runOnMainSync { Appearance.choose(instrumentation.targetContext, Brightness.LIGHT) }

        // The sign-in form, as it first comes.
        app.waitForIdle()
        Thread.sleep(1000)
        both("04-sign-in")

        // Signed in, and let in with the recovery key: the account's security, verified.
        signInAnotherDevice(user!!, password)
        waitFor("word that this device is not verified", hasText(t("Confirm it is you to read your message history on this device.")))
        app.onNodeWithText(t("Verify")).performClick()
        waitFor("the field for the key", hasTestTag("recovery-key-entry"))
        app.onNodeWithTag("recovery-key-entry").performTextReplacement(key)
        app.onNodeWithText(t("Verify this device")).performScrollTo().performClick()
        waitFor("this device verified", hasText(t("This device is verified.").removeSuffix("."), substring = true))
        closeKeyboard()
        both("05-security")
        back()
        waitFor("the list of rooms", hasText("Weekend in Lisbon"))

        // Everything said (the script leaves a file on the device), and come.
        waitLong("the world to be said", 20) { shell("ls /data/local/tmp/store-shots-said 2>/dev/null").isNotBlank() }
        // (The list keeps the row that was at its top in view as rooms move up above it: scrolled
        // back to the top. And notifications not asked about: the question would stand above it.)
        waitLong("the voice message in the list", 5) {
            if (shown(hasTestTag("notify-offer"))) app.onNodeWithText(t("Not now")).performClick()
            app.onNodeWithTag("conversation-list").performScrollToIndex(0)
            shown(hasText(t("Voice message"), substring = true)) && !shown(hasTestTag("notify-offer"))
        }
        Thread.sleep(6000)
        app.waitForIdle()
        both("01-room-list")

        // The group in Lisbon.
        app.onNodeWithText("Weekend in Lisbon").performClick()
        waitFor("the newest picture", hasText("Our street, by the way", substring = true))
        Thread.sleep(3000)
        both("02-conversation")
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // The book club's thread, opened from under its message.
        waitFor("the list of rooms", hasText("Book club"))
        app.onNodeWithText("Book club").performClick()
        waitFor("the newest message", hasText("Perfect, see you all there!", substring = true))
        val fourReplies = t("{n} replies", "n" to 4)
        app.onNodeWithTag("messages").performScrollToNode(hasText(fourReplies, substring = true))
        app.onAllNodes(hasText(fourReplies, substring = true) and hasAnyAncestor(hasTestTag("thread-under")), useUnmergedTree = true)
            .onFirst().performClick()
        waitFor("the thread", hasText("No spoilers please", substring = true))
        Thread.sleep(2000)
        both("03-thread")
        back()
    }

    private fun closeKeyboard() {
        androidx.test.espresso.Espresso.closeSoftKeyboard()
        app.waitForIdle()
    }

    private companion object {
        /** Where the pictures go, for the script to fetch. */
        const val FOLDER = "/sdcard/Download/smaltino-store-shots"
    }
}
