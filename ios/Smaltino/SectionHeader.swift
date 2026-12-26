import SwiftUI

// The header over a part of a list, the same wherever a list has parts, as Android's
// SectionHeader.kt and the web's SectionHeader.tsx have it: titleSmall, in the
// on-surface-variant (a group of settings has it in the primary), 16 points in from the
// sides, 16 above it and 4 under it, so that it stands with what it heads. It may say how
// many it heads ("Admins (2)"), fold its part away and back (a chevron that turns, at
// `short`; it is then 44 points high in all, as a touch asks), and carry a badge at its end,
// where the badges of the rows under it end. A header to VoiceOver. As a `List`'s section
// header it sets its own insets and keeps its case. Over a card of one of iOS's own
// inset-grouped lists (`inCards`), it has the list's insets at its sides, as the rows of the
// card have them, so that its words stand where theirs (or their drawings) begin.

/// The colour of a header: quiet, as a list's parts have it, or the primary, as a group of
/// settings has it.
enum HeaderTone {
    case quiet, primary

    var colour: Color { self == .quiet ? Theme.onSurfaceVariant : Theme.primary }
}

/// A part's header: `title` (drawn in titleSmall and the header's colour), with a badge at
/// its end where given. With `fold` it folds its part away and back: `expanded` says
/// whether it is open, and `named` is what it is called to VoiceOver.
struct SectionHeader<Title: View>: View {
    let tone: HeaderTone
    let expanded: Bool
    let fold: (() -> Void)?
    /// What it is called where it folds: its title in words.
    let named: String
    let badge: AnyView?
    /// The first thing under a sheet's title or at the top of a card, whose own room above
    /// it is there already: without the header's own.
    let atTop: Bool
    /// Over a card of an inset-grouped list: its sides are the list's.
    let inCards: Bool
    let title: Title

    @Environment(\.layoutDirection) private var direction

    init(tone: HeaderTone = .quiet, expanded: Bool = true, fold: (() -> Void)? = nil, named: String = "",
         badge: AnyView? = nil, atTop: Bool = false, inCards: Bool = false, @ViewBuilder title: () -> Title) {
        self.tone = tone
        self.expanded = expanded
        self.fold = fold
        self.named = named
        self.badge = badge
        self.atTop = atTop
        self.inCards = inCards
        self.title = title()
    }

    var body: some View {
        Group {
            if let fold {
                Button(action: fold) { line.contentShape(Rectangle()) }
                    .buttonStyle(.pressed)
                    .accessibilityLabel(named)
                    .accessibilityHint(expanded ? t("Hide {title}", ["title": named]) : t("Show {title}", ["title": named]))
                    .accessibilityAddTraits(.isHeader)
            } else {
                line
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isHeader)
            }
        }
        .insets(inCards)
        .textCase(nil)
    }

    private var line: some View {
        HStack(spacing: Space.s) {
            if fold != nil {
                // (In a room of 20, as Android's and the web's drawing: the words after it
                // begin where theirs do, 44 from the edge.)
                // (A drawing, not words: kept outside the type roles.)
                Image(systemName: "chevron.down")
                    .font(.footnote.weight(.semibold))
                    .rotationEffect(.degrees(expanded ? 0 : direction == .rightToLeft ? 90 : -90))
                    .motion(Motion.standard(Motion.short), value: expanded)
                    .frame(width: chevron)
                    .accessibilityHidden(true)
            }
            title
                .font(.titleSmall)
                .lines(1)
            if let badge {
                Spacer(minLength: 0)
                badge
            }
        }
        .foregroundStyle(tone.colour)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, inCards ? 0 : Space.l)
        .padding(.top, atTop ? 0 : Space.l)
        .padding(.bottom, Space.xs)
        // (One that folds is touched over 44 points in all, its words at its foot.)
        .frame(minHeight: fold == nil ? nil : Touch.least, alignment: .bottom)
    }
}

/// The room a header's chevron stands in.
private let chevron: CGFloat = 20

private extension View {
    /// A header's insets in a list: none, as it has its own, or over a card the list's at its
    /// sides (as `cardRowInsets` gives a row of the card).
    @ViewBuilder func insets(_ inCards: Bool) -> some View {
        if inCards { cardRowInsets() } else { listRowInsets(EdgeInsets()) }
    }
}

extension SectionHeader where Title == Text {
    /// A part's header in words: `title`, and "(n)" after it where `count` is given.
    init(_ title: String, count: Int? = nil, tone: HeaderTone = .quiet, expanded: Bool = true,
         fold: (() -> Void)? = nil, badge: AnyView? = nil, atTop: Bool = false, inCards: Bool = false) {
        let words = count.map { "\(title) (\($0))" } ?? title
        self.init(tone: tone, expanded: expanded, fold: fold, named: words, badge: badge, atTop: atTop, inCards: inCards) { Text(words) }
    }
}

extension View {
    /// The title of a page of a sheet whose bar has no room for it beside a long answer ("Join
    /// and add"), which iOS cuts short there: `HeadTitle` shows it whole, as the first thing on
    /// the page. The bar keeps it as its name, not shown (as the room list's does, RoomsView.swift).
    func titled(atHead title: String) -> some View {
        navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1).accessibilityHidden(true) }
            }
    }
}

/// The title of a page at its head, whole, on as many lines as it takes: the first section of a
/// form that is `titled(atHead:)`. As the question over leaving a space (LeaveSpace.swift).
struct HeadTitle: View {
    let words: String

    init(_ words: String) { self.words = words }

    var body: some View {
        Section {
            Text(words)
                .font(.titleLarge)
                .foregroundStyle(Theme.onSurface)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("page-title")
        }
        .listRowBackground(Color.clear)
    }
}
