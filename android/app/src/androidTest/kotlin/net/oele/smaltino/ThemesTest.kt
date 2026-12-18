package net.oele.smaltino

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.ThemeChoice
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import net.oele.smaltino.ui.Themes
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The theme is the account's (the design lead, 2026-11-28): smaltino's own with one of its
 * accents, or one of the known colour schemes, chosen in the settings. Each is drawn in its
 * own ground and accent, a scheme that comes in dark only is dark whatever was chosen, and
 * what is chosen here is the account's, which another device of it (the core alone, a peer)
 * reads; what that one chooses, this one shows.
 *
 * With `-e smaltinoShots 1` it also pictures the room list and a conversation in each theme,
 * light and dark where it has both (`theme-<name>-rooms`, `theme-<name>-conversation`).
 */
@RunWith(AndroidJUnit4::class)
class ThemesTest : AppTest() {
    private val context get() = instrumentation.targetContext

    @After
    fun asItComes() {
        // The next tests see smaltino's own again, as the device has it.
        instrumentation.runOnMainSync {
            Appearance.show(context, "smaltino", "gold")
            Appearance.choose(context, Brightness.SYSTEM)
        }
    }

    /** The colour of the window's corner, under the status bar: the page's ground. */
    private fun ground(): Int = app.onAllNodes(isRoot()).onFirst().captureToImage().asAndroidBitmap().getPixel(4, 4)

    /** Whether the heading `title` has the colour `accent` in its words, as drawn. */
    private fun drawnIn(title: String, accent: Color): Boolean {
        val words = app.onAllNodes(hasText(title) and hasAnyAncestor(isHeading()), useUnmergedTree = true).onFirst()
        val image = words.captureToImage().asAndroidBitmap()
        for (x in 0 until image.width) {
            for (y in 0 until image.height) {
                val drawn = Color(image.getPixel(x, y))
                if (abs(drawn.red - accent.red) + abs(drawn.green - accent.green) + abs(drawn.blue - accent.blue) < 0.03f) return true
            }
        }
        return false
    }

    private fun chooseTheme(id: String) {
        app.onNodeWithTag("theme-$id").performScrollTo().performClick()
        app.waitForIdle()
    }

    /** That the page's ground and an accent are `theme`'s, light or dark. */
    private fun shows(what: String, theme: String, accent: String, dark: Boolean) {
        val colours = Themes.colours(theme, accent, dark).scheme
        waitUntil("$what: the ground") { ground() == colours.surface.toArgb() }
        app.onAllNodes(hasText("Theme") and hasAnyAncestor(isHeading()), useUnmergedTree = true).onFirst().performScrollTo()
        waitUntil("$what: the header in the accent") { drawnIn("Theme", colours.primary) }
    }

    @Test
    fun aThemeIsChosenAndIsTheAccountsOnEveryDevice() {
        register("tilde$run", "tilde-secret-1")
        signIn("tilde$run", "tilde-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        // Another device of the account: the core alone.
        val other = peer("tilde$run", "tilde-secret-1")
        instrumentation.runOnMainSync { Appearance.choose(context, Brightness.LIGHT) }
        app.onNodeWithContentDescription("Account").performClick()
        accountTab("settings")
        waitFor("the themes", hasTestTag("theme-solarized"))
        // As it comes: Smaltino's own, with the gold, by the app's name as it is written.
        shows("smaltino", "smaltino", "gold", dark = false)
        waitFor("Smaltino's own theme, by its name", hasTestTag("theme-smaltino") and hasText("Smaltino"))

        // Solarized, in light as light is chosen: the account keeps it.
        chooseTheme("solarized")
        shows("Solarized Light", "solarized", "gold", dark = false)
        waitUntil("the other device to know of Solarized") { runBlocking { other.themeChoice() } == ThemeChoice("solarized", "gold") }
        // No accent of smaltino's in it, and no black.
        assertTrue("no accents in Solarized", app.onAllNodes(hasTestTag("accents")).fetchSemanticsNodes().isEmpty())
        assertTrue("no black in Solarized", app.onAllNodes(hasTestTag("appearance-black")).fetchSemanticsNodes().isEmpty())

        // Dracula is dark only: dark although light is chosen, and no choice of light or dark.
        chooseTheme("dracula")
        shows("Dracula", "dracula", "gold", dark = true)
        waitFor("word that it is dark only", hasText("Dracula comes in dark only."))
        assertTrue("no choice of light or dark", app.onAllNodes(hasTestTag("appearance")).fetchSemanticsNodes().isEmpty())
        waitUntil("the other device to know of Dracula") { runBlocking { other.themeChoice() } == ThemeChoice("dracula", "gold") }

        // smaltino's own again, with teal: its grey grounds, the teal as the accent.
        chooseTheme("smaltino")
        app.onNodeWithTag("accent-teal").performScrollTo().performClick()
        shows("smaltino with teal", "smaltino", "teal", dark = false)
        waitUntil("the other device to know of the teal") { runBlocking { other.themeChoice() } == ThemeChoice("smaltino", "teal") }

        // Chosen on the other device: shown here as it arrives.
        runBlocking { other.setThemeChoice(ThemeChoice("nord", "teal")) }
        shows("Nord, chosen elsewhere", "nord", "teal", dark = true)
        assertEquals("Nord", "nord", Appearance.theme)
    }

    /** Pictures of the room list and a conversation in every theme: only with `-e smaltinoShots 1`. */
    @Test
    fun everyThemePictured() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("smaltinoShots") != null)
        val ada = register("ada$run", "ada-secret-1")
        register("bob$run", "bob-secret-1")
        signIn("ada$run", "ada-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val bob = peer("bob$run", "bob-secret-1")
        val ownOther = peer("ada$run", "ada-secret-1")
        val room = runBlocking { bob.createRoom("Glaze notes", listOf(ada), false, null) }
        runBlocking { bob.createRoom("Kiln log", listOf(ada), false, null) }
        waitFor("the invitation", hasText("Glaze notes"))
        runBlocking { ownOther.joinRoom(room) }
        val bobs = runBlocking { bob.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }
        val adas = runBlocking { ownOther.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }
        runBlocking { bobs.sendText("The celadon came out greener than the test tile.") }
        runBlocking { adas.sendText("Two coats on the rim next time?") }
        runBlocking { bobs.sendText("**Yes**: and fire it to cone 10. Notes at https://example.org/glaze") }
        waitFor("the room in the list", hasText("Glaze notes"))
        val looks = buildList {
            add(Triple("smaltino-light", "smaltino" to "gold", Brightness.LIGHT))
            add(Triple("smaltino-dark", "smaltino" to "gold", Brightness.DARK))
            add(Triple("smaltino-teal-light", "smaltino" to "teal", Brightness.LIGHT))
            for (offered in Themes.offered.drop(1)) {
                if (offered.light) {
                    add(Triple("${offered.id}-light", offered.id to "gold", Brightness.LIGHT))
                    add(Triple("${offered.id}-dark", offered.id to "gold", Brightness.DARK))
                } else {
                    add(Triple(offered.id, offered.id to "gold", Brightness.SYSTEM))
                }
            }
        }
        for ((name, theme, brightness) in looks) {
            instrumentation.runOnMainSync {
                Appearance.show(context, theme.first, theme.second)
                Appearance.choose(context, brightness)
            }
            app.waitForIdle()
            Thread.sleep(800)
            shotNow("theme-$name-rooms")
            app.onNodeWithText("Glaze notes").performClick()
            waitFor("the conversation", hasTestTag("composer"))
            waitFor("what was said", hasText("Two coats on the rim next time?"))
            app.waitForIdle()
            Thread.sleep(800)
            shotNow("theme-$name-conversation")
            back()
            waitFor("the list", hasText("Kiln log"))
        }
    }
}
