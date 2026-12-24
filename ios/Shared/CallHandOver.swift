import CryptoKit
import Foundation

/// What the extension for notifications and the app agree on about a ring that is handed to
/// iOS's own call screen (CallKit).
///
/// The push for a ring says no more than any other (an event in a room), so that it is a ring
/// is known only on the device, once the extension has read it. For that iOS has a way from the
/// extension into the app: `CXProvider.reportNewIncomingVoIPPushPayload`, for an extension with
/// Apple's leave to show nothing for a push (NotificationFilter.swift). iOS starts or wakes the
/// app with what the extension gave it, as if a call's own push had come (PushKit), and the app
/// tells CallKit of the call (ios/Smaltino/SystemCalls.swift). The extension then hands over
/// nothing to show.
///
/// The app has to tell CallKit of a call for every such push, at once: iOS ends an app that does
/// not, and after a few times wakes it no more. So everything it needs for that is in what is
/// handed over (`Handed`), and nothing has to be looked up.
///
/// Where the ring is not handed over, it is a notification, as before there was a call screen
/// (NotificationService.swift, `watched`).
enum CallHandOver {
    /// A ring, as it is handed over.
    struct Handed: Equatable {
        let roomId: String
        /// The event that rang.
        let eventId: String
        /// Whose it is, by Matrix ID.
        let account: String
        /// Who is calling, for the call screen: as much as a notification may say
        /// (`NotificationShows`).
        let who: String
        /// The same in a sentence, for a notification in the call screen's place.
        let words: String
        /// When the ring is over by itself.
        let until: Date

        /// The call it is on the call screen: always the same for one ring, however often it is
        /// told of.
        var id: UUID { CallHandOver.id(of: eventId) }
    }

    /// Whether this device may have the call screen. Not in China: CallKit may not be used in
    /// apps offered there, so not where the device's region is China (mainland; Hong Kong and
    /// Macao are regions of their own). Rings are notifications there.
    static func allowed(in region: String?) -> Bool { region != "CN" }

    /// Whether rings can go to the call screen on this device: not in China (`allowed`), not in
    /// a simulator, whose iOS has no call screen (the tests have a stand-in for it), and not on
    /// a Mac that runs the iPad's app.
    static var here: Bool {
        guard allowed(in: Locale.current.region?.identifier) else { return false }
        #if targetEnvironment(simulator)
        return false
        #else
        #if DEBUG
        if off { return false }
        #endif
        return !ProcessInfo.processInfo.isiOSAppOnMac
        #endif
    }

    // MARK: what is handed over

    /// `ring` as `account`'s, in words that say as much as `shows` lets a notification say; in
    /// what a push may carry (strings and numbers).
    static func payload(_ ring: Ring, as account: String, shows: NotificationShows = .chosen) -> [AnyHashable: Any] {
        [
            "room_id": ring.roomId, "event_id": ring.eventId, "account": account,
            "who": who(ring, shows: shows), "words": ringNotificationWording(ring, shows: shows),
            "until": NSNumber(value: ring.until),
        ]
    }

    /// The ring in what a push carried; nil where it is none of the extension's.
    static func ring(in payload: [AnyHashable: Any]) -> Handed? {
        guard let roomId = payload["room_id"] as? String, let eventId = payload["event_id"] as? String,
              let account = payload["account"] as? String, let until = payload["until"] as? NSNumber else { return nil }
        let who = payload["who"] as? String ?? t("Incoming call")
        return Handed(roomId: roomId, eventId: eventId, account: account, who: who,
                      words: payload["words"] as? String ?? who, until: Date(timeIntervalSince1970: until.doubleValue / 1000))
    }

    /// Who is calling, and where if that is not said by who; or only that someone is.
    static func who(_ ring: Ring, shows: NotificationShows = .chosen) -> String {
        if shows == .nothing { return t("Incoming call") }
        let name = ring.caller.displayName ?? localpart(ring.caller.userId)
        let room = ring.roomName
        return room.isEmpty || room == name ? name : t("{who} in {room}", ["who": name, "room": room])
    }

    /// The UUID a ring goes by on the call screen, made from its event's ID.
    static func id(of eventId: String) -> UUID {
        var bytes = Array(SHA256.hash(data: Data("ring \(eventId)".utf8)).prefix(16))
        // (As a UUID made from a name has it: version 8, the one for any way of one's own.)
        bytes[6] = bytes[6] & 0x0F | 0x80
        bytes[8] = bytes[8] & 0x3F | 0x80
        return bytes.withUnsafeBytes { UUID(uuid: $0.loadUnaligned(as: uuid_t.self)) }
    }

    // MARK: whether the app rings itself

    private static let ringsItselfKey = "app-rings-itself"
    private static var kept: UserDefaults { AppGroup.defaults ?? .standard }

    /// Whether the app is in front, where it rings itself (Ringing.swift), or in a call, during
    /// which another ring is a notification: then nothing is handed over. Written by the app
    /// whenever it changes, and at every start; an app that broke down in front has its rings
    /// as notifications until it is started again.
    static var appRingsItself: Bool {
        get { kept.bool(forKey: ringsItselfKey) }
        set { kept.set(newValue, forKey: ringsItselfKey) }
    }

    #if DEBUG
    private static let offKey = "call-screen-off"

    /// For the tests on a device that look at a ring's notification: the app started with
    /// `--no-call-screen`, until it is started from nothing without it.
    static var off: Bool {
        get { kept.bool(forKey: offKey) }
        set { kept.set(newValue, forKey: offKey) }
    }
    #endif
}
