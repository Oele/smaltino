import SwiftUI

// Code and quotes in a message as the web draws them (styles.css, `.formatted`): code among words on a ground of the line
// colour (the conversation's outline-variant) with corners of 4, in letters of a fixed width
// 0.9 the size of the words, with a little room inside either end; a block of code on a
// ground of the same with corners of 6, room inside it of half the words' size above and
// below and 0.7 of it at the start, its long lines broken (all of it in sight at once, as on the web and Android), with a button in
// its top right corner that copies it (`CopyCode`); a quote behind a bar of that
// colour 3 points wide at its left, its words 10 points from it, upright, in the quiet colour
// (on-surface-variant). Until then iOS had code on no ground, and a quote as a "▍" before
// each of its lines, in italics.
//
// SwiftUI draws a ground behind words only as a rectangle per run, and nothing behind a
// block of them: so a message whose words hold a block of code or a quote is drawn in parts
// (`formatted`), one under the other, each in a view of its own; and the ground of code
// among words is drawn by the Text itself (`InlineCodeGrounds`).

/// The words of a message as they are drawn: in parts, where they hold a block of code, a
/// quote or a table (MessageTable.swift), else as one Text, as before (`drawnWords`). The
/// distances between the parts are those the formatting asks for (16 points under a
/// paragraph, a quote, a block of code or a table at the usual size of text), from the edges
/// of the lines of words as the web has them: a line there is as high as the typeface's
/// lines are apart, so half the room between two lines lies above and under each part of
/// words (none at the message's top and foot, where one Text had none either). `before`
/// stands before the first words, `after` after the last (the room for the message's time,
/// which then stands beside them: MessageView); where the message ends in a block of code, a
/// quote or a table, the time stands under it. Read out part by part, in order, each as its
/// words.
struct MessageWords: View {
    let of: EventBody
    /// Whether the message is for everyone in the room: "@room" in it is a mention then.
    var namesRoom = false
    let session: Session
    let people: RoomPeople
    let shown: Set<Int>
    /// How large words are, as the device has its text: what the conversation's typeface is
    /// sized from (`ChatSet`), and the pictures among the words (`grown`).
    let size: CGFloat
    /// By day or by night: a mention's pill and the grounds are drawn in the colours of either.
    let dark: Bool
    var before = ""
    var after: Text?
    /// The body's size as this window has it: the device's, and the app's own larger text on
    /// top of it (Looks.swift), which the words grow with (`InChatWords`).
    @ScaledMetric(relativeTo: .body) private var body17: CGFloat = 17
    /// How wide the bar beside a quote is drawn (the web's `3px`).
    private static let quoteBar: CGFloat = 3
    /// What a link in the words does where they are (a link to a room is followed in the app,
    /// something hidden is shown): every link but one that copies code (`codeScheme`).
    @Environment(\.openURL) private var openURL
    @Environment(\.tell) private var tell

    /// `size`, grown with the app's own larger text as the words are: code and the pictures
    /// among the words grow with them.
    private var grown: CGFloat {
        size * body17 / UIFont.preferredFont(forTextStyle: .body).pointSize
    }

    var body: some View {
        let set = ChatSet(Typefaces.shared.chat, body: grown)
        let drawn = set.size
        let parts = formatted(of, people: people.byId, me: people.me, shown: shown, size: drawn, namesRoom: namesRoom)
        // The code among the words that copies itself (`codeScheme`): VoiceOver offers an
        // action for each piece among the message's, as a touch on it copies it. Named "Copy
        // code" where there is one; of several, or beside a block of code (whose button, and
        // the message's actions, say "Copy code" too), each also by its words, which tell
        // them apart. As on Android.
        let pieces = copiedCode(parts)
        let named = pieces.count > 1 || holdsCodeBlock(parts)
        // And what is still covered: an action that shows each thing, as a touch on it does,
        // with which it is where there are several.
        let hidden = covered(parts)
        Group {
            if parts.count == 1, case let .words(said) = parts[0].part {
                // Most messages: words and nothing else.
                words(said, before: before, after: after)
            } else {
                column(parts, top: true, trimmed: (true, true), drawn: drawn, lead: set.between)
            }
        }
        // In the conversation's words' colour: black or white in smaltino's own, as iOS's
        // label was; a known colour scheme's own words in it.
        .foregroundStyle(InChat.onSurface)
        .environment(\.openURL, OpenURLAction { url in
            if let code = codeCopied(by: url) {
                copy(code)
            } else {
                openURL(url)
            }
            return .handled
        })
        .accessibilityActions {
            ForEach(hidden.indices, id: \.self) { index in
                Button(hidden.count > 1 ? t("Show hidden text, {n} of {total}", ["n": index + 1, "total": hidden.count]) : t("Show hidden text")) {
                    if let address = hiddenAddress(hidden[index]) { openURL(address) }
                }
            }
            ForEach(pieces.indices, id: \.self) { index in
                Button(named ? t("Copy code: {code}", ["code": pieces[index]]) : t("Copy code")) { copy(pieces[index]) }
            }
        }
    }

    /// Copies a piece of code among the words, and says so, as the button of a block of code does.
    private func copy(_ code: String) {
        UIPasteboard.general.string = code
        tell(t("Code copied."))
    }

    /// One part of words, in one Text: `quiet` in a quote, whose words are drawn in the quieter colour.
    private func words(_ words: AttributedString, before: String, after: Text?, quiet: Bool = false) -> some View {
        drawnWords(words, session: session, people: people, size: grown, dark: dark, before: before, after: after)
            .modifier(InlineCodeGrounds(dark: dark, coded: words.runs.contains { $0[InlineCodeKey.self] != nil }, quiet: quiet))
            .modifier(HeldOverLinks(linked: words.runs.contains { $0.link != nil }))
    }

    /// Parts one under the other, each the room it asks for under the one before. `top`: of
    /// the message itself, not of a quote in it. `trimmed`: whether the lines at the column's
    /// top and at its foot are without the half of the room between lines that lies over and
    /// under them elsewhere (at the message's own top and foot, where one Text had none).
    private func column(_ parts: [SpacedPart], top: Bool, trimmed: (top: Bool, foot: Bool), drawn: CGFloat, lead: CGFloat) -> AnyView {
        var items: [(gap: CGFloat, fills: Bool, view: AnyView)] = []
        // (Something done, "/me", over a message that begins with a block of code or a quote.)
        if top, !before.isEmpty, parts.first.map({ if case .words = $0.part { false } else { true } }) == true {
            items.append((0, false, AnyView(Text(before))))
        }
        for (index, spaced) in parts.enumerated() {
            let (first, last) = (index == 0, index == parts.count - 1)
            let gap = first ? (items.isEmpty ? 0 : lead / 2) : spaced.above
            switch spaced.part {
            case let .words(said):
                items.append((gap, false, AnyView(
                    words(said, before: top && first ? before : "", after: top && last ? after : nil, quiet: !top)
                        .padding(.top, trimmed.top && first ? 0 : lead / 2)
                        .padding(.bottom, trimmed.foot && last ? 0 : lead / 2))))
            case let .code(code):
                // (Its lines end before the room kept for the button that copies it, which is
                // laid over its top right corner: `codeCopying`.)
                items.append((gap, true, AnyView(
                    drawnWords(code, session: session, people: people, size: grown, dark: dark)
                        .tracking(0)
                        .padding(.vertical, drawn * 0.5)
                        .padding(.leading, drawn * 0.7)
                        .padding(.trailing, CopyCode.room)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        // (Code's corner, of a block as of code in a line: as on Android and the web.)
                        .background(RoundedRectangle(cornerRadius: Radius.xs).fill(InChat.outlineVariant))
                        .anchorPreference(key: CodeBlocksPlace.self, value: .bounds) { [CodeBlockPlace(bounds: $0, code: codeText(code))] })))
            case let .table(table):
                items.append((gap, false, AnyView(MessageTableView(table: table) { cell in words(cell, before: "", after: nil, quiet: !top) })))
            case let .quote(inner):
                items.append((gap, false, AnyView(
                    column(inner, top: false, trimmed: (trimmed.top && first, trimmed.foot && last), drawn: drawn, lead: lead)
                        // (Its words 12 from its bar and from its end, as on Android and the web.)
                        .padding(.leading, Self.quoteBar + Space.m)
                        .padding(.trailing, Space.m)
                        .overlay(alignment: .leading) { InChat.outlineVariant.frame(width: Self.quoteBar).accessibilityHidden(true) }
                        .foregroundStyle(InChat.onSurfaceVariant))))
            }
        }
        // The room for the time under a block of code or a quote the message ends in.
        if top, let after, parts.last.map({ if case .words = $0.part { false } else { true } }) == true {
            items.append((lead / 2, false, AnyView(after.accessibilityHidden(true))))
        }
        return AnyView(WordsColumn(gaps: items.map(\.gap)) {
            ForEach(items.indices, id: \.self) { index in
                items[index].view.layoutValue(key: FillsColumn.self, value: items[index].fills)
            }
        })
    }
}

/// Whether a part of a message's words is as wide as the widest of them (a block of code, its
/// ground), rather than as wide as its own words.
private struct FillsColumn: LayoutValueKey {
    static let defaultValue = false
}

/// The parts of a message's words one under the other, `gaps` apart, from the left: as wide
/// as the widest of them, which a block of code then fills.
private struct WordsColumn: Layout {
    let gaps: [CGFloat]

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = measured(proposal, subviews)
        return CGSize(width: sizes.map(\.width).max() ?? 0,
                      height: sizes.map(\.height).reduce(0, +) + gaps.dropFirst().reduce(0, +))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        // (Measured as for the room it was offered, as MessageAndReactions does: not for the
        // room it took.)
        let sizes = measured(proposal, subviews)
        let widest = sizes.map(\.width).max() ?? 0
        var y = bounds.minY
        for (index, part) in subviews.enumerated() {
            if index > 0 { y += gaps[index] }
            let width = part[FillsColumn.self] ? widest : sizes[index].width
            part.place(at: CGPoint(x: bounds.minX, y: y), proposal: ProposedViewSize(width: width, height: sizes[index].height))
            y += sizes[index].height
        }
    }

    private func measured(_ proposal: ProposedViewSize, _ subviews: Subviews) -> [CGSize] {
        subviews.map { part in
            guard part[FillsColumn.self] else { return part.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil)) }
            // One that fills as wide as it is given: as wide as its words would be, at most.
            let own = part.sizeThatFits(.unspecified).width
            let width = proposal.width.map { min(own, $0) } ?? own
            return part.sizeThatFits(ProposedViewSize(width: width, height: nil))
        }
    }
}

/// Code among words (`InlineCodeKey`), as a Text knows it to draw a ground behind it; whether
/// it is the link that copies it (`codeScheme`), and the colour its writer gave it, if any.
@available(iOS 18, *)
struct InlineCodeMark: TextAttribute {
    let code: InlineCode
    var copies = false
    var ink: Color?
}

/// Draws the ground behind each piece of code among the words of a Text, before the words:
/// rounded at 4, from the room inside its start to that inside its end, a point higher and
/// lower than its letters reach; on each line the piece is on, where it runs over a line's
/// end. Before iOS 18 the words carry a square ground instead (`drawnWords`). A piece that
/// copies itself is a link (`codeScheme`), which iOS would draw in its accent colour: it is
/// drawn in the words' colour (the quieter one in a quote, `quiet`), as other code is.
struct InlineCodeGrounds: ViewModifier {
    let dark: Bool
    /// Whether there is code among the words: else they are drawn as any Text is.
    let coded: Bool
    var quiet = false

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            if coded {
                let looks = UITraitCollection(userInterfaceStyle: dark ? .dark : .light)
                content.textRenderer(InlineCodeRenderer(
                    ground: Color(UIColor(InChat.outlineVariant).resolvedColor(with: looks)),
                    ink: Color(UIColor(quiet ? InChat.onSurfaceVariant : InChat.onSurface).resolvedColor(with: looks))))
            } else {
                content
            }
        } else {
            content
        }
    }
}

@available(iOS 18, *)
private struct InlineCodeRenderer: TextRenderer {
    let ground: Color
    /// The words' colour, for code that copies itself (see `InlineCodeGrounds`).
    let ink: Color

    /// (The grounds reach a point above and below the lines.)
    var displayPadding: EdgeInsets { EdgeInsets(top: 2, leading: 2, bottom: 2, trailing: 2) }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        for line in layout {
            // Each piece of code on this line: from where its first run begins to where its
            // last ends, as high as its letters (not the room at its ends) reach.
            var pieces: [(span: Int, box: CGRect, high: CGRect?)] = []
            for run in line {
                guard let mark = run[InlineCodeMark.self] else { continue }
                let box = run.typographicBounds.rect
                let high = mark.code.edge ? nil : box
                if let at = pieces.lastIndex(where: { $0.span == mark.code.span }) {
                    pieces[at].box = pieces[at].box.union(box)
                    if let high { pieces[at].high = pieces[at].high.map { $0.union(high) } ?? high }
                } else {
                    pieces.append((mark.code.span, box, high))
                }
            }
            for piece in pieces {
                let high = piece.high ?? piece.box
                let ground = CGRect(x: piece.box.minX, y: high.minY - 1, width: piece.box.width, height: high.height + 2)
                context.fill(Path(roundedRect: ground, cornerRadius: Radius.xs), with: .color(self.ground))
            }
        }
        for line in layout {
            for run in line {
                guard let mark = run[InlineCodeMark.self], mark.copies else {
                    context.draw(run)
                    continue
                }
                // Its letters as they are drawn, as a mask, filled with the colour it is to be.
                var inked = context
                inked.clipToLayer { layer in layer.draw(run) }
                inked.fill(Path(run.typographicBounds.rect.insetBy(dx: -4, dy: -4)), with: .color(mark.ink ?? ink))
            }
        }
    }
}

// The button that copies a block of code: in the block's top right
// corner, 2 points in, drawn 32 and touched over 44, in room kept for it at the end of the
// block's lines (40 points), so that it covers none of them; as on the web (MessageText.tsx,
// `CopyCode`) and Android (Formatted.kt, `CopyCode`). It copies the block's words alone, not
// the message's, and says so with the conversation's toast. It is laid over the message
// rather than drawn in it (`codeCopying`), as the thread under a message is: a message is
// read out as one thing, and VoiceOver and the tests could not reach a button inside it.

/// A block of code among the words of a message: where it is drawn, and its words as they
/// are copied (`codeText`).
struct CodeBlockPlace {
    let bounds: Anchor<CGRect>
    let code: String
}

/// The blocks of code in what a view holds, in order.
struct CodeBlocksPlace: PreferenceKey {
    static let defaultValue: [CodeBlockPlace] = []

    static func reduce(value: inout [CodeBlockPlace], nextValue: () -> [CodeBlockPlace]) {
        value += nextValue()
    }
}

extension View {
    /// The button that copies each block of code in the words of the message this is, laid
    /// over its top right corner. `held`: what a long press on the button does, as one
    /// anywhere on the message does (its actions); nothing without it.
    /// (`held` is also what a long press on a link among its words does: `HeldOverLinks`.)
    func codeCopying(held: (() -> Void)? = nil) -> some View {
        environment(\.heldMessage, held).overlayPreferenceValue(CodeBlocksPlace.self) { places in
            if !places.isEmpty {
                GeometryReader { space in
                    ForEach(places.indices, id: \.self) { index in
                        let frame = space[places[index].bounds]
                        CopyCode(code: places[index].code, held: held)
                            .position(x: frame.maxX - CopyCode.inset - CopyCode.drawn / 2,
                                      y: frame.minY + CopyCode.inset + CopyCode.drawn / 2)
                    }
                }
            }
        }
    }
}

/// The button in a block of code's corner that copies it (see above).
struct CopyCode: View {
    let code: String
    var held: (() -> Void)?
    @Environment(\.tell) private var tell
    @State private var pressing = false

    /// How large it is drawn, and how far in from the block's corner.
    static let drawn: CGFloat = Space.xxl
    static let inset: CGFloat = Space.xxs
    /// The room kept for it at the end of the block's lines: it, and 6 points between it and them.
    static let room: CGFloat = Space.xxl + Space.s

    var body: some View {
        // (Not a Button: a long press on it is the message's, as on the web and Android, and
        // a Button would still copy as it is let go.)
        // (A drawing, not words: kept outside the type roles, in its frame of `drawn`.)
        Image(systemName: "doc.on.doc")
            .font(.system(size: 15))
            .foregroundStyle(InChat.onSurfaceVariant)
            .frame(width: Self.drawn, height: Self.drawn)
            .pressedLook(pressing)
            .touchArea()
            .onTapGesture(perform: copy)
            .onLongPressGesture(minimumDuration: 0.4) {
                held?()
            } onPressingChanged: { now in
                pressing = now
            }
            .accessibilityElement()
            .accessibilityLabel(t("Copy code"))
            .accessibilityAddTraits(.isButton)
            .accessibilityAction(.default) { copy() }
            .accessibilityIdentifier("copy-code")
    }

    private func copy() {
        UIPasteboard.general.string = code
        tell(t("Code copied."))
    }
}

private struct TellKey: EnvironmentKey {
    static let defaultValue: (String) -> Void = { _ in }
}

/// What a long press on a message does (its actions), for what in it would otherwise take
/// that press for its own: set by `codeCopying`.
private struct HeldMessageKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}

/// A long press on words that hold a link is the message's, as anywhere on it: a link's own
/// touch would otherwise keep the press from the message. On an address the long press was
/// taken for a touch, and followed it (Safari opened it) with no actions offered (2026-12-04,
/// MessageActionTests). Code that copies itself (`codeScheme`) is such a link from iOS 18 on,
/// and so is what the writer hid until it is shown (`hiddenScheme`).
private struct HeldOverLinks: ViewModifier {
    let linked: Bool
    @Environment(\.heldMessage) private var held

    func body(content: Content) -> some View {
        if linked, let held {
            content.highPriorityGesture(LongPressGesture(minimumDuration: 0.4).onEnded { _ in held() })
        } else {
            content
        }
    }
}

extension EnvironmentValues {
    /// What a long press on the message these words are of does (`HeldMessageKey`).
    var heldMessage: (() -> Void)? {
        get { self[HeldMessageKey.self] }
        set { self[HeldMessageKey.self] = newValue }
    }

    /// Says what was done, for a moment, over the foot of the conversation (`MessageWork.tell`,
    /// Toast.swift). A conversation sets it; elsewhere nothing is said.
    var tell: (String) -> Void {
        get { self[TellKey.self] }
        set { self[TellKey.self] = newValue }
    }
}
