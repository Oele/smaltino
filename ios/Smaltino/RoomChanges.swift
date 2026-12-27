import SwiftUI

// Changes of the room that follow each other (who came, went or was invited, a name, a topic),
// told in one line that opens: as on Android (ui/RoomChanges.kt) and the web (room-changes.ts).
// Only how the conversation is drawn: what it holds (`Conversation.items`), and all that goes by
// that, is as it was.

extension TimelineItem {
    /// Whether this is a change of the room that goes into one line with others: the core's word,
    /// which leaves out what is not to be missed (someone removed or banned, the room encrypted).
    fileprivate var folds: Bool {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, folds) = self else { return false }
        return folds
    }

    /// What a change is remembered by, whichever run it is in.
    fileprivate var change: String {
        guard case let .event(id, eventId, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _) = self else { return id }
        return eventId ?? id
    }
}

/// Which runs of changes of a conversation are open, and the rows that makes of its items.
@Observable @MainActor
final class RoomChanges {
    /// So many changes in a row make one line.
    private static let from = 3
    private static let prefix = "room-changes:"

    /// Three or more changes in a row, in one line, the oldest first.
    struct Line: Equatable {
        let id: String
        let changes: [String]
        let open: Bool
    }

    /// What stands in a row of the conversation: the item at `index`, or a line of changes, which
    /// stands over them where it is open.
    struct Row: Identifiable {
        let id: String
        let index: Int
        let line: Line?
    }

    /// The changes whose run is open, by themselves: it stays open as older history or a new
    /// change makes it longer.
    private var open: Set<String> = []
    /// The items that gave a line its ID: a run that grows at its start keeps the line it had, and
    /// with it its place (`HoldsThePlaceRead`).
    @ObservationIgnored private var named: Set<String> = []

    /// The rows of `items`. Everything but such a change ends a run: a message, a call, a day's
    /// line, the line above what is new.
    func rows(_ items: [TimelineItem]) -> [Row] {
        var rows: [Row] = []
        rows.reserveCapacity(items.count)
        var at = 0
        while at < items.count {
            var end = at
            while end < items.count, items[end].folds { end += 1 }
            let line = line(items[at..<end])
            if let line { rows.append(Row(id: line.id, index: at, line: line)) }
            if line == nil || line?.open == true {
                for index in at..<max(end, at + 1) { rows.append(Row(id: items[index].id, index: index, line: nil)) }
            }
            at = max(end, at + 1)
        }
        return rows
    }

    private func line(_ run: ArraySlice<TimelineItem>) -> Line? {
        guard run.count >= Self.from, let first = run.first else { return nil }
        let name = (run.first { named.contains($0.id) } ?? first).id
        named.insert(name)
        let changes = run.map(\.change)
        return Line(id: Self.prefix + name, changes: changes, open: !open.isDisjoint(with: changes))
    }

    /// Opens a line that is closed, and closes one that is open.
    func turn(_ line: Line) {
        if line.open { open.subtract(line.changes) } else { open.formUnion(line.changes) }
    }

    /// A change that is gone to: its run is open from now on.
    func reveal(_ item: TimelineItem) {
        if item.folds, !open.contains(item.change) { open.insert(item.change) }
    }

    /// The row that shows the item `id`: its own, or the closed line that it is in.
    func row(of id: String, in items: [TimelineItem]) -> String {
        guard let at = items.lastIndex(where: { $0.id == id }), items[at].folds else { return id }
        var (first, last) = (at, at)
        while first > 0, items[first - 1].folds { first -= 1 }
        while last + 1 < items.count, items[last + 1].folds { last += 1 }
        guard let line = line(items[first...last]), !line.open else { return id }
        return line.id
    }

    /// The item a row stands for: a line's is one of its changes.
    static func item(of row: String) -> String {
        row.hasPrefix(prefix) ? String(row.dropFirst(prefix.count)) : row
    }
}

/// The line that stands for several changes of the room, as wide as the lines it stands for: its
/// arrow where they have a picture.
struct RoomChangesLine: View {
    let line: RoomChanges.Line
    let turn: () -> Void
    @Environment(\.layoutDirection) private var direction
    @Environment(\.aloneWith) private var aloneWith

    var body: some View {
        let title = t("{count} room changes", ["count": line.changes.count])
        Button(action: turn) {
            HStack(alignment: .center, spacing: Space.xs) {
                // (A drawing, not words: kept outside the type roles.)
                Image(systemName: "chevron.down")
                    .font(.labelSmall)
                    .rotationEffect(.degrees(line.open ? 0 : direction == .rightToLeft ? 90 : -90))
                    .motion(Motion.standard(Motion.short), value: line.open)
                    .frame(minWidth: 14)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.bodySmall)
                    .fontWeight(.semibold)
                    .multilineTextAlignment(.leading)
            }
            .foregroundStyle(InChat.onSurfaceVariant)
            .touchArea()
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(title)
        .accessibilityHint(line.open ? t("Hide {title}", ["title": title]) : t("Show {title}", ["title": title]))
        .accessibilityIdentifier(line.open ? "room-changes-open" : "room-changes")
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, MessageMeasure.gutter(alone: aloneWith))
        .padding(.vertical, Space.xs)
    }
}
