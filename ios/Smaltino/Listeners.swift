import Foundation

// The core tells of changes through objects that the app hands it: one small class for
// each kind of listener, which passes what it hears on to a closure. The closures are
// called on the core's threads; they hand their work to the main thread (`onMain`).

final class SessionHeard: SessionListener, @unchecked Sendable {
    private let heard: @Sendable (String) -> Void
    init(_ heard: @escaping @Sendable (String) -> Void) { self.heard = heard }
    func onChange(session: String) { heard(session) }
}

final class SyncStateHeard: SyncStateListener, @unchecked Sendable {
    private let heard: @Sendable (SyncState) -> Void
    init(_ heard: @escaping @Sendable (SyncState) -> Void) { self.heard = heard }
    func onChange(state: SyncState) { heard(state) }
}

final class RoomListHeard: RoomListListener, @unchecked Sendable {
    private let heard: @Sendable (RoomList) -> Void
    init(_ heard: @escaping @Sendable (RoomList) -> Void) { self.heard = heard }
    func onUpdate(list: RoomList) { heard(list) }
}

final class OwnListsHeard: OwnListsListener, @unchecked Sendable {
    private let heard: @Sendable ([OwnList]) -> Void
    init(_ heard: @escaping @Sendable ([OwnList]) -> Void) { self.heard = heard }
    func onChange(lists: [OwnList]) { heard(lists) }
}

#if DEBUG
/// For the tests that stand in for Apple: what the core announces (`Push.arrived`).
final class AnnouncementHeard: AnnouncementListener, @unchecked Sendable {
    private let heard: @Sendable (Announcement) -> Void
    init(_ heard: @escaping @Sendable (Announcement) -> Void) { self.heard = heard }
    func onAnnouncement(announcement: Announcement) { heard(announcement) }
}
#endif

/// What changed in an open room's timeline (TimelineChanges.swift), not all of it every time.
final class TimelineChangesHeard: TimelineChangeListener, @unchecked Sendable {
    private let heard: @Sendable ([TimelineChange]) -> Void
    init(_ heard: @escaping @Sendable ([TimelineChange]) -> Void) { self.heard = heard }
    func onChanges(changes: [TimelineChange]) { heard(changes) }
}

final class SecurityHeard: SecurityListener, @unchecked Sendable {
    private let heard: @Sendable (Security) -> Void
    init(_ heard: @escaping @Sendable (Security) -> Void) { self.heard = heard }
    func onChange(security: Security) { heard(security) }
}

final class VerificationHeard: VerificationListener, @unchecked Sendable {
    private let heard: @Sendable (Verification) -> Void
    init(_ heard: @escaping @Sendable (Verification) -> Void) { self.heard = heard }
    func onChange(verification: Verification) { heard(verification) }
}

final class RoomSettingsHeard: RoomSettingsListener, @unchecked Sendable {
    private let heard: @Sendable (RoomSettings) -> Void
    init(_ heard: @escaping @Sendable (RoomSettings) -> Void) { self.heard = heard }
    func onUpdate(settings: RoomSettings) { heard(settings) }
}

final class RoomDetailsHeard: RoomDetailsListener, @unchecked Sendable {
    private let heard: @Sendable (RoomDetails) -> Void
    init(_ heard: @escaping @Sendable (RoomDetails) -> Void) { self.heard = heard }
    func onUpdate(details: RoomDetails) { heard(details) }
}

final class PostingHeard: PostingListener, @unchecked Sendable {
    private let heard: @Sendable (Posting) -> Void
    init(_ heard: @escaping @Sendable (Posting) -> Void) { self.heard = heard }
    func onUpdate(posting: Posting) { heard(posting) }
}

final class TypingHeard: TypingListener, @unchecked Sendable {
    private let heard: @Sendable ([Person]) -> Void
    init(_ heard: @escaping @Sendable ([Person]) -> Void) { self.heard = heard }
    func onUpdate(people: [Person]) { heard(people) }
}
