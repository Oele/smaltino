import SwiftUI

/// A conversation's name in the bar over it, with the room's picture and the line under the
/// name: for those in the room, one button to the room's info, as in Element X, WhatsApp and
/// Signal; its people are a row there. In a conversation of two, the
/// other's status (TheirStatus.swift) and whether they are online stand under the name, the
/// latter asked when it is shown and every minute while it is (sync does not bring it). Before
/// the name, the lock that says whether the room is encrypted (RoomLock.swift). As on Android
/// (ui/Room.kt).
///
/// At an accessibility size of text (`oneLine`) the bar over the conversation is one row, as at
/// the usual sizes (the owner's choice, 2026-12-11; as Android and the web have it): the picture
/// and the name on one line, cut short where it is long, the line under it left out; held, the
/// name is shown large and whole. In the bar its text is at most at its largest usual size,
/// as iOS's own bars cap theirs.
struct RoomTitle: View {
    let session: Session
    let roomId: String
    /// One line: at an accessibility size of text (see above).
    var oneLine = false
    /// Shows the room's info; or a page behind it, where the lock's popover leads.
    let open: (InfoStart?) -> Void
    /// The room's people, in a conversation of two: whether the other one is verified.
    @State private var info = RoomInfo()
    @State private var presence: Presence?
    @State private var status: Status?

    var body: some View {
        // (Its own changes, not every change of the list: `RoomWatch`.)
        let room = session.watch(roomId).room
        let joined = room?.membership == .joined
        // (A touch on it, and to VoiceOver and the tests a button, for those in the room.)
        // As on Android: right after the way back, the room's picture (32 points), and beside
        // it its name over how many are in the room (and its topic), or in a conversation of
        // two whether the other is online; from the start, not in the middle of the bar. (The
        // room's buttons beside it are kept close together for it: RoomBarButtons.)
        HStack(spacing: Space.m) {
            if let room {
                // An invitation's picture is someone else's choice (PictureRules.swift).
                Avatar(session: session, id: room.pictureId, name: room.name,
                       mxc: room.membership == .invited ? Shown.shared.invitationPicture(room.avatarUrl) : room.avatarUrl, size: 32)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: Space.xs) {
                    Text(room?.name ?? "").font(.titleMedium).lineLimit(1)
                        // (Room for the lock, laid before it below.)
                        .padding(.leading, joined ? RoomLock.before : 0)
                        .anchorPreference(key: WordsSpot.self, value: .bounds) { WordsSpot.Spots(name: $0) }
                    // The other one of a conversation of two is verified: a check after their name.
                    if joined, let other = room?.directWith, info.details?.members.first(where: { $0.userId == other })?.verified == true {
                        Image(systemName: "checkmark.shield.fill").font(.bodySmall).foregroundStyle(Theme.primary)
                            .accessibilityLabel(t("Verified"))
                    }
                }
                if !oneLine, let line = under(room) {
                    Text(line).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).lineLimit(1)
                        .anchorPreference(key: WordsSpot.self, value: .bounds) { WordsSpot.Spots(under: $0) }
                }
            }
            .frame(minWidth: RoomLock.titleWordsLeast, alignment: .leading)
        }
        .contentShape(Rectangle())
        .onTapGesture { if joined { open(nil) } }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(joined ? .isButton : [])
        .accessibilityHint(joined ? t("Show the room info") : "")
        .accessibilityAction(.default) { if joined { open(nil) } }
        .accessibilityIdentifier("room-title")
        // The bar keeps its height at the larger sizes of text, and cuts the name and the
        // line under it short: held, they are shown large and whole, as iOS's own bars do.
        .accessibilityShowsLargeContentViewer()
        // The lock before the name, as a browser's before an address: laid over the title once
        // that is one element, so that it stays a button of its own, the first of the two. It
        // is told where the name and the line under it stand, which keep their touches.
        .overlayPreferenceValue(WordsSpot.self) { spots in
            if let room, joined, let spot = spots.name {
                GeometryReader { proxy in
                    let name = proxy[spot]
                    let middle = CGPoint(x: name.minX + RoomLock.width / 2, y: name.midY)
                    RoomLock(session: session, room: room,
                             name: name.offsetBy(dx: -middle.x, dy: -middle.y),
                             under: spots.under.map { proxy[$0].offsetBy(dx: -middle.x, dy: -middle.y) }) { open($0) }
                        .position(middle)
                }
                .accessibilitySortPriority(1)
            }
        }
        .followingStatus(of: room?.directWith, in: session, into: $status)
        .task(id: room?.directWith) {
            presence = nil
            guard let other = room?.directWith else { return }
            if joined { info.open(session, roomId: roomId) }
            while !Task.isCancelled {
                presence = try? await session.client.presenceOf(userId: other)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        // (The bar gives it the room between the way back and the buttons; it takes it from
        // the start, as a title on Android does.)
        .frame(maxWidth: .infinity, alignment: .leading)
        // (Its text, and the lock's, at most at the largest usual size, as iOS's own bars cap
        // theirs: at an accessibility size the name in the bar's height.)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    /// The line under the name: in a conversation of two, the other's status first, then
    /// whether they are online; in a room, how many are in it, and its topic. "Not encrypted"
    /// before those, where that is worth a word, as "Not secure" in an address bar.
    private func under(_ room: RoomSummary?) -> String? {
        guard let room else { return nil }
        let warning = warnsUnencrypted(room) ? t("Not encrypted") : nil
        if room.directWith != nil {
            let line = [warning, statusLine(status), presenceLine(presence)].compactMap { $0 }.joined(separator: " · ")
            return line.isEmpty ? nil : line
        }
        guard room.membership == .joined else { return nil }
        let people = room.memberCount == 1 ? t("Only you") : t("{n} people", ["n": room.memberCount])
        let topic = room.topic?.trimmingCharacters(in: .whitespacesAndNewlines)
        return [warning, people, topic?.isEmpty == false ? topic : nil].compactMap { $0 }.joined(separator: " · ")
    }
}

/// Where the room's name stands in its title, and the line under it, for the lock before it.
private struct WordsSpot: PreferenceKey {
    struct Spots {
        var name: Anchor<CGRect>?
        var under: Anchor<CGRect>?
    }

    static var defaultValue: Spots { Spots() }
    static func reduce(value: inout Spots, nextValue: () -> Spots) {
        let next = nextValue()
        value.name = value.name ?? next.name
        value.under = value.under ?? next.under
    }
}
