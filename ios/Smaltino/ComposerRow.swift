import SwiftUI

// The row under a conversation that a message is written in (RoomView.swift, `entry`), in
// WhatsApp's form: one box from the row's start to just before the
// filled button, which only grows taller as lines are added (up to the box's limit, after
// which its words scroll: ComposerBox.swift). The plus and the emoji stand inside the box, at
// its foot, the plus at its start and the emoji at its end: beside the last line, whatever
// the number of lines; the words run between them. The filled button (record, send or save)
// stands outside the box, right of it, at its foot. Nothing moves sideways as lines come and
// go. The card of what is answered or corrected stands at the top of the box, across its
// width.
//
// The box is a filled field, with no edge: the conversation's surfaceContainerHigh (a light
// grey on the white of light, a dark grey on the black of dark and black), fully round on
// one line, and as round as that in the corners as it grows (`Radius.xl`). A thin light edge
// on black made it look narrow and heavy; a filled field reads as room to write.
//
// The same on Android (ui/ComposerRow.kt) and the web (RoomView.tsx, `.composer .entry`).

/// The row: `card` (if any) over `attach`, `field` and `emoji` in the box, and `main` beside
/// it. The box is known to the tests as "composer-box".
struct ComposerRow<Card: View, Attach: View, Field: View, Emoji: View, Main: View>: View {
    @ViewBuilder let card: Card
    @ViewBuilder let attach: Attach
    @ViewBuilder let field: Field
    @ViewBuilder let emoji: Emoji
    @ViewBuilder let main: Main

    var body: some View {
        HStack(alignment: .bottom, spacing: Space.xs) {
            VStack(alignment: .leading, spacing: 0) {
                card
                // (Each button 48 points square, its drawing in the middle of it: level with
                // the words of one line, and beside the last line of more.)
                HStack(alignment: .bottom, spacing: 0) {
                    attach
                    field.frame(maxWidth: .infinity, alignment: .leading)
                    emoji
                }
            }
            // (Rounded by 28 as on Android: fully round at one line, which is 48 high.)
            .background(RoundedRectangle(cornerRadius: Radius.xl).fill(InChat.surfaceContainerHigh))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("composer-box")
            main
        }
    }
}
