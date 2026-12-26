package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.width
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.roundToInt
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.Space
import net.oele.smaltino.ui.TabsThatFit
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * No tab's name is cut short (Tabs.kt, `TabsThatFit`): the tabs share the width while each name
 * fits its share whole, and scroll sideways, each as wide as its name, where one would not. In
 * Dutch the tab "Instellingen" that the account's screen had was cut to "Instellinge" on a screen
 * 411 wide at the usual size of text. Drawn alone, with no server, as LargeTextTest draws its
 * parts: in widths of 280 to 600 and at font scales of 0.85 to 2 (a LocalDensity of that scale),
 * in the language the app was started in: English, and Dutch and Spanish with
 * `-e smaltinoLanguage nl` or `es` (scripts/test-android.sh with SMALTINO_ANDROID_LANGUAGE and
 * SMALTINO_ANDROID_CLASS). With `-e smaltinoShots 1` each language's narrowest and widest are
 * kept as pictures (`tabs-…`).
 */
@RunWith(AndroidJUnit4::class)
class TabsTest {
    @get:Rule
    val compose = createComposeRule()

    private val language = InstrumentationRegistry.getArguments().getString("smaltinoLanguage") ?: "en"

    private val widths = listOf(280, 320, 360, 393, 411, 600)

    /** How large a reaction's drawing is on its tab (WhoReacted.kt). */
    private val DRAWN = 20.dp
    private val scales = listOf(0.85f, 1f, 1.15f, 1.3f, 1.5f, 1.8f, 2f)

    /**
     * Any tabs that share a row while they fit, as the reactions' sheet's three (WhoReacted.kt):
     * "All" with how many there are, in this language, and two of a drawing and a count, as a
     * reaction's tab is, at every width and size, whole.
     */
    @Test
    fun tabsThatWouldBeCutShortScrollInstead() {
        val all = "${t("All")} 128"
        val counts = listOf("64", "32")
        var scale by mutableStateOf(1f)
        var width by mutableIntStateOf(widths.first())
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.surface) {
                        Column(Modifier.wrapContentWidth(Alignment.Start, unbounded = true).width(width.dp)) {
                            TabsThatFit(0, listOf(all) + counts, beside = listOf(0.dp, DRAWN + Space.s, DRAWN + Space.s)) {
                                Tab(selected = true, onClick = {}, text = { Text(all, maxLines = 1) }, modifier = Modifier.testTag("tab-0"))
                                counts.forEachIndexed { index, count ->
                                    Tab(selected = false, onClick = {}, modifier = Modifier.testTag("tab-${index + 1}"), text = {
                                        Row(horizontalArrangement = Arrangement.spacedBy(Space.s), verticalAlignment = Alignment.CenterVertically) {
                                            Box(Modifier.size(DRAWN))
                                            Text(count, maxLines = 1)
                                        }
                                    })
                                }
                            }
                        }
                    }
                }
            }
        }
        val cut = mutableListOf<String>()
        for (size in scales) {
            for (wide in widths) {
                scale = size
                width = wide
                compose.waitForIdle()
                val where = "$language, $size×, $wide dp"
                (listOf(all) + counts).forEachIndexed { index, name -> cut += whole(name, "tab-$index", where) }
                if ((wide == widths.first() || wide == widths.last()) && (size == 1f || size == 2f)) shot("tabs-$language-${wide}dp-${size}x")
            }
        }
        assertTrue("names cut short, ${cut.size}: ${cut.take(12)}", cut.isEmpty())
    }

    /**
     * What is wrong with the name `name` on the tab tagged `tab`: nothing, where it is whole, on
     * one line, within its tab. Whole is: given at least the width it needs on one line, with no
     * line left out. (Not `hasVisualOverflow`: the layout the semantics hand back said
     * overflowing for names drawn whole, 2026-12-19.)
     */
    private fun whole(name: String, tab: String, where: String): List<String> {
        val words = hasText(name) and hasAnyAncestor(hasTestTag(tab))
        val laid = layout(words)
        val needs = laid.multiParagraph.intrinsics.maxIntrinsicWidth
        val drawn = compose.onNode(words, useUnmergedTree = true).getUnclippedBoundsInRoot()
        val around = compose.onNodeWithTag(tab).getUnclippedBoundsInRoot()
        return buildList {
            if (laid.lineCount != 1 || laid.multiParagraph.didExceedMaxLines || needs > laid.size.width + 0.5f) {
                add("$where: $name (${laid.lineCount} lines, needs ${needs.roundToInt()} px of ${laid.size.width})")
            }
            if (drawn.left < around.left - 0.5.dp || drawn.right > around.right + 0.5.dp) add("$where: $name beyond its tab ($drawn in $around)")
        }
    }

    /** How the words that `words` finds are laid out. */
    private fun layout(words: SemanticsMatcher): TextLayoutResult {
        val laid = mutableListOf<TextLayoutResult>()
        compose.onNode(words, useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first()
    }

    /** A picture of the screen, when asked for (`-e smaltinoShots 1`): as LargeTextTest's, through the shell. */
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
