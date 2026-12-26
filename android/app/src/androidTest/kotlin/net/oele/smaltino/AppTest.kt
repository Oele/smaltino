package net.oele.smaltino

import org.junit.Assert.assertTrue
import com.google.android.apps.common.testing.accessibility.framework.Parameters
import org.junit.rules.TestName
import com.google.android.apps.common.testing.accessibility.framework.integrations.espresso.AccessibilityValidator
import com.google.android.apps.common.testing.accessibility.framework.AccessibilityCheckResult.AccessibilityCheckResultType
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.hasTestTag
import android.os.ParcelFileDescriptor
import com.google.android.apps.common.testing.accessibility.framework.uielement.ViewHierarchyElement
import android.os.SystemClock
import android.util.Base64
import android.util.Log
import android.view.WindowManager
import android.view.inspector.WindowInspector
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.printToString
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.net.Socket
import java.net.URL
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import net.oele.smaltino.ui.SettingsPage
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Before
import org.junit.Rule

/**
 * What the app's tests share. Each runs the app on a device or emulator against a lab
 * homeserver, with a second party that is the core itself, called from the test.
 * `scripts/test-android.sh` runs them and says where the server is (`smaltinoLab`); from an
 * emulator, the machine it runs on is reached through a port that adb passes on.
 */
abstract class AppTest {
    /**
     * Of the rules' second version: what the app waits for goes on on the main thread, as it does
     * outside the tests. With the first it went on on the thread that brought the answer, which
     * is the core's own here: the screen was then drawn on two threads at once, which now and then
     * failed a test ("performMeasureAndLayout called during measure layout") or ended the app
     * (an index out of bounds in Compose's SlotWriter), and the whole run with it.
     */
    @get:Rule
    val app = createAndroidComposeRule<MainActivity>()

    protected val instrumentation = InstrumentationRegistry.getInstrumentation()
    protected open val lab = InstrumentationRegistry.getArguments().getString("smaltinoLab") ?: "http://localhost:38008"
    protected val account get() = (instrumentation.targetContext.applicationContext as SmaltinoApplication).account

    /** Opens the lines that stand for several changes of the room, until [line], one of those, is there. */
    protected fun revealRoomChange(line: SemanticsMatcher) {
        val folded = hasTestTag("room-changes") and SemanticsMatcher.keyIsDefined(SemanticsActions.Expand)
        waitUntil("the change, or the line it is in") {
            if (app.onAllNodes(line).fetchSemanticsNodes().isNotEmpty()) return@waitUntil true
            if (app.onAllNodes(folded).fetchSemanticsNodes().isNotEmpty()) app.onAllNodes(folded).onFirst().performClick()
            false
        }
    }

    protected fun toggleConversationFilter(label: String) {
        val filter = hasText(t(label)) and hasAnyAncestor(hasTestTag("conversation-filter"))
        val chip = app.onNode(filter).performScrollTo()
        val before = chip.fetchSemanticsNode().config[SemanticsProperties.Selected]
        chip.performClick()
        waitFor("the $label filter toggled", filter and SemanticsMatcher.expectValue(SemanticsProperties.Selected, !before))
    }

    protected fun clearConversationFilters() {
        app.onNodeWithTag("conversation-filter-clear").performClick()
        waitUntil("the filters cleared") {
            app.onAllNodes(hasTestTag("conversation-filter-clear")).fetchSemanticsNodes().isEmpty()
        }
    }

    /** Different for every test that runs: names made with it are new to the server. */
    protected val run: String = java.lang.Long.toString(System.nanoTime() % 2_000_000_000_000, 36)

    /** With `-e smaltinoShots 1`, pictures of the screen are kept along the way: see [shot]. */
    private val shots = InstrumentationRegistry.getArguments().getString("smaltinoShots") != null
    private val peers = mutableListOf<Client>()
    private val held = mutableListOf<Any>()
    private var again: ActivityScenario<MainActivity>? = null

    /**
     * Every screen a test acts on is looked over by Google's accessibility checks, and what
     * they call an error fails the test at its end (`-e smaltinoA11y off` leaves them out).
     * Touch targets are asked to be 40dp, not the 48dp of Android's guidelines, which the
     * rows of emoji and of reactions do not have room for. Left out of account:
     * - how large the things in a conversation are to touch (a message, a line of what
     *   happened, a name, who read it, a file): they are as tall as their line of text, as
     *   in every chat, and Compose takes a touch around them as one on them;
     * - the contrast of emoji, which have their own colours, and of what is switched off;
     * - a picture that moves, which is a view inside a named item: named once, by the item.
     * - the handle on top of a bottom sheet, which is Material's own and 32dp wide.
     * What they only warn about is written to the device's log, as the errors are: tag `smaltino-a11y`.
     */
    private val looking = InstrumentationRegistry.getArguments().getString("smaltinoA11y") != "off"
    private val found = LinkedHashSet<String>()
    private val warned = LinkedHashSet<String>()

    @Before
    fun lookedOver() {
        if (!looking) return
        app.enableAccessibilityChecks(
            AccessibilityValidator()
                .setRunChecksFromRootView(true)
                .setThrowExceptionForErrors(false)
                .setParameters(Parameters().apply { putCustomTouchTargetSize(TOUCH_DP) })
                .addCheckListener { _, results ->
                    for (result in results) {
                        val error = result.type == AccessibilityCheckResultType.ERROR
                        if (!error && result.type != AccessibilityCheckResultType.WARNING) continue
                        val item = result.element
                        val check = result.sourceCheckClass.simpleName
                        if (item != null && passedOver(check, item)) continue
                        // Which item: by what it says, or is called, or is tagged in the tests.
                        val what = listOfNotNull(
                            item?.testTag?.toString()?.takeIf { it.isNotEmpty() }?.let { "tag $it" },
                            item?.contentDescription?.toString()?.takeIf { it.isNotEmpty() }?.let { "called “$it”" },
                            item?.text?.toString()?.takeIf { it.isNotEmpty() }?.let { "saying “${it.take(40)}”" },
                        ).joinToString(", ").ifEmpty {
                            "${item?.className} holding “${item?.let(::words).orEmpty().take(60)}” at ${item?.boundsInScreen?.toShortString()}"
                        }
                        // (Where a touch target stands says much of why it is too small.)
                        val where = if (check == "TouchTargetSizeCheck") " at ${item?.boundsInScreen?.toShortString()}" else ""
                        (if (error) found else warned) += "$check [$what]$where: ${result.message.toString().replace('\n', ' ')}"
                    }
                },
        )
    }

    /** Whether a finding is one that this test's class leaves out of account, besides those of [passedOver]. */
    protected open fun passedOverHere(check: String, item: ViewHierarchyElement): Boolean = false

    /** Whether a finding is one of those left out of account: see [looking]. */
    private fun passedOver(check: String, item: ViewHierarchyElement): Boolean = passedOverHere(check, item) || when (check) {
        "TouchTargetSizeCheck" -> generateSequence(item) { it.parentView }.any { it.testTag?.toString() == "messages" } ||
            // Tabs are Material's, 48dp high and never scrolled; content scrolled under them keeps
            // its full bounds to the checks, which then count a tab as covered where it lies over
            // that content (seen 19 November: a chip under a tab).
            item.testTag?.toString().orEmpty().startsWith("tab-") ||
            // The handle of a sheet is Material's own, 32dp wide; the whole sheet takes the swipe.
            item.contentDescription?.toString() == "Drag handle" || words(item) == "Drag handle"
        "TextContrastCheck" -> !item.isEnabled || item.text?.toString().orEmpty().none { it.isLetterOrDigit() }
        "SpeakableTextPresentCheck" -> item.className?.toString().orEmpty().let { "ViewFactoryHolder" in it || "ImageView" in it }
        else -> false
    }

    /** What stands written inside an item that says nothing of itself. */
    private fun words(item: ViewHierarchyElement): String =
        (0 until item.childViewCount).joinToString(" ") { n ->
            val child = item.getChildView(n)
            (child.text?.toString() ?: child.contentDescription?.toString()).orEmpty().ifEmpty { words(child) }
        }.trim()

    /** What the checks found during this test: in the device's log, and an error fails the test. */
    @After
    fun looked() {
        if (!looking) return
        val name = "${javaClass.simpleName}.${testName.methodName}"
        for (one in warned) Log.w("smaltino-a11y", "$name\twarning\t$one")
        for (one in found) Log.e("smaltino-a11y", "$name\terror\t$one")
        assertTrue("accessibility, ${found.size} found:\n" + found.joinToString("\n"), found.isEmpty())
    }

    @get:Rule
    val testName = TestName()

    @Before
    fun signedOut() {
        // An earlier run may have ended signed in, and then with any screen open: the app
        // comes back to the conversation it last showed.
        waitUntil("the app to have started") { account.stage.value !is Stage.Starting }
        // Every account of it: signing out of one puts the next on screen.
        while (account.stage.value is Stage.SignedIn) runBlocking { account.signOut() }
        // Left at the form for a further account, with nobody left to go back to.
        waitUntil("everyone signed out") { account.accounts.value.isEmpty() }
        waitFor("the sign-in form", signedOutBy)
    }

    /**
     * The emoji picker opens on the tab that was used last, which the app keeps on the device,
     * not for the account, and which signing out leaves: put back before each test, so that
     * none finds the tab another left. (FilesTest left the stickers, and SettingsLookTest, run
     * after it with no class between that went back to the emoji, found no emoji's "add".)
     * The same for the height it was dragged to (PickerSize.kt).
     */
    @Before
    fun pickerOnItsFirstTab() {
        instrumentation.targetContext.getSharedPreferences("picker", android.content.Context.MODE_PRIVATE).edit().remove("tab").remove("size").commit()
    }

    /**
     * The attach panel asks Android for the device's photos the first time it opens
     * (AttachPanel.kt): Android's question over the app, which only AttachPanelTest answers.
     * Said to be asked already, the panel offers the tile that asks instead, and the tests
     * that go through it to its buttons meet no question.
     */
    @Before
    fun photosAskedBefore() {
        instrumentation.targetContext.getSharedPreferences("photos", android.content.Context.MODE_PRIVATE).edit().putBoolean("asked", true).commit()
    }

    /** Most scenarios open invitations as setup. They start with that section explicitly unfolded. */
    @Before
    fun unfoldedInvites() {
        instrumentation.targetContext.getSharedPreferences("smaltino", android.content.Context.MODE_PRIVATE)
            .edit().putStringSet("rooms-folded", setOf("Low priority")).commit()
    }

    /** How the sign-in form is known to be there; by its words in the app's language, unless a test says otherwise. */
    protected open val signedOutBy: SemanticsMatcher = hasText(t("Sign in"))

    @After
    fun peersGone() {
        for (peer in peers) runBlocking { runCatching { peer.logout() } }
        held.clear()
    }

    /**
     * Holds on to a timeline or whatever else tells a listener something, until the test is over.
     * On the build that is not for debugging, an object whose name is not used again may go at
     * once, though the test still waits for what it tells: nothing more came then
     * (PersonMenuTest, on the small build, 2026-12-26).
     */
    protected fun <T : Any> T.kept(): T = also { held += it }

    @After
    fun windowGone() {
        again?.close()
    }

    /**
     * Closes the app's window and opens a new one, to which nothing of the old one is
     * handed on: what the user sees of a new start of the app. The process stays, and
     * with it the account; what the app shows it has to know from what it kept on disk.
     */
    protected fun startAgain() {
        closeScreen()
        again = ActivityScenario.launch(MainActivity::class.java)
        closed = false
    }

    /** Whether the app's window was closed, for [startAgain] to open a new one. */
    private var closed = false

    private fun closeScreen() {
        if (closed) return
        // What the last touch or word set going goes on first, as it does within a frame outside
        // the tests: the rule's second version does it only when it is waited for, and what was
        // typed right before was lost with the screen, not kept as a draft.
        app.waitForIdle()
        (again ?: app.activityRule.scenario).close()
        closed = true
    }

    /** A device of `name`, signed in and syncing, that is the core alone: no screen. */
    protected fun peer(name: String, password: String, server: String = lab): Client = runBlocking {
        val store = File(instrumentation.targetContext.cacheDir, "peer-$run-${peers.size}").path
        Client.login(store, null, server, name, password, "test peer").also {
            it.startSync()
            peers += it
        }
    }

    /** Signs in through the form, as a person would. */
    protected fun signIn(name: String, password: String, server: String = lab) {
        app.onNodeWithTag("server").performTextReplacement(server)
        app.onNodeWithTag("username").performTextReplacement(name)
        app.onNodeWithTag("password").performTextReplacement(password)
        app.onNodeWithText(t("Sign in")).performClick()
    }

    /** Reveal the lower rows before measuring or tapping them. Short sheets already fit. */
    protected fun expandSheet() {
        val handle = SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss) and SemanticsMatcher.keyIsDefined(SemanticsActions.Expand)
        if (app.onAllNodes(handle).fetchSemanticsNodes().isNotEmpty()) {
            app.onNode(handle).performSemanticsAction(SemanticsActions.Expand)
            app.waitForIdle()
        }
    }

    /** Past the step after signing in, without confirming this device: it stays unverified. */
    protected fun confirmLater() {
        waitFor("the way past the step after signing in", hasTestTag("cannot-confirm"))
        assertTrue("no conversations yet", app.onAllNodes(hasTestTag("me")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("cannot-confirm").performScrollTo().performClick()
        waitFor("the choice to go on without", hasTestTag("continue-unconfirmed"))
        app.onNodeWithTag("continue-unconfirmed").performScrollTo().performClick()
        waitUntil("the step gone") { app.onAllNodes(hasTestTag("device-check")).fetchSemanticsNodes().isEmpty() }
    }

    /** Signs in through the form to an account that has a verified device elsewhere, and goes on without confirming this one. */
    protected fun signInAnotherDevice(name: String, password: String) {
        signIn(name, password)
        confirmLater()
    }

    /**
     * Android's own "back". Not Espresso's `pressBack`: that waits for the window that has
     * the focus to come to rest, and gives up after ten seconds where a dialog's window is
     * taking the focus in that very moment (RootViewWithoutFocusException: twice in four
     * runs on the quicker emulator, and again on the other). The key itself has no such
     * wait: it goes to whichever window has the focus when it arrives.
     */
    protected fun back() {
        app.waitForIdle()
        topWindowHasFocus()
        instrumentation.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
        app.waitForIdle()
    }

    /**
     * Waits until the topmost of the app's windows that takes keys has them, [most]
     * milliseconds at most (none of them has where the system stands over the app). A sheet or
     * a dialog is a window of its own, made anew with other colours: it is there for Compose
     * before it is drawn, and a key pressed then goes to no window at all.
     */
    private fun topWindowHasFocus(most: Long = 5_000) {
        val until = SystemClock.uptimeMillis() + most
        while (SystemClock.uptimeMillis() < until) {
            var has = false
            instrumentation.runOnMainSync {
                val top = WindowInspector.getGlobalWindowViews().lastOrNull {
                    ((it.layoutParams as? WindowManager.LayoutParams)?.flags ?: 0) and WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE == 0
                }
                has = top == null || top.hasWindowFocus()
            }
            if (has) return
            Thread.sleep(50)
        }
    }

    /**
     * That what [matcher] finds (a list) reaches from one side of the screen to the other, as
     * the list in a sheet from below does (ListSheet in Sheets.kt): a dialog stands in from
     * the sides.
     */
    protected fun inASheet(what: String, matcher: SemanticsMatcher) {
        app.waitForIdle()
        val bounds = app.onAllNodes(matcher).onFirst().fetchSemanticsNode().boundsInWindow
        val wide = instrumentation.targetContext.resources.displayMetrics.widthPixels
        assertTrue("$what from ${bounds.left} to ${bounds.right} of $wide: not in a sheet", bounds.left < 2f && bounds.right > wide - 2f)
    }

    /** That what [matcher] finds (a page in a window of its own) lies over the whole screen, the system's bars too. */
    protected fun overTheWholeScreen(what: String, matcher: SemanticsMatcher) {
        app.waitForIdle()
        val at = app.onNode(matcher).fetchSemanticsNode()
        val screen = instrumentation.targetContext.getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
        assertTrue("$what is ${at.size}, on a screen of $screen", at.size.width == screen.width() && at.size.height == screen.height())
    }

    /** Waits for something that is not on the screen, such as what the second party sees. */
    protected fun waitUntil(what: String, condition: () -> Boolean) {
        try {
            app.waitUntil(TIMEOUT) { shownNow(condition) }
        } catch (e: ComposeTimeoutException) {
            throw AssertionError("timed out waiting for $what", e)
        }
    }

    /**
     * Lets the app go on for [ms], to see that something does not happen in that time. Not a
     * plain sleep: the rule's second version runs the app's effects (an answered call is joined
     * in one) only while it waits, so that after a sleep nothing had happened whatever the app does.
     */
    protected fun goOnFor(ms: Long) {
        val until = SystemClock.uptimeMillis() + ms
        app.waitUntil(ms + TIMEOUT) { SystemClock.uptimeMillis() >= until }
        app.waitForIdle()
    }

    /**
     * What [look] finds once it has stopped changing: the same at every look, with the app idle,
     * for [STILL_MS] on end, the keyboard standing still with it (it moves what is on the screen
     * outside Compose's clock). Two looks alike 150 ms apart were taken as rest before: on a
     * loaded machine both can fall within one slow frame of a layout still on its way, or before
     * something that comes after a delay of the app's own.
     */
    protected fun <T> atRest(what: String, look: () -> T): T {
        var last: Pair<T, Int>? = null
        var since = 0L
        waitUntil(what) {
            app.waitForIdle()
            val now = look() to imeBottom()
            val at = SystemClock.uptimeMillis()
            if (now != last) {
                last = now
                since = at
            }
            (at - since >= STILL_MS).also { if (!it) Thread.sleep(50) }
        }
        return last!!.first
    }

    /** How high the keyboard stands from the window's foot, in pixels: 0 where it is down. */
    protected fun imeBottom(): Int =
        ViewCompat.getRootWindowInsets(app.activity.window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0

    /**
     * Keeps a picture of the screen as `/sdcard/Download/smaltino-shots/NAME.png` on the
     * device, when asked for (scripts/test-android.sh with SMALTINO_ANDROID_SHOTS=1). They
     * outlast the app, which is removed after the tests: `adb pull` fetches them.
     */
    /**
     * Waits until the keyboard has done coming up or going away: while it moves, what is
     * on the screen moves with it, and a touch meant for a button can land beside it.
     */
    protected fun keyboardSettled() {
        var last = -1
        var same = 0
        repeat(50) {
            val now = ViewCompat.getRootWindowInsets(app.activity.window.decorView)
                ?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0
            same = if (now == last) same + 1 else 0
            last = now
            if (same >= 5) return
            Thread.sleep(100)
        }
    }

    /**
     * Touches "Sign out" at the foot of the settings' list, which it opens. Where signing out
     * would cost encrypted messages that is asked first, and answered with signing out all the
     * same.
     */
    protected fun signOutHere() {
        openSettings()
        app.onNodeWithTag("sign-out").performScrollTo().performClick()
        val answer = hasTestTag("sign-out-anyway") or hasTestTag("sign-out-confirm")
        // The question comes, or signing out goes ahead without it (the button says so, or
        // the settings are gone already).
        waitUntil("the question, or signing out") {
            app.onAllNodes(answer).fetchSemanticsNodes().isNotEmpty() ||
                app.onAllNodes(hasTestTag("sign-out") and hasText(t("Signing out…")))
                    .fetchSemanticsNodes().isNotEmpty() ||
                app.onAllNodes(hasTestTag("sign-out")).fetchSemanticsNodes().isEmpty()
        }
        if (app.onAllNodes(answer).fetchSemanticsNodes().isNotEmpty()) app.onNode(answer).performClick()
    }

    /**
     * To the emoji of a verification that both sides have agreed to: on a device with a camera
     * (the emulator has one) they are a step away from the code that the other one shows.
     */
    protected fun toTheEmoji() {
        waitUntil("the choice, or the emoji") {
            listOf("verify-emoji", "emoji").any { app.onAllNodesWithTag(it).fetchSemanticsNodes().isNotEmpty() }
        }
        if (app.onAllNodesWithTag("verify-emoji").fetchSemanticsNodes().isNotEmpty()) {
            app.onNodeWithTag("verify-emoji").performScrollTo().performClick()
        }
        waitFor("the emoji", hasTestTag("emoji"))
    }

    /** Whether something is there that `matcher` finds. */
    private fun there(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()

    /**
     * Opens the settings (SettingsList.kt), at the subject `page` where one is given, else at their
     * list: from the rooms by one's own picture over them, from another page of the settings by
     * the list again, as a finger would.
     */
    protected fun openSettings(page: SettingsPage? = null) {
        val list = hasTestTag("settings-list")
        val title = hasTestTag("settings-title")
        // (From a page they were opened at straight away, back is out of the settings: in again.)
        repeat(3) {
            app.waitForIdle()
            waitUntil("the rooms, or the settings") { there(title) || there(hasTestTag("me")) }
            when {
                there(list) -> return@repeat
                there(title) -> app.onNodeWithTag("settings-back").performClick()
                else -> app.onNodeWithTag("me").performClick()
            }
        }
        waitFor("the settings' list", list)
        if (page == null) return
        app.onNodeWithTag("settings-${page.key}").performScrollTo().performClick()
        waitFor("the settings' page ${page.key}", hasTestTag("settings-page-${page.key}"))
        // (The list has slid away: what is found next is on the page.)
        app.waitForIdle()
    }

    /** Out of the settings, from whichever page of them: back, and back again from their list. */
    protected fun leaveSettings() {
        repeat(3) {
            app.waitForIdle()
            if (!there(hasTestTag("settings-title"))) return
            app.onNodeWithTag("settings-back").performClick()
        }
        waitUntil("the settings left") { !there(hasTestTag("settings-title")) }
    }

    /**
     * Touches what `target` finds, and again if `shown` does not come of it within a few
     * seconds: on a loaded machine a touch now and then gets lost in the emulator. Only for
     * a touch that does no harm when the first one worked after all, because `target` is
     * then covered or gone.
     */
    protected fun touchUntil(what: String, target: SemanticsMatcher, shown: SemanticsMatcher) {
        repeat(3) {
            app.onAllNodes(target).onFirst().performClick()
            try {
                app.waitUntil(8_000) { app.onAllNodes(shown).fetchSemanticsNodes().isNotEmpty() }
                return
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor(what, shown)
    }

    /**
     * Touches "Send", and again if that did nothing. Sending empties the box at once, and
     * the button is then the one that records; while "Send" still stands there a moment
     * later, the touch was lost. On a loaded machine that happens now and then: the
     * button also shows its name after a long press, and a touch that the emulator draws
     * out counts as one.
     */
    protected fun send() {
        fun sent() = app.onAllNodes(hasContentDescription(t("Send"))).fetchSemanticsNodes().isEmpty()
        repeat(3) { times ->
            try {
                app.onNodeWithContentDescription(t("Send")).performClick()
            } catch (e: AssertionError) {
                // (Pressed again just as the first press had it sent after all, on a slow device.)
                if (times > 0 && sent()) return
                throw e
            }
            app.waitForIdle()
            Thread.sleep(1500)
            if (sent()) return
        }
    }

    protected fun shot(name: String) {
        if (!shots) return
        app.waitForIdle()
        topWindowHasFocus(2_000)
        shotNow(name)
    }

    /** As [shot], in light, dark and black (NAME-light and so on); then as the device has it again. */
    protected fun themedShots(name: String) {
        if (!shots) return
        // (The app's own context: after [startAgain] the rule's activity is gone.)
        val context = instrumentation.targetContext
        try {
            for (brightness in listOf(Brightness.LIGHT, Brightness.DARK, Brightness.BLACK)) {
                app.runOnUiThread { Appearance.choose(context, brightness) }
                shot("$name-${brightness.id}")
            }
        } finally {
            app.runOnUiThread { Appearance.choose(context, Brightness.SYSTEM) }
        }
    }

    /**
     * Sets the device's font scale (2 is Android 14's largest): for the app as it starts again
     * ([startAgain]). A test that sets it puts it back after itself ([usualFontScale]).
     *
     * The app's window is closed before it: Android makes an open one anew for another size of
     * text, and the rule, waiting for the app in the middle of that, now and then waited for good
     * (nothing went on in the app: twice on 26 December 2026).
     */
    protected fun fontScale(scale: Float) {
        closeScreen()
        setFontScale(scale)
        val until = SystemClock.uptimeMillis() + 5_000
        while (instrumentation.targetContext.resources.configuration.fontScale != scale && SystemClock.uptimeMillis() < until) Thread.sleep(50)
    }

    /** The size of text the device came with, at the end of a test that set another. */
    protected fun usualFontScale() = setFontScale(1f)

    private fun setFontScale(scale: Float) {
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand("settings put system font_scale $scale"))
            .use { it.readBytes() }
    }

    /**
     * That nothing in an open sheet that can be touched now (a row, a button, an emoji) shows
     * only a sliver of itself: of each, nothing shows, or all of it, or at least 48dp. A sheet
     * that opens halfway has the bottom edge of the screen across what lies there, where a
     * touch meant to draw the sheet up would take it (Sheets.kt, `keptFromEdge`). Something
     * there is to touch all the same. In the sheet named [pane], or in any sheet.
     */
    protected fun noSliverToTouch(where: String, pane: String? = null) {
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val sheet = if (pane == null) SemanticsMatcher.keyIsDefined(SemanticsProperties.PaneTitle) else SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, pane)
        val touchable = app.onAllNodes(hasClickAction() and isEnabled() and hasAnyAncestor(sheet)).fetchSemanticsNodes()
        for (one in touchable) {
            val shown = one.boundsInWindow.height
            val whole = one.size.height.toFloat()
            val what = (one.config.getOrNull(SemanticsProperties.Text) ?: one.config.getOrNull(SemanticsProperties.ContentDescription))
                ?.joinToString() ?: one.config.toString()
            assertTrue(
                "$where: ${shown / dp} dp of “$what” to touch, of ${whole / dp}",
                shown <= 0f || shown >= minOf(48 * dp, whole) - 1,
            )
        }
        assertTrue("$where: nothing to touch", touchable.any { it.boundsInWindow.height > 0f })
    }

    /**
     * A sheet for [walkedWithoutSlivers]: its [name] in what a failure says, its [pane] title,
     * what it [lists], and how to [open] it from where the app is.
     */
    protected class Sheet(val name: String, val pane: String, val lists: SemanticsMatcher, val open: () -> Unit)

    /**
     * [sheets] that open halfway, as one that holds more than half the screen does, each
     * walked through at the usual size of text and then at twice it, with nothing in it to
     * touch showing a sliver of itself ([noSliverToTouch]): halfway, where what it lists
     * reaches past the bottom edge of the screen; drawn up; and let down to halfway again by
     * the back key, as Material's sheet is. A second back key sends it away. Each opens from
     * where the app is: at twice the size the app starts again first, and [again] brings it
     * back there.
     */
    protected fun walkedWithoutSlivers(vararg sheets: Sheet, again: () -> Unit) {
        val halfway = SemanticsMatcher.keyIsDefined(SemanticsActions.Dismiss) and SemanticsMatcher.keyIsDefined(SemanticsActions.Expand)
        try {
            for ((scale, size) in listOf(1f to "usual", 2f to "large")) {
                if (scale != 1f) {
                    fontScale(scale)
                    startAgain()
                    again()
                }
                for (sheet in sheets) {
                    val name = sheet.name
                    sheet.open()
                    waitFor("$name, halfway, at the $size size", halfway)
                    waitFor("what $name lists, at the $size size", sheet.lists)
                    app.waitForIdle()
                    val list = app.onAllNodes(sheet.lists).onFirst().fetchSemanticsNode()
                    assertTrue(
                        "$name halfway reaching past the edge at the $size size: ${list.boundsInWindow} of ${list.size}",
                        list.boundsInWindow.height < list.size.height - 1,
                    )
                    noSliverToTouch("$name, halfway, at the $size size", sheet.pane)
                    shot("sliver-${sheet.pane}-$size".lowercase().replace(' ', '-'))
                    expandSheet()
                    noSliverToTouch("$name, drawn up, at the $size size", sheet.pane)
                    back()
                    waitFor("$name halfway again, at the $size size", halfway)
                    noSliverToTouch("$name, halfway again, at the $size size", sheet.pane)
                    back()
                    waitUntil("$name gone, at the $size size") { app.onAllNodes(sheet.lists).fetchSemanticsNodes().isEmpty() }
                }
            }
        } finally {
            usualFontScale()
        }
    }

    /** The screen as it is this moment, whether it is still or not. */
    protected fun shotNow(name: String) {
        if (!shots) return
        val folder = "/sdcard/Download/smaltino-shots"
        // As the shell, which may write there; the answer is read to its end, which is
        // when the command is done.
        for (command in listOf("mkdir -p $folder", "screencap -p $folder/$name.png")) {
            ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command))
                .use { it.readBytes() }
        }
    }

    /**
     * Pictures of the screen in light, dark and black (`NAME-light`, `NAME-dark`,
     * `NAME-black`), and then as the phone has it again: for what has a colour of its own in
     * each, such as the bands over the lists and conversations. Nothing when no pictures are
     * asked for. `again` brings back, in each, what a change of look may have put away (the
     * picker under the box), and once more at the end.
     */
    protected fun shotInEach(name: String, again: () -> Unit = {}) {
        if (!shots) return
        val context = instrumentation.targetContext
        for ((brightness, look) in listOf(Brightness.LIGHT to "light", Brightness.DARK to "dark", Brightness.BLACK to "black")) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            app.waitForIdle()
            Thread.sleep(600)
            again()
            shotNow("$name-$look")
        }
        instrumentation.runOnMainSync { Appearance.choose(context, Brightness.SYSTEM) }
        app.waitForIdle()
        again()
    }

    /**
     * Whether `condition` holds now. A moment with no screen at all, as when the app's activity
     * comes up again for "Share" in another app, is a no and not a failure: the next look
     * finds it (seen once on 2026-11-14, right after that step).
     */
    private fun shownNow(condition: () -> Boolean): Boolean = try {
        condition()
    } catch (e: IllegalStateException) {
        if (e.message?.startsWith("No compose hierarchies") == true) false else throw e
    }

    protected fun waitFor(what: String, matcher: SemanticsMatcher, more: () -> String = { "" }) {
        try {
            app.waitUntil(TIMEOUT) { shownNow { app.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() } }
        } catch (e: ComposeTimeoutException) {
            // With what is on screen instead.
            val shown = app.onAllNodes(isRoot()).printToString(Int.MAX_VALUE)
            throw AssertionError("timed out waiting for $what; ${more()}\nshowing:\n$shown", e)
        }
    }

    // Compose can keep the Password flag while the eye is open. Check what it actually
    // lays out, including the masking dots before and after each reveal.
    protected fun checkSecret(tag: String, typed: String, hidden: Boolean) {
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

    /**
     * Types [text] in the field [tag] without a touch on it first: the field must have taken
     * the focus by itself as it came, as one does in a dialog or on a screen that is opened to
     * write in (`focusedAtOnce`). The words go in as the keyboard gives them, at the cursor.
     */
    protected fun typeAtOnce(tag: String, text: String) {
        waitFor("the field $tag with the focus, untouched", hasTestTag(tag) and isFocused())
        app.onNode(hasTestTag(tag) and isFocused()).performTextInput(text)
        // (A password's are shown as dots: there, as many as were typed.)
        waitUntil("\"$text\" in the field $tag") {
            val field = app.onNode(hasTestTag(tag)).fetchSemanticsNode().config
            val shown = field.getOrNull(SemanticsProperties.EditableText)?.text
            if (SemanticsProperties.Password in field) shown?.length == text.length else shown == text
        }
    }

    /**
     * Makes an account on the lab server and returns its full Matrix ID.
     *
     * Asked over a plain socket: Android's own HTTP refuses addresses without TLS, as the
     * app's network settings say it should, and the lab server has none. (The core's
     * requests do not go through Android's HTTP, which is how the app itself reaches it.)
     */
    protected fun register(name: String, password: String, server: String = lab, agreed: Boolean = true): String {
        val body = JSONObject()
            .put("username", name)
            .put("password", password)
            .put("inhibit_login", !agreed)
            .put("auth", JSONObject().put("type", "m.login.dummy"))
        val made = JSONObject(send("POST", "/_matrix/client/v3/register", body, null, server))
        val userId = made.getString("user_id")
        // Agreed to the community rules, as the app keeps that (in the account's data): Google
        // Play's build shows the rooms at once, as for anyone who agreed before. Without, it
        // asks first (ui/CommunityRules.kt; the website build never asks). Agreeing takes a
        // sign-in of its own, ended at once.
        // (A server whose sign-ins are an authentication service's gives no token here: its
        // accounts are asked, as one made there is.)
        val token = made.optString("access_token")
        if (agreed && token.isNotEmpty()) {
            val path = "/_matrix/client/v3/user/${java.net.URLEncoder.encode(userId, "UTF-8")}/account_data/$RULES_TYPE"
            send("PUT", path, JSONObject().put("version", 1), token, server)
            send("POST", "/_matrix/client/v3/logout", JSONObject(), token, server)
        }
        return userId
    }

    /** A 32 × 24 GIF alternating solid red and blue every 200 ms, forever. */
    protected fun turningGif() = Base64.decode(
        "R0lGODlhIAAYAIEAAMg8HgAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQAFAAAACwAAAAAIAAYAAAILwABCBxIsKDBgwgTKlzIsKHDhxAjSpxIsaLFixgzatzIsaPHjyBDihxJsqTJjQEBACH5BAEUAAEALAAAAAAgABgAgR48yAAAAAAAAAAAAAgvAAEIHEiwoMGDCBMqXMiwocOHECNKnEixosWLGDNq3Mixo8ePIEOKHEmypMmNAQEAOw==",
        Base64.DEFAULT,
    )

    /** Sends `body` to `path` on the lab server, over a plain socket, and returns the answer's body. */
    protected fun post(path: String, body: Any): String = send("POST", path, body, null)

    /** As [post], with the way of asking said, and as whoever `token` belongs to; to another server with `to`. */
    protected fun send(method: String, path: String, body: Any, token: String?, to: String = lab): String {
        val body = body.toString().toByteArray()
        val server = URL(to)
        val answer = Socket(server.host, server.port).use { socket ->
            // HTTP 1.0: the answer comes in one piece and ends with the connection.
            val head = "$method $path HTTP/1.0\r\n" +
                "Host: ${server.host}:${server.port}\r\n" +
                (token?.let { "Authorization: Bearer $it\r\n" } ?: "") +
                "Content-Type: application/json\r\n" +
                "Content-Length: ${body.size}\r\n\r\n"
            socket.getOutputStream().apply {
                write(head.toByteArray())
                write(body)
                flush()
            }
            socket.getInputStream().readBytes().decodeToString()
        }
        check(answer.substringBefore("\r\n").contains(" 200")) { "$path: ${answer.substringBefore("\r\n")}" }
        return answer.substringAfter("\r\n\r\n")
    }

    /**
     * Has the lab proxy (the test's `lab`, where it signs in through one) tell the app what
     * its server says of link previews (`m.preview_url` among its capabilities, Matrix 1.20):
     * that it makes them or not (`enabled`), or (null) nothing at all, as a server from before
     * 1.20 says. For the session signed in now alone, so that the app's own requests are told
     * and no one else's. The lab Synapse says it makes none, the lab asaroton that it does: a
     * test that has previews answered for its pages says nothing, and the app asks for them as
     * it always did. The core reads it once a session, the first time a conversation wants
     * it: said before one opens. Gives the rule's number, for the test to take out.
     */
    protected fun previewsSaid(enabled: Boolean?): Int {
        val token = JSONObject(account.everyone().single().session()).getString("access_token")
        val rule = JSONObject()
            .put("path", "/capabilities")
            .put("token", token)
            .put("member", JSONArray().put("capabilities").put("m.preview_url"))
        if (enabled == null) {
            rule.put("action", "strip")
        } else {
            rule.put("action", "set").put("json", JSONObject().put("enabled", enabled))
        }
        return JSONObject(post("/_proxy/rules", rule)).getInt("id")
    }

    protected companion object {
        /** A sign-in and a first sync on an emulator take their time. */
        const val TIMEOUT = 60_000L

        /** How long what is measured stands still before it is taken to be at rest ([atRest]): longer than a keyboard takes to come up. */
        const val STILL_MS = 600L

        /** The account data the agreement to the community rules is kept in (the core's rules.rs). */
        const val RULES_TYPE = "net.oele.smaltino.rules"
    }
}

/** How large something that is touched has to be, each way, in dp. */
private const val TOUCH_DP = 40
