package net.oele.smaltino

import android.content.Context
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.test.espresso.Espresso.closeSoftKeyboard
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.Security
import net.oele.smaltino.ui.DarkColors
import net.oele.smaltino.ui.LightColors
import net.oele.smaltino.ui.SettingsPage
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The settings, drawn as the other lists are (ListRow, SectionHeader): the pages of
 * the settings, a room's settings, and the forms that choose (exporting, a poll, an emoji of one's
 * own, a new room, what parental control allows). A switch is a row that is one switch to a
 * screen reader, the whole row turning it; a row that does something has its drawing 16 from
 * the card's edge and its words 16 after it, and is red where it cannot be undone; a group's
 * header is in the primary colour, its words in line with the rows'.
 *
 * And the buttons of their dialogs (design step 6): the answers of the lock's, parental
 * control's and the room's encryption question are text buttons, none filled; signing chosen
 * devices out is red words, there and in its question, never a red button; verifying another
 * device is an outlined button; the dialog of what is allowed has its Save as words at the end
 * of its bar. With `-e smaltinoShots 1` each page is kept as a picture (`settings-…`).
 *
 * And the choices (design step 8b): the appearance, text size and pictures segmented, radio
 * buttons touched over 48; the language and what is heard chips that are radio buttons, one
 * of them chosen; the typefaces, who may do what in a room and the space a new room goes in
 * selects, drop-down lists that can be expanded, in line with the fields; who may join and
 * read radio rows under their headers in the primary, their words where a row's are.
 */
@RunWith(AndroidJUnit4::class)
class SettingsLookTest : AppTest() {
    /** A picture of the screen once what moves has come to rest. */
    private fun still(name: String) {
        app.waitForIdle()
        Thread.sleep(800)
        shot("settings-$name")
    }

    /** What the checks found wrong, said all together at the end: each page is pictured all the same. */
    private val wrong = mutableListOf<String>()

    /** The checks of one page (when [checking]): a failure is kept, and the test goes on to the next page. */
    private fun checks(look: () -> Unit) {
        if (!checking) return
        try {
            look()
        } catch (e: AssertionError) {
            wrong += e.message.orEmpty()
        } catch (e: RuntimeException) {
            // (A node that is not there, or no layout of its words.)
            wrong += "${e.javaClass.simpleName}: ${e.message}"
        }
    }

    @After
    fun lookedRight() {
        assertTrue("${wrong.size} wrong:\n" + wrong.joinToString("\n"), wrong.isEmpty())
    }

    /** The first node `matcher` finds, merged or not. */
    private fun node(matcher: SemanticsMatcher, unmerged: Boolean = false) =
        app.onAllNodes(matcher, useUnmergedTree = unmerged).onFirst().fetchSemanticsNode()

    /**
     * Where what `matcher` finds is, in dp from the edge of its window, whole: also where part
     * of it has scrolled out of view (a page of settings is longer than the screen).
     */
    private fun bounds(matcher: SemanticsMatcher, unmerged: Boolean = false) =
        app.onAllNodes(matcher, useUnmergedTree = unmerged).onFirst().getUnclippedBoundsInRoot()

    /** How tall what `row` finds is, in dp. */
    private fun height(row: SemanticsMatcher): Float = bounds(row).height.value

    /** That the row `row` finds is as tall as its kind of row is. */
    private fun row(what: String, row: SemanticsMatcher, high: Int) {
        val found = height(row)
        assertTrue("$what is $found dp high, not $high", abs(found - high) < 1f)
    }

    /** That the row `row` finds is at least as tall as its kind of row is (its words wrap). */
    private fun rowAtLeast(what: String, row: SemanticsMatcher, high: Int) {
        val found = height(row)
        assertTrue("$what is $found dp high, less than $high", found > high - 1f)
    }

    /** Where the words `text` begin, in dp from the edge of the window. */
    private fun begins(text: SemanticsMatcher): Float = bounds(text, unmerged = true).left.value

    /** That the words `text` begin `at` dp from the edge of the window. */
    private fun words(what: String, text: SemanticsMatcher, at: Float) {
        val found = begins(text)
        assertTrue("$what: its words at $found dp, not $at", abs(found - at) < 1f)
    }

    private fun words(what: String, text: String, at: Float) = words(what, hasText(t(text)), at)

    /** The colour the words `text` are written in, as laid out. */
    private fun colourOf(text: SemanticsMatcher): Color {
        val laid = mutableListOf<TextLayoutResult>()
        node(text, unmerged = true).config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first().layoutInput.style.color
    }

    /** That `text` is in the error colour: it cannot be undone. */
    private fun danger(what: String, text: SemanticsMatcher) {
        val colour = colourOf(text)
        assertTrue("$what in $colour, not the error colour", colour == LightColors.error || colour == DarkColors.error)
    }

    /** That the header `title` is a heading in the primary colour, its words `at` dp from the edge. */
    private fun header(title: String, at: Float) {
        // (Its words, as they are drawn inside the heading; the last such, after the top bar's
        // title, which may be a heading too: "Account".)
        val said = hasText(t(title)) and hasAnyAncestor(isHeading())
        val found = app.onAllNodes(said, useUnmergedTree = true)
        val count = found.fetchSemanticsNodes().size
        assertTrue("$title is a heading", count > 0)
        val words = found[count - 1]
        val laid = mutableListOf<TextLayoutResult>()
        words.fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        val colour = laid.first().layoutInput.style.color
        assertTrue("$title in $colour, not the primary", colour == LightColors.primary || colour == DarkColors.primary)
        val left = words.getUnclippedBoundsInRoot().left.value
        assertTrue("the header $title: its words at $left dp, not $at", abs(left - at) < 1f)
    }

    /** That what `matcher` finds is drawn `high` dp high, and touched over 48 (its place, which its bounds are inside). */
    private fun touched(what: String, matcher: SemanticsMatcher, high: Int) {
        row(what, matcher, high)
        val place = node(matcher).layoutInfo.height / instrumentation.targetContext.resources.displayMetrics.density
        assertTrue("$what is touched over $place dp, not 48", abs(place - 48f) < 1f)
    }

    /**
     * That the segmented choice `tag` is its segments `tag-<each>`: radio buttons drawn 40 high
     * and touched over 48, as wide as each other, `chosen` the one selected (where it is known).
     */
    private fun segments(tag: String, each: List<String>, chosen: String?) {
        val widths = each.map { bounds(hasTestTag("$tag-$it")).width.value }
        for (one in each) {
            val segment = node(hasTestTag("$tag-$one"))
            touched("$tag-$one", hasTestTag("$tag-$one"), 40)
            assertTrue("$tag-$one is a radio button", segment.config.getOrNull(SemanticsProperties.Role) == Role.RadioButton)
            if (chosen != null) assertTrue("$tag-$one chosen or not", segment.config.getOrNull(SemanticsProperties.Selected) == (one == chosen))
        }
        assertTrue("$tag: as wide as each other, $widths", widths.all { abs(it - widths[0]) < 1.5f })
    }

    /**
     * That the chips of `group` with the words `each` are radio buttons drawn 32 high and
     * touched over 48, the first `at` dp from the edge, `chosen` the one selected (or one of them).
     */
    private fun chips(group: String, each: List<String>, at: Float, chosen: String? = null) {
        // (Found in the app's language: what is given is the English.)
        val shown = each.map { t(it) }
        val picked = chosen?.let { t(it) }
        val selected = shown.filter { words ->
            val chip = node(hasText(words) and hasAnyAncestor(hasTestTag(group)))
            touched("the chip $words", hasText(words) and hasAnyAncestor(hasTestTag(group)), 32)
            assertTrue("the chip $words is a radio button", chip.config.getOrNull(SemanticsProperties.Role) == Role.RadioButton)
            chip.config.getOrNull(SemanticsProperties.Selected) == true
        }
        assertTrue("$group: one chosen, not $selected", selected.size == 1 && (picked == null || selected.single() == picked))
        val first = bounds(hasText(shown.first()) and hasAnyAncestor(hasTestTag(group))).left.value
        assertTrue("$group: the first chip at $first dp, not $at", abs(first - at) < 1f)
    }

    /** That `tag` is a select: a drop-down list, closed, that can be opened, `at` dp from the edge as a field is. */
    private fun select(tag: String, at: Float) {
        val field = node(hasTestTag(tag))
        assertTrue("$tag is a drop-down list", field.config.getOrNull(SemanticsProperties.Role) == Role.DropdownList)
        assertTrue("$tag can be expanded", field.config.contains(SemanticsActions.Expand))
        val left = bounds(hasTestTag(tag)).left.value
        assertTrue("$tag at $left dp, not $at", abs(left - at) < 1f)
    }

    /** The switch tagged `tag-on` or `tag-off` (named by what a touch does), whichever is there. */
    private fun switchTagged(tag: String) = hasTestTag("$tag-on") or hasTestTag("$tag-off")

    /**
     * That the setting `tag` is a row that is one switch: the role of a switch and its state on
     * the row, nothing under it that is turned by itself, its words `at` dp from the edge, and
     * at least two lines high (what it is, and what that means).
     */
    private fun switchRow(what: String, tag: String, at: Float, high: Int = 72) {
        val row = node(switchTagged(tag))
        assertTrue("$what has the role ${row.config.getOrNull(SemanticsProperties.Role)}", row.config.getOrNull(SemanticsProperties.Role) == Role.Switch)
        assertTrue("$what is on or off", row.config.getOrNull(SemanticsProperties.ToggleableState) != null)
        val within = app.onAllNodes(
            hasAnyAncestor(switchTagged(tag)) and SemanticsMatcher.keyIsDefined(SemanticsProperties.ToggleableState),
            useUnmergedTree = true,
        ).fetchSemanticsNodes()
        assertTrue("$what has ${within.size} more switches inside it", within.isEmpty())
        rowAtLeast(what, switchTagged(tag), high)
        val said = row.config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
        words(what, hasText(said.first()) and hasAnyAncestor(switchTagged(tag)), at)
    }

    /** The account's first device, which vouches for itself: the core alone, with what it reports. */
    private class First(val client: Client) {
        val security = AtomicReference<Security?>(null)
        private val watching = client.subscribeSecurity(
            object : SecurityListener {
                override fun onChange(security: Security) = this@First.security.set(security)
            },
        )
    }

    /** "Not now" to notifications, which stands above the list and would be in the pictures. */
    private fun notNow() {
        if (app.onAllNodes(hasText(t("Not now"))).fetchSemanticsNodes().isNotEmpty()) app.onNodeWithText(t("Not now")).performClick()
    }

    /**
     * "Not now" to notifications is kept for the app, not the account: taken back after each
     * test, or NotifyTest and the missed call in CallsTest, which come after it, find
     * notifications turned off (as ActionsLookTest does).
     */
    @After
    fun notificationsUndecided() {
        instrumentation.targetContext.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit().remove("notify").apply()
    }

    /** The lock set below is taken away again there; and here, should the test end before that. */
    @After
    fun lockGone() = AppLock.clear(instrumentation.targetContext)

    private val look by lazy { ButtonLook(app, instrumentation.targetContext.resources.displayMetrics.density) }

    /** That the dialog's answer `answer` is words, not a button of their own, and not red. */
    private fun plainAnswer(what: String, answer: SemanticsMatcher) {
        look.assertText(what, answer)
        val colour = colourOf(hasAnyAncestor(answer) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text))
        assertTrue("$what in the error colour", colour != LightColors.error && colour != DarkColors.error)
    }

    /** That `answer` is red words: what cannot be undone, never a red button. */
    private fun dangerAnswer(what: String, answer: SemanticsMatcher) {
        look.assertText(what, answer)
        danger(what, hasAnyAncestor(answer) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text))
    }

    /** Types `code` into the field `tag` of a dialog, the keyboard put away again. */
    private fun typeCode(tag: String, code: String) {
        waitFor("the field $tag", hasTestTag(tag))
        app.onNodeWithTag(tag).performTextReplacement(code)
        closeSoftKeyboard()
        Thread.sleep(500)
    }

    /** Where a card's words begin: the page's 16 and the card's 16. */
    private val inCard = 32f

    /** Where a card's words begin after a drawing or a box: 16 more, the drawing's 24 and 16. */
    private val afterDrawing = 72f

    @Test
    fun theSettingsPages() {
        register("pia$run", "pia-secret-1")
        val first = First(peer("pia$run", "pia-secret-1"))
        waitUntil("the first device to vouch for itself") { first.security.get()?.device == DeviceTrust.VERIFIED }
        val key = runBlocking { first.client.newRecoveryKey() }
        waitUntil("recovery to be set up") { first.security.get()?.recovery == RecoveryStatus.ENABLED }

        // Signed in on the app as a second device: told it is not verified, and taken there.
        signInAnotherDevice("pia$run", "pia-secret-1")
        waitFor("word that this device is not verified", hasText(t("Confirm it is you to read your message history on this device.")))
        app.onNodeWithText(t("Verify")).performClick()
        waitFor("the account", hasText(t("This device is not verified yet. Until it is, it cannot read your earlier messages, and other people see a warning next to what you send from it."), substring = true))
        waitFor("the way to start over", hasTestTag("reset-identity"))
        still("security-unverified")
        checks {
            for (action in listOf("Verify with another device", "Start over with a new identity")) {
                row(action, hasText(t(action)), 56)
                words(action, action, afterDrawing)
            }
            danger("starting over", hasText(t("Start over with a new identity")))
        }

        // Verified with the recovery key: what is offered then, and the lock over the app.
        app.onNodeWithTag("recovery-key-entry").performTextReplacement(key)
        closeSoftKeyboard()
        app.onNodeWithText(t("Verify this device")).performScrollTo().performClick()
        waitFor("this device verified", hasText(t("This device is verified.").removeSuffix("."), substring = true))
        waitFor("the lock's switch", switchTagged("app-lock"))
        still("security")
        checks {
            row("a new recovery key", hasText(t("Create a new recovery key")), 56)
            words("a new recovery key", "Create a new recovery key", afterDrawing)
            switchRow("the app's lock", "app-lock", inCard)
        }
        // The lock: a code chosen in a dialog, and taken away in one; their answers words.
        app.onNodeWithTag("app-lock-on").performScrollTo().performClick()
        typeCode("lock-new-code", "1357")
        still("lock-new")
        checks { plainAnswer("the lock's Next", hasTestTag("lock-next")) }
        app.onNodeWithTag("lock-next").performClick()
        typeCode("lock-new-code-again", "1357")
        app.onNodeWithTag("lock-next").performClick()
        waitUntil("the lock on") { AppLock.on }
        waitFor("the lock's switch, on", hasTestTag("app-lock-off"))
        app.onNodeWithTag("app-lock-off").performScrollTo().performClick()
        typeCode("lock-remove-code", "1357")
        still("lock-remove")
        // (Taking the lock away is not danger: it can be put back.)
        checks { plainAnswer("taking the lock away", hasTestTag("lock-remove")) }
        app.onNodeWithTag("lock-remove").performClick()
        waitUntil("the lock off") { !AppLock.on }

        // The list of the subjects: rows with a drawing, those that say how they stand taller.
        openSettings()
        still("list")
        checks {
            for (page in SettingsPage.entries) {
                rowAtLeast(page.key, hasTestTag("settings-${page.key}"), 56)
                if (page != SettingsPage.ACCOUNT) words(page.key, hasText(page.title) and hasAnyAncestor(hasTestTag("settings-list")), afterDrawing)
            }
        }

        // About the app.
        openSettings(SettingsPage.ABOUT)
        waitFor("the facts", hasText(first.client.userId()))
        still("about")
        checks {
            for (fact in listOf("This device", "Version")) {
                row(fact, hasText(t(fact)) and hasAnyAncestor(hasTestTag("about")), 72)
                words(fact, hasText(t(fact)) and hasAnyAncestor(hasTestTag("about")), inCard)
            }
        }

        // Who is signed in.
        openSettings(SettingsPage.ACCOUNT)
        waitFor("the way to a further account", hasTestTag("add-account"))
        app.onNodeWithTag("add-account").performScrollTo()
        still("profile")
        checks {
            header("Accounts", inCard)
            row("adding an account", hasTestTag("add-account"), 56)
            words("adding an account", "Add account", afterDrawing)
        }
        app.onNodeWithTag("delete-account").performScrollTo()
        still("profile-account")
        checks {
            header("Account", inCard)
            for ((tag, action) in listOf("change-password" to "Change password", "delete-account" to "Delete account")) {
                row(action, hasTestTag(tag), 56)
                words(action, action, afterDrawing)
            }
            danger("deleting the account", hasText(t("Delete account")))
            if (app.onAllNodes(hasTestTag("add-email")).fetchSemanticsNodes().isNotEmpty()) {
                app.onNodeWithTag("add-email").performScrollTo()
                header("Email addresses", inCard)
                row("adding an address", hasTestTag("add-email"), 56)
                words("adding an address", "Add an email address", afterDrawing)
            }
        }
        // Deleting it asks once more: what is sent forgotten too, a box the whole row ticks.
        app.onNodeWithTag("delete-account").performClick()
        waitFor("the question", hasTestTag("delete-password"))
        still("delete-account")
        checks {
            val forget = hasText(t("Also ask the server to forget what you sent"))
            val title = begins(hasText(t("Delete your account?")))
            words("forgetting what was sent", forget and hasAnyAncestor(isDialog()), title + 40f)
            assertTrue("the whole row is the box", node(forget and hasAnyAncestor(isDialog())).config.getOrNull(SemanticsProperties.Role) == Role.Checkbox)
        }
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("delete-password")).fetchSemanticsNodes().isEmpty() }

        // The settings, a page at a time.
        openSettings(SettingsPage.NOTIFICATIONS)
        waitFor("the switch for notifications", switchTagged("notify"))
        waitFor("whether push works", hasTestTag("push"))
        still("notifications")
        checks {
            // (Google Play's build has no "Stay connected".)
            for (tag in listOfNotNull("notify", "stay".takeIf { Built.staying != null })) switchRow(tag, tag, inCard)
            words("push", hasText("Push") and hasAnyAncestor(hasTestTag("push")), inCard)
            header("Show in notifications", inCard)
            segments("notification-shows", listOf("all", "names", "nothing"), "all")
            header("Conversations of two", inCard)
        }
        app.onNodeWithTag("keyword-entry").performScrollTo()
        still("hearing")
        checks {
            header("Groups", inCard)
            header("Keywords", inCard)
            for (tag in listOf("room-mentions", "invitations")) switchRow(tag, tag, inCard)
            for (group in listOf("hearing-one-to-one", "hearing-groups")) {
                chips(group, listOf("All messages", "Mentions and keywords"), inCard)
            }
        }
        openSettings(SettingsPage.PRIVACY)
        waitFor("the switch of read receipts", switchTagged("read-receipts"))
        still("privacy")
        checks { for (tag in listOf("read-receipts", "online-status", "previews", "maps")) switchRow(tag, tag, inCard) }
        openSettings(SettingsPage.CONVERSATIONS)
        waitFor("when pictures show", hasTestTag("show-media"))
        still("conversations")
        checks {
            header("Show pictures and videos", inCard)
            segments("show-media", listOf("always", "private_rooms", "never"), "private_rooms")
            for (tag in listOf("invite-pictures", "send-smaller", "adult-rooms", "effects")) switchRow(tag, tag, inCard)
        }
        openSettings(SettingsPage.APPEARANCE)
        app.onNodeWithTag("text-size").performScrollTo()
        still("appearance")
        checks {
            for (title in listOf("Appearance", "Text size")) header(title, inCard)
            segments("appearance", listOf("system", "light", "dark", "black"), "system")
            segments("text-size", listOf("normal", "larger", "largest"), "normal")
            for (tag in listOf("font-interface", "font-chat")) select(tag, inCard)
        }
        openSettings(SettingsPage.LANGUAGE)
        still("language")
        checks {
            // (The one the app was started in, where a test run chose one: `-e smaltinoLanguage nl`.)
            val language = Language.ALL.firstOrNull { it.first == Language.chosen(instrumentation.targetContext) }?.second
            chips("language", listOf("As the device has it", "English", "Nederlands"), inCard, chosen = language ?: "As the device has it")
        }
        // Parental control, once it has a code: the switch, what is allowed, the code.
        openSettings(SettingsPage.PARENTAL)
        app.onNodeWithTag("parental-setup").performScrollTo().performClick()
        fun type(tag: String, code: String) {
            waitFor("the field $tag", hasTestTag(tag))
            app.onNodeWithTag(tag).performTextReplacement(code)
            closeSoftKeyboard()
            Thread.sleep(500)
        }
        type("parental-new-code", "24680")
        still("parental-code")
        checks { plainAnswer("parental control's Next", hasTestTag("parental-next")) }
        app.onNodeWithTag("parental-next").performClick()
        type("parental-new-code-again", "24680")
        still("parental-code-again")
        checks { plainAnswer("setting parental control's code", hasTestTag("parental-set-code")) }
        app.onNodeWithTag("parental-set-code").performClick()
        waitFor("the code set", hasTestTag("parental-code-set"))
        // (As a finger finds it: after the keys that put the keyboard away, the one button left has the focus, and its tint.)
        instrumentation.setInTouchMode(true)
        still("parental-code-set")
        checks { plainAnswer("parental control's Done", hasTestTag("parental-done")) }
        app.onNodeWithTag("parental-done").performClick()
        waitFor("the switch, once there is a code", switchTagged("parental"))
        app.onNodeWithTag("parental-change-code").performScrollTo()
        still("parental")
        checks {
            switchRow("parental control", "parental", inCard)
            row("what is allowed", hasTestTag("parental-choose"), 56)
            words("what is allowed", hasText(t("Allowed")) and hasAnyAncestor(hasTestTag("parental")), inCard)
            row("changing the code", hasTestTag("parental-change-code"), 56)
            words("changing the code", "Change the code", afterDrawing)
        }

        // The devices: this one, the first (which the account vouches for), and two more that
        // nothing vouches for, all chosen at once.
        val more = List(2) { peer("pia$run", "pia-secret-1") }
        openSettings(SettingsPage.DEVICES)
        waitFor("the devices that are not verified", hasTestTag("devices unverified"))
        waitUntil("both of them") {
            more.all { app.onAllNodes(hasTestTag("device ${it.deviceId()}")).fetchSemanticsNodes().isNotEmpty() }
        }
        app.onNodeWithTag("select all").performScrollTo().performClick()
        waitFor("both chosen", hasText(t("{n} devices selected", "n" to 2)))
        app.onNodeWithTag("link-device-open").performScrollTo()
        still("devices")
        checks {
            words("linking a device", "Link a new device", inCard)
            header("This device", inCard)
            header("${t("Verified")} (1)", inCard)
            header("${t("Not verified")} (2)", inCard)
            // This one, without a box; the others after theirs; each with its mark of trust.
            words("this device", hasText(account.everyone().single().deviceId(), substring = true) and hasAnyAncestor(hasTestTag("devices current")), inCard)
            words("the first device", hasText("test peer") and hasAnyAncestor(hasTestTag("devices verified")), afterDrawing)
            for (device in more) rowAtLeast("a device not verified", hasTestTag("device ${device.deviceId()}"), 84)
            row("choosing all", hasTestTag("select all"), 56)
            words("choosing all", "Select all", afterDrawing)
            // Verifying one of them: an outlined button, as verifying a person is.
            for (device in more) look.assertOutlined("verifying a device", hasTestTag("verify ${device.deviceId()}"))
        }
        app.onNodeWithTag("signing out").performScrollTo()
        still("devices-chosen")
        checks { dangerAnswer("signing the chosen out", hasTestTag("sign out chosen")) }
        // Its question: the password, and the answer in red words.
        app.onNodeWithTag("sign out chosen").performClick()
        waitFor("the question", hasTestTag("sign-out password"))
        app.onNodeWithTag("sign-out password").performTextReplacement("pia-secret-1")
        closeSoftKeyboard()
        Thread.sleep(500)
        still("devices-sign-out")
        checks { dangerAnswer("signing out, answered", hasTestTag("sign out confirm")) }
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("sign-out password")).fetchSemanticsNodes().isEmpty() }
    }

    @Test
    fun theRoomsSettingsAndTheFormsThatChoose() {
        val ada = register("ada$run", "ada-secret-1")
        val adas = peer("ada$run", "ada-secret-1")
        register("pia$run", "pia-secret-1")
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        // Hers, with ada in it, not encrypted (so that it can be); and a space to put rooms in.
        val kiln = runBlocking { mine.createRoom("Kiln club", listOf(ada), false, null) }
        runBlocking {
            adas.joinRoom(kiln)
            mine.createSpace("Pottery", emptyList())
        }
        waitFor("the room", hasText("Kiln club"))
        notNow()

        // The room's settings, a page of its info.
        app.onNodeWithText("Kiln club").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the way to its settings", hasTestTag("room-settings"))
        app.onNodeWithTag("room-settings").performScrollTo().performClick()
        waitFor("its settings", hasTestTag("room-address"))
        waitFor("whether it is listed", hasText(t("Listed in the server's room directory")))
        still("room")
        checks {
            val field = begins(hasTestTag("room-address"))
            val listed = hasText(t("Listed in the server's room directory"))
            row("being listed", listed, 56)
            words("being listed", listed, field + 40f)
            assertTrue("the whole row is the box", node(listed).config.getOrNull(SemanticsProperties.Role) == Role.Checkbox)
            row("switching encryption on", hasText(t("Switch encryption on…")), 56)
            words("switching encryption on", "Switch encryption on…", field + 40f)
            header("Who may join", field)
            header("Who may read what was said before", field)
            for (tag in listOf("joining-invited", "joining-anyone", "joining-asking", "history-joined", "history-invited", "history-everything", "history-anyone")) {
                rowAtLeast(tag, hasTestTag(tag), 56)
                assertTrue("$tag is a radio button", node(hasTestTag(tag)).config.getOrNull(SemanticsProperties.Role) == Role.RadioButton)
            }
            words("a choice of who may join", "Only people who are invited", field + 40f)
            assertTrue("as the room was made: invited only", node(hasTestTag("joining-invited")).config.getOrNull(SemanticsProperties.Selected) == true)
            assertTrue("the others not chosen", node(hasTestTag("joining-anyone")).config.getOrNull(SemanticsProperties.Selected) == false)
        }
        app.onNodeWithText(t("Switch encryption on…")).performScrollTo().performClick()
        waitFor("the question", hasText(t("Switch on")))
        still("room-encryption")
        checks {
            assertTrue("asked in a dialog", app.onAllNodes(hasText(t("Switch on")) and hasAnyAncestor(isDialog())).fetchSemanticsNodes().isNotEmpty())
            plainAnswer("switching encryption on", hasTestTag("encrypt-confirm"))
        }
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasText(t("Switch on"))).fetchSemanticsNodes().isEmpty() }
        // (Where the fields begin on a page of settings, for the roles' page, which has no address.)
        val fieldAt = begins(hasTestTag("room-address"))
        // What it takes to do each thing: a page of its own, as Element X has it.
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the way to its roles", hasTestTag("room-roles"))
        app.onNodeWithTag("room-roles").performScrollTo().performClick()
        waitFor("who may do what", hasTestTag("level-settings"))
        still("room-levels")
        checks {
            header("Who may…", fieldAt)
            for (what in listOf("say", "invite", "remove", "ban", "delete", "describe", "settings")) select("level-$what", fieldAt)
        }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the room's info again", hasTestTag("export-room"))

        // Exporting it: as what, and of when.
        app.onNodeWithTag("export-room").performScrollTo().performClick()
        waitFor("the choices", hasTestTag("export-all"))
        still("export")
        checks {
            val title = begins(hasText(t("Export conversation")) and hasAnyAncestor(isDialog()))
            for (tag in listOf("export-text", "export-json", "export-all", "export-period")) row(tag, hasTestTag(tag), 48)
            words("text", "Text, to read", title + 40f)
            words("the period's header", hasText(t("Period")), title)
        }
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the choices gone") { app.onAllNodes(hasTestTag("export-all")).fetchSemanticsNodes().isEmpty() }
        back()
        waitFor("the conversation again", hasTestTag("composer"))

        // A poll: whether several answers may be chosen, and when the results show.
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-poll").performClick()
        waitFor("the poll's form", hasTestTag("poll-question"))
        // (Nothing typed, no keyboard to put away: Espresso's way of doing so waits for the
        // window under the dialog to have the focus, which it never gets back while the dialog
        // stands, and gave up after ten seconds.)
        still("poll")
        checks {
            val title = begins(hasTestTag("poll-question"))
            for (choice in listOf("Several answers may be chosen", "Results only when the poll has ended")) {
                rowAtLeast(choice, hasText(t(choice)), 48)
                words(choice, choice, title + 40f)
                assertTrue("$choice: the whole row is the box", node(hasText(t(choice))).config.getOrNull(SemanticsProperties.Role) == Role.Checkbox)
            }
        }
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the poll's form gone") { app.onAllNodes(hasTestTag("poll-question")).fetchSemanticsNodes().isEmpty() }

        // An emoji of one's own: for whom, and as what.
        touchUntil("the picker's tabs", hasContentDescription("Emoji"), hasTestTag("tab-Emoji"))
        waitFor("the way to add one", hasTestTag("add-emoji"))
        app.onNodeWithTag("add-emoji").performClick()
        waitFor("the question", hasTestTag("emoji-mine"))
        // (The room's own emoji, which she may add to, are known a moment later: in each picture alike.)
        try {
            app.waitUntil(10_000) { app.onAllNodes(hasTestTag("emoji-room") and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
        } catch (_: ComposeTimeoutException) {
            // Pictured as it is.
        }
        still("add-emoji")
        checks {
            val title = begins(hasText(t("Add emoji")) and hasAnyAncestor(isDialog()))
            for (tag in listOf("emoji-mine", "emoji-room", "emoji-only", "emoji-both")) rowAtLeast(tag, hasTestTag(tag), 48)
            words("for me", "Me, in every room", title + 40f)
            header("For whom", title)
            header("As", title)
        }
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasTestTag("emoji-mine")).fetchSemanticsNodes().isEmpty() }
        back()
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A new room: in which space, and whether it is encrypted.
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-room"))
        app.onNodeWithTag("start-room").performClick()
        waitFor("the room's name", hasTestTag("room-name"))
        waitFor("the space to put it in", hasTestTag("in-space"))
        closeSoftKeyboard()
        still("new-room")
        checks {
            val field = begins(hasTestTag("room-name"))
            val sealed = hasText(t("End-to-end encrypted"))
            rowAtLeast("encrypted", sealed, 72)
            words("encrypted", sealed, field + 40f)
            assertTrue("the whole row is the box", node(sealed).config.getOrNull(SemanticsProperties.Role) == Role.Checkbox)
            select("in-space", field)
            assertTrue("in no space, to begin with", node(hasTestTag("in-space")).config.getOrNull(SemanticsProperties.EditableText)?.text == t("None"))
        }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // What parental control allows: the room and ada, each with a box at its end.
        openSettings(SettingsPage.PARENTAL)
        app.onNodeWithTag("parental-setup").performScrollTo().performClick()
        fun type(tag: String, code: String) {
            waitFor("the field $tag", hasTestTag(tag))
            app.onNodeWithTag(tag).performTextReplacement(code)
            closeSoftKeyboard()
            Thread.sleep(500)
        }
        type("parental-new-code", "24680")
        app.onNodeWithTag("parental-next").performClick()
        type("parental-new-code-again", "24680")
        app.onNodeWithTag("parental-set-code").performClick()
        waitFor("the code set", hasTestTag("parental-code-set"))
        app.onNodeWithTag("parental-done").performClick()
        waitFor("the way to what is allowed", hasTestTag("parental-choose"))
        app.onNodeWithTag("parental-choose").performScrollTo().performClick()
        waitFor("the room listed", hasTestTag("allow $kiln"))
        waitFor("ada listed", hasTestTag("allow $ada"))
        app.onNodeWithTag("allow $kiln").performClick()
        waitFor("the room ticked", hasTestTag("allow $kiln") and isOn())
        // (Its pictures settled.)
        Thread.sleep(1500)
        still("allowed")
        checks {
            // The bar of a dialog that fills the screen: the cross that leaves it, the title, and
            // Save as words at the bar's end.
            assertTrue("the cross", app.onAllNodes(hasContentDescription(t("Cancel"))).fetchSemanticsNodes().isNotEmpty())
            plainAnswer("saving what is allowed", hasTestTag("parental-save"))
            val width = instrumentation.targetContext.resources.displayMetrics.let { it.widthPixels / it.density }
            val saved = look.end(hasTestTag("parental-save"))
            assertTrue("Save ends at $saved dp, not at the bar's end", saved > width - 24f)
            for (tag in listOf("allow $kiln", "allow $ada")) row(tag, hasTestTag(tag), 72)
            words("the room", hasText("Kiln club") and hasAnyAncestor(hasTestTag("allow $kiln")), 72f)
            assertTrue("the whole row is the box", node(hasTestTag("allow $kiln")).config.getOrNull(SemanticsProperties.Role) == Role.Checkbox)
        }
        app.onNodeWithContentDescription(t("Cancel")).performClick()
        waitUntil("the list gone") { app.onAllNodes(hasTestTag("parental-allowed")).fetchSemanticsNodes().isEmpty() }
    }

    /** Whether the looks are checked as well as shown (false only to take pictures of the look before it). */
    private val checking = true
}
