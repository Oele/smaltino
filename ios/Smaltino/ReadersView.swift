import SwiftUI

// Who has read up to where: under the last message someone has read, their picture, small;
// a touch lists them, with when they read it, and each of them leads to who it is. As on
// Android (ui/MessageActions.kt, `Readers` and `ReadersList`) and the web (RoomView.tsx,
// `Readers`).

extension TimelineItem {
    /// The people who have read up to this message and no further, and when: the latest first.
    var readBy: [Reader] {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, readBy, _, _, _, _, _, _, _, _, _, _, _, _) = self else { return [] }
        return readBy
    }
}

/// How many readers are shown by their picture; the rest are counted.
private let readersShown = 3

/// The people who have read up to a message and no further, under it: their pictures,
/// overlapping a little. They are too small to aim at one of them: a touch on the row
/// lists who they are (`list`).
struct ReadersRow: View {
    let session: Session
    let readers: [Reader]
    let list: () -> Void

    var body: some View {
        let people = readers.map(\.person)
        let names = people.map { $0.displayName ?? localpart($0.userId) }
        Button(action: list) {
            HStack(spacing: -4) {
                ForEach(Array(people.prefix(readersShown).enumerated()), id: \.element.userId) { index, person in
                    Avatar(session: session, id: person.userId, name: names[index], mxc: person.avatarUrl, size: 16)
                        // Ringed in the ground, so that the one under it still shows where it ends.
                        .overlay(Circle().strokeBorder(InChat.surface, lineWidth: 1))
                }
                if people.count > readersShown {
                    Text("+\(people.count - readersShown)")
                        .font(.labelSmall)
                        .foregroundStyle(InChat.onSurfaceVariant)
                        .padding(.leading, Space.s)
                }
            }
            .padding(.vertical, Space.xs)
            .padding(.leading, Space.m)
            // Touched over 44 points: under it, and above it only in the gap between it and
            // the message, which keeps its own touches.
            .touchArea(rising: Space.xxs)
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(t("Read by {names}", ["names": names.joined(separator: ", ")]))
        .accessibilityHint(t("Read by"))
        .accessibilityIdentifier("readers")
    }
}

/// Who has read a message, in a sheet as who reacted is (`ReactionsList`), after Element X's
/// "Seen by": the latest first, each as people are listed everywhere
/// (`PersonRow`: their picture, their name and their address), and at the end when they read
/// it (`readAt`: the time today, else the day too). A touch on one leads to who it is (`pick`).
///
/// The sheet stands as high as its rows need, up to half the screen (where `.medium` had it),
/// as who reacted does; drawn all the way up, it stays up. A list longer than there is room
/// for scrolls under the bar.
struct ReadersList: View {
    let session: Session
    let readers: [Reader]
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    /// Whether the sheet is drawn all the way up.
    @State private var up = false
    /// What the sheet's height holds besides its list: its bar, as `ReactionsList` has it
    /// without its row of chips (48: a chip of 32 and `Space.s` over and under it).
    private static let over: CGFloat = 36

    /// How high the sheet stands until it is drawn up: a row of two lines for each reader (of
    /// the size the text is set to) and the room under them for the sheet's round corners, over
    /// them its bar; up to half the screen. Counted rather than measured, as `ReactionsList`'s.
    private var stands: CGFloat {
        let all = UIFontMetrics.default.scaledValue(for: Self.over + CGFloat(readers.count) * RowDensity.twoLine.height + Space.xl)
        let screen = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.bounds.height ?? 800
        return min(all, screen / 2)
    }

    var body: some View {
        NavigationStack {
            List(readers, id: \.person.userId) { reader in
                let name = reader.person.displayName ?? localpart(reader.person.userId)
                PersonRow(session: session, person: reader.person, trailing: reader.timestamp.map { Trailing.meta(readAt($0, now: Days.now)) } ?? Trailing.none) {
                    pick(reader.person.userId)
                }
                .accessibilityHint(t("About {sender}", ["sender": name]))
                .accessibilityIdentifier("reader")
                // (Its rows on the page's own ground where the app draws it: Looks.swift.)
                .flat()
            }
            .listStyle(.plain)
            .listOfRows()
            .accessibilityIdentifier("readers-list")
            .surfaces()
            .navigationTitle(t("Read by"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("readers-close")
                }
            }
        }
        .presentationDetents([.height(stands), .large],
                             selection: Binding { up ? .large : .height(stands) } set: { up = $0 == .large })
    }
}
