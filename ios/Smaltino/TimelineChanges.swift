import Foundation

// An open conversation is told what changed in it (`TimelineChange`, TimelineChangesHeard),
// not all of it every time: in a long room the whole list, 800 items for the two or three
// that changed, was lifted out of the core at every update, and every row on screen was
// compared and drawn again. The changes are made to the list the conversation has, in
// order, each to the list as the one before left it. What no change names stays as it was,
// the very same values: SwiftUI finds them unchanged at a glance, and their rows are left
// as they are (`ItemView`, which is `Equatable`). As on Android and the web. (The rows'
// `ForEach` still goes through a copy of the list with their places: a view of the list
// without the copy made SwiftUI's update twice as slow at 780 items, 3 December 2026.)

/// Makes `changes` to `items`, in order. False where one of them does not fit the list as
/// the ones before it left it (an `at` past its end), which should never be: `items` is then
/// as it was, and the whole list is to be asked for again (`Timeline.resend`).
func apply(_ changes: some Collection<TimelineChange>, to items: inout [TimelineItem]) -> Bool {
    // (All are measured against the list first: one changed halfway would be no list at all.)
    var count = items.count
    for change in changes {
        switch change {
        case let .reset(all):
            count = all.count
        case let .insert(at, new):
            guard Int(at) <= count else { return false }
            count += new.count
        case let .remove(at, gone):
            guard Int(at) + Int(gone) <= count else { return false }
            count -= Int(gone)
        case let .set(at, _):
            guard Int(at) < count else { return false }
        }
    }
    for change in changes {
        switch change {
        case let .reset(all): items = all
        case let .insert(at, new): items.insert(contentsOf: new, at: Int(at))
        case let .remove(at, gone): items.removeSubrange(Int(at) ..< Int(at) + Int(gone))
        case let .set(at, item): items[Int(at)] = item
        }
    }
    return true
}

/// Makes `changes` to `items` where all of them only set an item in its place, each shown as
/// the one before it there was (an event shown in place of one that was, one not shown in
/// place of one that was not, a day's line in place of a day's line); and gives `shown`, what
/// was shown of `items`, with those it shows in their places. What is shown around them stays
/// as it was, a day's line and the line above what is new too, which stand or go by the
/// events after them. Most changes in a busy room are such (a receipt that moved, a reaction,
/// a message the server took), and what is shown was made over all of the items again for
/// each. Nil, and `items` as they were, where they are not such changes, or do not fit.
func setInPlace(_ changes: [TimelineChange], to items: inout [TimelineItem], shown: [TimelineItem]) -> [TimelineItem]? {
    // (Each against the item as the ones before it left it: a batch may set one twice.)
    var set: [Int: TimelineItem] = [:]
    for change in changes {
        guard case let .set(place, item) = change, Int(place) < items.count else { return nil }
        let at = Int(place)
        guard showsAlike(set[at] ?? items[at], item) else { return nil }
        set[at] = item
    }
    guard let first = set.keys.min() else { return nil }
    // Where each stands among those shown: counted from the end, over what is shown after
    // it, as `shown` decides it (Words.swift). Those set are mostly among the latest: a few
    // items are gone over, not all of them.
    var after = shown
    var kept = 0
    var something = false
    var anything = false
    for at in stride(from: items.count - 1, through: first, by: -1) {
        let shows: Bool
        switch items[at] {
        case .dateDivider:
            shows = something
            something = false
        case .readMarker:
            shows = anything
        case .event:
            shows = isShown(items[at])
            if shows {
                something = true
                anything = true
            }
        default:
            shows = true
        }
        guard shows else { continue }
        kept += 1
        // (More shown than there are: not what was shown of these items, which should never be.)
        guard kept <= after.count else { return nil }
        if let item = set[at] { after[after.count - kept] = item }
    }
    for (at, item) in set { items[at] = item }
    return after
}

/// Whether `new`, in the place of `old`, is shown as that was: both events that are shown,
/// or both not; both a day's line, both the line above what is new, or both the start.
private func showsAlike(_ old: TimelineItem, _ new: TimelineItem) -> Bool {
    switch (old, new) {
    case (.event, .event): isShown(old) == isShown(new)
    case (.dateDivider, .dateDivider), (.readMarker, .readMarker), (.timelineStart, .timelineStart): true
    default: false
    }
}

/// Whether an event is shown at all (`shown`). (By its body alone: not all it holds made into
/// a `Message` for it.)
private func isShown(_ item: TimelineItem) -> Bool {
    guard case let .event(_, _, _, _, _, _, _, _, body, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _) = item else { return false }
    return isVisible(body)
}

// A row of the conversation is drawn again only where what it shows changed: its item, or
// the message above it (which decides whether its sender's name and picture are shown,
// `begins`). Not because the conversation got a new list, nor for the ways to act on a
// message, which are closures made anew every time and do the same. (Every row on screen was
// drawn again at every update.) A day's line is, always: it says "Today" or "Yesterday" as
// the day is when it is drawn, as it did before.
extension ItemView: Equatable {
    nonisolated static func == (one: ItemView, other: ItemView) -> Bool {
        if case .dateDivider = one.item { return false }
        return one.session === other.session && one.item == other.item && one.before == other.before
    }
}

extension TimelineChange {
    /// Whether this is the whole list, in place of what was there.
    var isReset: Bool {
        if case .reset = self { true } else { false }
    }

    /// Whether this sets the line above what is new.
    var setsReadMarker: Bool {
        if case let .set(_, item) = self, case .readMarker = item { true } else { false }
    }

    /// The message this sets that is deleted, by its event ID.
    var deletes: String? {
        guard case let .set(_, item) = self, let message = item.message, case .redacted = message.body else { return nil }
        return message.eventId
    }
}
