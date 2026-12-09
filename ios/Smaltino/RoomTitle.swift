import SwiftUI

/// A conversation's name in the bar over it, with the room's picture and the line under the
/// name: for those in the room, one button to the room's info, as in Element X, WhatsApp and
/// Signal; its people are a row there. In a conversation of two, the
/// other's status (TheirStatus.swift) and whether they are online stand under the name, the
/// latter asked when it is shown and every minute while it is (sync does not bring it). Before
/// the name, the lock that says whether the room is encrypted (RoomLock.swift). As on Android
/// (ui/Room.kt).
struct RoomTitle: View {
    let session: Session
    let roomId: String
    /// Shows the room's info; or a page behind it, where the lock's popover leads.
    let open: (InfoStart?) -> Void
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
                Avatar(session: session, id: room.id, name: room.name,
                       mxc: room.membership == .invited ? Shown.shared.invitationPicture(room.avatarUrl) : room.avatarUrl, size: 32)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 0) {
                Text(room?.name ?? "").font(.titleMedium).lines(1)
                    // (Room for the lock, laid before it below.)
                    .padding(.leading, joined ? RoomLock.before : 0)
                    .anchorPreference(key: NameSpot.self, value: .bounds) { $0 }
                if let line = under(room) {
                    Text(line).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).lines(1)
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
        // line under it short: held, they are shown large and whole, as iOS's own bars do. (At
        // an accessibility size they stand under the bar instead, and wrap: RoomView.swift.)
        .accessibilityShowsLargeContentViewer()
        // The lock before the name, as a browser's before an address: laid over the title once
        // that is one element, so that it stays a button of its own, the first of the two.
        .overlayPreferenceValue(NameSpot.self) { spot in
            if let room, joined, let spot {
                GeometryReader { proxy in
                    let name = proxy[spot]
                    RoomLock(session: session, room: room) { open($0) }
                        .position(x: name.minX + RoomLock.width / 2, y: name.midY)
                }
                .accessibilitySortPriority(1)
            }
        }
        .followingStatus(of: room?.directWith, in: session, into: $status)
        .task(id: room?.directWith) {
            presence = nil
            guard let other = room?.directWith else { return }
            while !Task.isCancelled {
                presence = try? await session.client.presenceOf(userId: other)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        // (The bar gives it the room between the way back and the buttons; it takes it from
        // the start, as a title on Android does.)
        .frame(maxWidth: .infinity, alignment: .leading)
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

/// Where the room's name stands in its title, for the lock before it.
private struct NameSpot: PreferenceKey {
    static var defaultValue: Anchor<CGRect>? { nil }
    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}
