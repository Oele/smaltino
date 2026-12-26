package net.oele.smaltino

import android.content.Context
import android.os.Build
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import net.oele.smaltino.ui.SettingsPage
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** The lock over the whole app: a code of its own, asked before anything of the app shows. */
@RunWith(AndroidJUnit4::class)
class AppLockTest : AppTest() {
    private val deviceClocks = AppLock.clocks

    // Whatever happened, the next test finds the app without a lock, on Android's clocks.
    @After
    fun lockGone() {
        AppLock.clocks = deviceClocks
        AppLock.clear(instrumentation.targetContext)
    }

    /** Clocks that a test moves: a restart of the device is one more start, with the clock since the start back near nothing. */
    private class Clocks(var sinceStart: Long, var wall: Long, var start: Int) : AppLock.Clocks {
        override fun sinceStart() = sinceStart
        override fun wall() = wall
        override fun start(context: Context) = start
    }

    @Test
    fun aCodeLocksTheAppAndOpensIt() {
        register("lou$run", "lou-secret-1")
        signIn("lou$run", "lou-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        openSettings(SettingsPage.SECURITY)
        waitFor("the lock's switch", hasTestTag("app-lock-on"))
        app.onNodeWithTag("app-lock-on").performScrollTo().performClick()
        // The code twice; two that differ lead back to the first.
        app.onNodeWithTag("lock-new-code").performTextReplacement("1234")
        app.onNodeWithTag("lock-next").performClick()
        app.onNodeWithTag("lock-new-code-again").performTextReplacement("1243")
        app.onNodeWithTag("lock-next").performClick()
        waitFor("told they differed", hasText(t("The two were not the same: choose it again.")))
        app.onNodeWithTag("lock-new-code").performTextReplacement("1234")
        app.onNodeWithTag("lock-next").performClick()
        app.onNodeWithTag("lock-new-code-again").performTextReplacement("1234")
        app.onNodeWithTag("lock-next").performClick()
        waitUntil("the lock on") { AppLock.on }
        shot("app-lock-setting")

        // Away long enough: locked, and nothing of the app shows.
        AppLock.lockNow()
        waitFor("the lock screen", hasTestTag("app-locked"))
        assertTrue("the app hidden", app.onAllNodes(hasTestTag("me")).fetchSemanticsNodes().isEmpty())
        shot("app-locked")
        app.onNodeWithTag("lock-code").performTextReplacement("9999")
        waitFor("a wrong code refused", hasText(t("That is not the code. {n} more tries before a wait.", "n" to 4)))
        app.onNodeWithTag("lock-code").performTextReplacement("1234")
        waitUntil("open again") { app.onAllNodes(hasTestTag("app-locked")).fetchSemanticsNodes().isEmpty() }

        // Taken away again, after the code.
        waitFor("the lock's switch, on", hasTestTag("app-lock-off"))
        app.onNodeWithTag("app-lock-off").performScrollTo().performClick()
        app.onNodeWithTag("lock-remove-code").performTextReplacement("4321")
        app.onNodeWithTag("lock-remove").performClick()
        waitFor("a wrong code refused", hasText(t("That is not the code.")))
        app.onNodeWithTag("lock-remove-code").performTextReplacement("1234")
        app.onNodeWithTag("lock-remove").performClick()
        waitUntil("the lock off") { !AppLock.on }
    }

    /**
     * What lies over the app in a window of its own (a sheet from below, a dialog) goes when
     * the app locks, and is back as it was once the code is given. It lay above the lock,
     * readable and touchable beside the code: Android draws such windows over the app's own,
     * and the lock is drawn inside that.
     */
    @Test
    fun nothingOfTheAppShowsAboveTheLock() {
        register("lev$run", "lev-secret-1")
        signIn("lev$run", "lev-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        AppLock.set(instrumentation.targetContext, "1234")

        // A sheet: the "+" of the room list.
        app.onNodeWithTag("new").performClick()
        waitFor("the sheet of the +", hasTestTag("start-person"))
        AppLock.lockNow()
        waitFor("the lock screen", hasTestTag("app-locked"))
        waitUntil("the sheet gone under the lock") { app.onAllNodes(hasTestTag("start-person")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("lock-code").performTextReplacement("1234")
        waitFor("the sheet back, once open", hasTestTag("start-person"))
        back()
        waitUntil("the sheet closed") { app.onAllNodes(hasTestTag("start-person")).fetchSemanticsNodes().isEmpty() }

        // A dialog: one's own name, being changed.
        openSettings(SettingsPage.ACCOUNT)
        waitFor("the offer to change the name", hasText(t("Change name")))
        app.onNodeWithText(t("Change name")).performClick()
        waitFor("the field for the name", hasTestTag("own-name"))
        AppLock.lockNow()
        waitFor("the lock screen", hasTestTag("app-locked"))
        waitUntil("the dialog gone under the lock") { app.onAllNodes(hasTestTag("own-name")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("lock-code").performTextReplacement("1234")
        waitFor("the dialog back, once open", hasTestTag("own-name"))
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the dialog closed") { app.onAllNodes(hasTestTag("own-name")).fetchSemanticsNodes().isEmpty() }

        // A whole page in a window of its own.
        openSettings(SettingsPage.ABOUT)
        app.onNodeWithTag("about-licences").performScrollTo().performClick()
        waitFor("the licences", hasTestTag("licences-page"))
        AppLock.lockNow()
        waitFor("the lock screen", hasTestTag("app-locked"))
        waitUntil("the page gone under the lock") { app.onAllNodes(hasTestTag("licences-page")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("lock-code").performTextReplacement("1234")
        waitFor("the page back, once open", hasTestTag("licences-page"))
    }

    /**
     * A wait after too many wrong codes is not ended by starting the device again. It was
     * counted on the clock since the device started, which a restart sets back to nothing:
     * one more try for every restart.
     */
    @Test
    fun aWrongCodeWaitOutlastsARestart() {
        val context = instrumentation.targetContext
        // Two days since the device started.
        val clocks = Clocks(sinceStart = 2 * 24 * 3600_000L, wall = 1_800_000_000_000L, start = 7)
        AppLock.clocks = clocks
        AppLock.set(context, "1234")
        AppLock.lockNow()
        repeat(4) { assertTrue("wrong, and more tries left", AppLock.tryCode(context, "0000") is AppLock.Tried.Wrong) }
        assertEquals("the fifth wrong one: a wait", AppLock.Tried.Wait(30), AppLock.tryCode(context, "0000"))
        // Twenty seconds on, the device started again.
        clocks.start = 8
        clocks.sinceStart = 15_000L
        clocks.wall += 20_000L
        val tried = AppLock.tryCode(context, "1234")
        assertTrue("still waiting after a restart, not opened: $tried", tried is AppLock.Tried.Wait && tried.seconds in 1L..10L)
        assertTrue("still locked", AppLock.locked.value)
        // Once the wait is over, the right code opens it.
        clocks.wall += 11_000L
        clocks.sinceStart += 11_000L
        assertEquals("open after the wait", AppLock.Tried.Right, AppLock.tryCode(context, "1234"))
    }

    /**
     * With a lock, the app's window is kept out of the pictures of the recent apps: from
     * Android 13 on by asking Android to take none, before that by a secure window (the only
     * way there is there; it keeps screenshots of the app out too). Android 12 and older
     * showed the conversation that was open among the recent apps, lock or not.
     */
    @Test
    fun theRecentAppsShowNothingOfALockedApp() {
        val context = instrumentation.targetContext
        assertEquals("no lock, nothing hidden", AppLock.Hidden.NOT, AppLock.hiding(Build.VERSION_CODES.S_V2))
        AppLock.set(context, "1234")
        assertEquals("Android 12L: a secure window", AppLock.Hidden.SECURE, AppLock.hiding(Build.VERSION_CODES.S_V2))
        assertEquals("Android 7: a secure window", AppLock.Hidden.SECURE, AppLock.hiding(Build.VERSION_CODES.N))
        assertEquals("Android 13: no picture", AppLock.Hidden.NO_PICTURE, AppLock.hiding(Build.VERSION_CODES.TIRAMISU))
        // This device's window, as the lock has it for its version.
        waitUntil("the window as the lock has it") {
            val secure = app.activity.window.attributes.flags and android.view.WindowManager.LayoutParams.FLAG_SECURE != 0
            secure == (AppLock.hiding(Build.VERSION.SDK_INT) == AppLock.Hidden.SECURE)
        }
    }
}
