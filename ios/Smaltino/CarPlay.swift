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
/// A scene of its own beside the device's windows, which CarPlay connects only for an app with
/// Apple's leave for it (the entitlement `com.apple.developer.carplay-communication`); its icon
/// is on the car's home screen as soon as the app has that leave. The scene and this, its
/// delegate, are declared in the app's Info.plist (Smaltino-Info.plist), as Apple has it. Given
/// by the app's delegate instead (application(_:configurationForConnecting:options:)), it was
/// taken by SwiftUI, whose delegate the app's is, and the car's scene was configured with no
/// delegate at all; CarPlay found none to hand its screen to and stopped the app as it opened
/// in a car ("does not implement CarPlay template application lifecycle methods", 12 December
/// 2026). Should anything come between again, the car's scene is given one as it connects
/// (`watchForTheCar`). CarTests checks all of this as far as it can be without a car: the
/// declaration as UIKit and SwiftUI read it, that this answers what CarPlay calls, and the
/// list and its items as made here.
///
/// The app may be started for the car alone: the accounts come back as at any start
/// (SmaltinoApp.swift), and the list follows the account on screen. While the car shows the
/// app, the app counts as on screen, and the core goes on syncing.
final class CarPlayScene: UIResponder, CPTemplateApplicationSceneDelegate {
    private(set) var list: CPListTemplate?
    private var watching: Task<Void, Never>?
    /// What the list shows now.
    private var shown: CarPlay.Shown?
    private var wasBackgrounded = false

    private static var current: CarPlay.Shown {
        CarPlay.shown(limit: CPListTemplate.maximumItemCount)
    }

    /// The car's screen, connected: the list, filled from now on. (The selectors CarPlay calls,
    /// spelled out, so that no renaming in Swift can take them from it.)
    @objc(templateApplicationScene:didConnectInterfaceController:)
    func templateApplicationScene(_ scene: CPTemplateApplicationScene,
                                  didConnect interfaceController: CPInterfaceController) {
        watching?.cancel()
        connect { [weak interfaceController] list, done in
            interfaceController?.setRootTemplate(list, animated: false, completion: done)
        }
        watching = Task { [weak self] in
            // The list is drawn anew when what it shows changes; looked at every second.
            while !Task.isCancelled {
                self?.draw(Self.current)
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    // The test can stand in for the display, which needs a car to connect.
    typealias Display = (CPListTemplate, @escaping (Bool, Error?) -> Void) -> Void
    private var display: Display?

    func connect(_ display: @escaping Display) {
        self.display = display
        wasBackgrounded = false
        present()
    }

    // CarPlay can keep a scrolled list where it was, even after an unread conversation
    // has moved to the top. Start fresh on a real return. At that moment the badge may
    // already be on the icon while the account still has to sync. Keep the same list
    // for those updates and through brief interruptions such as Siri.
    func sceneDidEnterBackground(_ scene: UIScene) {
        wasBackgrounded = true
    }

    func sceneWillEnterForeground(_ scene: UIScene) {
        guard wasBackgrounded else { return }
        wasBackgrounded = false
        present()
    }

    private func present() {
        guard let display else { return }
        let previous = list
        let fresh = Self.newList()
        list = fresh
        shown = nil
        draw(Self.current)
        // A completion keeps a failure from becoming an exception. If a replacement
        // fails, keep updating the previous list while it remains on screen.
        display(fresh) { [weak self] installed, error in
            guard !installed else { return }
            if let error { NSLog("smaltino: CarPlay did not show the list: \(error.localizedDescription)") }
            guard let self, self.list === fresh else { return }
            self.list = previous
            self.shown = nil
        }
    }

    @objc(templateApplicationScene:didDisconnectInterfaceController:)
    func templateApplicationScene(_ scene: CPTemplateApplicationScene,
                                  didDisconnectInterfaceController interfaceController: CPInterfaceController) {
        watching?.cancel()
        watching = nil
        display = nil
        wasBackgrounded = false
        list = nil
        shown = nil
    }

    /// From the app's start (AppDelegate), before any scene connects: should a scene of the
    /// car's come with another delegate than this, or none (as it did when SwiftUI was handed
    /// this by the app's delegate), it gets one of these, on the notice on which CarPlay hands
    /// over its screen too. Ours is listened for from the start, CarPlay's from when it makes
    /// the scene: told in that order, as is usual, though not promised. CarPlay stops the app
    /// where its scene's delegate does not answer it.
    static func watchForTheCar() {
        // (No queue: at once, as the notice is posted, on the main thread.)
        _ = NotificationCenter.default.addObserver(forName: UIScene.willConnectNotification, object: nil,
                                                   queue: nil) { notice in
            MainActor.assumeIsolated {
                guard let car = notice.object as? CPTemplateApplicationScene, !(car.delegate is CarPlayScene) else { return }
                NSLog("smaltino: the car's scene came with \(car.delegate.map { String(describing: type(of: $0)) } ?? "no delegate"); given its own")
                car.delegate = CarPlayScene()
            }
        }
    }

    /// An empty list, ready to fill before showing it.
    static func newList() -> CPListTemplate {
        CPListTemplate(title: t("Conversations"), sections: [])
    }

    func draw(_ now: CarPlay.Shown) {
        guard let list else { return }
        guard now != shown else { return }
        shown = now
        let made = Self.fill(list, with: now)
        // With the rooms' pictures, as they come (from the cache, mostly).
        guard case let .rooms(_, session) = now else { return }
        let size = CPMaximumMessageItemImageSize
        for (row, item) in made {
            guard let mxc = row.avatar else { continue }
            Task {
                guard let picture = await session.avatar(mxc, size: max(size.width, size.height)) else { return }
                item.leadingConfiguration = Self.leading(row, image: picture)
            }
        }
    }

    /// Fills `list` with what is to be shown: the conversations, as CarPlay's items for an app
    /// people write each other in, or what is said where there are none (no section at all
    /// then, so that the car shows it). Gives each row with its item.
    @discardableResult
    static func fill(_ list: CPListTemplate, with shown: CarPlay.Shown) -> [(CarPlay.Row, CPMessageListItem)] {
        switch shown {
        case .starting:
            list.emptyViewTitleVariants = [t("Loading your conversations…")]
            list.updateSections([])
            return []
        case .signedOut:
            list.emptyViewTitleVariants = [t("Not signed in.")]
            list.updateSections([])
            return []
        case let .rooms(rows, _):
            list.emptyViewTitleVariants = [t("No conversations yet.")]
            let items = rows.map { row in
                CPMessageListItem(conversationIdentifier: row.roomId, text: row.name,
                                  leadingConfiguration: leading(row, image: nil), trailingConfiguration: nil,
                                  detailText: row.detail, trailingText: row.when)
            }
            list.updateSections(items.isEmpty ? [] : [CPListSection(items: items)])
            return Array(zip(rows, items))
        }
    }

    /// What stands at the start of a row: a star for a favourite, the room's picture, and
    /// whether something waits in it (from which Siri knows to read it out).
    private static func leading(_ row: CarPlay.Row, image: UIImage?) -> CPMessageListItemLeadingConfiguration {
        CPMessageListItemLeadingConfiguration(leadingItem: row.favourite ? .star : .none, leadingImage: image, unread: row.unread)
    }
}

/// What the car's list shows, worked out apart from CarPlay's own types, so that the tests can
/// look at it as well as at the list made of it (CarLab.swift).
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
