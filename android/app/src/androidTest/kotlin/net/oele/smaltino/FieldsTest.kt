package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.width
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.abs
import net.oele.smaltino.core.ShowMedia
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import net.oele.smaltino.ui.Chip
import net.oele.smaltino.ui.ChipKind
import net.oele.smaltino.ui.ChipSet
import net.oele.smaltino.ui.DarkColors
import net.oele.smaltino.ui.FieldKind
import net.oele.smaltino.ui.LightColors
import net.oele.smaltino.ui.MediaChoices
import net.oele.smaltino.ui.SearchField
import net.oele.smaltino.ui.SearchSize
import net.oele.smaltino.ui.Segmented
import net.oele.smaltino.ui.Select
import net.oele.smaltino.ui.SelectOption
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.TextInput
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The fields of design step 8, drawn alone, with no server: a field is Material's outlined
 * one, 56 high (its label standing on its top edge above that), its help, error and count
 * under it where its own words begin; its edge and label at rest, focused, in error and
 * disabled in light, dark and black; an error marks the field and goes again; typing stops
 * at a limit and at a code's digits; a day is one button. A search is a pill of 48 (40 in a
 * picker) on a ground of its own, a shade higher while focused; its cross is there only with
 * words, empties the field and leaves it focused, and is touched over 48 dp.
 *
 * And the choices of step 8b: a select is such a field (56), read-only, with a Down of 24 12 in
 * from its end, that opens its menu with a touch, a key or a screen reader's "expand", and
 * says whether it is open; a segmented choice is drawn 40 high and touched over 48, its
 * segments as wide as each other, radio buttons, the chosen one on the secondary container
 * with no tick; a chip is drawn 32 high and touched over 48, 8 from the next, chosen on the
 * secondary container with no edge and no tick, unchosen outlined in the outline-variant,
 * each kind what it is to a screen reader. With `-e smaltinoShots 1` the fields and the
 * choices are kept as a picture in each brightness (`fields-components-…`, `choices-components-…`).
 */
@RunWith(AndroidJUnit4::class)
class FieldsTest {
    @get:Rule
    val compose = createComposeRule()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val shots = InstrumentationRegistry.getArguments().getString("smaltinoShots") != null
    private val density get() = context.resources.displayMetrics.density

    @After
    fun asThePhoneHasIt() {
        instrumentation.runOnMainSync { Appearance.choose(context, Brightness.SYSTEM) }
        // Back to touch, which the system holds for every window: left in its keyboard mode,
        // the tests after this one found a dialog's first button focused, and lit.
        instrumentation.setInTouchMode(true)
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

    /** Where `tag` is, in dp. */
    private fun bounds(tag: String) = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot()

    /** How far down a labelled field the middle of its outline is: the label's half line, and 28. */
    private val outlineMiddle get() = ((labelOver.value + 28f) * density).toInt()

    /** The colour of a labelled field's edge: `inset` pixels in from its start, half way down its outline. */
    private fun edgeOf(tag: String, inset: Int = 1): Color {
        val shown = compose.onNodeWithTag(tag).captureToImage().toPixelMap()
        return shown[inset, outlineMiddle]
    }

    /** The ground of a search, 4 dp in from its start, half way down. */
    private fun groundOf(tag: String): Color {
        val shown = compose.onNodeWithTag(tag).captureToImage().toPixelMap()
        return shown[(4 * density).toInt(), shown.height / 2]
    }

    /** Half a line of the label that stands on a field's top edge: what Material puts above the outline. */
    private var labelOver = 0.dp

    private fun brightnesses() = listOf(Brightness.LIGHT, Brightness.DARK, Brightness.BLACK)

    /** The colours of the theme in a brightness, black as Theme.kt makes it. */
    private fun scheme(brightness: Brightness): ColorScheme = when (brightness) {
        Brightness.LIGHT -> LightColors
        Brightness.DARK -> DarkColors
        else -> DarkColors.copy(background = Color.Black, surfaceContainerHigh = Color(0xFF1A1A1A), surfaceContainerHighest = Color(0xFF222222))
    }

    @Test
    fun aFieldIs56HighWithItsHelpUnderItWhereItsWordsBegin() {
        compose.setContent {
            SmaltinoTheme {
                labelOver = with(androidx.compose.ui.platform.LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() } / 2
                Column(Modifier.padding(16.dp)) {
                    TextInput("", {}, Modifier.testTag("named"), name = "New keyword", placeholder = "A word of your own")
                    TextInput("Ada", {}, Modifier.testTag("labelled"), label = "Name")
                    TextInput(
                        "ada@example.org",
                        {},
                        Modifier.testTag("helped"),
                        label = "Email address",
                        supporting = "Your server mails a code to it, to be sure it is yours.",
                    )
                }
            }
        }
        // Without a label: the outline alone, 56. With one: its half line above that.
        near(56.dp, bounds("named").height, "a field with no label")
        near(56.dp + labelOver, bounds("labelled").height, "a field with a label")
        // Its name, for a screen reader, where there is no label; the placeholder says what goes in.
        val named = compose.onNodeWithTag("named").fetchSemanticsNode()
        assertEquals(listOf("New keyword"), named.config.getOrNull(SemanticsProperties.ContentDescription))
        assertTrue("the placeholder shown", compose.onAllNodes(hasText("A word of your own"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        // Help under the outline, 4 below it, where the field's words begin (16 in), in on-surface-variant.
        val field = bounds("helped")
        val help = compose.onNode(hasText("Your server mails", substring = true), useUnmergedTree = true).getUnclippedBoundsInRoot()
        near(field.top + labelOver + 56.dp + 4.dp, help.top, "the help's top")
        near(field.left + 16.dp, help.left, "where the help begins")
        assertTrue("the help in on-surface-variant", same(inkOf("Your server mails a code to it, to be sure it is yours."), LightColors.onSurfaceVariant) || same(inkOf("Your server mails a code to it, to be sure it is yours."), DarkColors.onSurfaceVariant))
    }

    @Test
    fun anErrorMarksTheFieldUnderItAndGoesWhenItIsPutRight() {
        var error by mutableStateOf<String?>(null)
        var urgent by mutableStateOf(false)
        compose.setContent {
            SmaltinoTheme {
                labelOver = with(androidx.compose.ui.platform.LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() } / 2
                Column(Modifier.padding(16.dp)) {
                    TextInput("secret", {}, Modifier.testTag("again"), label = "New password again", error = error, urgent = urgent, kind = FieldKind.Password)
                    TextInput("27 Oct", {}, Modifier.testTag("first"), label = "First day", error = error, saysError = false, kind = FieldKind.Day)
                }
            }
        }
        val words = "The two new passwords are not the same."
        fun marked(tag: String) = compose.onNodeWithTag(tag).fetchSemanticsNode().config.contains(SemanticsProperties.Error)
        assertTrue("not marked to begin with", !marked("again") && !marked("first"))
        near(56.dp + labelOver, bounds("again").height, "with no error, no line under it")

        error = words
        compose.waitForIdle()
        assertTrue("the field marked in error", marked("again"))
        val said = compose.onNode(hasText(words), useUnmergedTree = true)
        val under = said.getUnclippedBoundsInRoot()
        val field = bounds("again")
        near(field.top + labelOver + 56.dp + 4.dp, under.top, "the error under the outline")
        near(field.left + 16.dp, under.left, "where the error begins")
        assertTrue("in the error colour", same(inkOf(words), LightColors.error) || same(inkOf(words), DarkColors.error))
        assertEquals("heard politely", LiveRegionMode.Polite, said.fetchSemanticsNode().config.getOrNull(SemanticsProperties.LiveRegion))
        // One error under two fields: the other is marked with it, and does not say it again.
        assertTrue("the day marked too", marked("first"))
        assertEquals("said once", 1, compose.onAllNodes(hasText(words), useUnmergedTree = true).fetchSemanticsNodes().size)

        // Where the user just did what failed: heard at once.
        urgent = true
        compose.waitForIdle()
        assertEquals("heard at once", LiveRegionMode.Assertive, compose.onNode(hasText(words), useUnmergedTree = true).fetchSemanticsNode().config.getOrNull(SemanticsProperties.LiveRegion))

        // Put right: the error and the line under the field go.
        error = null
        compose.waitForIdle()
        assertTrue("no longer marked", !marked("again") && !marked("first"))
        assertTrue("the words gone", compose.onAllNodes(hasText(words), useUnmergedTree = true).fetchSemanticsNodes().isEmpty())
        near(56.dp + labelOver, bounds("again").height, "the line folded away")
    }

    /** The colours expected of a field's edge and label in each of its states. */
    @Test
    fun aFieldsEdgeAndLabelAtRestFocusedInErrorAndDisabledInLightDarkAndBlack() {
        compose.setContent {
            SmaltinoTheme {
                labelOver = with(androidx.compose.ui.platform.LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() } / 2
                Surface(color = MaterialTheme.colorScheme.background) {
                    Column(Modifier.padding(16.dp)) {
                        TextInput("Ada", {}, Modifier.testTag("rest"), label = "At rest")
                        TextInput("Ada", {}, Modifier.testTag("focus"), label = "Focused")
                        TextInput("Ada", {}, Modifier.testTag("error"), label = "In error", error = "Not this one.")
                        TextInput("Ada", {}, Modifier.testTag("disabled"), label = "Disabled", enabled = false)
                    }
                }
            }
        }
        compose.onNodeWithTag("focus").requestFocus()
        compose.waitForIdle()
        compose.onNodeWithTag("focus").assertIsFocused()
        for (brightness in brightnesses()) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            compose.waitForIdle()
            val colours = scheme(brightness)
            val background = if (brightness == Brightness.BLACK) Color.Black else colours.background
            for ((tag, edge, label) in listOf(
                Triple("rest", colours.outline, "At rest" to colours.onSurfaceVariant),
                Triple("focus", colours.primary, "Focused" to colours.primary),
                Triple("error", colours.error, "In error" to colours.error),
                Triple("disabled", colours.onSurface.copy(alpha = 0.12f).compositeOver(background), "Disabled" to colours.onSurface),
            )) {
                val drawn = edgeOf(tag)
                assertTrue("$tag in $brightness: its edge $drawn, not $edge", same(drawn, edge))
                val ink = inkOf(label.first)
                assertTrue("$tag in $brightness: its label in $ink, not ${label.second}", same(ink, label.second))
            }
            // A disabled field's words at 38%.
            assertTrue("the disabled label at 38%", abs(inkOf("Disabled").alpha - 0.38f) < 0.02f)
        }
        // The focused edge is 2 wide (black's primary is dark's): 1.5 dp in it is still primary.
        val inside = edgeOf("focus", (1.5f * density).toInt())
        assertTrue("2 wide when focused: $inside", same(inside, DarkColors.primary))
    }

    @Test
    fun theCountShowsFromEightyPercentOfTheLimitAndTypingStopsThere() {
        var text by mutableStateOf("a".repeat(63))
        var code by mutableStateOf("")
        compose.setContent {
            SmaltinoTheme {
                Column(Modifier.padding(16.dp)) {
                    TextInput(text, { text = it }, Modifier.testTag("status"), label = "Status", limit = 80)
                    TextInput(code, { code = it }, Modifier.testTag("code"), label = "A code of five digits", kind = FieldKind.Code(5, hidden = true))
                }
            }
        }
        assertTrue("no count at 63 of 80", compose.onAllNodes(hasTestTag("field-count"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty())
        compose.onNodeWithTag("status").performTextReplacement("a".repeat(64))
        compose.waitForIdle()
        val count = compose.onNode(hasTestTag("field-count"), useUnmergedTree = true)
        assertTrue("the count from 64", compose.onAllNodes(hasText("64/80"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertEquals(listOf(t("{n} of {limit} characters", "n" to 64, "limit" to 80)), count.fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription))
        // At the line's end, as far in from the field's end as the words are from its start.
        near(bounds("status").right - 16.dp, count.getUnclippedBoundsInRoot().right, "the count's end")
        // More than the limit is cut there.
        compose.onNodeWithTag("status").performTextReplacement("b".repeat(100))
        compose.waitForIdle()
        assertEquals(80, text.length)
        assertTrue("the count at the limit", compose.onAllNodes(hasText("80/80"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        // A code: its digits only, so many at most.
        compose.onNodeWithTag("code").performTextReplacement("12a3-45678")
        compose.waitForIdle()
        assertEquals("12345", code)
    }

    @Test
    fun aDayIsOneButtonThatSaysItsNameAndDay() {
        var opened by mutableIntStateOf(0)
        compose.setContent {
            SmaltinoTheme {
                Column(Modifier.padding(16.dp)) {
                    TextInput("27 October 2026", {}, Modifier.testTag("day"), label = "First day", kind = FieldKind.Day, onClick = { opened++ })
                }
            }
        }
        val day = compose.onNodeWithTag("day").fetchSemanticsNode()
        assertTrue("a button", hasClickAction().matches(day))
        assertEquals(Role.Button, day.config.getOrNull(SemanticsProperties.Role))
        assertEquals(listOf("First day"), day.config.getOrNull(SemanticsProperties.ContentDescription))
        assertEquals("27 October 2026", day.config.getOrNull(SemanticsProperties.StateDescription))
        compose.onNodeWithTag("day").performClick()
        compose.waitForIdle()
        assertEquals("the picker asked for", 1, opened)
    }

    @Test
    fun aSearchIsAPillOf48Or40OnItsOwnGroundAShadeHigherWhileFocused() {
        compose.setContent {
            SmaltinoTheme {
                Surface(color = MaterialTheme.colorScheme.background) {
                    Column(Modifier.padding(16.dp)) {
                        SearchField("", {}, "Search", "regular")
                        Spacer(Modifier.height(16.dp))
                        SearchField("", {}, "Search emoji", "compact", size = SearchSize.Compact)
                    }
                }
            }
        }
        near(48.dp, bounds("regular").height, "a search")
        near(40.dp, bounds("compact").height, "a search in a picker")
        // Its placeholder is its name while it is empty.
        assertTrue("named by its placeholder", hasText("Search").matches(compose.onNodeWithTag("regular").fetchSemanticsNode()))
        for (brightness in brightnesses()) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            compose.waitForIdle()
            val colours = scheme(brightness)
            for (tag in listOf("regular", "compact")) {
                val ground = groundOf(tag)
                assertTrue("$tag in $brightness: its ground $ground, not ${colours.surfaceContainerHigh}", same(ground, colours.surfaceContainerHigh))
            }
            assertTrue("$brightness: the placeholder in on-surface-variant", same(inkOf("Search"), colours.onSurfaceVariant))
        }
        compose.onNodeWithTag("regular").requestFocus()
        compose.waitForIdle()
        for (brightness in brightnesses()) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            compose.waitForIdle()
            val ground = groundOf("regular")
            val colours = scheme(brightness)
            assertTrue("focused in $brightness: its ground $ground, not ${colours.surfaceContainerHighest}", same(ground, colours.surfaceContainerHighest))
        }
    }

    @Test
    fun theCrossIsThereOnlyWithWordsEmptiesTheFieldKeepsItsFocusAndIsTouchedOver48() {
        var sought by mutableStateOf("")
        var picked by mutableStateOf("")
        var cleared by mutableIntStateOf(0)
        compose.setContent {
            SmaltinoTheme {
                Column(Modifier.padding(16.dp)) {
                    SearchField(sought, { sought = it }, "Search", "search", onClear = { cleared++ })
                    Spacer(Modifier.height(24.dp))
                    SearchField(picked, { picked = it }, "Search emoji", "emoji-search", size = SearchSize.Compact)
                }
            }
        }
        fun crosses(tag: String) = compose.onAllNodes(hasTestTag("$tag-clear")).fetchSemanticsNodes()
        assertTrue("no cross while empty", crosses("search").isEmpty())
        compose.onNodeWithTag("search").requestFocus()
        compose.onNodeWithTag("search").performTextReplacement("kiln")
        compose.waitForIdle()
        assertEquals("one cross with words", 1, crosses("search").size)
        // Its name, and its touch: the whole of its place, 48 by 48.
        val cross = compose.onNodeWithTag("search-clear").fetchSemanticsNode()
        assertEquals(listOf(t("Clear")), cross.config.getOrNull(SemanticsProperties.ContentDescription))
        val touch = cross.layoutInfo
        assertTrue("the cross ${touch.width / density} by ${touch.height / density} dp to touch", touch.width / density >= 47.5f && touch.height / density >= 47.5f)
        // Drawn 40 wide (what its node's bounds are) in its place of 48 at the pill's end: 4 in
        // from it. A touch 2 dp before what is drawn, in its 48, empties the field and leaves it
        // focused.
        near(bounds("search").right - 4.dp, bounds("search-clear").right, "the cross's end")
        fun touchBeside(field: String) {
            val pill = bounds(field)
            val reach = bounds("$field-clear").left - 2.dp - pill.left
            compose.onNodeWithTag(field).performTouchInput { click(Offset(reach.toPx(), centerY)) }
            compose.waitForIdle()
        }
        touchBeside("search")
        assertEquals("emptied", "", sought)
        assertEquals("told", 1, cleared)
        compose.onNodeWithTag("search").assertIsFocused()
        assertTrue("the cross gone with the words", crosses("search").isEmpty())

        // In a picker's pill of 40 the cross is drawn 40 high, and reached the same way.
        compose.onNodeWithTag("emoji-search").requestFocus()
        compose.onNodeWithTag("emoji-search").performTextReplacement("grin")
        compose.waitForIdle()
        val place = compose.onNodeWithTag("emoji-search-clear").fetchSemanticsNode().layoutInfo
        assertTrue("its place ${place.width / density} wide", place.width / density >= 47.5f)
        touchBeside("emoji-search")
        assertEquals("emptied by a touch beside the drawn cross", "", picked)
        compose.onNodeWithTag("emoji-search").assertIsFocused()
    }

    /**
     * How high the place of what `tag` is, in dp: what a touch reaches. A chip's or a
     * segment's is 48, what is drawn of it (its bounds) less, in its middle.
     */
    private fun touchedHeight(tag: String): Dp = (compose.onNodeWithTag(tag).fetchSemanticsNode().layoutInfo.height / density).dp

    /** How the app is used: by touch, or with a keyboard (set by the content of each test). */
    private var inputs: InputModeManager? = null

    /**
     * Enter on `tag`, with the keyboard: the app in its keyboard mode first, as a hardware
     * keyboard puts it (in touch mode a button takes no focus), then focused, as Tab leaves it.
     */
    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    private fun enterOn(tag: String) {
        instrumentation.runOnMainSync { inputs?.requestInputMode(InputMode.Keyboard) }
        compose.onNodeWithTag(tag).requestFocus()
        compose.waitForIdle()
        compose.onNodeWithTag(tag).assertIsFocused()
        compose.onNodeWithTag(tag).performKeyInput { pressKey(Key.Enter) }
        compose.waitForIdle()
    }

    /** The colour of what `tag` draws `inset` pixels in from its start, half way down. */
    private fun colourAt(tag: String, inset: Int): Color {
        val shown = compose.onNodeWithTag(tag).captureToImage().toPixelMap()
        return shown[inset, shown.height / 2]
    }

    @Test
    fun aSelectIsAFieldThatOpensItsMenuAndSaysWhetherItIsOpen() {
        var chosen by mutableStateOf("roboto")
        compose.setContent {
            SmaltinoTheme {
                labelOver = with(androidx.compose.ui.platform.LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() } / 2
                Column(Modifier.padding(16.dp)) {
                    Select(
                        "Typeface of conversations",
                        chosen,
                        listOf(SelectOption("roboto", "Roboto", tag = "face-roboto"), SelectOption("inter", "Inter", tag = "face-inter")),
                        { chosen = it },
                        Modifier.fillMaxWidth().testTag("select"),
                    )
                    Select("Write messages", "admin", listOf(SelectOption("admin", "Admins only")), {}, Modifier.fillMaxWidth().testTag("held"), enabled = false)
                }
            }
        }
        fun node() = compose.onNodeWithTag("select").fetchSemanticsNode()
        fun open() = compose.onAllNodes(hasTestTag("face-inter")).fetchSemanticsNodes().isNotEmpty()
        // A field of 56 (its label on its top edge above that), its value in it, read-only.
        near(56.dp + labelOver, bounds("select").height, "a select")
        assertTrue("its value", hasText("Roboto").matches(node()))
        assertTrue("its label", hasText("Typeface of conversations").matches(node()))
        // Its Down: 24, 12 in from its end.
        val down = compose.onNode(hasTestTag("opens") and hasAnyAncestor(hasTestTag("select")), useUnmergedTree = true).getUnclippedBoundsInRoot()
        near(24.dp, down.width, "the Down's size")
        near(bounds("select").right - 12.dp, down.right, "the Down's end")
        // A drop-down list to a screen reader, closed: it can be expanded.
        assertEquals(Role.DropdownList, node().config.getOrNull(SemanticsProperties.Role))
        assertTrue("closed: it can be expanded", node().config.contains(SemanticsActions.Expand) && !node().config.contains(SemanticsActions.Collapse))
        assertFalse("no menu yet", open())

        // A touch opens it; it says so; a value chosen closes it.
        compose.onNodeWithTag("select").performClick()
        compose.waitForIdle()
        assertTrue("open", open())
        assertTrue("open: it can be collapsed", node().config.contains(SemanticsActions.Collapse) && !node().config.contains(SemanticsActions.Expand))
        compose.onNodeWithTag("face-inter").performClick()
        compose.waitForIdle()
        assertEquals("inter", chosen)
        assertFalse("closed once chosen", open())
        assertTrue("the value shown", hasText("Inter").matches(node()))

        // A screen reader's expand and collapse.
        compose.onNodeWithTag("select").performSemanticsAction(SemanticsActions.Expand)
        compose.waitForIdle()
        assertTrue("opened by a screen reader", open())
        compose.onNodeWithTag("select").performSemanticsAction(SemanticsActions.Collapse)
        compose.waitForIdle()
        assertFalse("closed by a screen reader", open())

        // With the keyboard: focused, Enter opens it.
        compose.onNodeWithTag("select").requestFocus()
        compose.onNodeWithTag("select").performKeyInput { pressKey(Key.Enter) }
        compose.waitForIdle()
        assertTrue("opened with Enter", open())
        compose.onNodeWithTag("face-roboto").performClick()
        compose.waitForIdle()
        assertEquals("roboto", chosen)

        // One that cannot be changed cannot be opened.
        val held = compose.onNodeWithTag("held").fetchSemanticsNode()
        assertFalse("held: nothing to expand", held.config.contains(SemanticsActions.Expand))
        assertTrue("held: disabled", held.config.contains(SemanticsProperties.Disabled))
    }

    @Test
    fun aSegmentedChoiceIs40HighTouchedOver48ItsChosenOneTonalWithNoTick() {
        var chosen by mutableStateOf("light")
        compose.setContent {
            inputs = LocalInputModeManager.current
            SmaltinoTheme {
                Surface(color = MaterialTheme.colorScheme.background) {
                    Column(Modifier.padding(16.dp)) {
                        Segmented(
                            chosen,
                            listOf("system" to "System", "light" to "Light", "dark" to "Dark", "black" to "Black"),
                            { chosen = it },
                            Modifier.testTag("segments"),
                            label = "Appearance",
                            tag = { "seg-$it" },
                        )
                    }
                }
            }
        }
        val tags = listOf("seg-system", "seg-light", "seg-dark", "seg-black")
        // Touched over 48, drawn 40; as wide as each other, filling the row.
        for (tag in tags) {
            near(48.dp, touchedHeight(tag), "$tag touched over")
            near(40.dp, bounds(tag).height, "$tag drawn")
        }
        val widths = tags.map { bounds(it).width }
        assertTrue("as wide as each other: $widths", widths.all { abs(it.value - widths[0].value) < 1.5f })
        assertTrue("filling the row", abs(bounds("segments").width.value - widths.sumOf { it.value.toDouble() }.toFloat()) < 4f)
        // Radio buttons in a group named by its label, the chosen one selected.
        assertEquals(listOf("Appearance"), compose.onNodeWithTag("segments").fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription))
        for (tag in tags) {
            val node = compose.onNodeWithTag(tag).fetchSemanticsNode()
            assertEquals("$tag a radio button", Role.RadioButton, node.config.getOrNull(SemanticsProperties.Role))
            assertEquals("$tag chosen or not", tag == "seg-light", node.config.getOrNull(SemanticsProperties.Selected))
        }
        // No tick: the chosen one's words stand in its middle, as the others' do.
        val words = compose.onNode(hasText("Light"), useUnmergedTree = true).getUnclippedBoundsInRoot()
        val segment = bounds("seg-light")
        near((segment.left + segment.right) / 2, (words.left + words.right) / 2, "the chosen one's words in its middle")
        // The chosen one on the secondary container, its words in their on-colour; the others
        // not on it; in light, dark and black.
        for (brightness in brightnesses()) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            compose.waitForIdle()
            val colours = scheme(brightness)
            val inside = (6 * density).toInt()
            val ground = colourAt("seg-light", inside)
            assertTrue("$brightness: the chosen one on $ground, not ${colours.secondaryContainer}", same(ground, colours.secondaryContainer))
            assertTrue("$brightness: an unchosen one not tonal", !same(colourAt("seg-dark", inside), colours.secondaryContainer))
            assertTrue("$brightness: the chosen one's words", same(inkOf("Light"), colours.onSecondaryContainer))
        }
        // A touch chooses; and with the keyboard, Enter on the focused one.
        compose.onNodeWithTag("seg-dark").performClick()
        compose.waitForIdle()
        assertEquals("dark", chosen)
        assertEquals(true, compose.onNodeWithTag("seg-dark").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Selected))
        enterOn("seg-black")
        assertEquals("black", chosen)
    }

    @Test
    fun mediaChoicesKeepTheirFullLabelsOnANarrowScreen() {
        var chosen by mutableStateOf(ShowMedia.PRIVATE_ROOMS)
        var scale by mutableStateOf(1f)
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        // A screen of 320 dp, with the settings page and card each inset by 16 dp.
                        Column(Modifier.widthIn(max = 320.dp).padding(32.dp)) {
                            MediaChoices(chosen) { chosen = it }
                        }
                    }
                }
            }
        }
        val labels = listOf("always" to t("Always"), "private_rooms" to t("In private rooms"), "never" to t("Never"))
        fun checkLabels(selected: String) {
            compose.waitForIdle()
            val width = bounds("show-media").width
            assertTrue("the choice fits the narrow card: $width", width <= 257.dp)
            for ((option, words) in labels) {
                val tag = "show-media-$option"
                val button = compose.onNodeWithTag(tag).fetchSemanticsNode()
                assertEquals(Role.RadioButton, button.config.getOrNull(SemanticsProperties.Role))
                assertEquals("$tag selected", option == selected, button.config.getOrNull(SemanticsProperties.Selected))
                assertTrue("$tag accessible label", hasText(words).matches(button))
                // As high as each other (two lines of label-large), whichever of them takes both.
                // (A line grows with its letters, 14 to 20, and not as 20.sp would by itself:
                // Android makes larger letters grow less than small ones.)
                val high = with(Density(compose.density.density, scale)) { 14.sp.toDp() * (20f / 14f) * 2 }
                near(high, bounds(tag).height, "$tag drawn")
                near(maxOf(48.dp, high), touchedHeight(tag), "$tag touched over")
                // Semantics still carries the full string when the last word is drawn as an ellipsis.
                val laid = mutableListOf<TextLayoutResult>()
                compose.onNode(hasText(words) and hasAnyAncestor(hasTestTag(tag)), useUnmergedTree = true)
                    .fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
                val text = laid.single()
                // (Not `hasVisualOverflow`: see TabsTest.)
                assertFalse("$tag clipped", text.didOverflowHeight)
                assertTrue("$tag on two lines at most", text.lineCount <= 2)
                assertFalse("$tag cut short", (0 until text.lineCount).any { text.isLineEllipsized(it) })
            }
        }
        checkLabels("private_rooms")
        shot("choices-components-media-private")
        compose.onNodeWithTag("show-media-never").performClick()
        checkLabels("never")
        shot("choices-components-media-never")
        compose.runOnIdle { scale = 1.15f }
        checkLabels("never")
        shot("choices-components-media-larger-text")
    }

    @Test
    fun atAnAccessibilitySizeASegmentedChoiceIsChipsThatWrapWhole() {
        var chosen by mutableStateOf("light")
        var scale by mutableStateOf(1f)
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        Column(Modifier.widthIn(max = 360.dp).padding(16.dp)) {
                            Segmented(
                                chosen,
                                listOf("system" to "System", "light" to "Light", "dark" to "Dark", "black" to "Black"),
                                { chosen = it },
                                Modifier.testTag("segments"),
                                label = "Appearance",
                                tag = { "seg-$it" },
                            )
                        }
                    }
                }
            }
        }
        val tags = listOf("seg-system", "seg-light", "seg-dark", "seg-black")
        val words = listOf("System", "Light", "Dark", "Black")
        // At the usual size, segments: on one line, drawn 40 high.
        assertTrue("segments on one line", tags.map { bounds(it).top }.distinct().size == 1)
        near(40.dp, bounds("seg-light").height, "a segment drawn")
        // At twice the size, a chip each, the chosen one ticked, the words of each on one line,
        // whole, and a chip that does not fit on the next line; radio buttons in a group named
        // by its label still, each touched over 48.
        scale = 2f
        compose.waitForIdle()
        for (word in words) {
            val laid = mutableListOf<TextLayoutResult>()
            compose.onNode(hasText(word), useUnmergedTree = true).fetchSemanticsNode()
                .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
            assertEquals("$word on one line, whole", 1, laid.first().lineCount)
        }
        assertTrue("the chips on more than one line", tags.map { bounds(it).top }.distinct().size > 1)
        assertEquals(listOf("Appearance"), compose.onNodeWithTag("segments").fetchSemanticsNode().config.getOrNull(SemanticsProperties.ContentDescription))
        for (tag in tags) {
            val node = compose.onNodeWithTag(tag).fetchSemanticsNode()
            assertEquals("$tag a radio button", Role.RadioButton, node.config.getOrNull(SemanticsProperties.Role))
            assertEquals("$tag chosen or not", tag == "seg-light", node.config.getOrNull(SemanticsProperties.Selected))
            assertTrue("$tag touched over 48: ${touchedHeight(tag)}", touchedHeight(tag) >= 48.dp - 0.5.dp)
        }
        // The chosen one's tick before its words: they begin further in than another's.
        fun inset(tag: String, word: String) = compose.onNode(hasText(word), useUnmergedTree = true).getUnclippedBoundsInRoot().left - bounds(tag).left
        assertTrue("the chosen one ticked", inset("seg-light", "Light") > inset("seg-dark", "Dark") + 12.dp)
        // A touch chooses.
        compose.onNodeWithTag("seg-dark").performClick()
        compose.waitForIdle()
        assertEquals("dark", chosen)
        assertEquals(true, compose.onNodeWithTag("seg-dark").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Selected))
    }

    @Test
    fun aChipIs32HighTouchedOver48ChosenTonalWithNoTickAndEachKindIsWhatItSays() {
        var language by mutableStateOf("en")
        var filtered by mutableIntStateOf(0)
        var removed by mutableIntStateOf(0)
        var taken by mutableIntStateOf(0)
        compose.setContent {
            inputs = LocalInputModeManager.current
            SmaltinoTheme {
                Surface(color = MaterialTheme.colorScheme.background) {
                    Column(Modifier.padding(16.dp)) {
                        ChipSet(Modifier.testTag("languages"), radio = true) {
                            Chip("English", { language = "en" }, Modifier.testTag("chip-en"), chosen = language == "en", radio = true)
                            Chip("Nederlands", { language = "nl" }, Modifier.testTag("chip-nl"), chosen = language == "nl", radio = true)
                        }
                        ChipSet {
                            Chip("Last 7 days", { filtered++ }, Modifier.testTag("chip-filter"), kind = ChipKind.Filter, chosen = true)
                            Chip("kiln", { removed++ }, Modifier.testTag("chip-input"), kind = ChipKind.Input, removeLabel = "Remove kiln")
                            Chip("In a meeting", { taken++ }, Modifier.testTag("chip-suggestion"), kind = ChipKind.Suggestion)
                        }
                    }
                }
            }
        }
        val tags = listOf("chip-en", "chip-nl", "chip-filter", "chip-input", "chip-suggestion")
        for (tag in tags) {
            near(48.dp, touchedHeight(tag), "$tag touched over")
            near(32.dp, bounds(tag).height, "$tag drawn")
        }
        // 8 apart; the words 16 in from the start (no tick before them), a drawing 8 in from the end.
        near(8.dp, bounds("chip-nl").left - bounds("chip-en").right, "between two chips")
        near(bounds("chip-en").left + 16.dp, compose.onNode(hasText("English"), useUnmergedTree = true).getUnclippedBoundsInRoot().left, "the chosen one's words, with no tick before them")
        val opens = compose.onNode(hasTestTag("opens") and hasAnyAncestor(hasTestTag("chip-filter")), useUnmergedTree = true).getUnclippedBoundsInRoot()
        near(18.dp, opens.width, "a filter's Down")
        near(bounds("chip-filter").right - 8.dp, opens.right, "a filter's Down at its end")

        // What each is to a screen reader.
        fun config(tag: String) = compose.onNodeWithTag(tag).fetchSemanticsNode().config
        assertEquals("a language: a radio button", Role.RadioButton, config("chip-en").getOrNull(SemanticsProperties.Role))
        assertEquals("the one chosen", true, config("chip-en").getOrNull(SemanticsProperties.Selected))
        assertEquals("the other not", false, config("chip-nl").getOrNull(SemanticsProperties.Selected))
        assertTrue("a group of radio buttons", compose.onNodeWithTag("languages").fetchSemanticsNode().config.contains(SemanticsProperties.SelectableGroup))
        assertEquals("a filter: chosen while it narrows", true, config("chip-filter").getOrNull(SemanticsProperties.Selected))
        assertEquals("a keyword: a button", Role.Button, config("chip-input").getOrNull(SemanticsProperties.Role))
        assertEquals("named by what it does", listOf("Remove kiln"), config("chip-input").getOrNull(SemanticsProperties.ContentDescription))
        assertFalse("a keyword is never chosen", config("chip-input").contains(SemanticsProperties.Selected))
        assertEquals("a suggestion: a button", Role.Button, config("chip-suggestion").getOrNull(SemanticsProperties.Role))
        assertFalse("a suggestion is never chosen", config("chip-suggestion").contains(SemanticsProperties.Selected))

        // Chosen on the secondary container with no edge; unchosen outlined in the
        // outline-variant on the ground; in light, dark and black.
        for (brightness in brightnesses()) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            compose.waitForIdle()
            val colours = scheme(brightness)
            val background = if (brightness == Brightness.BLACK) Color.Black else colours.background
            for (tag in listOf("chip-en", "chip-filter")) {
                assertTrue("$brightness: $tag chosen, its edge", same(colourAt(tag, 1), colours.secondaryContainer))
                assertTrue("$brightness: $tag chosen, its ground", same(colourAt(tag, (4 * density).toInt()), colours.secondaryContainer))
            }
            assertTrue("$brightness: the chosen one's words", same(inkOf("English"), colours.onSecondaryContainer))
            for (tag in listOf("chip-nl", "chip-input", "chip-suggestion")) {
                val edge = colourAt(tag, 1)
                assertTrue("$brightness: $tag's edge $edge, not ${colours.outlineVariant}", same(edge, colours.outlineVariant))
                assertTrue("$brightness: $tag on the ground", same(colourAt(tag, (4 * density).toInt()), background))
            }
            assertTrue("$brightness: an unchosen one's words", same(inkOf("Nederlands"), colours.onSurfaceVariant))
        }
        // Touched: a choice is made, a filter opens, a keyword goes, a suggestion is taken;
        // Enter on a focused one as a touch.
        compose.onNodeWithTag("chip-nl").performClick()
        compose.onNodeWithTag("chip-filter").performClick()
        compose.onNodeWithTag("chip-input").performClick()
        compose.onNodeWithTag("chip-suggestion").performClick()
        compose.waitForIdle()
        assertEquals("nl", language)
        assertEquals(listOf(1, 1, 1), listOf(filtered, removed, taken))
        enterOn("chip-en")
        assertEquals("en", language)
    }


    /** A picture of the screen, when asked for: as StatesTest's, through the shell. */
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
    fun everyKindOfFieldInEachBrightness() {
        compose.setContent {
            SmaltinoTheme {
                Surface(color = MaterialTheme.colorScheme.background) {
                    Column(Modifier.padding(16.dp)) {
                        SearchField("", {}, "Search", "pill-empty")
                        Spacer(Modifier.height(8.dp))
                        SearchField("kiln", {}, "Search", "pill-typed")
                        Spacer(Modifier.height(8.dp))
                        SearchField("grin", {}, "Search emoji", "pill-compact", size = SearchSize.Compact)
                        Spacer(Modifier.height(16.dp))
                        TextInput("", {}, label = "Server", placeholder = "example.org")
                        TextInput("ada", {}, label = "Username")
                        TextInput("secret", {}, label = "Password", kind = FieldKind.Password)
                        TextInput("secret", {}, label = "New password again", error = "The two new passwords are not the same.", kind = FieldKind.Password)
                        TextInput("Glazing the big bowls all afternoon, back in the evening", {}, label = "Status", limit = 80)
                        TextInput("123", {}, label = "A code of five digits", kind = FieldKind.Code(5, hidden = true))
                        TextInput("EsTc 5oNy b4Zr 7Wq2 KxPm 9DvL 3hJt 6YnB Qa8F cR2s", {}, label = "Recovery key", kind = FieldKind.Lines(3, monospaced = true))
                        TextInput("27 October 2026", {}, label = "First day", kind = FieldKind.Day)
                        TextInput("Ada", {}, label = "Room name", enabled = false)
                    }
                }
            }
        }
        for ((brightness, look) in listOf(Brightness.LIGHT to "light", Brightness.DARK to "dark", Brightness.BLACK to "black")) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            shot("fields-components-$look")
        }
        // (Pictures only: the measures are the tests above.)
    }

    @Test
    fun everyChoiceInEachBrightness() {
        compose.setContent {
            SmaltinoTheme {
                Surface(color = MaterialTheme.colorScheme.background) {
                    Column(Modifier.padding(16.dp)) {
                        Select("Typeface of conversations", "inter", listOf(SelectOption("inter", "Inter")), {}, Modifier.fillMaxWidth())
                        Select("Write messages", "everyone", listOf(SelectOption("everyone", "Everyone")), {}, Modifier.fillMaxWidth(), enabled = false)
                        Spacer(Modifier.height(16.dp))
                        Segmented("light", listOf("system" to "System", "light" to "Light", "dark" to "Dark", "black" to "Black"), {})
                        Spacer(Modifier.height(8.dp))
                        Segmented(60, listOf(15 to "15 minutes", 60 to "1 hour", 480 to "8 hours"), {})
                        Spacer(Modifier.height(16.dp))
                        ChipSet(radio = true) {
                            Chip("As the device has it", {}, chosen = true, radio = true)
                            Chip("English", {}, radio = true)
                            Chip("Nederlands", {}, radio = true)
                        }
                        ChipSet {
                            Chip("From anyone", {}, kind = ChipKind.Filter)
                            Chip("Last 7 days", {}, kind = ChipKind.Filter, chosen = true)
                        }
                        ChipSet {
                            Chip("kiln", {}, kind = ChipKind.Input, removeLabel = "Remove kiln")
                            Chip("📅 In a meeting", {}, kind = ChipKind.Suggestion)
                            Chip("Disabled", {}, enabled = false)
                        }
                    }
                }
            }
        }
        for ((brightness, look) in listOf(Brightness.LIGHT to "light", Brightness.DARK to "dark", Brightness.BLACK to "black")) {
            instrumentation.runOnMainSync { Appearance.choose(context, brightness) }
            shot("choices-components-$look")
        }
        // (Pictures only: the measures are the tests above.)
    }
}
