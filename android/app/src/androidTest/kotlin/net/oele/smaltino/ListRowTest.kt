package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Density
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.compose.material3.Surface
import net.oele.smaltino.ui.UnreadBadge
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.captureToImage
import net.oele.smaltino.ui.Drawing
import net.oele.smaltino.ui.Leading
import net.oele.smaltino.ui.ListRow
import net.oele.smaltino.ui.RowDensity
import net.oele.smaltino.ui.RowMark
import net.oele.smaltino.ui.SectionHeader
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.Space
import net.oele.smaltino.ui.Trailing
import net.oele.smaltino.ui.outset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A list's row is as tall as its density says, its picture as large, and at least as large
 * as a touch needs; it is one node to a screen reader, with its role; a box at its start is
 * ticked by a touch anywhere on it; one that reaches out over a dialog's padding is touched
 * there too. Drawn alone, with no server: the picture is someone's initial, which needs no
 * client that works.
 */
@RunWith(AndroidJUnit4::class)
class ListRowTest {
    @get:Rule
    val compose = createComposeRule()

    /** A client that is never called: a picture without an address is drawn from the name. */
    private val nobody = Client(NoHandle)

    /** Within a dp: each measure is rounded to whole pixels (36 dp is 94.5 of them at 2.625). */
    private fun near(expected: Dp, actual: Dp, what: String) =
        assertTrue("$what: $actual, not $expected", kotlin.math.abs(actual.value - expected.value) < 1f)

    @Test
    fun eachDensityHasItsHeightAndPicture() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    for (density in RowDensity.entries) {
                        ListRow(
                            "Ada Vermeer",
                            Modifier.testTag("row-$density"),
                            supporting = "@ada:example.org".takeIf { density == RowDensity.TwoLine },
                            leading = Leading.Picture(nobody, "@ada:example.org", null, "Ada Vermeer"),
                            density = density,
                            onClick = {},
                        )
                    }
                }
            }
        }
        for ((density, picture) in listOf(RowDensity.TwoLine to 40.dp, RowDensity.OneLine to 40.dp, RowDensity.Compact to 36.dp)) {
            val row = compose.onNodeWithTag("row-$density")
            row.assertHeightIsEqualTo(density.height)
            assertEquals("the picture of $density", picture, density.picture)
            // At least a touch's size, whichever.
            val bounds = row.getUnclippedBoundsInRoot()
            assertTrue("$density is ${bounds.height} high", bounds.height >= 48.dp)
            // One node, saying both lines, a button.
            val node = row.fetchSemanticsNode()
            val said = node.config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
            assertTrue("$density says $said", "Ada Vermeer" in said)
            if (density == RowDensity.TwoLine) assertTrue("$density says $said", "@ada:example.org" in said)
            assertEquals(Role.Button, node.config.getOrNull(SemanticsProperties.Role))
            assertTrue(hasClickAction().matches(node))
        }
        // The picture itself, by where the words begin: 16 from the row's start, the
        // picture, and 16 more.
        val names = compose.onAllNodes(hasText("Ada Vermeer"), useUnmergedTree = true).fetchSemanticsNodes()
            .sortedBy { it.boundsInRoot.top }
        assertEquals(3, names.size)
        names.zip(listOf(40.dp, 40.dp, 36.dp)).forEachIndexed { at, (node, picture) ->
            val left = with(compose.density) { node.boundsInRoot.left.toDp() }
            near(Space.l + picture + Space.l, left, "the words of row ${RowDensity.entries[at]}")
        }
    }

    /** How the words `text` are set, as laid out. */
    private fun weightOf(text: String): FontWeight? {
        val laid = mutableListOf<TextLayoutResult>()
        compose.onNode(hasText(text), useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first().layoutInput.style.fontWeight
    }

    @Test
    fun aRoomWithSomethingToReadAndOneOfThreeLines() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    ListRow(
                        "Kiln club",
                        Modifier.testTag("unread"),
                        supporting = "Ada: Firing on Friday",
                        trailing = Trailing.Meta("4:54 AM") { Text("2") },
                        density = RowDensity.TwoLine,
                        emphasized = true,
                        onClick = {},
                    )
                    // Two lines high with nothing under the name yet, as a room's row is.
                    ListRow("Raku", Modifier.testTag("quiet"), density = RowDensity.TwoLine, onClick = {})
                    ListRow(
                        "Clay swap",
                        Modifier.testTag("three"),
                        supporting = "12 people · #clay-swap:example.org, an address long enough to be cut short",
                        thirdLine = "Buckets of leftover clay",
                    )
                }
            }
        }
        // The name of a room with something to read in weight 600; another's as the theme has it.
        assertEquals(FontWeight.SemiBold, weightOf("Kiln club"))
        assertTrue("the quiet room's name: ${weightOf("Raku")}", weightOf("Raku") != FontWeight.SemiBold)
        compose.onNodeWithTag("unread").assertHeightIsEqualTo(RowDensity.TwoLine.height)
        compose.onNodeWithTag("quiet").assertHeightIsEqualTo(RowDensity.TwoLine.height)
        // Three lines, each one line high: 8 + 4 above, 24 + 20 + 20, 8 under.
        val three = compose.onNodeWithTag("three").getUnclippedBoundsInRoot()
        near(84.dp, three.height, "a row of three lines")
        val said = compose.onNodeWithTag("three").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
        assertTrue("it says $said", "Buckets of leftover clay" in said)
    }

    /** When it was last said stands on the line of a room's name, with a badge under it or without, and neither moves as one comes. */
    @Test
    fun aRoomsTimeStandsOnTheLineOfItsName() {
        compose.setContent {
            SmaltinoTheme {
                Column {
                    ListRow("Kiln", Modifier.testTag("badge"), supporting = "Ada: Firing", trailing = Trailing.Meta("4:54 AM") { UnreadBadge(2, mention = false) }, density = RowDensity.TwoLine, preview = true, onClick = {})
                    ListRow("Raku", Modifier.testTag("none"), supporting = "Bo: Smoke", trailing = Trailing.Meta("5:12 AM"), density = RowDensity.TwoLine, preview = true, onClick = {})
                }
            }
        }
        fun at(text: String) = compose.onNode(hasText(text), useUnmergedTree = true).getUnclippedBoundsInRoot()
        val places = listOf(Triple("badge", "Kiln", "4:54 AM"), Triple("none", "Raku", "5:12 AM")).map { (tag, name, time) ->
            compose.onNodeWithTag(tag).assertHeightIsEqualTo(RowDensity.TwoLine.height)
            val top = compose.onNodeWithTag(tag).getUnclippedBoundsInRoot().top
            val (said, whenSaid) = at(name) to at(time)
            assertTrue("$time on the line of $name: $whenSaid, $said", whenSaid.top >= said.top && whenSaid.bottom <= said.bottom)
            said.top - top to whenSaid.top - top
        }
        near(places[0].first, places[1].first, "the name, with a badge and without")
        near(places[0].second, places[1].second, "the time, with a badge and without")
    }

    @Test
    fun aBoxIsTickedByTheWholeRowAndAControlIsItsOwn() {
        var ticked by mutableStateOf(false)
        var switched = false
        compose.setContent {
            SmaltinoTheme {
                Column {
                    ListRow("Kiln club", Modifier.testTag("ticked"), leading = Leading.Check(ticked) { ticked = it })
                    ListRow(
                        "Notifications",
                        Modifier.testTag("setting"),
                        trailing = Trailing.Control { Switch(false, { switched = true }, Modifier.testTag("switch")) },
                    )
                }
            }
        }
        val row = compose.onNodeWithTag("ticked")
        row.assertIsOff()
        assertEquals(Role.Checkbox, row.fetchSemanticsNode().config.getOrNull(SemanticsProperties.Role))
        // Touched at its far end, away from the box.
        row.performTouchInput { click(Offset(width - 10f, centerY)) }
        row.assertIsOn()
        row.assertHeightIsEqualTo(RowDensity.OneLine.height)
        compose.onNodeWithTag("switch").performClick()
        compose.waitForIdle()
        assertTrue("the switch, touched", switched)
    }

    /** Whether anything under the row tagged `tag` is turned or ticked by itself. */
    private fun togglesWithin(tag: String): List<SemanticsNode> =
        compose.onAllNodes(
            hasAnyAncestor(hasTestTag(tag)) and SemanticsMatcher.keyIsDefined(SemanticsProperties.ToggleableState),
            useUnmergedTree = true,
        ).fetchSemanticsNodes()

    @Test
    fun aSettingIsOneSwitchThatTheWholeRowTurns() {
        var on by mutableStateOf(false)
        var allowed by mutableStateOf(false)
        compose.setContent {
            SmaltinoTheme {
                Column {
                    ListRow(
                        "Read receipts",
                        Modifier.testTag("setting"),
                        supporting = "Off: others do not see how far you have read. You still see how far they have, and your other devices still know.",
                        trailing = Trailing.Switch(on) { on = it },
                        wrap = true,
                    )
                    ListRow(
                        "Kiln club",
                        Modifier.testTag("allowed"),
                        supporting = "Room",
                        leading = Leading.Picture(nobody, "!kiln:example.org", null, "Kiln club"),
                        trailing = Trailing.Check(allowed) { allowed = it },
                    )
                }
            }
        }
        // One node, a switch, saying what it is and what that means; nothing in it that is a switch by itself.
        val setting = compose.onNodeWithTag("setting")
        setting.assertIsOff()
        val node = setting.fetchSemanticsNode()
        assertEquals(Role.Switch, node.config.getOrNull(SemanticsProperties.Role))
        val said = node.config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
        assertTrue("it says $said", "Read receipts" in said && said.any { it.startsWith("Off: others do not see") })
        assertTrue("a switch inside it", togglesWithin("setting").isEmpty())
        // Its words wrap, all of them: taller than two lines, its switch in the middle of them.
        val bounds = setting.getUnclippedBoundsInRoot()
        assertTrue("the setting is ${bounds.height} high", bounds.height > RowDensity.TwoLine.height)
        // Turned by a touch on its words, at its start.
        setting.performTouchInput { click(Offset(width * 0.2f, centerY)) }
        setting.assertIsOn()
        // A box at the end, where a picture is at the start: the whole row ticks it, as one at the start.
        val allowedRow = compose.onNodeWithTag("allowed")
        assertEquals(Role.Checkbox, allowedRow.fetchSemanticsNode().config.getOrNull(SemanticsProperties.Role))
        assertTrue("a box inside it", togglesWithin("allowed").isEmpty())
        allowedRow.performTouchInput { click(Offset(width * 0.3f, centerY)) }
        allowedRow.assertIsOn()
        allowedRow.assertHeightIsEqualTo(RowDensity.TwoLine.height)
    }

    @Test
    fun aMarkIsALineOfItsOwnAndARowCanBeOutOfReach() {
        var ticked by mutableStateOf(false)
        compose.setContent {
            SmaltinoTheme {
                Column {
                    ListRow(
                        "Pixel 6",
                        Modifier.testTag("device"),
                        supporting = "ABCDEFGHIJ · last seen 27 Nov",
                        leading = Leading.Check(false) {},
                        mark = RowMark(Drawing.Verified, "Verified", Color(0xFF1D6B33)),
                    )
                    ListRow(
                        "Listed in the server's room directory",
                        Modifier.testTag("listed"),
                        leading = Leading.Check(ticked) { ticked = it },
                        enabled = false,
                    )
                }
            }
        }
        // Three lines, as one with a third line: 8 + 4 above, 24 + 20 + 20, 8 under; one node
        // saying all of them.
        near(84.dp, compose.onNodeWithTag("device").getUnclippedBoundsInRoot().height, "a row with a mark")
        val said = compose.onNodeWithTag("device").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
        assertTrue("it says $said", said == listOf("Pixel 6", "Verified", "ABCDEFGHIJ · last seen 27 Nov"))
        // Out of reach: not ticked by a touch, and said to be so.
        val listed = compose.onNodeWithTag("listed")
        listed.assertIsNotEnabled()
        listed.performTouchInput { click(Offset(width - 10f, centerY)) }
        listed.assertIsOff()
    }

    @Test
    fun aRowReachesOutOverADialogsPadding() {
        var touched = 0
        compose.setContent {
            SmaltinoTheme {
                // As an AlertDialog has its text: in padding, scrolled inside it.
                Box(Modifier.testTag("dialog").padding(24.dp)) {
                    Column(Modifier.verticalScroll(rememberScrollState())) {
                        SectionHeader("Members", Modifier.outset().testTag("header"), count = 2)
                        ListRow("Ada Vermeer", Modifier.outset().testTag("row"), density = RowDensity.Compact, onClick = { touched++ })
                    }
                }
            }
        }
        val dialog = compose.onNodeWithTag("dialog").getUnclippedBoundsInRoot()
        // Its words, and the header's, where the dialog's own padding ends: in line with its title.
        val words = compose.onNode(hasText("Ada Vermeer"), useUnmergedTree = true).getUnclippedBoundsInRoot()
        near(dialog.left + 24.dp, words.left, "the row's words")
        val title = compose.onNode(hasText("Members (2)"), useUnmergedTree = true).getUnclippedBoundsInRoot()
        near(dialog.left + 24.dp, title.left, "the header's words")
        // Lit and touched beyond them, over the padding: 4 dp in from the padding's 8 left over.
        val row = compose.onNodeWithTag("row").getUnclippedBoundsInRoot()
        near(dialog.left + 24.dp - Space.l + Space.xs, row.left, "where the row is touched, at its start")
        near(dialog.right - 24.dp + Space.l - Space.xs, row.right, "where the row is touched, at its end")
        // Touched over the padding, 16 dp in from the dialog's edge: the row's.
        compose.onRoot().performTouchInput { click(Offset((dialog.left + 16.dp).toPx(), (row.top + row.height / 2).toPx())) }
        compose.waitForIdle()
        assertEquals("touches on the row over the padding", 1, touched)
        // The header says its count, as one heading.
        val said = compose.onNodeWithTag("header").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text)?.map { it.text }
        assertEquals(listOf("Members (2)"), said)
        assertTrue(compose.onNodeWithTag("header").fetchSemanticsNode().config.contains(SemanticsProperties.Heading))
    }

    /** The colour the words `text` are written in, as laid out. */
    private fun colourOf(text: String): Color {
        val laid = mutableListOf<TextLayoutResult>()
        compose.onNode(hasText(text), useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first().layoutInput.style.color
    }

    /** Whether the row tagged `tag` has a pixel of `colour` where its drawing stands: 16 to 40 dp from its start. */
    private fun drawnIn(tag: String, colour: Color): Boolean {
        val pixels = compose.onNodeWithTag(tag).captureToImage().toPixelMap()
        val from = with(compose.density) { Space.l.toPx() }.toInt()
        val to = with(compose.density) { (Space.l + 24.dp).toPx() }.toInt()
        for (x in from until minOf(to, pixels.width)) {
            for (y in 0 until pixels.height) {
                val p = pixels[x, y]
                if (kotlin.math.abs(p.red - colour.red) < 0.03f && kotlin.math.abs(p.green - colour.green) < 0.03f &&
                    kotlin.math.abs(p.blue - colour.blue) < 0.03f
                ) {
                    return true
                }
            }
        }
        return false
    }

    @Test
    fun aRowThatLeadsOnAndOneThatCannotBeUndone() {
        var scheme: ColorScheme? = null
        compose.setContent {
            SmaltinoTheme {
                scheme = MaterialTheme.colorScheme
                Column {
                    ListRow(
                        "People (3)",
                        Modifier.testTag("page"),
                        leading = Leading.Icon(Drawing.People),
                        trailing = Trailing.Chevron("1 banned"),
                        onClick = {},
                    )
                    ListRow("Leave room", Modifier.testTag("leave"), leading = Leading.Icon(Drawing.Leave), danger = true, onClick = {})
                }
            }
        }
        val colours = scheme!!
        // Rows of one line, their drawings 16 from the start and their words 16 after them.
        for ((tag, text) in listOf("page" to "People (3)", "leave" to "Leave room")) {
            compose.onNodeWithTag(tag).assertHeightIsEqualTo(RowDensity.OneLine.height)
            val words = compose.onNode(hasText(text), useUnmergedTree = true).getUnclippedBoundsInRoot()
            near(Space.l + 24.dp + Space.l, words.left, "the words of $text")
        }
        // What is known of the page behind it ends 8 before the chevron, which is 16 from the end
        // (of the screen, which the row is as wide as: the row's own node is where it lights,
        // 4 in from its sides); and the row says it, as one node.
        val screen = compose.onRoot().getUnclippedBoundsInRoot()
        val aside = compose.onNode(hasText("1 banned"), useUnmergedTree = true).getUnclippedBoundsInRoot()
        near(screen.right - Space.l - 24.dp - Space.s, aside.right, "the end of what is known of the page")
        val said = compose.onNodeWithTag("page").fetchSemanticsNode().config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()
        assertTrue("it says $said", "People (3)" in said && "1 banned" in said)
        // What cannot be undone in the error colour, its words and its drawing; the other not.
        assertEquals(colours.error, colourOf("Leave room"))
        assertEquals(colours.onSurface, colourOf("People (3)"))
        assertTrue("the drawing of what cannot be undone, in the error colour", drawnIn("leave", colours.error))
        assertTrue("the other drawing, in the on-surface-variant", drawnIn("page", colours.onSurfaceVariant))
        assertTrue("the other drawing, not in the error colour", !drawnIn("page", colours.error))
    }

    /**
     * Whether the words `text` are laid out with no word broken: each line but the last ends
     * after a space.
     */
    private fun wholeWords(text: String): Boolean {
        val laid = mutableListOf<TextLayoutResult>()
        compose.onNode(hasText(text), useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        val layout = laid.first()
        return (0 until layout.lineCount - 1).all { text[layout.getLineEnd(it) - 1] == ' ' }
    }

    @Test
    fun atAnAccessibilitySizeAButtonThatWouldBreakTheWordsStandsUnderThem() {
        var scale by mutableStateOf(1f)
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Column(Modifier.widthIn(max = 360.dp)) {
                        ListRow(
                            "2 devices selected",
                            Modifier.testTag("chosen"),
                            trailing = Trailing.Control {
                                TextButton(onClick = {}, modifier = Modifier.testTag("sign out")) { Text("Sign out 2 devices") }
                            },
                            wrap = true,
                        )
                        // (A small control stays beside its words, which keep theirs whole there.)
                        ListRow(
                            "Smaltino",
                            Modifier.testTag("theme"),
                            supporting = "Light, dark and black",
                            leading = Leading.Radio(true) {},
                            trailing = Trailing.Control { Box(Modifier.size(24.dp).testTag("swatch")) },
                            wrap = true,
                        )
                    }
                }
            }
        }
        fun bounds(tag: String) = compose.onNodeWithTag(tag, useUnmergedTree = true).getUnclippedBoundsInRoot()
        fun words(text: String) = compose.onNode(hasText(text), useUnmergedTree = true).getUnclippedBoundsInRoot()
        // At the usual size: each beside its words, at the row's end.
        for ((tag, text) in listOf("sign out" to "2 devices selected", "swatch" to "Light, dark and black")) {
            assertTrue("$tag beside its words at the usual size", bounds(tag).left >= words(text).right)
            assertTrue("$tag level with its words at the usual size", bounds(tag).top < words(text).bottom)
        }
        // At twice the size: the button of words under its row's, where they begin, which keep
        // their words whole; the small control still beside its own.
        scale = 2f
        compose.waitForIdle()
        val chosen = words("2 devices selected")
        val signOut = bounds("sign out")
        assertTrue("the button under the words: $signOut, the words $chosen", signOut.top >= chosen.bottom)
        near(chosen.left, signOut.left, "the button, where the words begin")
        assertTrue("2 devices selected: no word broken", wholeWords("2 devices selected"))
        assertTrue("the small control beside its words", bounds("swatch").left >= words("Light, dark and black").right)
        assertTrue("Light, dark and black: no word broken", wholeWords("Light, dark and black"))
    }

    /**
     * At an accessibility size of text, what is known at a row's end (a room's time and its
     * badge) stands under the row's words, where they begin, where beside it the longest of
     * them would break, as a button there does; where they fit beside it, it stays there. A
     * preview of what was said, which breaks where it must (a link), has no say in it. As the
     * web has it (docs/STYLE.md, "Large text").
     */
    @Test
    fun atAnAccessibilitySizeWhatIsKnownAtARowsEndStandsUnderWordsItWouldBreak() {
        var scale by mutableStateOf(1f)
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        Column(Modifier.widthIn(max = 360.dp)) {
                            for ((name, time) in listOf("Glazing masterclass" to "Yesterday", "Mosaic workshop" to "Wednesday")) {
                                ListRow(
                                    name,
                                    supporting = "Ada: https://example.org/kiln/firing-schedule",
                                    leading = Leading.Picture(nobody, "!$name:example.org", null, name),
                                    trailing = Trailing.Meta(time, badge = { UnreadBadge(3, mention = false) }),
                                    density = RowDensity.TwoLine,
                                    preview = true,
                                    emphasized = true,
                                    onClick = {},
                                )
                            }
                            ListRow(
                                "Kiln club",
                                supporting = "Bo: the kiln is warm",
                                leading = Leading.Picture(nobody, "!kiln:example.org", null, "Kiln club"),
                                trailing = Trailing.Meta("12:45"),
                                density = RowDensity.TwoLine,
                                preview = true,
                                onClick = {},
                            )
                        }
                    }
                }
            }
        }
        fun words(text: String) = compose.onNode(hasText(text), useUnmergedTree = true).getUnclippedBoundsInRoot()
        val rows = listOf("Glazing masterclass" to "Yesterday", "Mosaic workshop" to "Wednesday", "Kiln club" to "12:45")
        // At the usual size: each beside its words, at the row's end.
        for ((name, time) in rows) {
            assertTrue("$time beside $name at the usual size", words(time).left >= words(name).right)
        }
        shot("row-ends-usual")
        scale = 2f
        compose.waitForIdle()
        shot("row-ends-large")
        // At twice the size: no word of a row's name broken; what is at its end beside them, or
        // under them where they begin.
        for ((name, time) in rows) {
            val said = words(name)
            val end = words(time)
            assertTrue("$name: no word broken beside $time ($end, the words $said)", wholeWords(name))
            assertTrue("$time beside $name or under it: $end, $said", end.left >= said.right || (end.top >= said.bottom && kotlin.math.abs(end.left.value - said.left.value) < 1f))
        }
        // The longest word of the first would break beside its time: the time under it. The
        // last's fit: its time beside them.
        assertTrue("the time under Glazing masterclass", words("Yesterday").top >= words("Glazing masterclass").bottom)
        assertTrue("the time beside Kiln club", words("12:45").left >= words("Kiln club").right)
    }

    /**
     * At an accessibility size of text, a setting's switch stands under its words, where they
     * begin, its words the whole width: also where they would fit beside it ("Effects"), and
     * after a drawing at the row's start ("Favourite"). At the usual size it stands beside them,
     * at the row's end. (The owner's choice, 2026-12-11, the same on the web and iOS:
     * docs/STYLE.md, "Large text".)
     */
    @Test
    fun atAnAccessibilitySizeASettingsSwitchStandsUnderItsWords() {
        var scale by mutableStateOf(1f)
        val means = "Others see whether you are online, and when you were last."
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        Column(Modifier.widthIn(max = 360.dp)) {
                            ListRow("Effects", Modifier.testTag("effects"), trailing = Trailing.Switch(true) {}, wrap = true)
                            ListRow("Online status", Modifier.testTag("online"), supporting = means, trailing = Trailing.Switch(false) {}, wrap = true)
                            ListRow("Favourite", Modifier.testTag("favourite"), leading = Leading.Icon(Drawing.Favourite), trailing = Trailing.Switch(false) {})
                        }
                    }
                }
            }
        }
        fun switchOf(row: String) =
            compose.onNode(hasTestTag("row-switch") and hasAnyAncestor(hasTestTag(row)), useUnmergedTree = true).getUnclippedBoundsInRoot()
        fun words(text: String) = compose.onNode(hasText(text), useUnmergedTree = true).getUnclippedBoundsInRoot()
        // (Each row: its headline, and the last of its words.)
        val rows = listOf(Triple("effects", "Effects", "Effects"), Triple("online", "Online status", means), Triple("favourite", "Favourite", "Favourite"))
        for ((tag, headline, _) in rows) {
            assertTrue("$headline: its switch beside its words at the usual size", switchOf(tag).left >= words(headline).right)
            assertTrue("$headline: its switch level with its words at the usual size", switchOf(tag).top < words(headline).bottom)
        }
        shot("row-switches-usual")
        scale = 2f
        compose.waitForIdle()
        shot("row-switches-large")
        for ((tag, headline, last) in rows) {
            val drawn = switchOf(tag)
            assertTrue("$headline: its switch under its words: $drawn, ${words(last)}", drawn.top >= words(last).bottom)
            near(words(headline).left, drawn.left, "$headline: its switch, where its words begin")
            assertTrue("$headline: no word broken", wholeWords(headline))
        }
        // (Where the words begin: after the star, as at the usual size.)
        assertTrue("Favourite's switch after its star", switchOf("favourite").left > words("Effects").left)
    }

    /** A picture of the screen, when asked for (`-e smaltinoShots 1`): as StatesTest's, through the shell. */
    private fun shot(name: String) {
        if (InstrumentationRegistry.getArguments().getString("smaltinoShots") == null) return
        compose.waitForIdle()
        Thread.sleep(400)
        val folder = "/sdcard/Download/smaltino-shots"
        for (command in listOf("mkdir -p $folder", "screencap -p $folder/$name.png")) {
            ParcelFileDescriptor.AutoCloseInputStream(InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)).use { it.readBytes() }
        }
    }
}
