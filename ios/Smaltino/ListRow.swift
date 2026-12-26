import SwiftUI

// One row of a list, the same wherever there is a list: Material 3's list item, by the
// design's measures (Tokens.swift), as Android's ListRow.kt and the web's ListRow.tsx have
// it. Something at its start (a picture, a drawing, a box to tick, a thumbnail, a reaction,
// or nothing), a headline of one line (bodyLarge), up to two lines under it (bodyMedium, in
// the on-surface-variant; or one, and a third of its own), and something at its end (what
// is known of it, a control, a chevron, or nothing); 16 points at its sides and between its
// parts. Three heights: two lines (72, a picture of 40), one line (56, 40), and compact (48,
// 36) for sheets and menus. Lit while it is pressed, in its own shape: 4 points in from its
// sides with round corners (as the room list has it on Android and the web), across its
// whole width, or, in one of iOS's own inset-grouped lists or forms (kept as iOS has them:
// the design inventory's 6.4), as iOS lights a row of its own, the whole of it in its card.
//
// A row of what can be done that cannot be undone, takes the user or someone out, or reports
// (leave, remove, ban, delete, every Report) is in the error colour, its words and its
// drawing (`danger`): the same on a page and in a sheet, as iOS's own menus have such an
// item in their red. As on Android and the web.
//
// To VoiceOver it is one thing: a button where it is touched (its words its label), else
// its words together; a control at its end is a thing of its own. It sets what a list asks of
// its rows (its insets, its separator, its ground while pressed) itself, so that it goes into
// a `List` as it is.
//
// A setting is a row with its switch at its end (`.toggle`): the whole row turns it, and to
// VoiceOver the row is that one switch, saying what it is and what that means. A box at its
// end (`.check`) is ticked by the whole row, as one at its start is, for a row whose start
// has a picture. A mark (`RowMark`) is a line of its own under the headline, a drawing and a
// word in a colour of their own (a device's trust). Its words may wrap (`wrap`), all their
// lines, for a setting's explanation or a choice in a form, what stands at its start and end
// then in the middle of them. A row out of reach (`.disabled`, from wherever it is said) is
// not touched and is drawn faded, as Material has it (38%). As Android's ListRow.kt has these.
//
// At the accessibility sizes of text (LargeText.swift) its words wrap, as many lines as they
// need, rather than being cut short; the lines under the headline of a row whose words are a
// preview of what was said (`preview`: a room's last message, a thread) keep three lines each
// there; a control at its end stands under its words unless they keep their lines beside it,
// a setting's switch under them always, its words the whole width (the owner's choice,
// 2026-12-11, as on Android and the web), and what is known of it there in words (a time, a
// role) under them, where they begin; and
// what is drawn at its start or end (a drawing, a box to tick, a choice), which grows with
// the text, keeps a frame as large as it is, so that it stands clear of the words. Below those
// sizes its lines are as said above.

/// How tall a row is at least, and how large its picture.
enum RowDensity {
    /// A headline and a line under it: a room and what was said last, someone and their address.
    case twoLine
    /// A headline alone, on a page.
    case oneLine
    /// A headline alone, in a sheet or a menu, where rows stand closer.
    case compact

    var height: CGFloat {
        switch self {
        case .twoLine: 72
        case .oneLine: 56
        case .compact: 48
        }
    }

    var picture: CGFloat { self == .compact ? 36 : 40 }

    /// Where a row's words begin, from where its picture does: for what is shown under a
    /// row, in line with them.
    var words: CGFloat { picture + Space.l }
}

/// Where a row lights up as it is pressed or chosen, and what holds it.
enum RowHighlight {
    /// Inside it, 4 points from its sides, with round corners (`Radius.l`): a list of its
    /// own, flat, as the room list on Android and the web.
    case inset
    /// Across its whole width, square: a row that touches the edges of what holds it.
    case bleed
    /// A row of one of iOS's inset-grouped lists or forms: lit as iOS lights a row of its
    /// own, the whole of it in its card; its sides are the list's, as the other rows of its
    /// card have them, so that its picture stands where their words (a field's) begin.
    case card
}

/// What stands at the start of a row.
enum Leading {
    case none
    /// Someone's or a room's picture, as large as the row's density has it (`Avatar`).
    case picture(Session, id: String, name: String, mxc: String?)
    /// A drawing (an SF Symbol), 24 points, in the on-surface-variant.
    case icon(String)
    /// A box to tick: a touch anywhere on the row ticks it (the row's action).
    case check(Bool)
    /// One of a few to choose: a touch anywhere on the row chooses it (the row's action).
    case radio(Bool)
    /// A small picture of what the row is (a file), `thumbnailSize` square, with a
    /// thumbnail's corners (`Radius.s`).
    case thumbnail(AnyView)
    /// A reaction (an emoji, or the picture of one of a room's own), as large as a picture is
    /// at the row's density and where a picture stands: who gave which, in "All" of who
    /// reacted. Drawn by what it is given at the size it is given; to VoiceOver the row's
    /// words say it.
    case reaction((CGFloat) -> AnyView)

    /// How large a thumbnail is: a row's words begin `Space.l` after it, and so does what
    /// stands under them (a file's way to its message).
    static let thumbnailSize: CGFloat = 56
}

/// What stands at the end of a row.
enum Trailing {
    case none
    /// What is known of it, small (`labelSmall`): a time or a mark ("Admin"), and a badge
    /// under it.
    case meta(String?, badge: AnyView? = nil)
    /// Something to be done with it there and then: a switch, a button. A touch on it is its
    /// own, not the row's; to VoiceOver it is a thing of its own.
    case control(AnyView)
    /// That a touch leads further, to a page behind it, as iOS's own rows show it; with what
    /// is known of it before it (`aside`, as `meta`).
    case chevron(aside: String? = nil)
    /// A room member's chevron and any marks shown with their address.
    case memberRole(String?)
    /// A switch, on or off, that the whole row turns (`change` is given what it is to be):
    /// the row is that switch, to a touch and to VoiceOver. A setting.
    case toggle(Bool, change: (Bool) -> Void)
    /// A box to tick, at its end: a touch anywhere on the row ticks it (the row's action).
    case check(Bool)
}

/// A line of its own under a row's headline: a drawing and a word, in a colour of their own
/// (a device's trust: green where it is vouched for, red where it is not).
struct RowMark {
    let symbol: String
    let words: String
    let colour: Color
}

/// One row of a list (see the top of this file). Touched where `action` is given; a box or
/// a choice at its start is ticked or chosen by that action.
struct ListRow: View {
    let headline: String
    var supporting: String?
    /// How many lines `supporting` may take: one or two.
    var supportingLines = 1
    /// A further line under `supporting`, cut short on its own (a public room's topic, under
    /// how many are in it and its address): the row is then of three lines, as with two of
    /// `supporting`, and neither of the two can push the other out.
    var thirdLine: String?
    /// Where `thirdLine` is cut short when it is too long: at its end, or in its middle (a
    /// Matrix ID, whose name and server both say whose it is).
    var thirdLineCut: Text.TruncationMode = .tail
    var leading: Leading = .none
    var trailing: Trailing = .none
    /// Two lines where there is a line under the headline, one where there is not, unless
    /// said otherwise.
    var density: RowDensity?
    var highlight: RowHighlight = .inset
    /// The headline in weight 600: a room in which something waits to be read, as all three
    /// apps have it.
    var emphasized = false
    /// Chosen, as one is among several: lit in the secondary container.
    var selected = false
    /// What it does cannot be undone, takes the user or someone out, or reports: its words and
    /// its drawing in the error colour.
    var danger = false
    /// A line of its own under the headline (`RowMark`): the row is then of three lines.
    var mark: RowMark?
    /// Its headline and the line under it wrap, all their lines, rather than being cut short.
    var wrap = false
    /// The lines under the headline are a preview of what was said (a room's last message, a
    /// thread and its latest answer): at the accessibility sizes of text they keep a limit, of
    /// three lines each, where all else in the row wraps.
    var preview = false
    /// The lines under the headline can be chosen and copied (what is known: an ID, a version).
    var selectable = false
    var action: (() -> Void)?

    @Environment(\.isEnabled) private var enabled
    @Environment(\.dynamicTypeSize) private var typeSize
    /// A drawing's frame grown with the text, as the drawing in it is (in `.title3`).
    @ScaledMetric(relativeTo: .title3) private var grownDrawing: CGFloat = drawing

    /// At an accessibility size of text (LargeText.swift): its words wrap.
    private var large: Bool { typeSize.isAccessibilitySize }
    /// The frame of a drawing at its start or end: 24 points, as Android's icons are; at an
    /// accessibility size of text as large as the drawing has grown. (Its symbol is drawn in
    /// `.title3`, some 50 points at AX5, and in its frame of 24 it reached over the 16 points
    /// between it and the words: the tick of "Select all" touched the "S".)
    private var drawingSide: CGFloat { large ? max(drawing, grownDrawing) : drawing }
    /// How many lines each line under the headline may take at an accessibility size: all
    /// that it needs, or three of a preview.
    private var largeLines: Int? { preview ? previewLines : nil }

    init(_ headline: String, supporting: String? = nil, supportingLines: Int = 1, thirdLine: String? = nil,
         thirdLineCut: Text.TruncationMode = .tail, leading: Leading = .none, trailing: Trailing = .none,
         density: RowDensity? = nil, highlight: RowHighlight = .inset, emphasized: Bool = false, selected: Bool = false, danger: Bool = false, mark: RowMark? = nil, wrap: Bool = false,
         preview: Bool = false, selectable: Bool = false, action: (() -> Void)? = nil) {
        self.headline = headline
        self.supporting = supporting
        self.supportingLines = supportingLines
        self.thirdLine = thirdLine
        self.thirdLineCut = thirdLineCut
        self.leading = leading
        self.trailing = trailing
        self.density = density
        self.highlight = highlight
        self.emphasized = emphasized
        self.selected = selected
        self.danger = danger
        self.mark = mark
        self.wrap = wrap
        self.preview = preview
        self.selectable = selectable
        self.action = action
    }

    private var rows: RowDensity { density ?? (supporting == nil && mark == nil ? .oneLine : .twoLine) }
    /// Of three lines: Material's keep their start and end at the top. (Words that wrap keep
    /// them in the middle, as a setting's switch is.)
    private var tall: Bool {
        !wrap && (supporting != nil && (supportingLines > 1 || thirdLine != nil || mark != nil))
    }
    private var control: AnyView? {
        guard case let .control(view) = trailing else { return nil }
        return view
    }

    var body: some View {
        placed(touched)
    }

    /// The row as it is touched: a button, or its words together and its control apart.
    @ViewBuilder private var touched: some View {
        if case let .toggle(on, change) = trailing {
            // The whole row turns it; the switch drawn at its end is its look, not a control
            // of its own. To VoiceOver it is the one switch, its words saying what it is and
            // what that means.
            button({ change(!on) }) {
                switchLayout {
                    parts(end: false)
                    Toggle("", isOn: Binding(get: { on }, set: change))
                        .labelsHidden()
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
                .padding(.trailing, sides)
                .frame(minHeight: rows.height)
            }
            .accessibilityRepresentation {
                Toggle(isOn: Binding(get: { on }, set: change)) { Text(spoken) }
            }
        } else if let action {
            if let control {
                besideOrUnder(button(action) { parts(end: false) }, control)
                .padding(.trailing, sides)
                .frame(minHeight: rows.height)
                .contentShape(.accessibility, Rectangle())
                .accessibilityElement(children: .contain)
                // (The row, which holds its button and its control, says what its button does:
                // its words, and whether it is ticked.)
                .accessibilityLabel(spoken)
                .accessibilityAddTraits(traits)
            } else {
                button(action) { parts(end: true).padding(.trailing, sides).frame(minHeight: rows.height) }
            }
        } else {
            Group {
                if let control {
                    besideOrUnder(parts(end: false).accessibilityElement(children: .combine), control)
                } else {
                    HStack(spacing: Space.l) {
                        parts(end: false).accessibilityElement(children: .combine)
                        end
                    }
                }
            }
            .padding(.trailing, sides)
            .frame(minHeight: rows.height)
            .background { if selected { ground.fill(Theme.secondaryContainer) } }
            // (To VoiceOver as large as the row, as a button's is, not as its words.)
            .contentShape(.accessibility, Rectangle())
            .accessibilityElement(children: control == nil ? .combine : .contain)
            .accessibilityAddTraits(selected ? .isSelected : [])
        }
    }

    /// The row's words, and what stands at their start, with the control at its end beside
    /// them. At an accessibility size of text (LargeText.swift) the control stands under the
    /// words, where they begin, unless the words keep their lines beside it (a small control,
    /// a word or two): a button of words is as long as its words, and beside the row's it
    /// left them a letter or two to a line, its own too. The same two views at every size, in
    /// one layout or the other (`BesideOrUnder`, which measures them, and an HStack's below
    /// those sizes), as `wordsThenMeta` has them.
    private func besideOrUnder(_ words: some View, _ control: AnyView) -> some View {
        let layout = large
            ? AnyLayout(BesideOrUnder(gap: Space.l, from: sides + wordsFrom, after: wrap ? Space.m : Space.s))
            : AnyLayout(HStackLayout(spacing: Space.l))
        return layout {
            words
            control
        }
    }

    /// A setting's words and its switch: beside each other at the usual sizes of text; at an
    /// accessibility size the switch under the words always, where they begin, the words the
    /// whole width, as on Android and the web: beside it, words that fitted stood in a narrow
    /// column, and one row's switch beside its words where the next one's stood under them. One
    /// layout or the other of the same two views, as `besideOrUnder` has them.
    private var switchLayout: AnyLayout {
        large ? AnyLayout(BesideOrUnder(gap: Space.l, from: sides + wordsFrom, after: wrap ? Space.m : Space.s, always: true))
            : AnyLayout(HStackLayout(spacing: Space.l))
    }

    /// How far from its start (inside its sides) the row's words begin: after what stands at
    /// its start, and `Space.l`.
    private var wordsFrom: CGFloat {
        switch leading {
        case .none: 0
        case .picture, .reaction: rows.picture + Space.l
        case .icon, .check, .radio: drawingSide + Space.l
        case .thumbnail: Leading.thumbnailSize + Space.l
        }
    }

    /// A button of the whole row, lit as `highlight` says while it is pressed.
    @ViewBuilder private func button<Label: View>(_ action: @escaping () -> Void, @ViewBuilder _ label: () -> Label) -> some View {
        let button = Button(action: action) {
            label()
                .contentShape(Rectangle())
                .background { if selected { ground.fill(Theme.secondaryContainer) } }
        }
        .accessibilityAddTraits(traits)
        switch highlight {
        case .inset: button.buttonStyle(.lit(InsetRow()))
        case .bleed: button.buttonStyle(.lit(Rectangle()))
        case .card: button.pressedRow()
        }
    }

    /// What it says to VoiceOver: its words, one after the other.
    private var spoken: String {
        [headline, mark?.words, supporting, thirdLine].compactMap { $0 }.joined(separator: ", ")
    }

    /// What it is to VoiceOver beyond a button: a box ticked, or the one chosen, said as chosen
    /// (`isSelected`), as the app's rows with a tick have said it. (Not `isToggle` too: such a
    /// row is a switch to VoiceOver and XCUITest, whose state is a value of its own, and was
    /// not said to be chosen.)
    private var traits: AccessibilityTraits {
        if case let .check(on) = trailing { return on ? .isSelected : [] }
        return switch leading {
        case let .check(on): on ? .isSelected : []
        case let .radio(on): on ? .isSelected : []
        default: selected ? .isSelected : []
        }
    }

    /// The shape it is lit in.
    private var ground: AnyShape {
        highlight == .inset ? AnyShape(InsetRow()) : AnyShape(Rectangle())
    }

    /// Its sides: its own 16 points, or those of the list it is a row of (`.card`).
    private var sides: CGFloat { highlight == .card ? 0 : Space.l }

    /// Its start, its words, and (with `end`) its end, laid out in a row; faded where it is out
    /// of reach. What is known of it at its end (`.meta`, with words: a time, a role) stands
    /// under its words at an accessibility size of text, where they begin (`wordsThenMeta`).
    private func parts(end: Bool) -> some View {
        HStack(alignment: tall ? .top : .center, spacing: Space.l) {
            lead
            if case let .memberRole(.some(role)) = trailing {
                // The chevron stays beside the words even when the role moves below them.
                HStack(spacing: large ? Space.l : Space.s) {
                    wordsWithMemberRole(role)
                    if end { self.end }
                }
            } else if end && metaInWords {
                wordsThenMeta {
                    words
                    self.end
                }
            } else {
                words
                if end { self.end }
            }
        }
        .padding(.leading, sides)
        .padding(.vertical, wrap ? Space.m : rows == .compact ? Space.xs : Space.s)
        .opacity(enabled ? 1 : Self.outOfReach)
    }

    /// Whether what stands at its end is what is known of it in words (a time, a role, "You"):
    /// text that grows with the text, as the row's own words do. (A badge alone, or a theme's
    /// swatch, keeps its size, and its place beside the words.)
    private var metaInWords: Bool {
        if case .meta(.some, _) = trailing { return true }
        return false
    }

    /// The row's words and what is known of it at its end: beside each other at the usual
    /// sizes of text, as the row's parts are; at an accessibility size, that under the words,
    /// `Space.s` under them, where they begin, as Android's `BesideOrUnder` and the web's rows
    /// have it: beside them it grew with the text and left a room's name a letter or two to
    /// a line ("Glazin", "g", its time "11:28A", "M"). Decided by the size of text alone,
    /// rather than measured, and one layout or the other of the same two views (`AnyLayout`),
    /// so that the words stay the same views as the size changes: as two views, one for each
    /// size (`if`, or `ViewThatFits`), the words the accessibility audit had read at the usual
    /// size were gone at the larger sizes it tries, and it said a room's name was cut off.
    private var wordsThenMeta: AnyLayout {
        large ? AnyLayout(VStackLayout(alignment: .leading, spacing: Space.s))
            : AnyLayout(HStackLayout(alignment: preview ? .firstTextBaseline : tall ? .top : .center, spacing: Space.l))
    }

    /// Keep all the marks together. A translated role and invitation can take more
    /// than two lines even before the marks move below the address at AX1. Beside the words
    /// the marks are never narrower than their longest word, which would break inside it:
    /// "Administrado", "r" at XXXL in Spanish (its words one by one, hidden and of no height,
    /// hold them that wide; under the words, at an accessibility size, of no width either).
    private func wordsWithMemberRole(_ role: String) -> some View {
        wordsThenMeta {
            words
            ZStack(alignment: large ? .leading : .trailing) {
                HiddenWords(text: role, font: .labelSmall.monospacedDigit())
                    .frame(maxWidth: large ? 0 : nil, maxHeight: 0)
                Text(role)
                    .font(.labelSmall.monospacedDigit())
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: true)
                    .multilineTextAlignment(large ? .leading : .trailing)
            }
        }
    }

    /// Whether the headline is whole on as many lines as it takes at every size of text, as
    /// a room member's name is beside their address, which is whole too (`supportingLayout`):
    /// at XXXL a long name was cut to one line beside the marks. Other rows keep one line
    /// below the accessibility sizes.
    private var wholeHeadline: Bool {
        if case .memberRole = trailing { return true }
        return wrap || large
    }

    /// Show the full address for every room member. Even two lines can hide the server
    /// on a narrow screen. A short address still takes only the height it needs.
    private var supportingLayout: (limit: Int?, fullHeight: Bool) {
        if wrap { return (nil, true) }
        if large { return (largeLines, true) }
        if thirdLine != nil { return (1, false) }
        if case .memberRole = trailing { return (nil, true) }
        return (min(max(supportingLines, 1), 2), false)
    }

    /// Its words: its headline, its mark, and the lines under them.
    private var words: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(headline)
                .font(.bodyLarge.weight(emphasized ? .semibold : .regular))
                .foregroundStyle(danger ? Theme.error : selected ? Theme.onSecondaryContainer : Theme.onSurface)
                .lineLimit(wholeHeadline ? nil : 1)
                .fixedSize(horizontal: false, vertical: wholeHeadline)
            if let mark {
                HStack(spacing: Space.xs) {
                    // (A drawing, not words: kept outside the type roles, in its frame of 16.)
                    Image(systemName: mark.symbol)
                        .font(.footnote.weight(.semibold))
                        .frame(width: markDrawing, height: markDrawing)
                        .accessibilityHidden(true)
                    Text(mark.words).font(.bodyMedium).lines(1)
                }
                .foregroundStyle(mark.colour)
            }
            if let supporting {
                let layout = supportingLayout
                selectableIf(Text(drawn(supporting))
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .lineLimit(layout.limit)
                    .fixedSize(horizontal: false, vertical: layout.fullHeight)
                    .identified(preview ? previewId : nil))
                if let thirdLine {
                    selectableIf(Text(thirdLine)
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .lineLimit(large ? largeLines : 1)
                        .fixedSize(horizontal: false, vertical: large)
                        .truncationMode(thirdLineCut)
                        .identified(preview ? previewId : nil))
                }
            }
        }
        .padding(.top, tall ? Space.xs : 0)
        .frame(maxWidth: .infinity, alignment: .leading)
        // (In a card, the line between it and the next begins under its words.)
        .alignmentGuide(.listRowSeparatorLeading) { $0[.leading] }
    }

    /// How much of a row out of reach shows: Material's 38%.
    static let outOfReach: Double = 0.38

    /// The words under the headline as they are drawn. In a switch's row, which VoiceOver hears
    /// as one switch saying `spoken` (the words as they are written), and whose words cannot
    /// be chosen, a command named in them ("/confetti", after a space) keeps its slash: a line
    /// may end before it (a zero-width space) and not between the slash and its name (a word
    /// joiner). Text otherwise ends a line after a slash, which left it alone at a line's end
    /// at large sizes of text (EffectsWordsTests). Never where the words are copied or heard.
    private func drawn(_ words: String) -> String {
        guard case .toggle = trailing, !selectable else { return words }
        return words.replacingOccurrences(of: #"(?<=\s)/(?=\p{L})"#, with: "\u{200B}/\u{2060}", options: .regularExpression)
    }

    /// The line under the headline, to be chosen and copied where it is `selectable`.
    @ViewBuilder private func selectableIf(_ text: some View) -> some View {
        if selectable { text.textSelection(.enabled) } else { text }
    }

    @ViewBuilder private var lead: some View {
        switch leading {
        case .none:
            EmptyView()
        case let .picture(session, id, name, mxc):
            Avatar(session: session, id: id, name: name, mxc: mxc, size: rows.picture)
        // (Here and in the check and the radio: drawings, not words, kept outside the type roles;
        // iOS's size for a symbol in a frame of 24, as Android's icons are 24.)
        case let .icon(symbol):
            Image(systemName: symbol)
                .font(.title3)
                .foregroundStyle(danger ? Theme.error : Theme.onSurfaceVariant)
                .frame(width: drawingSide, height: drawingSide)
                .accessibilityHidden(true)
        case let .check(on):
            Image(systemName: on ? "checkmark.circle.fill" : "circle")
                .font(.title3)
                .foregroundStyle(on ? Theme.primary : Theme.onSurfaceVariant)
                .frame(width: drawingSide, height: drawingSide)
                .accessibilityHidden(true)
        case let .radio(on):
            Image(systemName: on ? "largecircle.fill.circle" : "circle")
                .font(.title3)
                .foregroundStyle(on ? Theme.primary : Theme.onSurfaceVariant)
                .frame(width: drawingSide, height: drawingSide)
                .accessibilityHidden(true)
        case let .thumbnail(view):
            view
                .frame(width: Leading.thumbnailSize, height: Leading.thumbnailSize)
                .clipShape(RoundedRectangle(cornerRadius: Radius.s))
        case let .reaction(drawn):
            drawn(rows.picture)
                .frame(width: rows.picture, height: rows.picture)
                .accessibilityHidden(true)
        }
    }

    @ViewBuilder private var end: some View {
        switch trailing {
        case .none, .control, .toggle:
            EmptyView()
        // (A drawing, not words: kept outside the type roles, as the check at a row's start.)
        case let .check(on):
            Image(systemName: on ? "checkmark.circle.fill" : "circle")
                .font(.title3)
                .foregroundStyle(on ? Theme.primary : Theme.onSurfaceVariant)
                .frame(width: drawingSide, height: drawingSide)
                .accessibilityHidden(true)
        case let .meta(text, badge):
            // (Beside a preview the time stands on the headline's line, with a badge under it or
            // without: the badge takes its width there, and no height, so that the row's name
            // does not move as one comes.)
            let hanging = preview && text != nil && !large
            VStack(alignment: .trailing, spacing: Space.xs) {
                if let text { aside(text) }
                if let badge { badge.frame(height: hanging ? 0 : nil, alignment: .top) }
            }
        case let .chevron(text):
            HStack(spacing: Space.s) {
                if let text { aside(text) }
                chevron
            }
        case .memberRole:
            chevron
        }
    }

    // A drawing, kept outside the type roles as in a section header that folds.
    private var chevron: some View {
        Image(systemName: "chevron.forward")
            .font(.footnote.weight(.semibold))
            .foregroundStyle(Theme.onSurfaceVariant)
            .accessibilityHidden(true)
    }

    private func aside(_ text: String) -> some View {
        // (Its figures of one width: a room's time, as the list has had it.)
        Text(text)
            .font(.labelSmall.monospacedDigit())
            .foregroundStyle(Theme.onSurfaceVariant)
            .lineLimit(2)
            .multilineTextAlignment(.trailing)
    }

    /// What a list asks of its rows: its insets (none, as it has its own, or, in a card, only
    /// the list's at its sides), no line between it and the next but in a card, and in a card
    /// its ground while it is pressed (`pressedRow`, on the button).
    @ViewBuilder private func placed(_ row: some View) -> some View {
        switch highlight {
        case .inset, .bleed:
            row
                .listRowInsets(EdgeInsets())
                .listRowSeparator(.hidden)
        case .card:
            row.cardRowInsets()
        }
    }
}

extension View {
    /// A flat list of `ListRow`s, under `SectionHeader`s where it has parts: its rows of the
    /// height they have (iOS 26 holds a list's rows to 52 points at least, where a compact
    /// row is 48), and no room between its parts but their headers' own (iOS gives a plain
    /// list's parts some 22 points more).
    func listOfRows() -> some View {
        environment(\.defaultMinListRowHeight, 0)
            .environment(\.defaultMinListHeaderHeight, 0)
            .listSectionSpacing(0)
    }

    /// A row of an inset-grouped list or form, with the list's insets at its sides (as the
    /// other rows of its card have them) and none above and under it: for a `ListRow` in a
    /// card (`.card`), and for a row that holds one with more under it. (Before iOS 26 the
    /// list's own cannot be kept at the sides alone: 16 points there.)
    @ViewBuilder func cardRowInsets() -> some View {
        if #available(iOS 26, *) {
            listRowInsets(.vertical, 0)
        } else {
            listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
        }
    }
}

/// The shape a row is lit in: 4 points in from its sides, with round corners.
struct InsetRow: Shape {
    func path(in rect: CGRect) -> Path {
        RoundedRectangle(cornerRadius: Radius.l).path(in: rect.insetBy(dx: Space.xs, dy: 0))
    }
}

/// A drawing at a row's start.
private let drawing: CGFloat = 24
/// The drawing of a mark, before its word.
private let markDrawing: CGFloat = 16


/// The drawing of an item of one of iOS's own menus that cannot be undone, takes someone out
/// or reports (`role: .destructive`), in iOS's red as its words are: a menu draws its items'
/// drawings in the app's tint, that of such an item too, so that only its words were red. As
/// a danger row of the app's own has its drawing in the error colour.
func dangerDrawing(_ symbol: String) -> Image {
    guard let drawn = UIImage(systemName: symbol)?.withTintColor(.systemRed, renderingMode: .alwaysOriginal) else {
        return Image(systemName: symbol)
    }
    return Image(uiImage: drawn)
}
