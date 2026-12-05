import SwiftUI

// The buttons in the row under a conversation, measured as Android's (ui/Icons.kt,
// `DrawnButton`): each takes 48 points square, which is where it is touched, and they stand
// at the foot of the box, so that each is level with a box of one line and beside the last
// line of a longer one. A plain one is its drawing alone, in the words' colour; a filled one
// (record, send) is a circle of 40 points in the theme's colour with its drawing in the
// colour on it. The drawings are as large as Android's look (its plus 14 points across, its
// smile 18): iOS's symbols at 22 points, as these were, came out a fifth larger.

/// How large a button in the row is, each way: where it is touched.
let composerButtonSide: CGFloat = 48

/// A plain button of the row: its drawing alone.
struct ComposerGlyph: View {
    let symbol: String
    var size: CGFloat = 18
    var body: some View {
        // (A drawing, not words: kept outside the type roles, at the box's own sizes.)
        Image(systemName: symbol)
            .font(.system(size: size))
            .foregroundStyle(InChat.onSurface)
            .frame(width: composerButtonSide, height: composerButtonSide)
            .contentShape(Rectangle())
    }
}

/// A filled button of the row: the drawing on a circle in the theme's colour. While it
/// cannot be used, faint on a faint circle, as Material has it.
struct ComposerRound: View {
    let symbol: String
    var size: CGFloat = 20
    /// Turned about its middle: iOS's paper plane flies up to the right, Android's to the right.
    var turned: Double = 0
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        // (A drawing, not words: kept outside the type roles, at the box's own sizes.)
        Image(systemName: symbol)
            .font(.system(size: size))
            .rotationEffect(.degrees(turned))
            .foregroundStyle(enabled ? Theme.onPrimary : InChat.onSurface.opacity(0.38))
            .frame(width: 40, height: 40)
            .background(Circle().fill(enabled ? Theme.primary : InChat.onSurface.opacity(0.12)))
            .frame(width: composerButtonSide, height: composerButtonSide)
            .contentShape(Rectangle())
    }
}

/// Sending, as Android draws it: a paper plane flying to the right.
struct ComposerSend: View {
    var body: some View { ComposerRound(symbol: "paperplane", size: 17, turned: 45) }
}

/// Of two things in the same place, the one `state` says (the microphone or the send button,
/// the emoji or the keyboard): as it changes, the one cross-fades into the other, each
/// growing in from four fifths of its size or shrinking to it (`short`, `AnyTransition.grow`);
/// at once where the system is asked for less motion. One over the other while they do, so
/// that the row does not move for it. (Both kept there, the one not shown faded out and
/// hidden from VoiceOver, it was still found by the tests: so the one that goes is gone.)
struct Swapping<Content: View>: View {
    let state: Bool
    let content: (Bool) -> Content

    init(_ state: Bool, @ViewBuilder _ content: @escaping (Bool) -> Content) {
        self.state = state
        self.content = content
    }

    var body: some View {
        ZStack {
            if state {
                content(true).transition(.grow)
            } else {
                content(false).transition(.grow)
            }
        }
        .motion(Motion.standard(Motion.short), value: state)
    }
}
