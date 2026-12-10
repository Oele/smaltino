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

/// At the accessibility sizes of text: words, and what stands at their end (a ring's two
/// answers), beside each other where the longest word of the words fits beside it, and
/// otherwise that under the words, where they begin. Its three parts, in this order: the
/// words (with what stands before them, `from` wide, such as a picture), what stands at their
/// end, and the words one by one, hidden (`HiddenWords`), whose widest says how wide the
/// longest word is. As Android's `BesideOrUnder` (ui/ListRow.kt) and the web's rows
/// (styles.css) decide it: beside a caller's picture and the answers, the caller's name broke
/// ("Bartholo", "mew"). (A control at a row's end goes by whether the row's lines fit beside
/// it unwrapped instead: ListRow.swift.)
struct BesideOrUnder: Layout {
    /// Between the words and what stands beside them.
    var gap: CGFloat
    /// How far into it the words begin: where what goes under them begins.
    var from: CGFloat = 0
    /// Between the words and what stands under them.
    var under: CGFloat = 0
    /// Under what stands under the words.
    var after: CGFloat = 0
    /// The two at the top, rather than in the middle of each other, where they stand beside
    /// each other.
    var top = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let end = subviews[1].sizeThatFits(.unspecified)
        guard let width = proposal.width, width.isFinite else {
            let words = subviews[0].sizeThatFits(.unspecified)
            return CGSize(width: words.width + gap + end.width, height: max(words.height, end.height))
        }
        if beside(width, end, subviews) {
            let words = subviews[0].sizeThatFits(ProposedViewSize(width: width - gap - end.width, height: nil))
            return CGSize(width: width, height: max(words.height, end.height))
        }
        let words = subviews[0].sizeThatFits(ProposedViewSize(width: width, height: nil))
        return CGSize(width: width, height: words.height + under + end.height + after)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let end = subviews[1].sizeThatFits(.unspecified)
        let width = bounds.width
        if beside(width, end, subviews) {
            let room = ProposedViewSize(width: width - gap - end.width, height: nil)
            let words = subviews[0].sizeThatFits(room)
            let height = max(words.height, end.height)
            subviews[0].place(at: CGPoint(x: bounds.minX, y: bounds.minY + (top ? 0 : (height - words.height) / 2)), proposal: room)
            subviews[1].place(at: CGPoint(x: bounds.maxX - end.width, y: bounds.minY + (top ? 0 : (height - end.height) / 2)),
                              proposal: ProposedViewSize(end))
        } else {
            let room = ProposedViewSize(width: width, height: nil)
            let words = subviews[0].sizeThatFits(room)
            subviews[0].place(at: bounds.origin, proposal: room)
            subviews[1].place(at: CGPoint(x: bounds.minX + from, y: bounds.minY + words.height + under), proposal: ProposedViewSize(end))
        }
        // (Drawn nowhere: hidden.)
        subviews[2].place(at: bounds.origin, proposal: .zero)
    }

    /// Whether the longest word fits beside what stands at the words' end.
    private func beside(_ width: CGFloat, _ end: CGSize, _ subviews: Subviews) -> Bool {
        subviews[2].sizeThatFits(.unspecified).width <= width - from - gap - end.width
    }
}

/// The words of `text`, one by one, each in `font`, hidden and kept from VoiceOver: as wide
/// as the longest of them (for `BesideOrUnder`). Several texts' words, each in its font, in a
/// `VStack` of these.
struct HiddenWords: View {
    let text: String
    let font: Font

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(Set(text.split(whereSeparator: \.isWhitespace).map(String.init))).sorted(), id: \.self) { word in
                Text(verbatim: word).font(font).lineLimit(1).fixedSize()
            }
        }
        .hidden()
        .accessibilityHidden(true)
    }
}
