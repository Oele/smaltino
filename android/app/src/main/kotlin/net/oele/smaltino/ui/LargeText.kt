package net.oele.smaltino.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.platform.LocalDensity

/*
 * Text at the accessibility sizes: what the device's font size and the app's own size of text
 * on top of it (TextSize, Theme.kt) together come to, from a font scale of 1.45 up. There,
 * words that the design holds to a line or two (a name, a title, a banner, a setting) wrap,
 * as many lines as they need, rather than being cut short: at those sizes a line holds only a
 * word or two, and what was cut off is lost. Below it nothing changes. A preview of what was
 * said (a room's last message, a thread's latest answer, the message a reply quotes) still
 * keeps a limit there, of three lines: the whole of it is a touch away, and a list whose rows
 * grew without end would show one room to a screen.
 *
 * Why 1.45: iOS's accessibility sizes (AX1 to AX5, which iOS keeps apart from the usual seven)
 * begin at 1.65 times its usual size of text, after 1.35 for the largest of the usual ones.
 * Android's own font sizes go up to 1.3, and since Android 14 on to 1.5, 1.8 and 2, which are
 * those for poor sight: from 1.5 on is from AX1 on. With the app's "Larger" (1.125) or
 * "Largest" (1.25) on top, which on iOS are one or two of its steps further, 1.45 draws the line
 * where iOS does: 1.3 with "Larger" (1.46) is AX1 there, 1.15 with "Largest" (1.44) its largest
 * usual size. As iOS (LargeText.swift) and the web (`data-large-text`, textSize.ts) have it;
 * the rule for all three is in docs/STYLE.md.
 */

/** The font scale from which text is at an accessibility size. */
const val LARGE_TEXT_SCALE = 1.45f

/** How many lines a preview of what was said keeps at the accessibility sizes. */
const val PREVIEW_LINES = 3

/** Whether text is at an accessibility size here (see the top of this file). */
val largeText: Boolean
    @Composable @ReadOnlyComposable
    get() = LocalDensity.current.fontScale >= LARGE_TEXT_SCALE

/**
 * At most [usual] lines at the usual sizes of text; at the accessibility sizes, as many as the
 * words need, or [large] where a limit stays there too (a preview: [PREVIEW_LINES]).
 */
@Composable
@ReadOnlyComposable
fun lines(usual: Int, large: Int = Int.MAX_VALUE): Int = if (largeText) large else usual
