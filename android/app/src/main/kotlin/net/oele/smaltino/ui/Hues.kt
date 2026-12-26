package net.oele.smaltino.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import net.oele.smaltino.core.RoomSummary
import kotlin.math.abs

/**
 * A colour for each person and room, as Element gives them: one of six, picked by their
 * Matrix ID, so that it is the same everywhere and on every device. A name is written in
 * [ink], and a circle that stands in for a missing picture has its letter in it on
 * [ground], a lighter shade of the same. The web client picks the same way, with the same
 * colours (web/src/hue.ts, styles.css).
 */
data class Hue(val ink: Color, val ground: Color)

private val LIGHT = listOf(
    Hue(Color(0xFF005C45), Color(0xFFD9F4E7)),
    Hue(Color(0xFF0B55B3), Color(0xFFDBE9FF)),
    Hue(Color(0xFF6B2FC5), Color(0xFFEBE2FF)),
    Hue(Color(0xFFA80D55), Color(0xFFFFE0EC)),
    Hue(Color(0xFF8A3B00), Color(0xFFFFE5CC)),
    Hue(Color(0xFF00627A), Color(0xFFD5F1F6)),
)

private val DARK = listOf(
    Hue(Color(0xFF6FE0B5), Color(0xFF0F3D2E)),
    Hue(Color(0xFF8FBCFF), Color(0xFF12305C)),
    Hue(Color(0xFFC3A3FF), Color(0xFF32205E)),
    Hue(Color(0xFFFF9CC2), Color(0xFF521230)),
    Hue(Color(0xFFFFB980), Color(0xFF4A2508)),
    Hue(Color(0xFF7FD9EC), Color(0xFF0D3A45)),
)

/**
 * Whose colour the letter of a room's picture has: the other person's in a conversation of two
 * (or who invites to one), so that they have one colour in the list, over the conversation, by
 * their messages and on the page about them; else the room's own.
 */
val RoomSummary.pictureId: String
    get() = directWith ?: inviter?.userId?.takeIf { isDirect } ?: id

/** The colour of `id`. The same number as the web client works out, from the same letters. */
@Composable
fun hueOf(id: String): Hue = hueOf(id, isDark())

/** The same for a picture made outside the app's screens, on a light ground or a dark one. */
fun hueOf(id: String, dark: Boolean): Hue {
    val which = (abs(id.hashCode().toLong()) % 6).toInt()
    return (if (dark) DARK else LIGHT)[which]
}
