package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.abs
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Banner
import net.oele.smaltino.ui.BannerAction
import net.oele.smaltino.ui.Brightness
import net.oele.smaltino.ui.DarkColors
import net.oele.smaltino.ui.Drawing
import net.oele.smaltino.ui.LightColors
import net.oele.smaltino.ui.LoadingRows
import net.oele.smaltino.ui.Motion
import net.oele.smaltino.ui.Placement
import net.oele.smaltino.ui.RowDensity
import net.oele.smaltino.ui.RowShape
import net.oele.smaltino.ui.Shown
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.Tone
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The banners and the states of design step 7, drawn alone, with no server: a banner is 56 dp
 * high with one line of words and its actions beside them, its actions under its words where
 * those do not fit beside them; each tone has its ground and its ink in light, dark and black;
 * a banner is one node to a screen reader, heard politely, its actions apart and each 48 dp to
 * touch; placeholder rows are as high as the rows they stand for, one node saying what comes;
 * and nothing that waits shows before its moment has gone by, on the test's own clock. With
 * `-e smaltinoShots 1` every banner is kept as a picture in each brightness (`states-banners-…`).
 */
@RunWith(AndroidJUnit4::class)
class StatesTest {
    @get:Rule
    val compose = createComposeRule()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val shots = InstrumentationRegistry.getArguments().getString("smaltinoShots") != null

    @After
    fun asThePhoneHasIt() {
        instrumentation.runOnMainSync { Appearance.choose(context, Brightness.SYSTEM) }
    }

    /** Within a dp: each measure is rounded to whole pixels. */
    private fun near(expected: Dp, actual: Dp, what: String) =
        assertTrue("$what: $actual, not $expected", abs(actual.value - expected.value) < 1f)

    /** Whether two colours are the same to the eye. */
    private fun same(a: Color, b: Color) = abs(a.red - b.red) + abs(a.green - b.green) + abs(a.blue - b.blue) < 0.03f

    /** The colour the words `text` are drawn in, as laid out. */
    private fun inkOf(text: String): Color {
        val laid = mutableListOf<TextLayoutResult>()
        compose.onNode(hasText(text), useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first().layoutInput.style.color
    }

    /** The ground of what is tagged `tag`, 2 dp in from its top left corner. */
    private fun groundOf(tag: String): Color {
        val shown = compose.onNodeWithTag(tag).captureToImage().toPixelMap()
        val at = (2 * context.resources.displayMetrics.density).toInt()
        return shown[at, at]
    }

    @Test
    fun aBannerIsOneLineHighWhereItsWordsFitBesideItsActionsAndTwoWhereNot() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    Banner(
                        Tone.Info,
                        "Catching up",
                        Modifier.testTag("short"),
                        icon = Drawing.Call,
                        actions = listOf(BannerAction("Join", {}, main = true, tag = "short-join")),
                    )
                    Banner(
                        Tone.Warning,
                        "Confirm it is you to read your message history on this device, and on every other one you sign in on.",
                        Modifier.testTag("long"),
                        icon = Drawing.Unverified,
                        actions = listOf(BannerAction("Verify", {}, main = true, tag = "long-verify")),
                        onDismiss = {},
                    )
                    Banner(Tone.Info, "Offline", Modifier.testTag("plain"))
                }
            }
        }
        // One line with its action beside it: 56, the action at the end and in the middle.
        val short = compose.onNodeWithTag("short").getUnclippedBoundsInRoot()
        near(56.dp, short.height, "a banner of one line with an action")
        val join = compose.onNodeWithTag("short-join").getUnclippedBoundsInRoot()
        near(short.right - 8.dp, join.right, "its action's end")
        // (A button's node is what is drawn, 40 high: its touch reaches 4 beyond it, above and under.)
        near(short.top + 8.dp, join.top, "its action's top, 8 under the banner's")
        // Words that do not fit beside the actions: the actions under them, at the end, "Not now" first.
        val long = compose.onNodeWithTag("long").getUnclippedBoundsInRoot()
        val verify = compose.onNodeWithTag("long-verify").getUnclippedBoundsInRoot()
        val words = compose.onNode(hasText("Confirm it is you", substring = true), useUnmergedTree = true).getUnclippedBoundsInRoot()
        assertTrue("the actions under the words: ${verify.top} against ${words.bottom}", verify.top >= words.bottom)
        near(long.right - 8.dp, verify.right, "the main action's end")
        near(long.bottom - 8.dp, verify.bottom, "the main action's foot, 8 over the banner's")
        val notNow = compose.onNode(hasText(t("Not now")) and hasClickAction()).getUnclippedBoundsInRoot()
        assertTrue("Not now before the main action", notNow.right <= verify.left)
        // The words start 16 after a drawing that starts 16 from the edge.
        near(long.left + 16.dp + 24.dp + 16.dp, words.left, "where the words start")
        // Without actions, as high as its words and 8 above and under: a drawing of none.
        val plain = compose.onNodeWithTag("plain").getUnclippedBoundsInRoot()
        assertTrue("a banner of words only, ${plain.height} high", plain.height < 56.dp && plain.height >= 36.dp)
    }

    /**
     * Actions that do not fit on one line under the words (the new version's three in Dutch,
     * at twice the size of text) go onto as many lines as they need, each whole: none squeezed
     * to a word broken in two or past the banner's side, every line at the end, the main one
     * last. Where they fit, on one line as before.
     */
    @Test
    fun aBannersActionsThatDoNotFitOnOneLineGoWholeOntoMore() {
        val labels = listOf("Later", "Wat is er nieuw", "Installeren")
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                    Column(Modifier.width(380.dp)) {
                        Banner(
                            Tone.Info,
                            "Smaltino 1966 (ca2b606f) is beschikbaar.",
                            Modifier.testTag("three"),
                            icon = Drawing.Download,
                            actions = listOf(
                                BannerAction(labels[1], {}, tag = "three-whats-new"),
                                BannerAction(labels[2], {}, main = true, tag = "three-install"),
                            ),
                            onDismiss = {},
                            dismissLabel = labels[0],
                            placement = Placement.Floating,
                        )
                    }
                }
            }
        }
        val banner = compose.onNodeWithTag("three").getUnclippedBoundsInRoot()
        for (label in labels) {
            val laid = mutableListOf<TextLayoutResult>()
            compose.onNode(hasText(label), useUnmergedTree = true).fetchSemanticsNode()
                .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
            assertEquals("“$label” on one line", 1, laid.first().lineCount)
            val action = compose.onNode(hasText(label) and hasClickAction()).getUnclippedBoundsInRoot()
            assertTrue("“$label” within the banner: $action of $banner", action.left >= banner.left && action.right <= banner.right + 0.5.dp)
        }
        val whatsNew = compose.onNodeWithTag("three-whats-new").getUnclippedBoundsInRoot()
        val install = compose.onNodeWithTag("three-install").getUnclippedBoundsInRoot()
        assertTrue("the main one on a line of its own under the others: $install, $whatsNew", install.top >= whatsNew.bottom)
        near(banner.right - 8.dp, install.right, "the main action at the end")
        near(banner.right - 8.dp, whatsNew.right, "the line above it at the end too")
        if (shots) shot("states-banner-three-actions-large")
    }

    @Test
    fun aBannerIsOneNodeHeardPolitelyItsActionsApartAndLargeEnoughToTouch() {
        compose.setContent {
            SmaltinoTheme {
                Banner(
                    Tone.Error,
                    "Their messages carry a warning until you withdraw the verification or verify them again.",
                    Modifier.testTag("identity"),
                    title = "Ada's identity has changed since you verified them.",
                    icon = Drawing.Unverified,
                    actions = listOf(BannerAction("Withdraw verification", {}, main = true, tag = "settle")),
                    problem = "The server could not be reached.",
                )
            }
        }
        val node = compose.onNodeWithTag("identity").fetchSemanticsNode()
        assertEquals(LiveRegionMode.Polite, node.config.getOrNull(SemanticsProperties.LiveRegion))
        val said = node.config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
        assertTrue("it says $said", said.any { it.startsWith("Ada's identity") } && said.any { it.startsWith("Their messages") })
        assertTrue("and what went wrong: $said", "The server could not be reached." in said)
        // Its words are in no other node; its action is a node of its own, a button.
        assertEquals(1, compose.onAllNodes(hasText("Their messages", substring = true)).fetchSemanticsNodes().size)
        val settle = compose.onNodeWithTag("settle")
        assertTrue("the action can be touched", hasClickAction().matches(settle.fetchSemanticsNode()))
        // (Its touch, the whole of its place: as large as Material's least, whatever is drawn.)
        val touch = settle.fetchSemanticsNode().layoutInfo
        val dp = context.resources.displayMetrics.density
        assertTrue("the action is ${touch.width / dp} by ${touch.height / dp} dp to touch", touch.width / dp >= 47.5f && touch.height / dp >= 47.5f)
        assertTrue("the action's words are its own, not the banner's: $said", "Withdraw verification" !in said)
    }

    /** Each tone's ground and ink, in each brightness. */
    private class Expected(val brightness: Brightness, val info: Pair<Color, Color>, val warning: Pair<Color, Color>, val error: Pair<Color, Color>)

    @Test
    fun eachToneHasItsGroundAndInkInLightDarkAndBlack() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    Banner(Tone.Info, "Catching up", Modifier.testTag("info"))
                    Banner(Tone.Warning, "Offline. Reconnecting", Modifier.testTag("warning"))
                    Banner(Tone.Error, "Sync failed", Modifier.testTag("error"))
                }
            }
        }
        val cases = listOf(
            Expected(
                Brightness.LIGHT,
                LightColors.surfaceContainerHigh to LightColors.onSurface,
                LightColors.primaryContainer to LightColors.onPrimaryContainer,
                LightColors.errorContainer to LightColors.onErrorContainer,
            ),
            Expected(
                Brightness.DARK,
                DarkColors.surfaceContainerHigh to DarkColors.onSurface,
                DarkColors.primaryContainer to DarkColors.onPrimaryContainer,
                DarkColors.errorContainer to DarkColors.onErrorContainer,
            ),
            // Black keeps the dark tones, on its own raised surface (Theme.kt, as the web's).
            Expected(
                Brightness.BLACK,
                Color(0xFF1A1A1A) to DarkColors.onSurface,
                DarkColors.primaryContainer to DarkColors.onPrimaryContainer,
                DarkColors.errorContainer to DarkColors.onErrorContainer,
            ),
        )
        for (case in cases) {
            instrumentation.runOnMainSync { Appearance.choose(context, case.brightness) }
            compose.waitForIdle()
            for ((tag, words, colours) in listOf(
                Triple("info", "Catching up", case.info),
                Triple("warning", "Offline. Reconnecting", case.warning),
                Triple("error", "Sync failed", case.error),
            )) {
                val ground = groundOf(tag)
                assertTrue("$tag in ${case.brightness}: its ground $ground, not ${colours.first}", same(ground, colours.first))
                val ink = inkOf(words)
                assertTrue("$tag in ${case.brightness}: its words in $ink, not ${colours.second}", same(ink, colours.second))
            }
        }
    }

    @Test
    fun placeholderRowsAreAsHighAsTheRowsTheyStandForAndOneNode() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    LoadingRows(RowShape.TwoLine, 3, "Loading rooms…", Modifier.testTag("two"))
                    LoadingRows(RowShape.OneLine, 1, "Loading devices…", Modifier.testTag("one"))
                }
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodes(hasTestTag("two")).fetchSemanticsNodes().any { it.size.height > 0 } }
        near(RowDensity.TwoLine.height * 3, compose.onNodeWithTag("two").getUnclippedBoundsInRoot().height, "three two-line rows")
        near(RowDensity.OneLine.height, compose.onNodeWithTag("one").getUnclippedBoundsInRoot().height, "a one-line row")
        // One node, saying what is on its way.
        val said = compose.onAllNodes(hasAnyAncestor(hasTestTag("two")) or hasTestTag("two"))
            .fetchSemanticsNodes().mapNotNull { it.config.getOrNull(SemanticsProperties.ContentDescription) }.flatten()
        assertEquals(listOf("Loading rooms…"), said)
    }

    @Test
    fun whatWaitsShowsOnlyOnceItsMomentHasGoneBy() {
        compose.mainClock.autoAdvance = false
        compose.setContent {
            SmaltinoTheme {
                Shown { Text("Opening…", Modifier.testTag("late")) }
            }
        }
        compose.mainClock.advanceTimeBy(Motion.medium - 100L)
        assertTrue("shown too soon", compose.onAllNodes(hasTestTag("late")).fetchSemanticsNodes().isEmpty())
        compose.mainClock.advanceTimeBy(200L)
        assertTrue("not shown after its moment", compose.onAllNodes(hasTestTag("late")).fetchSemanticsNodes().isNotEmpty())
        compose.mainClock.autoAdvance = true
    }

    /** A picture of the screen, when asked for: as AppTest's, through the shell. */
    private fun shot(name: String) {
        if (!shots) return
        compose.waitForIdle()
        Thread.sleep(400)
        val folder = "/sdcard/Download/smaltino-shots"
        for (command in listOf("mkdir -p $folder", "screencap -p $folder/$name.png")) {
            ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command)).use { it.readBytes() }
        }
    }

    @Test
    fun everyKindOfBannerInEachBrightness() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    Banner(Tone.Info, "Catching up…", busy = true)
                    Banner(Tone.Warning, "Offline. Reconnecting…", icon = Drawing.Offline)
                    Banner(Tone.Error, "Sync failed: the server answered 500.", icon = Drawing.Warning)
                    Banner(
                        Tone.Warning,
                        "Confirm it is you to read your message history on this device.",
                        icon = Drawing.Unverified,
                        actions = listOf(BannerAction("Verify", {}, main = true)),
                    )
                    Banner(
                        Tone.Info,
                        "Hear of new messages while Smaltino is in the background?",
                        actions = listOf(BannerAction("Turn on", {}, main = true)),
                        onDismiss = {},
                    )
                    Banner(Tone.Info, "1 person asks to join", icon = Drawing.People, actions = listOf(BannerAction("View", {}, main = true)))
                    Banner(
                        Tone.Error,
                        "Their messages carry a warning until you withdraw the verification or verify them again.",
                        title = "Ada's identity has changed since you verified them.",
                        icon = Drawing.Unverified,
                        actions = listOf(BannerAction("Withdraw verification", {}, main = true)),
                    )
                    Banner(
                        Tone.Info,
                        "You are looking at older messages.",
                        actions = listOf(BannerAction("Back to the latest", {}, main = true)),
                        placement = Placement.Foot,
                    )
                    Banner(
                        Tone.Info,
                        "Smaltino 1791 (9fb2495) is available.",
                        icon = Drawing.Download,
                        actions = listOf(BannerAction("Install", {}, main = true)),
                        onDismiss = {},
                        dismissLabel = "Later",
                        placement = Placement.Floating,
                    )
                }
            }
        }
        for ((brightness, look) in listOf(Brightness.LIGHT to "light", Brightness.DARK to "dark", Brightness.BLACK to "black")) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            shot("states-banners-$look")
        }
        // (Pictures only: the measures are the tests above.)
    }
}
