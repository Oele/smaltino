import SwiftUI

// The formatting bar by the box: Markdown marks put around what is selected (or at the
// cursor), which the core makes into formatting when the message goes. A mark already
// around the selection is taken away again. As on the web (formatting.ts) and Android
// (ui/Formatting.kt), mark for mark. Markdown has none for underlining: that is the element
// Matrix has for it, which the core leaves out of the message's plain text (underline.rs). Nor
// for hiding something (a spoiler): the core reads `||` for that, and leaves what is hidden out
// of the plain text (spoilers.rs). There it stands over the box; here under it, between the box
// and the keyboard, where iOS's own apps have such a bar: iOS shows its menu for what is
// selected (Cut, Copy, …) above the selection, which would cover a bar over the box.

/// What the bar offers.
enum FormatMark: String, CaseIterable {
    case bold, italic, underline, strike, spoiler, code, link, quote, bullets, numbers

    /// The marks put around words, before them and after.
    fileprivate var around: (String, String)? {
        switch self {
        case .bold: ("**", "**")
        case .italic: ("_", "_")
        case .underline: ("<u>", "</u>")
        case .strike: ("~~", "~~")
        case .spoiler: ("||", "||")
        case .code: ("`", "`")
        default: nil
        }
    }

    var label: String {
        switch self {
        case .bold: t("Bold")
        case .italic: t("Italic")
        case .underline: t("Underline")
        case .strike: t("Strikethrough")
        case .spoiler: t("Spoiler")
        case .code: t("Code")
        case .link: t("Link")
        case .quote: t("Quote")
        case .bullets: t("Bulleted list")
        case .numbers: t("Numbered list")
        }
    }

    fileprivate var drawing: String {
        switch self {
        case .bold: "bold"
        case .italic: "italic"
        case .underline: "underline"
        case .strike: "strikethrough"
        case .spoiler: "eye.slash"
        case .code: "chevron.left.forwardslash.chevron.right"
        case .link: "link"
        case .quote: "text.quote"
        case .bullets: "list.bullet"
        case .numbers: "list.number"
        }
    }
}

/// The words of the box after a mark, and what is selected then.
struct FormatMarked: Equatable {
    let text: String
    let selection: NSRange
}

/// `text` with `mark` applied to what is `selected` in it (counted as UIKit counts, in
/// UTF-16 units).
func formatMarked(_ text: String, _ selected: NSRange, _ mark: FormatMark) -> FormatMarked {
    let all = text as NSString
    var start = min(max(selected.location, 0), all.length)
    var end = min(max(NSMaxRange(selected), start), all.length)
    // (Marks with a space inside them hide nothing.)
    if mark == .spoiler {
        let blank = CharacterSet.whitespacesAndNewlines
        let isBlank: (Int) -> Bool = { UnicodeScalar(all.character(at: $0)).map(blank.contains) ?? false }
        while start < end, isBlank(start) { start += 1 }
        while start < end, isBlank(end - 1) { end -= 1 }
    }
    let chosen = all.substring(with: NSRange(location: start, length: end - start))
    if let around = mark.around {
        // Code over several lines is a block of its own; whole lines are hidden, a list or a
        // block of code too, by marks on lines of their own.
        let lineBreak = unichar(10)
        let whole = (start == 0 || all.character(at: start - 1) == lineBreak)
            && (end == all.length || all.character(at: end) == lineBreak)
        let fence: String? = switch mark {
        case .code where chosen.contains("\n"): "```"
        case .spoiler where whole && chosen.contains("\n"): "||"
        default: nil
        }
        let open = fence.map { $0 + "\n" } ?? around.0
        let close = fence.map { "\n" + $0 } ?? around.1
        let (opening, closing) = ((open as NSString).length, (close as NSString).length)
        let opened = start >= opening && all.substring(with: NSRange(location: start - opening, length: opening)) == open
        let closed = end + closing <= all.length && all.substring(with: NSRange(location: end, length: closing)) == close
        if opened && closed {
            return FormatMarked(text: all.substring(to: start - opening) + chosen + all.substring(from: end + closing),
                          selection: NSRange(location: start - opening, length: end - start))
        }
        return FormatMarked(text: all.substring(to: start) + open + chosen + close + all.substring(from: end),
                      selection: NSRange(location: start + opening, length: end - start))
    }
    if mark == .link {
        // The words as the link's, and the address to be typed: selected, to type over.
        let before = all.substring(to: start) + "[" + chosen + "]("
        let address = "https://"
        return FormatMarked(text: before + address + ")" + all.substring(from: end),
                      selection: NSRange(location: (before as NSString).length, length: (address as NSString).length))
    }
    // The lines that hold what is selected, each begun with the mark; or freed of it, where
    // all of them have it.
    let breakBefore = start == 0 ? NSNotFound : all.range(of: "\n", options: .backwards, range: NSRange(location: 0, length: start)).location
    let from = breakBefore == NSNotFound ? 0 : breakBefore + 1
    let breakAfter = all.range(of: "\n", options: [], range: NSRange(location: end, length: all.length - end)).location
    let to = breakAfter == NSNotFound ? all.length : breakAfter
    let lines = all.substring(with: NSRange(location: from, length: to - from)).components(separatedBy: "\n")
    let begun: (String) -> Int? = { line in
        switch mark {
        case .quote: line.hasPrefix("> ") ? 2 : nil
        case .bullets: line.hasPrefix("- ") ? 2 : nil
        default: line.prefixMatch(of: #/\d+\. /#).map { $0.0.count }
        }
    }
    let every = lines.allSatisfy { begun($0) != nil }
    let changed = lines.enumerated().map { n, line in
        if every { return String(line.dropFirst(begun(line) ?? 0)) }
        switch mark {
        case .quote: return "> " + line
        case .bullets: return "- " + line
        default: return "\(n + 1). " + line
        }
    }.joined(separator: "\n")
    return FormatMarked(text: all.substring(to: from) + changed + all.substring(from: to),
                  selection: NSRange(location: from, length: (changed as NSString).length))
}

/// The bar itself: the marks, then the way to close it. A mark keeps what is selected, so
/// that another can follow.
struct FormattingBar: View {
    let hand: ComposerHand
    let close: () -> Void

    var body: some View {
        // Each mark 44 points wide, side by side, and touched over 44 points high, drawn 36
        // high (`SidewaysRow`). The cross stays in sight beside them, as on the web: there are
        // more of them than a narrow screen is wide.
        HStack(spacing: 0) {
            SidewaysRow {
                HStack(spacing: 0) {
                    ForEach(FormatMark.allCases, id: \.self) { mark in
                        Button {
                            let done = formatMarked(hand.written, hand.selected, mark)
                            hand.set(done.text, selected: done.selection)
                        } label: {
                            Image(systemName: mark.drawing).frame(width: Touch.least, height: 36).touchArea()
                        }
                        .accessibilityLabel(mark.label)
                        .accessibilityIdentifier("format-\(mark.rawValue)")
                    }
                }
                .padding(.leading, Space.s)
            }
            Button(action: close) {
                Image(systemName: "xmark").frame(width: Touch.least, height: 36).touchArea()
            }
            .accessibilityLabel(t("Close text formatting"))
            .accessibilityIdentifier("format-close")
            .padding(.trailing, Space.s)
        }
        .foregroundStyle(InChat.onSurface)
        .zIndex(1)
        .padding(.bottom, Space.xs)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Text formatting"))
        .accessibilityIdentifier("format-bar")
    }
}
