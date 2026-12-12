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
/// answers, a control at a row's end), beside each other where the words fit beside it, and
/// otherwise that under the words, `from` into them, where they begin. Its parts, in this
/// order: the words (with what stands before them, `from` wide, such as a picture), what
/// stands at their end, and, where there is a third, the words one by one, hidden
/// (`HiddenWords`), whose widest says how wide the longest word is. With three it goes by
/// whether the longest word fits beside what stands at their end, as Android's
/// `BesideOrUnder` (ui/ListRow.kt) and the web's rows (styles.css) decide it: beside a
/// caller's picture and the answers, the caller's name broke ("Bartholo", "mew"). With two, by
/// whether all of the words fit beside it unwrapped, each of their lines (a control at a
/// row's end: ListRow.swift).
///
/// With `always`, under them at every accessibility size, unmeasured: a setting's switch.
///
/// Below the accessibility sizes (`large` false), what stands at their end stays beside them,
/// as an HStack would have it. A view that lays out its parts one way or the other by the size
/// of text does it with this, at every size, or with an `AnyLayout` of this and a stack, and
/// not with an `if` on the size or a `ViewThatFits`: those put other views in the place of
/// the words at another size, and the accessibility audit, which reads the words at one size
/// and looks for them at the larger sizes it tries, finds them gone (said to be cut off) or
/// new (ios/SmaltinoUITests/Audit.swift); and a `ViewThatFits` that chooses again by its
/// own size can go on choosing.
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
    /// Whether the text is at an accessibility size, where what stands at the words' end may
    /// go under them; below those sizes it stays beside them.
    var large = true
    /// At an accessibility size, what stands at the words' end under them always, the words the
    /// whole width, whether or not they would fit beside it (a setting's switch: ListRow.swift).
    var always = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let end = subviews[1].sizeThatFits(.unspecified)
        guard let width = proposal.width, width.isFinite else {
            let words = subviews[0].sizeThatFits(.unspecified)
            return CGSize(width: words.width + gap + end.width, height: max(words.height, end.height))
        }
        if beside(width, end, subviews) {
            let words = subviews[0].sizeThatFits(ProposedViewSize(width: max(0, width - gap - end.width), height: nil))
            return CGSize(width: width, height: max(words.height, end.height))
        }
        let words = subviews[0].sizeThatFits(ProposedViewSize(width: width, height: nil))
        let under = underSize(width, end, subviews)
        return CGSize(width: width, height: words.height + self.under + under.height + after)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let end = subviews[1].sizeThatFits(.unspecified)
        let width = bounds.width
        if beside(width, end, subviews) {
            let room = ProposedViewSize(width: max(0, width - gap - end.width), height: nil)
            let words = subviews[0].sizeThatFits(room)
            let height = max(words.height, end.height)
            subviews[0].place(at: CGPoint(x: bounds.minX, y: bounds.minY + (top ? 0 : (height - words.height) / 2)), proposal: room)
            subviews[1].place(at: CGPoint(x: bounds.maxX - end.width, y: bounds.minY + (top ? 0 : (height - end.height) / 2)),
                              proposal: ProposedViewSize(end))
        } else {
            let room = ProposedViewSize(width: width, height: nil)
            let words = subviews[0].sizeThatFits(room)
            subviews[0].place(at: bounds.origin, proposal: room)
            subviews[1].place(at: CGPoint(x: bounds.minX + from, y: bounds.minY + words.height + under),
                              proposal: ProposedViewSize(underSize(width, end, subviews)))
        }
        // (Drawn nowhere: hidden.)
        if subviews.count > 2 { subviews[2].place(at: bounds.origin, proposal: .zero) }
    }

    /// Whether what stands at the words' end stands beside them, in `width`.
    private func beside(_ width: CGFloat, _ end: CGSize, _ subviews: Subviews) -> Bool {
        guard large else { return true }
        if always { return false }
        if subviews.count > 2 { return subviews[2].sizeThatFits(.unspecified).width <= width - from - gap - end.width }
        return subviews[0].sizeThatFits(.unspecified).width <= width - gap - end.width
    }

    /// The size of what stands at the words' end, under them: as wide as it would be, or as
    /// there is room for from where the words begin (a control of words then wraps them).
    private func underSize(_ width: CGFloat, _ end: CGSize, _ subviews: Subviews) -> CGSize {
        guard end.width > width - from else { return end }
        return subviews[1].sizeThatFits(ProposedViewSize(width: max(0, width - from), height: nil))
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
