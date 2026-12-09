import SwiftUI

// Text at the accessibility sizes: what the device's own size of text (in Settings,
// Accessibility, Larger Text) and the app's own on top of it (Looks.swift) together come to,
// from AX1 to AX5 (`DynamicTypeSize.isAccessibilitySize`). There, words that the design holds
// to a line or two (a name, a title, a banner, a setting) wrap, as many lines as they need,
// rather than being cut short: at those sizes a line holds only a word or two, and what was
// cut off is lost. Below them nothing changes. A preview of what was said (a room's last
// message, a thread's latest answer, the message a reply quotes) still keeps a limit there,
// of three lines: the whole of it is a touch away, and a list whose rows grew without end
// would show one room to a screen. As Android (`largeText`, ui/LargeText.kt) and the web
// (`data-large-text`, textSize.ts) have it; the rule for all three is in docs/STYLE.md.

extension View {
    /// At most `lines` lines at the usual sizes of text; at the accessibility sizes, as many
    /// as the words need, or `large` where a limit stays there too (a preview).
    func lines(_ lines: Int, large: Int? = nil) -> some View {
        modifier(LinesAtLargeText(usual: lines, large: large))
    }

    /// A preview of what was said, of `lines` lines at the usual sizes of text and three at
    /// the accessibility sizes; known by that (`previewId`) to the accessibility audit
    /// (ios/SmaltinoUITests/Audit.swift), which lets it be cut short.
    func saidPreview(_ lines: Int) -> some View {
        self.lines(lines, large: previewLines).accessibilityIdentifier(previewId)
    }
}

/// How many lines a preview of what was said keeps at the accessibility sizes of text.
let previewLines = 3
/// What a preview of what was said is known by to the tests (`saidPreview`).
let previewId = "preview"

private struct LinesAtLargeText: ViewModifier {
    @Environment(\.dynamicTypeSize) private var size
    let usual: Int
    let large: Int?

    func body(content: Content) -> some View {
        let wraps = size.isAccessibilitySize
        content
            .lineLimit(wraps ? large : usual)
            // (Its whole height, where what holds it would rather have cut it short.)
            .fixedSize(horizontal: false, vertical: wraps)
    }
}
