import Foundation
import ImageIO
import Observation
import UIKit

/// One signed-in device while it is on screen: its rooms and how the connection is doing.
@Observable @MainActor
final class Session {
    let client: Client
    let userId: String

    /// The rooms, most recently active first.
    private(set) var rooms: [RoomSummary] = []
    /// Whether the core has more rooms than these (`showMore`).
    private(set) var hasMore = false
    /// Whether the core has handed over its list of rooms yet: until then the list waits
    /// in placeholder rows (RoomList.swift), and is not said to be empty.
    private(set) var listed = false
    private(set) var sync: SyncState = .idle
    /// Whether the server's admin locked or suspended the account (Restricted.swift).
    private(set) var account: AccountState = .usable
    /// Whether the app is catching up with the server, once that has taken a moment
    /// (CatchingUp.swift).
    private(set) var catchingUp = false
    /// Whether this device is vouched for and the account has a recovery key; nil until the
    /// core has said.
    private(set) var security: Security?
    /// Whether this device has just signed in and is to be confirmed before its conversations
    /// show (DeviceCheckView.swift): until it is, or is gone on without. Not kept over a start of
    /// the app, whose conversations say what is left to confirm.
    var confirming = false
    /// The comparison of emoji that may be under way.
    private(set) var verification: Verification = .idle
    /// The person the verification under way is with; nil when it is with a device of this
    /// account. Only its first stages name the other side, so it is kept here until it ends.
    private(set) var party: Party?

    /// What is chosen about the room list: the space above it (RoomList.swift).
    let listState = ListState()

    /// Told when the server signs this device out.
    @ObservationIgnored var whenSignedOut: (() -> Void)?
    /// Told when the server ended the session but kept the device: the account is to sign in
    /// again as it (`Again`); nothing more is asked of the server with this session.
    @ObservationIgnored var whenSignInAgain: (() -> Void)?
    @ObservationIgnored private var roomList: RoomListSubscription?
    /// The rooms last noted for the extension for notifications (`noteRooms`).
    @ObservationIgnored private var noted: Set<String> = []
    /// The rooms where something waited for the user when the list last came (`noteDone`).
    @ObservationIgnored private var waiting: Set<String> = []
    /// Since when the core is catching up with what came while the app slept.
    @ObservationIgnored private var catchingUpSince: Date?
    @ObservationIgnored private var syncState: Subscription?
    @ObservationIgnored private var accountState: Subscription?
    @ObservationIgnored private var catchingUpHeard: Subscription?
    /// How often the core said whether it is catching up: what waits to say so is for the last.
    @ObservationIgnored private var catchingUpSaid = 0
    /// Whether the core says it is catching up, at once: for what waits until it has (Siri.swift).
    @ObservationIgnored private(set) var catchingUpNow = false
    @ObservationIgnored private var trust: [Subscription] = []
    /// Each room a conversation was opened for, by itself (`watch`): one for each, kept for as
    /// long as the session is.
    @ObservationIgnored private var watches: [String: RoomWatch] = [:]
    /// The rooms as last heard, for `watch` to read without being heard: called from a view's
    /// body, `rooms` would have the view evaluated again at every change of the list.
    @ObservationIgnored private var roomsUnheard: [RoomSummary] = []
    @ObservationIgnored private var moreUnheard = false
    @ObservationIgnored private var offPage = Set<String>()
    @ObservationIgnored private var watchedOffPage: RoomListSubscription?
    #if DEBUG
    /// What the core announces, for the tests that stand in for Apple (`Push.arrived`).
    @ObservationIgnored private var arrivals: Subscription?
    #endif
    @ObservationIgnored private let pictures = NSCache<NSString, UIImage>()
    /// The attachments' pictures on their way, by source: two views of one picture share
    /// one download (`picture(_:fresh:)`). How many downloads of each are on their way, the
    /// latest and those it took the place of; and the bytes of one that was tried again and
    /// came while one from before was still on its way.
    @ObservationIgnored private var picturesComing: [String: (attempt: UUID, coming: Task<Data?, Never>)] = [:]
    @ObservationIgnored private var picturesUnderWay: [String: Int] = [:]
    @ObservationIgnored private var picturesRetried: [String: Data] = [:]
    /// The SVG drawings being drawn, by where they are kept (`drawing(_:side:fresh:)`): two
    /// views of one share the drawing.
    @ObservationIgnored private var drawingsComing: [NSString: (attempt: UUID, coming: Task<UIImage?, Never>)] = [:]

    init(client: Client) {
        self.client = client
        userId = client.userId()
    }

    func start() {
        syncState = client.subscribeSyncState(listener: SyncStateHeard { [weak self] state in
            onMain {
                guard let self else { return }
                self.sync = state
                if state == .signedOut { self.whenSignedOut?() }
                if state == .signInAgain { self.whenSignInAgain?() }
            }
        })
        catchingUpHeard = client.subscribeCatchingUp(listener: CatchingUpHeard { [weak self] now in
            onMain { self?.heard(catchingUp: now) }
        })
        // Locked or suspended by the server's admin. Nothing is signed out for it: a lock keeps
        // the session, and everything goes on once it is lifted.
        accountState = client.subscribeAccountState(listener: AccountStateHeard { [weak self] state in
            onMain { self?.account = state }
        })
        roomList = client.subscribeRooms(listener: RoomListHeard { [weak self] list in
            onMain {
                guard let self, self.roomList != nil else { return }
                self.rooms = list.rooms
                self.hasMore = list.hasMore
                self.listed = true
                self.noteRooms(list.rooms)
                self.noteDone(list)
                self.tellWatches(list)
            }
        })
        client.setScansCodes(can: canScanCodes())
        trust = [
            client.subscribeSecurity(listener: SecurityHeard { [weak self] security in
                onMain { self?.security = security }
            }),
            client.subscribeVerification(listener: VerificationHeard { [weak self] verification in
                onMain { self?.heard(verification) }
            }),
        ]
        #if DEBUG
        if Push.announcesArrivals {
            let userId = userId
            arrivals = client.subscribeAnnouncements(listener: AnnouncementHeard { announcement in
                onMain { Push.shared.arrived(announcement, for: userId) }
            })
        }
        #endif
        let client = client
        Task { await client.startSync() }
    }

    /// Catching up is said once it has gone on for a second; caught up, at once.
    private func heard(catchingUp now: Bool) {
        catchingUpSaid += 1
        catchingUpNow = now
        guard now else {
            catchingUp = false
            if let since = catchingUpSince { doneWhileAway(before: since) }
            catchingUpSince = nil
            return
        }
        catchingUpSince = catchingUpSince ?? .now
        let said = catchingUpSaid
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            guard let self, self.catchingUpSaid == said else { return }
            self.catchingUp = true
        }
    }

    private func heard(_ verification: Verification) {
        switch verification {
        case let .requested(userId, userName, isSelf, _, _), let .waiting(userId, userName, isSelf):
            party = isSelf ? nil : Party(userId: userId, name: userName ?? localpart(userId))
        case .idle:
            party = nil
        default:
            break
        }
        self.verification = verification
    }

    func stop() {
        listState.stopFiltering()
        watchedOffPage?.cancel()
        watchedOffPage = nil
        offPage = []
        roomList?.cancel()
        syncState?.cancel()
        catchingUpHeard?.cancel()
        catchingUpHeard = nil
        accountState?.cancel()
        accountState = nil
        catchingUp = false
        catchingUpNow = false
        trust.forEach { $0.cancel() }
        trust = []
        #if DEBUG
        arrivals?.cancel()
        arrivals = nil
        #endif
        roomList = nil
        syncState = nil
        let client = client
        Task { await client.stopSync() }
    }

    /// Whether something waits in a room for the user: something unread, or an invitation for
    /// its answer.
    private static func waits(_ room: RoomSummary) -> Bool {
        room.membership == .invited || room.unreadMessages > 0 || room.unreadNotifications > 0 || room.unreadMentions > 0
    }

    /// Where something waited and nothing does any more, it was read or answered, here or on
    /// another device: what was announced of it goes, as on Android. A room gone from the
    /// whole list was declined, withdrawn or left.
    private func noteDone(_ list: RoomList) {
        guard roomList != nil else { return }
        let now = Set(list.rooms.filter(Self.waits).map(\.id))
        let there = Set(list.rooms.map(\.id))
        let done = waiting.subtracting(now).filter { there.contains($0) || !list.hasMore }
        waiting = waiting.subtracting(done).union(now)
        // (Not where it was read in the conversation on screen here, as it came: a call missed
        // there is only then being said, and stands until the room is opened again.)
        let here = UIApplication.shared.applicationState == .active
        for roomId in done where !(here && Push.shared.onScreen(roomId, of: userId)) {
            CallNotifications.answered(roomId, account: userId)
        }
        // (By now: what iOS shows a moment later is news.)
        Push.shared.done(with: done, of: userId, before: .now)
    }

    /// Caught up after a while away: what was announced meanwhile, before `then`, in a room
    /// where nothing waits was read or answered on another device, and goes. (What was
    /// announced later may be news the list does not have yet.)
    private func doneWhileAway(before then: Date) {
        Task { [weak self] in
            guard let client = self?.client, await client.caughtUp() else { return }
            await self?.takeDoneAway(before: then)
        }
    }

    /// Something was read on another device while the app is out of sight, and iOS woke it to
    /// hear what (`Push.readElsewhere`): what was announced there goes. Half a minute is all
    /// iOS gives for it, and the core pauses in that too: a server that takes longer to answer
    /// is heard the next time.
    func readElsewhere() async {
        let since = Date()
        let client = client
        let (answers, answer) = AsyncStream.makeStream(of: Bool.self)
        Task { answer.yield(await client.caughtUp()) }
        Task {
            try? await Task.sleep(for: .seconds(15))
            answer.yield(false)
        }
        guard await answers.first(where: { _ in true }) == true else { return }
        await takeDoneAway(before: since)
    }

    /// Takes away what was announced before `then` in the rooms where nothing waits any more,
    /// once the list has them as they are now.
    private func takeDoneAway(before then: Date) async {
        // (The list hears of it a moment after the core has caught up.)
        try? await Task.sleep(for: .seconds(1))
        guard roomList != nil else { return }
        await Push.shared.done(with: Set(roomsUnheard.filter { !Self.waits($0) }.map(\.id)), of: userId, before: then)?.value
    }

    /// Notes which rooms this account is in, where the extension for notifications looks to
    /// guess whose a notification is (`AccountsHere.owners`): whenever that changes, but not
    /// once the session has stopped.
    /// And tells Siri their names (Siri.swift), which it then hears.
    private func noteRooms(_ rooms: [RoomSummary]) {
        guard roomList != nil else { return }
        Siri.learn(rooms, of: userId)
        let ids = Set(rooms.map(\.id))
        guard ids != noted else { return }
        noted = ids
        AccountsHere.keepRooms(ids, of: userId)
    }

    /// The room `roomId` by itself, as its conversation reads it: what changes of it is told
    /// there, and nothing of the other rooms (`RoomWatch`).
    func watch(_ roomId: String) -> RoomWatch {
        if let kept = watches[roomId] { return kept }
        let made = RoomWatch(roomId)
        let visible = roomsUnheard.first { $0.id == roomId }
        made.heard(visible)
        watches[roomId] = made
        if visible == nil && moreUnheard { followOffPage(offPage.union([roomId])) }
        return made
    }

    /// Tells each room watched how the list has it now; one that is not in it, that it is not.
    private func tellWatches(_ list: RoomList) {
        roomsUnheard = list.rooms
        moreUnheard = list.hasMore
        guard !watches.isEmpty else { return }
        var told = Set<String>()
        for room in list.rooms where !told.contains(room.id) {
            guard let watch = watches[room.id] else { continue }
            told.insert(room.id)
            watch.heard(room)
        }
        let missing = Set(watches.keys).subtracting(told)
        followOffPage(list.hasMore ? missing : [])
        if !list.hasMore {
            for id in missing { watches[id]?.heard(nil) }
        }
    }

    /// A filtered list can open an older room outside the base subscription's first page.
    /// Follow those open rooms together so their titles and membership also update live.
    private func followOffPage(_ ids: Set<String>) {
        guard ids != offPage else { return }
        watchedOffPage?.cancel()
        watchedOffPage = nil
        offPage = ids
        guard !ids.isEmpty else { return }
        watchedOffPage = client.subscribeFilteredRooms(filters: [], roomIds: ids.sorted(), query: "",
                                                        listener: RoomListHeard { [weak self] list in
            onMain {
                guard let self, self.offPage == ids else { return }
                let rooms = Dictionary(uniqueKeysWithValues: list.rooms.map { ($0.id, $0) })
                for id in ids where rooms[id] != nil || !list.hasMore { self.watches[id]?.heard(rooms[id]) }
                if list.hasMore { self.watchedOffPage?.showMore() }
            }
        })
    }

    func showMore() { roomList?.showMore() }

    /// A room's or person's picture, `size` points square, from the cache or the server.
    func avatar(_ mxc: String, size: CGFloat) async -> UIImage? {
        let pixels = UInt32(size * UIScreen.main.scale)
        let key = "\(mxc)@\(pixels)" as NSString
        if let kept = pictures.object(forKey: key) { return kept }
        guard let data = try? await client.avatar(mxcUri: mxc, size: pixels),
              let image = UIImage(data: data) else { return nil }
        pictures.setObject(image, forKey: key)
        return image
    }

    /// A message's file, fetched (and decrypted) and kept among the passing ones under its
    /// name, to be looked at. What was looked at is cleared away once it has been (`letGo`),
    /// and whatever is left there (a run stopped while a file was open) at the next start of
    /// the app (`clearFetched`): iOS does not empty the app's temporary folder while it is
    /// used, and these are the files as they were decrypted.
    func file(_ source: String, named name: String) async -> URL? {
        guard let data = try? await client.media(source: source) else { return nil }
        let folder = Self.fetched.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let safe = name.replacingOccurrences(of: "/", with: "_")
        let file = folder.appending(path: safe.isEmpty ? "file" : safe)
        return (try? data.write(to: file)) != nil ? file : nil
    }

    /// Where the files fetched to be looked at are kept, each in a folder of its own.
    nonisolated static let fetched = FileManager.default.temporaryDirectory.appending(path: "media", directoryHint: .isDirectory)

    /// Clears away a file fetched to be looked at, once it has been.
    nonisolated static func letGo(_ file: URL) {
        let folder = file.deletingLastPathComponent()
        guard folder.deletingLastPathComponent().standardizedFileURL.path == fetched.standardizedFileURL.path else { return }
        try? FileManager.default.removeItem(at: folder)
    }

    /// Clears away every file fetched to be looked at: when the app starts, and when no
    /// account is left.
    nonisolated static func clearFetched() {
        try? FileManager.default.removeItem(at: fetched)
    }

    /// An attachment's picture (or its thumbnail), by the handle the timeline gave; nil where
    /// it could not be fetched or is no picture. Whoever asks while it is on its way waits for
    /// the same download. `fresh` is the user's "Try again": the core fetches it anew, past
    /// what it keeps (which may be bytes that came but are no picture), and keeps what comes
    /// instead. That takes the place of what is still on its way, whose answer is then kept
    /// nowhere here, so that one that comes late cannot undo the retry on screen. As on the
    /// web (media.ts, `usePictureMedia`) and Android (Pictures.kt).
    ///
    /// (The core keeps what a late download brings all the same, in the place of what the
    /// retry brought: on Android the download that was given up on is stopped, and on the web
    /// the core leaves it out, but a call of the core cannot be stopped from Swift. Where it
    /// brought something else, the picture is fetched anew once more, so that it is what is
    /// kept, and shown after a new start.)
    func picture(_ source: String, fresh: Bool = false) async -> UIImage? {
        let key = source as NSString
        if fresh {
            pictures.removeObject(forKey: key)
        } else {
            if let kept = pictures.object(forKey: key) { return kept }
            if let under = picturesComing[source] { return await under.coming.value.flatMap(UIImage.init(data:)) }
        }
        let attempt = UUID()
        let coming = Task { [client] in try? await client.media(source: source, fresh: fresh) }
        picturesComing[source] = (attempt, coming)
        picturesUnderWay[source, default: 0] += 1
        let bytes = await coming.value
        let others = (picturesUnderWay[source] ?? 1) - 1
        let retried = picturesRetried[source]
        picturesUnderWay[source] = others > 0 ? others : nil
        if others == 0 { picturesRetried[source] = nil }
        let image = bytes.flatMap(UIImage.init(data:))
        if picturesComing[source]?.attempt == attempt {
            picturesComing[source] = nil
            if let image {
                pictures.setObject(image, forKey: key)
                if fresh, others > 0 { picturesRetried[source] = bytes }
            }
        } else if let bytes, let retried, bytes != retried {
            _ = try? await client.media(source: source, fresh: true)
        }
        return image
    }

    /// An attachment's picture, if it is at hand without asking the core.
    func pictureAtHand(_ source: String) -> UIImage? {
        pictures.object(forKey: source as NSString)
    }

    /// An SVG drawing's file, fetched (and decrypted) and drawn as a picture `side` pixels on
    /// its longer side (Svg.swift), kept apart by that side; nil where it could not be fetched
    /// or drawn. One that came but could not be drawn as large as the conversation shows it is
    /// a file from then on (`Undrawn`), so that a drawing that does not draw is not tried over
    /// and over. `fresh` is the user's "Try again", as for a picture.
    func drawing(_ source: String, side: Int, fresh: Bool = false) async -> UIImage? {
        let key = Self.drawn(source, side)
        if !fresh {
            if let kept = pictures.object(forKey: key) { return kept }
            if let under = drawingsComing[key] { return await under.coming.value }
        }
        let attempt = UUID()
        let coming = Task { [client] () -> UIImage? in
            guard let bytes = try? await client.media(source: source, fresh: fresh) else { return nil }
            switch await Svg.picture(bytes, side: side) {
            case let .drawn(drawn): return UIImage(cgImage: drawn)
            // (Not where the app went out of sight meanwhile, which WebKit does not draw for.)
            case .not where side == Svg.smallSide && UIApplication.shared.applicationState == .active: Undrawn.shared.add(source)
            case .not, .noStart: break
            }
            return nil
        }
        drawingsComing[key] = (attempt, coming)
        let drawn = await coming.value
        if drawingsComing[key]?.attempt == attempt {
            drawingsComing[key] = nil
            if let drawn { pictures.setObject(drawn, forKey: key) }
        }
        return drawn
    }

    /// An SVG drawing drawn `side` pixels on its longer side, if it is at hand.
    func drawingAtHand(_ source: String, side: Int) -> UIImage? {
        pictures.object(forKey: Self.drawn(source, side))
    }

    /// Where an SVG drawing drawn `side` pixels on its longer side is kept.
    private static func drawn(_ source: String, _ side: Int) -> NSString { "svg \(side) \(source)" as NSString }

    /// A picture decoded no larger than `pixels` across, however large it is: for an emoji of
    /// someone's own, drawn a few dozen points high, whose picture could be of millions of
    /// pixels (decoded whole, it took that much memory; the security sweep of December 2026).
    func picture(_ source: String, atMost pixels: Int) async -> UIImage? {
        let key = "\(source)@\(pixels)" as NSString
        if let kept = pictures.object(forKey: key) { return kept }
        guard let data = try? await client.media(source: source),
              let image = await Task.detached(operation: { smallPicture(data, atMost: pixels) }).value else { return nil }
        pictures.setObject(image, forKey: key)
        return image
    }
}

/// `data`'s picture, decoded at most `pixels` across (ImageIO's thumbnail: the whole is never
/// decoded).
func smallPicture(_ data: Data, atMost pixels: Int) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceThumbnailMaxPixelSize: max(pixels, 1),
    ]
    guard let small = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
    return UIImage(cgImage: small)
}

extension RoomSummary: Identifiable {}

/// One room as its conversation reads it (`Session.watch`): told again only when what the
/// conversation shows of the room changes. Read from `Session.rooms`, every change of the list
/// had the open conversation's page and its rows evaluated again, 13 to 16 ms of SwiftUI's on
/// the main thread each, a few times a second in a busy account; and most of those changes are
/// of other rooms, or of what only the list shows: the latest message, how much is unread.
@Observable @MainActor
final class RoomWatch {
    let id: String
    /// The room as the list has it, but for what changes with every message in it, which a
    /// conversation does not show: no latest message, and nothing unread (nil, 0 and false
    /// here; the list's own rows have them). Nil while the room is not among the rooms.
    private(set) var room: RoomSummary?
    /// When the latest message worth showing was said in it, in milliseconds since 1970
    /// (`RoomSummary.latest`); 0 for none.
    private(set) var latestAt: UInt64 = 0

    /// The row and the open invitation can both be on screen. Once a report has been
    /// accepted neither should send it again, even if the invitation could not be declined.
    enum InvitationReport: Equatable { case sending(UUID), sent, unconfirmed }
    var invitationReport: InvitationReport?
    var decliningWithReport: Bool { invitationReport != nil && invitationReport != .unconfirmed }

    init(_ id: String) { self.id = id }

    /// The room as the list has it now: told on where it changed.
    fileprivate func heard(_ summary: RoomSummary?) {
        if invitationReport != nil,
           summary?.membership != .invited || summary?.inviter?.userId != room?.inviter?.userId {
            invitationReport = nil
        }
        var steady = summary
        steady?.latest = nil
        steady?.unreadMessages = 0
        steady?.unreadNotifications = 0
        steady?.unreadMentions = 0
        steady?.markedUnread = false
        if steady != room { room = steady }
        let at = summary?.latest?.timestamp ?? 0
        if at != latestAt { latestAt = at }
    }
}

/// Someone this account is verifying with: another person, as against another device of its own.
struct Party: Equatable {
    let userId: String
    let name: String
}

/// What, if anything, the user should do about the safety of the account right now: words,
/// the button's, and the banner's drawing (an SF Symbol). As on Android (ui/Trust.kt). (An
/// identity replaced on another device asks something first: ReplacedView.swift.)
func advice(_ security: Security) -> (text: String, action: String, symbol: String)? {
    // (Not asked for what cannot be done: the one way that is left.)
    if security.device == .unverified && security.nothingConfirms {
        return (t("This account has no recovery key, and no other device that can confirm this one."), t("Start over"), "lock.shield")
    }
    if security.device == .unverified || (security.device == .verified && security.recovery == .incomplete) {
        return (t("Confirm it is you to read your message history on this device."), t("Verify"), "lock.shield")
    }
    if security.device == .verified && security.recovery == .disabled {
        return (t("If you lose this device now, your message history is lost with it."), t("Set up recovery"), "key")
    }
    return nil
}
