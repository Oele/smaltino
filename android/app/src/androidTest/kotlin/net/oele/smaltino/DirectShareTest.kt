package net.oele.smaltino

import android.accessibilityservice.AccessibilityService
import android.content.Intent
import android.content.pm.ShortcutManager
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.espresso.Espresso.closeSoftKeyboard
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.filters.SdkSuppress
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The latest conversations as targets in Android's share sheet (ShareShortcuts.kt), as Android
 * has them; and what comes of one that is chosen there, or that another app only says was.
 */
@RunWith(AndroidJUnit4::class)
@SdkSuppress(minSdkVersion = 29)
class DirectShareTest : AppTest() {
    private val context get() = instrumentation.targetContext
    private val notifier get() = (context.applicationContext as SmaltinoApplication).notifier
    private val shortcuts
        get() = checkNotNull(context.getSystemService(ShortcutManager::class.java)).dynamicShortcuts
    private val names get() = shortcuts.map { it.shortLabel.toString() }
    private val words = "Plans for Friday"

    @After
    fun asItWas() {
        AppLock.clear(context)
        instrumentation.runOnMainSync { notifier.show(NotificationShows.ALL) }
    }

    private fun share(id: String, vararg files: String) {
        context.startActivity(
            Intent()
                .setClassName(instrumentation.context.packageName, OtherApp::class.java.name)
                .putExtra(OtherApp.PACKAGE, context.packageName)
                .putExtra(OtherApp.ACTIVITY, ShareActivity::class.java.name)
                .putExtra(Intent.EXTRA_SHORTCUT_ID, id)
                .apply { if (files.isEmpty()) putExtra(Intent.EXTRA_TEXT, words) else putExtra(OtherApp.FILES, files) }
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
        )
    }

    /** Shared with an ID that stands for nothing (any more), the app asks which conversation it is for. */
    private fun asked(id: String, room: String) {
        share(id)
        waitFor("the app's own list", hasTestTag("choose-room") and hasText(room))
        app.onNodeWithTag("composer").assertDoesNotExist()
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the list gone") { app.onAllNodes(hasTestTag("choose-rooms")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("composer").assertDoesNotExist()
    }

    /**
     * The conversations are there by name, nothing else said; one chosen opens with what is
     * shared in its box, to be changed, and sent only by "Send". A second share to the one that
     * is open comes to it too; and touched under the app's icon it opens.
     */
    @Test
    fun aConversationChosenInTheShareSheetOpensWithWhatIsShared() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val herself = peer("ida$run", "ida-secret-1")
        val kiln = runBlocking { jon.createRoom("Kiln", listOf(ida), false, null) }
        runBlocking {
            herself.joinRoom(kiln)
            jon.createRoom("Shed", listOf(ida), false, null)
            herself.createSpace("Potters", emptyList())
            // (One that is called by an address is not among them.)
            herself.createRoom("@ben$run:example.org", emptyList(), false, null)
        }
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val timeline = runBlocking {
            jon.openTimeline(
                kiln,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun messages() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { (it.body as? EventBody.Text)?.text }
        try {
            val secret = "Only the potters know"
            runBlocking { timeline.sendText(secret) }
            signInAnotherDevice("ida$run", "ida-secret-1")
            waitFor("the invitation", hasText("Shed"))
            waitFor("the last message", hasText(secret, substring = true))
            waitUntil("the one conversation of these that may be") { names == listOf("Kiln") }
            val shortcut = shortcuts.single()
            assertEquals("the category in share_targets.xml", setOf("net.oele.smaltino.SHARE"), shortcut.categories)
            assertTrue("an ID that says nothing", shortcut.id.matches(Regex("share-[a-f0-9-]{36}")))
            val told = listOf(shortcut.shortLabel, shortcut.longLabel, shortcut.disabledMessage, shortcut.extras, shortcut.intent?.toUri(Intent.URI_INTENT_SCHEME))
                .joinToString()
            for (detail in listOf(ida, kiln, secret)) assertTrue("said to Android: $detail", detail !in told)

            // Android's own sheet, for a look at it.
            context.startActivity(
                Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, words), null)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            Thread.sleep(5_000)
            shotNow("direct-share-sheet")
            instrumentation.uiAutomation.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)

            asked(kiln, "Kiln")
            asked("share-00000000-0000-0000-0000-000000000000", "Kiln")
            share(shortcut.id)
            waitFor("the words laid ready", hasTestTag("composer") and hasText(words))
            app.onNodeWithTag("choose-rooms").assertDoesNotExist()
            shot("direct-share-ready")

            share(shortcut.id, "winter.txt", "ash.txt")
            for (name in listOf("winter.txt", "ash.txt")) waitFor("the file $name in the box", hasText(name, substring = true))
            waitFor("the words still there", hasTestTag("composer") and hasText(words))
            assertTrue("both taken up", Sharing.laid.value == null && Sharing.waiting.value == null)
            assertEquals("nothing sent before Send", listOf(secret), messages())
            app.onNodeWithTag("composer").performTextReplacement("Plans for Saturday")
            keyboardSettled()
            send()
            waitUntil("the files at the other end") { seen.get().filterIsInstance<TimelineItem.Event>().count { it.body is EventBody.Media } == 2 }

            // (By the bar's button: the back key would first put the keyboard away.)
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the list", hasTestTag("me"))
            context.startActivity(checkNotNull(shortcut.intent).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            waitFor("the conversation touched under the app's icon", hasTestTag("composer"))
        } finally {
            timeline.close()
        }
    }

    /**
     * They go, and an ID from before stands for nothing any more, where notifications show no
     * names, with an app lock, under parental control, with another account on screen, and with
     * the account that signs out.
     */
    @Test
    fun theyFollowWhatMayBeSeenOutsideTheApp() {
        register("ida$run", "ida-secret-1")
        register("ben$run", "ben-secret-1")
        val elsewhere = peer("ida$run", "ida-secret-1")
        runBlocking {
            elsewhere.createRoom("Kiln", emptyList(), false, null)
            peer("ben$run", "ben-secret-1").createRoom("Studio", emptyList(), false, null)
        }
        signInAnotherDevice("ida$run", "ida-secret-1")
        waitFor("Ida's room", hasText("Kiln"))
        waitUntil("the conversation there") { names == listOf("Kiln") }
        var old = shortcuts.single().id
        fun gone(why: String, back: () -> Unit) {
            waitUntil("none, $why") { shortcuts.isEmpty() }
            asked(old, "Kiln")
            back()
            waitUntil("there again after it, $why") { names == listOf("Kiln") }
            assertTrue("by another ID, $why", shortcuts.single().id != old)
            old = shortcuts.single().id
        }

        app.onNodeWithTag("me").performClick()
        accountTab("settings")
        waitFor("what notifications show", hasTestTag("notification-shows"))
        app.onNodeWithTag("notification-shows-names").performScrollTo().performClick()
        waitUntil("only names") { notifier.shows() == NotificationShows.NAMES }
        assertEquals("there with names only", listOf("Kiln"), names)
        app.onNodeWithTag("notification-shows-nothing").performScrollTo().performClick()
        gone("with nothing shown in notifications") { instrumentation.runOnMainSync { notifier.show(NotificationShows.ALL) } }

        AppLock.set(context, "1234")
        gone("with an app lock") { AppLock.clear(context) }

        app.onNodeWithTag("me").performClick()
        accountTab("profile")
        app.onNodeWithTag("add-account").performScrollTo().performClick()
        waitFor("the form", hasTestTag("server"))
        signInAnotherDevice("ben$run", "ben-secret-1")
        waitFor("Ben's room", hasText("Studio"))
        waitUntil("Ben's alone") { names == listOf("Studio") }
        asked(old, "Studio")
        runBlocking { account.signOut() }
        waitUntil("Ida's again") { names == listOf("Kiln") }
        runBlocking { account.signOut() }
        waitFor("the sign-in form", signedOutBy)
        assertTrue("none after signing out", shortcuts.isEmpty())
    }

    /**
     * A share takes the app out of the account's settings, open with parental control's code:
     * it holds again, and only what is allowed can be shared to.
     */
    @Test
    fun aShareThatLeavesTheSettingsLocksParentalControlAgain() {
        register("ida$run", "ida-secret-1")
        val elsewhere = peer("ida$run", "ida-secret-1")
        runBlocking { elsewhere.createRoom("Kiln", emptyList(), false, null) }
        signInAnotherDevice("ida$run", "ida-secret-1")
        waitFor("Ida's room", hasText("Kiln"))
        waitUntil("the conversation there") { names == listOf("Kiln") }
        val old = shortcuts.single().id
        val allowed = runBlocking { elsewhere.createRoom("Studio", emptyList(), false, null) }
        waitFor("the second room", hasText("Studio"))
        val client = (account.stage.value as Stage.SignedIn).client
        runBlocking {
            client.setParentalCode("24680")
            client.setParental(true, listOf(allowed), emptyList())
        }
        client.lockParental()
        instrumentation.runOnMainSync { account.shortcuts.refresh() }
        waitUntil("none under parental control") { shortcuts.isEmpty() }
        startAgain()
        waitFor("the allowed room", hasText("Studio"))
        app.onNodeWithTag("me").performClick()
        waitFor("the code asked for", hasTestTag("parental-code"))
        app.onNodeWithTag("parental-code").performTextReplacement("24680")
        closeSoftKeyboard()
        app.onNodeWithTag("parental-open").performClick()
        accountTab("settings")
        waitUntil("open for the parent") { !client.parental().locked }
        assertTrue("none then either", shortcuts.isEmpty())

        share(old)
        waitFor("what is allowed", hasTestTag("choose-room") and hasText("Studio"))
        assertTrue("it holds again", client.parental().locked)
        app.onNode(hasTestTag("choose-room") and hasText("Kiln")).assertDoesNotExist()
        app.onNodeWithTag("composer").assertDoesNotExist()
        app.onNodeWithText(t("Cancel")).performClick()
    }
}
