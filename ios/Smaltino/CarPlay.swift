import CarPlay
import UIKit

/// smaltino on the car's screen (CarPlay), as an app people write each other in: the account's
/// conversations in a list, those with something unread first. A touch on one hands it to
/// Siri, which reads out what is unread there, or else asks what to answer (Siri.swift does
/// both); the screen itself never shows what anyone wrote, as Apple has it for the car. What
/// comes meanwhile is shown as notifications (in the car too: NotificationActions.swift) and
/// read out by Siri. As Android Auto has it (Android's Notifier.kt), whose own screens list
/// the conversations of the notifications.
///
/// A scene of its own beside the device's windows (`AppDelegate`), which CarPlay connects
/// only for an app with Apple's leave for it (the entitlement
/// `com.apple.developer.carplay-communication`); its icon is on the car's home screen as soon
/// as the app has that leave. The app may be started for the car alone: the accounts come
/// back as at any start (SmaltinoApp.swift), and the list follows the account on screen.
/// While the car shows the app, the app counts as on screen, and the core goes on syncing.
final class CarPlayScene: UIResponder, CPTemplateApplicationSceneDelegate {
    private var list: CPListTemplate?
    private var watching: Task<Void, Never>?
    /// What the list shows now.
    private var shown: CarPlay.Shown?

    func templateApplicationScene(_ scene: CPTemplateApplicationScene,
                                  didConnect interfaceController: CPInterfaceController) {
        let list = CPListTemplate(title: t("Conversations"), sections: [])
        self.list = list
        interfaceController.setRootTemplate(list, animated: false, completion: nil)
        watching = Task { [weak self] in
            // The list is drawn anew when what it shows changes; looked at every second.
            while !Task.isCancelled {
                self?.draw()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    func templateApplicationScene(_ scene: CPTemplateApplicationScene,
                                  didDisconnectInterfaceController interfaceController: CPInterfaceController) {
        watching?.cancel()
        watching = nil
        list = nil
        shown = nil
    }

    private func draw() {
        guard let list else { return }
        let now = CarPlay.shown(limit: CPListTemplate.maximumItemCount)
        guard now != shown else { return }
        shown = now
        switch now {
        case .starting:
            list.emptyViewTitleVariants = [t("Loading your conversations…")]
            list.updateSections([])
        case .signedOut:
            list.emptyViewTitleVariants = [t("Not signed in.")]
            list.updateSections([])
        case let .rooms(rows, session):
            list.emptyViewTitleVariants = [t("No conversations yet.")]
            let items = rows.map { row in
                CPMessageListItem(conversationIdentifier: row.roomId, text: row.name,
                                  leadingConfiguration: leading(row, image: nil),
                                  trailingConfiguration: CPMessageListItemTrailingConfiguration(trailingItem: .none, trailingImage: nil),
                                  detailText: row.detail, trailingText: row.when)
            }
            list.updateSections([CPListSection(items: items)])
            // With the rooms' pictures, as they come (from the cache, mostly).
            let size = CPMaximumMessageItemImageSize
            for (row, item) in zip(rows, items) {
                guard let mxc = row.avatar else { continue }
                Task { [weak self] in
                    guard let picture = await session.avatar(mxc, size: max(size.width, size.height)) else { return }
                    item.leadingConfiguration = self?.leading(row, image: picture) ?? item.leadingConfiguration
                }
            }
        }
    }

    /// What stands at the start of a row: a star for a favourite, the room's picture, and
    /// whether something waits in it (from which Siri knows to read it out).
    private func leading(_ row: CarPlay.Row, image: UIImage?) -> CPMessageListItemLeadingConfiguration {
        CPMessageListItemLeadingConfiguration(leadingItem: row.favourite ? .star : .none, leadingImage: image, unread: row.unread)
    }
}

/// What the car's list shows, worked out apart from CarPlay's own types, which can be made
/// only with Apple's leave: so that the tests can look at it (CarLab.swift).
@MainActor
enum CarPlay {
    /// The accounts signed in here, from the start of the app.
    private static weak var here: Account?

    static func met(_ account: Account) {
        here = account
    }

    /// One conversation of the list.
    struct Row: Equatable {
        let roomId: String
        let name: String
        /// How much waits to be read, as the room's row in the app counts it.
        let waiting: UInt64
        let markedUnread: Bool
        let favourite: Bool
        let avatar: String?
        /// When its latest message was written.
        let latest: UInt64?

        /// Whether something waits in it.
        var unread: Bool { waiting > 0 || markedUnread }
        /// Below its name: how much is unread. Never what anyone wrote.
        var detail: String? { waiting > 0 ? t("{unread} unread", ["unread": waiting]) : nil }
        /// At its end: when it was last written in.
        var when: String? { latest.map { recency($0) } }
    }

    enum Shown: Equatable {
        case starting
        case signedOut
        case rooms([Row], Session)

        static func == (one: Shown, other: Shown) -> Bool {
            switch (one, other) {
            case (.starting, .starting), (.signedOut, .signedOut): true
            case let (.rooms(a, x), .rooms(b, y)): a == b && x === y
            default: false
            }
        }
    }

    /// What the list is to show now: the conversations of the account on screen, at most `limit`.
    static func shown(limit: Int) -> Shown {
        switch here?.stage {
        case nil, .starting: return .starting
        case .signedOut: return .signedOut
        case let .signedIn(session):
            return .rooms(rows(session.rooms, limit: limit), session)
        }
    }

    /// The conversations to list: those the user is in (no invitations, which Android Auto
    /// passes over too; no spaces; not a room replaced by one the user is in), those with
    /// something unread first, then the rest, then those put aside as of low priority; each
    /// part in the order of the app's list (the latest written in first).
    static func rows(_ rooms: [RoomSummary], limit: Int) -> [Row] {
        let joined = rooms.filter { $0.membership == .joined }
        let ids = Set(joined.map(\.id))
        let listed = joined.filter { !$0.isSpace && !($0.replacedBy.map(ids.contains) ?? false) }
            .map { room in
                Row(roomId: room.id, name: room.name, waiting: Siri.waiting(in: room), markedUnread: room.markedUnread,
                    favourite: room.isFavourite, avatar: room.avatarUrl, latest: room.latest?.timestamp)
            }
        let lowPriority = Set(joined.filter(\.isLowPriority).map(\.id))
        let unread = listed.filter(\.unread)
        let rest = listed.filter { !$0.unread && !lowPriority.contains($0.roomId) }
        let aside = listed.filter { !$0.unread && lowPriority.contains($0.roomId) }
        return Array((unread + rest + aside).prefix(limit))
    }
}
