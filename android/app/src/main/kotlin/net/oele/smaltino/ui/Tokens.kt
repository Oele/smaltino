package net.oele.smaltino.ui

import android.os.Build
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.foundation.shape.CornerSize
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/*
 * The design's measures, by name: room between things, corners, motion, how far a thing
 * floats over another, and what is felt. The same names in all three clients (the web's custom properties,
 * ios/Smaltino/Tokens.swift), with the same values, in dp here.
 * The colours have a file of their own (Colors.kt, by scripts/make-theme.sh); the
 * conversation keeps its own measures as named constants of its own (Room.kt: picture,
 * gutter, halo, ground corner), shared with the other two clients.
 *
 * A value that is none of these (6, 10, 14 dp, …) is still written as it is, until it is
 * moved onto the scale.
 */

/** Room between and around things: padding, gaps, spacers. */
object Space {
    /** Between a line and its underline; hairline offsets. */
    val xxs: Dp = 2.dp

    /** Between two lines of one row; an icon and its label in a chip. */
    val xs: Dp = 4.dp

    /** Between controls; a chip's padding, a small card's. */
    val s: Dp = 8.dp

    /** Between a picture and its words in a compact row; a card's padding. */
    val m: Dp = 12.dp

    /** The page's gutter; between a row's picture and its words; a list's padding. */
    val l: Dp = 16.dp

    /** A dialog's or a sheet's padding; between sections. */
    val xl: Dp = 24.dp

    /** Between groups on a page that scrolls. */
    val xxl: Dp = 32.dp

    /** Around an empty state; space at the level of a page. */
    val xxxl: Dp = 48.dp
}

/**
 * Corners. An inner corner is the outer one less what lies between them (a card's 20
 * inside the composer's 28).
 */
object Radius {
    /** Fields, code, a link card's picture. */
    val xs: Dp = 4.dp

    /** Cards inside a message, thumbnails, chips, a poll's answers. */
    val s: Dp = 8.dp

    /** A message's ground, cards, banners as cards. */
    val m: Dp = 12.dp

    /** Rows when they are lit, settings cards, a floating action button. */
    val l: Dp = 16.dp

    /** Dialogs, the composer, the top of a sheet. */
    val xl: Dp = 28.dp

    /** Round ends: pills, avatars, badges, buttons (`RoundedCornerShape(Radius.full)`). */
    val full: CornerSize = CornerSize(percent = 50)
}

/**
 * How long things take to move, in milliseconds, and how they speed up and slow down
 * (Material 3's). Compose stretches or skips every animation as the system's animator
 * scale says, which is where a user asks for less motion.
 */
object Motion {
    /** State changes (pressed, selected), icons swapped, chips. */
    const val short: Int = 150

    /** What appears or goes inside a screen: messages, reactions, banners, list moves, dialogs, menus. */
    const val medium: Int = 300

    /** From one screen to another. */
    const val long: Int = 400

    /** Moves within the screen. */
    val standard: Easing = CubicBezierEasing(0.2f, 0f, 0f, 1f)

    /** What comes in: fast at first, long in coming to rest (Material's "emphasized decelerate"). */
    val enter: Easing = CubicBezierEasing(0.05f, 0.7f, 0.1f, 1f)

    /** What goes, at [short]: slow at first, then away (Material's "emphasized accelerate"). */
    val exit: Easing = CubicBezierEasing(0.3f, 0f, 0.8f, 0.15f)
}

/** How far something floats over what is under it: the depth of its shadow, or of its tone. */
object Elevation {
    /** Over the content: the jump buttons, the day's chip, a toast, a floating action button. */
    val raised: Dp = 3.dp

    /** Menus, dialogs, the ringing card. */
    val overlay: Dp = 6.dp
}

/**
 * What is felt, and where: a long press that opens what can be done with something, a
 * reaction given, a voice recording started and stopped. Nothing else (the same moments on
 * iOS). Through Compose's `LocalHapticFeedback`, which leaves it out where the system's touch
 * feedback is off.
 */
object Haptics {
    /** A long press that opens actions: what Compose's own long press gives. */
    val opens: HapticFeedbackType = HapticFeedbackType.LongPress

    /**
     * Something given, begun or ended with a touch (a reaction, a recording): lighter than a
     * long press. Android 11's "confirm"; before it, which has none, a context click's tick.
     */
    val done: HapticFeedbackType
        get() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackType.Confirm else HapticFeedbackType.ContextClick
}
