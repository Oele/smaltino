package net.oele.smaltino.ui

import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput

/*
 * Where a touch lands. Every touch target is at least 48 dp each way (Material's least):
 * Material's buttons, drawn 40 dp, lay themselves out at 48; and Compose takes a touch
 * within 48 dp of anything smaller that can be touched as a touch on it, wherever nothing
 * else is touched there.
 */

/**
 * Keeps the touches that land on this from what lies under it, as Material's Surface does:
 * over a list or a map, which take every touch on them, the ring of touch around a button
 * drawn smaller than 48 dp is otherwise theirs, not the button's. Given to what holds such a
 * button, at least as large as that ring, it makes the ring the button's; nothing in it is
 * done with the touches themselves.
 */
fun Modifier.keepsTouches(): Modifier = pointerInput(Unit) {}
