package net.oele.smaltino.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag

/*
 * The row under a conversation that a message is written in (Room.kt, `Composer`), in
 * WhatsApp's form: one box from the row's start to just before the
 * filled button, which only grows taller as lines are added (up to the field's limit, after
 * which its words scroll). The plus and the emoji stand inside the box, at its foot, the plus
 * at its start and the emoji at its end: beside the last line, whatever the number of lines;
 * the words run between them. The filled button (record, send or save) stands outside the
 * box, right of it, at its foot. Nothing moves sideways as lines come and go. The card of what
 * is answered or corrected stands at the top of the box, across its width.
 *
 * The box is a filled field, with no edge: the conversation's surfaceContainerHigh (InChatColours:
 * a light grey on the white of light, a dark grey on the black of dark and black), fully round
 * on one line, and as round as that in the corners as it grows (Radius.xl). A thin light edge
 * on black made it look narrow and heavy; a filled field reads as room to write.
 *
 * The same on the web (RoomView.tsx, `.composer .entry`) and on iOS (ComposerRow.swift).
 */

/**
 * The row: [card] (if any) over [attach], [field] and [emoji] in the box, and [main] beside
 * it. The box is tagged `composer-box` for the tests.
 */
@Composable
internal fun ComposerRow(
    modifier: Modifier,
    card: (@Composable () -> Unit)?,
    attach: @Composable () -> Unit,
    field: @Composable () -> Unit,
    emoji: @Composable () -> Unit,
    main: @Composable () -> Unit,
) {
    Row(modifier, verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
        val shape = RoundedCornerShape(Radius.xl)
        Column(
            Modifier
                .weight(1f)
                .testTag("composer-box")
                .clip(shape)
                .background(MaterialTheme.colorScheme.surfaceContainerHigh, shape),
        ) {
            card?.invoke()
            // (Each button 48 square, its drawing of 24 12 in from the box's edge and the
            // middle of the last line: level with the words of one line, as in a field.)
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
                attach()
                Box(Modifier.weight(1f)) { field() }
                emoji()
            }
        }
        main()
    }
}
