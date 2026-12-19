package net.oele.smaltino.ui

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.TabRowDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Primary tabs that share the row's width, as Material's fixed tabs do, while each of them fits
 * its share whole: its words ([names], one for each tab, as its label shows them) at the size of
 * text the device and the app have now, what stands [beside] them (a reaction's drawing, with
 * the room between), and the room a tab keeps at its sides. Where one would not, every tab is
 * as wide as it is, and the row scrolls sideways (Material's scrollable tabs), as Material's own
 * tab layout does in its "auto" mode, and as the web's tabs do (styles.css, `.tabs`). A name is
 * never cut short: in Dutch the account's "Instellingen" was cut to "Instellinge" in a quarter
 * of a 411 dp screen at the usual size of text, and the reactions' "Alles 128" in a third of a
 * 280 dp one from 1.15 times that size (TabsTest).
 *
 * The words are measured as a tab draws them (its label's style, title-small, over the text's
 * style where it stands), not by putting the tabs together twice. [share] false keeps them
 * scrolling whatever they need (more of them than share a row well).
 */
@Composable
fun TabsThatFit(
    selected: Int,
    names: List<String>,
    modifier: Modifier = Modifier,
    beside: List<Dp> = emptyList(),
    containerColor: Color = TabRowDefaults.primaryContainerColor,
    share: Boolean = true,
    tabs: @Composable () -> Unit,
) {
    val measurer = rememberTextMeasurer()
    val style = LocalTextStyle.current.merge(MaterialTheme.typography.titleSmall)
    val density = LocalDensity.current
    BoxWithConstraints(modifier) {
        val fits = share && names.isNotEmpty() && constraints.hasBoundedWidth && with(density) {
            val each = constraints.maxWidth / names.size
            val sides = (TAB_SIDES * 2).roundToPx()
            names.withIndex().all { (index, name) ->
                val words = measurer.measure(name, style, maxLines = 1, softWrap = false).size.width
                // (A pixel to spare: what is measured here and what the tab lays out may round apart.)
                words + (beside.getOrNull(index)?.roundToPx() ?: 0) + sides + 1 <= each
            }
        }
        if (fits) {
            PrimaryTabRow(selectedTabIndex = selected, containerColor = containerColor) { tabs() }
        } else {
            PrimaryScrollableTabRow(selectedTabIndex = selected, containerColor = containerColor, edgePadding = Space.s) { tabs() }
        }
    }
}

/** The room a Material tab keeps at each side of its words. */
private val TAB_SIDES = 16.dp
