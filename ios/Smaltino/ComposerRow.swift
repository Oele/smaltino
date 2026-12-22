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
// Short of room, as under the people offered for a name with the keyboard up
// (`OffersOverBox`), the box keeps its line with the cursor: its further lines scroll, and
// the card goes, whole, where the line and the card do not both fit.
//
// The same on Android (ui/ComposerRow.kt) and the web (RoomView.tsx, `.composer .entry`).

private struct CardDroppedKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Whether the card at the top of the box was given no room (`ComposerRow`): a button in
    /// it, as its cross, is then left out (MessageActions.swift, `DraftCard`), which hiding
    /// the card did not take out of reach.
    var cardDropped: Bool {
        get { self[CardDroppedKey.self] }
        set { self[CardDroppedKey.self] = newValue }
    }
}

/// The row: `card` (if any) over `attach`, `field` and `emoji` in the box, and `main` beside
/// it. The box is known to the tests as "composer-box".
struct ComposerRow<Card: View, Attach: View, Field: View, Emoji: View, Main: View>: View {
    @ViewBuilder let card: Card
    @ViewBuilder let attach: Attach
    @ViewBuilder let field: Field
    @ViewBuilder let emoji: Emoji
    @ViewBuilder let main: Main

    /// Whether the card was given no height (`CardOverWords`): then out of VoiceOver's reach
    /// as well, which otherwise still read a card that was not shown, its cross among it.
    @State private var cardDropped = false

    var body: some View {
        HStack(alignment: .bottom, spacing: Space.xs) {
            CardOverWords {
                // (Without room for it: none of it, clipped to nothing, and nothing of it read
                // out. A button in it stays in reach, hidden with it or not: told, the card
                // leaves its cross out. Where there is no card, there is nothing here either:
                // only the words are laid out.)
                card.frame(minHeight: 0, maxHeight: .infinity, alignment: .top).clipped()
                    .onGeometryChange(for: Bool.self) { $0.size.height < 1 } action: { cardDropped = $0 }
                    .accessibilityHidden(cardDropped)
                    .environment(\.cardDropped, cardDropped)
                    .layoutValue(key: IsCard.self, value: true)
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

/// The card of what is answered or corrected over the row of the box's words (`ComposerRow`):
/// the card whole and the words below it as high as they are given room for, down to their
/// line with the cursor; with less room than the card and that line take, only the words.
private struct CardOverWords: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (card, words) = heights(proposal, subviews)
        let width = proposal.width ?? subviews.map { $0.sizeThatFits(.unspecified).width }.max() ?? 0
        return CGSize(width: width, height: card + words)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (card, words) = heights(ProposedViewSize(width: bounds.width, height: bounds.height), subviews)
        var top = bounds.minY
        for view in subviews {
            let high = view[IsCard.self] ? card : words
            view.place(at: CGPoint(x: bounds.minX, y: top), anchor: .topLeading,
                       proposal: ProposedViewSize(width: bounds.width, height: high))
            top += high
        }
    }

    /// How high the card and the words are with `proposal`.
    private func heights(_ proposal: ProposedViewSize, _ subviews: Subviews) -> (card: CGFloat, words: CGFloat) {
        let width = proposal.width
        let card = subviews.first { $0[IsCard.self] }?.sizeThatFits(ProposedViewSize(width: width, height: nil)).height ?? 0
        guard let row = subviews.first(where: { !$0[IsCard.self] }) else { return (card, 0) }
        let words = row.sizeThatFits(ProposedViewSize(width: width, height: nil)).height
        guard let room = proposal.height, room.isFinite, room < card + words else { return (card, words) }
        let least = row.sizeThatFits(ProposedViewSize(width: width, height: 0)).height
        if room < card + least { return (0, max(least, min(words, room))) }
        return (card, room - card)
    }
}

/// Whether a view in `CardOverWords` is the card.
private struct IsCard: LayoutValueKey {
    static let defaultValue = false
}

/// Whether a view in `OffersOverBox` is the people offered for a name.
struct Offers: LayoutValueKey {
    static let defaultValue = false
}

/// The people offered for a name being written (marked `Offers`, scrolling, `rows` of them)
/// over the rest of what stands at the foot of a conversation: the box, with an answer's
/// card in it, and what lies ready (RoomView.swift, `composer`). Short of room, as with the
/// keyboard up, the offers give way first, down to one and a half rows (all of them, where
/// fewer); then the box, down to its line with the cursor and without the card
/// (`CardOverWords`); then the offers again. As on Android (Room.kt, `leavingOffers`).
struct OffersOverBox: Layout {
    let rows: Int

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (offers, rest) = heights(proposal, subviews)
        let width = proposal.width ?? subviews.map { $0.sizeThatFits(.unspecified).width }.max() ?? 0
        return CGSize(width: width, height: offers + rest)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (offers, rest) = heights(ProposedViewSize(width: bounds.width, height: bounds.height), subviews)
        var top = bounds.minY
        for view in subviews {
            let high = view[Offers.self] ? offers : rest
            view.place(at: CGPoint(x: bounds.minX, y: top), anchor: .topLeading,
                       proposal: ProposedViewSize(width: bounds.width, height: high))
            top += high
        }
    }

    /// How high the offers and the rest are with `proposal`.
    private func heights(_ proposal: ProposedViewSize, _ subviews: Subviews) -> (offers: CGFloat, rest: CGFloat) {
        let width = proposal.width
        let rest = subviews.first { !$0[Offers.self] }
        guard let offered = subviews.first(where: { $0[Offers.self] }), rows > 0 else {
            return (0, rest?.sizeThatFits(proposal).height ?? 0)
        }
        let offersAll = offered.sizeThatFits(ProposedViewSize(width: width, height: nil)).height
        let restAll = rest?.sizeThatFits(ProposedViewSize(width: width, height: nil)).height ?? 0
        guard let room = proposal.height, room.isFinite, offersAll + restAll > room else { return (offersAll, restAll) }
        let restLeast = rest?.sizeThatFits(ProposedViewSize(width: width, height: 0)).height ?? 0
        // (One and a half rows: the room over the first is part of it.)
        let row = (offersAll - Space.xs) / CGFloat(rows)
        let offersLeast = min(offersAll, Space.xs + row * 1.5)
        let restHigh = max(restLeast, min(restAll, room - offersLeast))
        return (max(0, min(offersAll, room - restHigh)), restHigh)
    }
}
