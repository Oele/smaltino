import Foundation
import Observation
import UIKit

/// Where the app is: finding out, waiting for a sign-in, or signed in.
enum Stage {
    case starting
    /// The sign-in form, with something to tell the user on it. With `again`, the form signs
    /// in again as that account's device (`Again`); with `unread`, it is for an account whose
    /// kept session could not be brought back (`Unread`).
    case signedOut(notice: String?, again: Again? = nil, unread: Unread? = nil)
    case signedIn(Session)
}

/// An account whose kept session could not be brought back: its store could not be opened
/// just then, say. What was kept stays as it is, never let go of for that, and is read again
/// at the next start of the app, or when the user asks (`Account.readAgain`). `lost`: it
/// never can be: the store it was made with is gone (the core's StoreGone), or what was kept
/// is no session. The user signs in again, which takes its place, or lets it go
/// (`Account.forgetWaiting`). `server`: where its server is, as what was kept says, if it
/// does. As on Android (`Unread`, Account.kt).
struct Unread: Equatable {
    let userId: String
    let server: String
    let lost: Bool
}

/// An account whose server ended its sign-in but kept its device (a "soft logout": the core's
/// `SyncState.signInAgain`). What brings it back and its store are kept until the user signs
/// in again as that device, at `server`, which keeps its keys and what it holds; or signs out
/// of it here. `oauth`: it signed in at the server's own page, and signs in again there.
struct Again: Equatable {
    let userId: String
    let deviceId: String
    let server: String
    let oauth: Bool

    /// Only lock the form to the device and server of this keychain account.
    init?(session: String, for userId: String) {
        guard let data = session.data(using: .utf8),
              let said = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              said["user_id"] as? String == userId,
              let deviceId = said["device_id"] as? String, !deviceId.isEmpty,
              let server = said["homeserver"] as? String,
              let url = URL(string: server), url.scheme == "https" || url.scheme == "http",
              let host = url.host, !host.isEmpty else { return nil }
        self.userId = userId
        self.deviceId = deviceId
        self.server = server
        oauth = said["oauth_client"] is String
    }
}

/// The accounts this app is signed in to, kept across restarts in the keychain (`Kept`),
/// each beside a folder of its own in which the core keeps that device's keys and cache.
/// All of them stay signed in, and the homeserver of each wakes this device for it
/// (Push.swift); one is on screen at a time. As on Android (Account.kt), but for what iOS
/// asks: an account that is not on screen lets go of its stores, as the one on screen does
/// when the app leaves the screen (Background.swift), since iOS ends an app that sleeps
/// with a database open in the folder it shares with its extension. It is brought back as
/// it was when it is shown again. What both the app and the extension need to know of the
/// accounts (their order, the one on screen, their rooms) is in `AccountsHere`.
@Observable @MainActor
final class Account {
    private(set) var stage: Stage = .starting
    /// The accounts signed in here, by Matrix ID, in the order they signed in.
    private(set) var accounts: [String] = []
    /// The account that was on screen when the sign-in form was opened to add another: the
    /// way back to it. It goes on as it was meanwhile.
    private(set) var adding: String?
    /// The account being brought on screen, while it is.
    private(set) var switching: String?
    /// The names of the accounts as their servers last gave them, for the list of them.
    private(set) var names: [String: String] = [:]

    /// The server that was signed in to last, to fill in on the form.
    var lastServer: String { UserDefaults.standard.string(forKey: "lastServer") ?? "" }

    /// The account on screen, if one is.
    var shown: String? {
        if case let .signedIn(session) = stage { return session.userId }
        return nil
    }

    /// Whether the accounts are still being brought back, at the start of the app.
    private var starting: Bool {
        if case .starting = stage { return true }
        return false
    }

    /// A sign-in at a server's own page that has begun, with the key of its store, and whether it
    /// is as a new device.
    @ObservationIgnored private var inBrowser: (begun: OAuthSignIn, storeKey: Data?, newDevice: Bool)?
    /// Each account brought back so far, by Matrix ID: one client for an account for as long
    /// as the app runs (two on one store would each take it for their own).
    @ObservationIgnored private var clients: [String: Client] = [:]
    /// Accounts being brought back, for whoever asks for one meanwhile.
    @ObservationIgnored private var opening: [String: Task<Client?, Never>] = [:]
    /// The accounts whose kept sessions were not brought back as their servers are on plain
    /// HTTP elsewhere than on the device, which a Release build does not take (the core's
    /// transport.rs): what was kept stays, and their form says why.
    @ObservationIgnored private var notSecure: Set<String> = []
    /// Each account that has been on screen: its rooms and the rest go on from where they
    /// were when it is shown again.
    @ObservationIgnored private var sessions: [String: Session] = [:]
    /// The accounts whose session has begun.
    @ObservationIgnored private var started: Set<String> = []
    /// The account whose stores are open and whose session runs: the one on screen, or the
    /// one the sign-in form was opened from to add another.
    @ObservationIgnored private var awake: String?
    /// What is being done with an account that is not on screen (`aside`), one thing after
    /// another: the last of it, to wait for.
    @ObservationIgnored private var asideWork: [String: Task<Void, Never>] = [:]
    /// The clients of accounts that are to sign in again, being put away (`setAside`), by
    /// Matrix ID: their stores closed for good (the core's `Client.putAway`), so that nothing
    /// of them writes there once the device opens its store anew to sign in again, in this
    /// process (one client on a store at a time: docs/ARCHITECTURE.md). Waited for by
    /// `putAwayFirst`. As on Android (`puttingAway`, Account.kt).
    @ObservationIgnored private var puttingAway: [String: Task<Void, Never>] = [:]
    /// What the app listens to while it waits for the keychain to open (`waitForTheKeychain`).
    @ObservationIgnored private var keychainWatch: [NSObjectProtocol] = []

    init() {
        // What the core says itself, in the language the app speaks: told before it says
        // anything, and again whenever another language is chosen.
        Language.heard = { useWords(words: $0) }
        // Every request of the core names the app (UserAgent): told before its first client.
        _ = UserAgent.value
        // What an earlier run fetched to be looked at and left (Session.file).
        Session.clearFetched()
        #if DEBUG
        // The tests start from nothing: no account, no store, no settings.
        if ProcessInfo.processInfo.arguments.contains("--forget-everything") {
            Keychain.forgetAll()
            AccountsHere.forgetAll()
            try? FileManager.default.removeItem(at: Self.stores)
            try? FileManager.default.removeItem(at: Self.ownStores)
            // (Asked of iOS itself: `AppGroup.folder` is nothing for a test that plays an
            // earlier build, and what a run before it left there is to go all the same.)
            if let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: AppGroup.group) {
                try? FileManager.default.removeItem(at: shared.appending(path: "stores", directoryHint: .isDirectory))
            }
            try? FileManager.default.removeItem(at: Self.movedFiles)
            LaidReady.forget()
            Drafts.forget()
            GivenBack.shared.forget()
            UserDefaults.standard.removePersistentDomain(forName: Bundle.main.bundleIdentifier ?? "")
            Language.forget()
            NotificationShows.forget()
            CallScreenLog.forget()
            NotificationSound.forget()
        }
        // And an update is played before anything is looked for: see `stores`, which moves them.
        if ProcessInfo.processInfo.arguments.contains("--files-moved") { _ = Self.stores }
        // For the tests, what a build from before there could be several accounts kept,
        // played at this start: the same sign-in, store and settings, and nothing of what
        // only this build notes of its accounts (their order, the one on screen, their rooms,
        // their names; the token told to the homeserver under the one name it had then).
        if ProcessInfo.processInfo.arguments.contains("--kept-by-one-account-build") {
            AccountsHere.forgetAll()
            UserDefaults.standard.removeObject(forKey: Self.namesKey)
            Push.keptAsOneAccountDid()
        }
        // For the tests, a start before the device was unlocked once after it started: the
        // keychain closed (`Keychain.closed`, and the lock's item: `--lock-keychain-closed`)
        // until the test opens it.
        let closing = ["--keychain-closed", "--lock-keychain-closed"]
        if ProcessInfo.processInfo.arguments.contains(where: closing.contains) { KeychainOpening.listen() }
        #endif
        // What an earlier build kept in the app's own places goes to the shared ones, before
        // anything is looked for: the stores (see `stores`), and what brings the account back.
        _ = Self.stores
        Keychain.moveToShared()
        // The rooms once chosen for the reading view, which is gone: forgotten.
        UserDefaults.standard.removeObject(forKey: "reading")
        #if DEBUG
        // For the tests (ChatTests): `--reading-as-before ROOM` leaves that room there, as the
        // builds that had the reading view kept it, for the next start to forget.
        let readingAsBefore = ProcessInfo.processInfo.arguments.firstIndex(of: "--reading-as-before")
        if let at = readingAsBefore, at + 1 < ProcessInfo.processInfo.arguments.count {
            UserDefaults.standard.set([ProcessInfo.processInfo.arguments[at + 1]], forKey: "reading")
        }
        // For the tests (WideTests): `--room-page N` has the room lists hold N rooms at first
        // and add N each time more are asked for, in place of two hundred, so that a test
        // reaches beyond the first page without making hundreds of rooms.
        let roomPage = ProcessInfo.processInfo.arguments.firstIndex(of: "--room-page")
        if let at = roomPage, at + 1 < ProcessInfo.processInfo.arguments.count,
           let rooms = UInt32(ProcessInfo.processInfo.arguments[at + 1]) {
            setRoomPage(rooms: rooms)
        }
        if ProcessInfo.processInfo.arguments.contains("--kept-token-ran-out") { KeptSessions.letTheTokensRunOut() }
        // For the tests, the store of every account kept here gone, as if its folder were
        // lost: what was kept can never be brought back (the core's StoreGone).
        if ProcessInfo.processInfo.arguments.contains("--kept-store-gone") {
            for (_, kept) in AccountsHere.all() {
                if let store = Self.store(of: kept) { try? FileManager.default.removeItem(at: store) }
            }
        }
        #endif
        // (A notification touched to start the app is opened once the accounts are back;
        // what is chosen on one is done as its account, once they are.)
        Push.shared.met(self)
        Background.shared.met(self)
        Siri.met(self)
        CarPlay.met(self)
        Task { await resume() }
    }

    /// The folder below which the core keeps each device's keys and cache, left out of
    /// backups (a store is no use on another device). It is in the folder the app shares
    /// with its extension for notifications (`AppGroup`), which is to read a message there
    /// with the keys of this device; where a build has no such folder, among the app's own
    /// files, as it was for every build before 2026-11-22.
    ///
    /// What such an earlier build left among the app's own files is moved to the shared
    /// folder here, the first time this is asked: before any store is opened (see `moved`).
    /// If that fails the stores stay where they were and are used there: a sign-in is not
    /// lost over it.
    ///
    /// Where either folder is changes: iOS gives the app another folder at every update, and
    /// moves its files there. So nothing that is kept may say where a store is, only what it
    /// is called: `resume` has the core look for it below this folder as it is now.
    static let stores: URL = {
        var url = ownStores
        if let there = AppGroup.stores, moved(from: ownStores, to: there) { url = there }
        #if DEBUG
        // For the tests, what an update does: the files are in another folder, and where
        // they were, nothing is to be found or made any more (a file is in the way).
        if ProcessInfo.processInfo.arguments.contains("--files-moved") {
            let moved = movedFiles.appending(path: "stores", directoryHint: .isDirectory)
            var isFolder: ObjCBool = false
            if FileManager.default.fileExists(atPath: url.path, isDirectory: &isFolder), isFolder.boolValue {
                try? FileManager.default.createDirectory(at: movedFiles, withIntermediateDirectories: true)
                try? FileManager.default.moveItem(at: url, to: moved)
                FileManager.default.createFile(atPath: url.path, contents: nil)
            }
            url = moved
        }
        #endif
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
        return url
    }()

    /// Where the stores were before there was a shared folder, and are where there is none.
    private static let ownStores = URL.applicationSupportDirectory.appending(path: "stores", directoryHint: .isDirectory)

    /// Moves the stores in `own` to `there`, and says whether none is left behind. The whole
    /// folder in one step where `there` is not yet (both are on the same disk, so it is
    /// there whole or not at all); store by store where it is, each a step of its own,
    /// and never over one of the same name. A store is looked for where this says, and one
    /// that is not found there would be made anew, empty, with the device's keys gone: so
    /// with anything left behind the answer is no, and the stores are used where they were.
    private static func moved(from own: URL, to there: URL) -> Bool {
        let files = FileManager.default
        guard files.fileExists(atPath: own.path) else { return true }
        if !files.fileExists(atPath: there.path) {
            do {
                try files.moveItem(at: own, to: there)
                return true
            } catch {
                NSLog("smaltino: the stores were not moved in one step: \(error.localizedDescription)")
                try? files.createDirectory(at: there, withIntermediateDirectories: true)
            }
        }
        var left = false
        for name in (try? files.contentsOfDirectory(atPath: own.path)) ?? [] {
            let to = there.appending(path: name)
            do {
                if files.fileExists(atPath: to.path) { throw CocoaError(.fileWriteFileExists) }
                try files.moveItem(at: own.appending(path: name), to: to)
            } catch {
                left = true
                NSLog("smaltino: a store stays among the app's own files: \(error.localizedDescription)")
            }
        }
        if !left { try? files.removeItem(at: own) }
        return !left
    }

    #if DEBUG
    /// Where the tests have the app's files moved to (`--files-moved`).
    private static let movedFiles = URL.applicationSupportDirectory.appending(path: "moved", directoryHint: .isDirectory)
    #endif

    /// What the server is told this device is called, in its list of the user's devices.
    static var deviceName: String { "Smaltino on \(UIDevice.current.model)" }

    /// Brings back the account that was on screen last, at the start of the app; the others
    /// are brought back when they are needed. What a build from before there could be
    /// several accounts kept is the first of them (`AccountsHere.userIdsIfOpen`). One that cannot be
    /// brought back is not forgotten for that: the next start tries again, and its form offers
    /// to (`Unread`). Where the keychain cannot be read yet, the app waits for it
    /// (`waitForTheKeychain`).
    private func resume() async {
        guard let userIds = AccountsHere.userIdsIfOpen() else { return waitForTheKeychain() }
        names = UserDefaults.standard.dictionary(forKey: Self.namesKey) as? [String: String] ?? [:]
        accounts = userIds
        guard let first = accounts.first else {
            stage = .signedOut(notice: nil)
            return
        }
        // (The token the homeserver was told of before there could be several accounts was
        // the one account's.)
        Push.carryOver(to: first)
        let shown = AccountsHere.shown.flatMap { accounts.contains($0) ? $0 : nil } ?? first
        let waiting = AccountsHere.toSignInAgain
        for userId in [shown] + accounts.filter({ $0 != shown }) {
            // (One that is to sign in again is not brought back: the server refuses its tokens.)
            if waiting.contains(userId) {
                if userId == shown { return showAgainForm(userId, back: nil) }
                continue
            }
            if let session = await session(for: userId) {
                present(session)
                return
            }
        }
        // Only accounts that are to sign in again: the form for the first.
        if let first = accounts.first(where: waiting.contains) { return showAgainForm(first, back: nil) }
        // None could be brought back: the form for the one that was on screen, which is kept.
        showUnreadForm(shown, back: nil)
    }

    /// The keychain could not be read at the start: iOS keeps it closed until the device was
    /// unlocked once after it started, and may start the app before that (to have it ready,
    /// or for what is chosen on a notification), which then stays in memory until it is
    /// opened. Nothing is known of the accounts meanwhile, and the sign-in form is not shown
    /// as if none were signed in: a sign-in there would make a new device in the place of the
    /// one kept, whose keys would be lost. The app stays at its start, and the accounts are
    /// brought back once iOS says the keychain is open, or else when the app comes to the
    /// front, as a start of the app then would.
    private func waitForTheKeychain() {
        NSLog("smaltino: the keychain cannot be read yet: the accounts are brought back once it can")
        guard starting, keychainWatch.isEmpty else { return }
        let center = NotificationCenter.default
        for name in [UIApplication.protectedDataDidBecomeAvailableNotification,
                     UIApplication.willEnterForegroundNotification,
                     UIApplication.didBecomeActiveNotification] {
            keychainWatch.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.keychainMayBeOpen() }
            })
        }
    }

    /// Goes on with the start, where the keychain can be read now (`waitForTheKeychain`):
    /// once, and only while the app is still at its start.
    private func keychainMayBeOpen() {
        guard !keychainWatch.isEmpty else { return }
        guard starting else { return stopWatchingTheKeychain() }
        guard AccountsHere.userIdsIfOpen() != nil else { return }
        stopWatchingTheKeychain()
        NSLog("smaltino: the keychain can be read: the accounts are brought back")
        // What the start did before it looked for the accounts, which found nothing then.
        Keychain.moveToShared()
        Push.shared.readAgain()
        Task { await resume() }
    }

    private func stopWatchingTheKeychain() {
        for watch in keychainWatch { NotificationCenter.default.removeObserver(watch) }
        keychainWatch = []
    }

    /// The form for signing in again as `userId`'s device, with `back` (or, without, another
    /// account that is signed in) as the way to another account.
    private func showAgainForm(_ userId: String, back: String?) {
        guard let kept = AccountsHere.all().first(where: { $0.userId == userId })?.kept,
              let again = Again(session: kept.session, for: userId), Self.hasStore(kept) else {
            return showUnreadForm(userId, back: back)
        }
        adding = backAccount(from: userId, preferring: back)
        stage = .signedOut(notice: t("Sign in again to go on. This device keeps its messages and keys."), again: again)
    }

    /// The form for an account whose kept session could not be brought back (`Unread`), with
    /// `back` (or, without, another account) as the way to another account.
    private func showUnreadForm(_ userId: String, back: String?) {
        adding = backAccount(from: userId, preferring: back)
        let notice = notSecure.contains(userId)
            ? t("This server doesn't use a secure connection")
            : t("A sign-in kept on this device could not be read. Sign in again.")
        stage = .signedOut(notice: notice, unread: unread(userId))
    }

    /// A damaged sign-in must not offer a way back to another device awaiting sign-in.
    private func backAccount(from userId: String, preferring back: String?) -> String? {
        let waiting = AccountsHere.toSignInAgain
        let others = accounts.filter { $0 != userId && !waiting.contains($0) }
        if let back, others.contains(back) { return back }
        return others.first
    }

    private static func hasStore(_ kept: Kept) -> Bool {
        guard let store = Self.store(of: kept) else { return false }
        var isFolder: ObjCBool = false
        return FileManager.default.fileExists(atPath: store.path, isDirectory: &isFolder) && isFolder.boolValue
    }

    /// What is known of an account whose kept session could not be brought back: whether it
    /// never can be, as the core's restore fails for good where the store it was made with is
    /// gone (`StoreGone`), or what was kept is no session. Not where the keychain cannot be
    /// read now: it may be later.
    private func unread(_ userId: String) -> Unread {
        guard let all = AccountsHere.allIfOpen() else { return Unread(userId: userId, server: "", lost: false) }
        guard let kept = all.first(where: { $0.userId == userId })?.kept,
              let said = Again(session: kept.session, for: userId) else {
            return Unread(userId: userId, server: "", lost: true)
        }
        return Unread(userId: userId, server: said.server, lost: !Self.hasStore(kept))
    }

    /// Reads the kept session of an account that could not be brought back (`Unread`) again,
    /// as the user asks on its form. Brought back, it comes on screen; otherwise it stays as
    /// it was, kept, and its form says so again.
    func readAgain(_ userId: String) async {
        guard case let .signedOut(_, _, unread) = stage, unread?.userId == userId else { return }
        let back = adding
        // If the keychain was closed for a soft logout, retry its own sign-in
        // form. The server has already refused this account's old tokens.
        if AccountsHere.toSignInAgain.contains(userId) { return showAgainForm(userId, back: back) }
        if let session = await session(for: userId) { return present(session) }
        // (Unless another form came meanwhile.)
        guard case let .signedOut(_, _, still) = stage, still?.userId == userId else { return }
        showUnreadForm(userId, back: back)
    }

    /// What comes on screen when the account on it is gone, or could not be brought back:
    /// another that can be, the form to sign in again as one that is to, the form for one that
    /// could not be brought back, or the sign-in form for anyone.
    private func showNext() async {
        let waiting = AccountsHere.toSignInAgain
        for next in accounts where !waiting.contains(next) {
            if let session = await session(for: next) {
                present(session)
                return
            }
        }
        if let next = accounts.first(where: waiting.contains) { return showAgainForm(next, back: nil) }
        if let next = accounts.first { return showUnreadForm(next, back: nil) }
        adding = nil
        stage = .signedOut(notice: nil)
    }

    /// The keychain can change while the form is open. Both sign-in routes must still
    /// address the device and server shown when the user chose to sign in again.
    private func keptForSignIn(_ again: Again) throws -> Kept {
        guard AccountsHere.toSignInAgain.contains(again.userId),
              let kept = AccountsHere.all().first(where: { $0.userId == again.userId })?.kept,
              Again(session: kept.session, for: again.userId) == again, Self.hasStore(kept) else {
            throw ClientError.Failed(message: t("A sign-in kept on this device could not be read. Sign in again."))
        }
        return kept
    }

    /// Signs in again with a password as the device of an account whose server ended its
    /// sign-in but kept the device (`Again`): its keys and what its store holds go on. Throws
    /// what the server or the core said.
    func signInAgain(_ again: Again, password: String) async throws {
        let kept = try keptForSignIn(again)
        await putAwayFirst(again.userId)
        let client = try await Client.loginAgain(session: kept.session, storeKey: kept.storeKey,
                                                 storeDir: Self.stores.path, password: password)
        try await took(client, storeKey: kept.storeKey, newDevice: false)
    }

    /// Lets go of an account that is to sign in again, here only (its device stays at the
    /// server, which refuses its tokens): what was kept of it, its store with it. Another
    /// account comes on screen, if one is signed in. The same for one whose kept session could
    /// not be brought back (`Unread`), as the user chooses: only then is that let go of (its
    /// device stays at the server, which this cannot tell; its store, where it is, goes).
    func forgetWaiting(_ userId: String) async {
        // (Its client put away first: its store goes.)
        await putAwayFirst(userId)
        forget(userId, store: nil)
        await showNext()
    }

    /// Signs in with a password, as a new device. Throws what the server or the core said.
    func signIn(server: String, username: String, password: String) async throws {
        let storeKey = Self.newStoreKey()
        let client = try await Client.login(
            storeDir: Self.stores.path, storeKey: storeKey, homeserver: server,
            username: username, password: password, deviceName: Self.deviceName)
        UserDefaults.standard.set(server, forKey: "lastServer")
        try await took(client, storeKey: storeKey, newDevice: true)
    }

    /// Begins signing in at the server's own page and gives its address, for the browser,
    /// which comes back to an address only this app opens (`cameBack`).
    func signInInBrowser(server: String, route: BrowserSignIn.Route, again: Again? = nil) async throws -> URL {
        // Again as the device of an account whose server ended its sign-in (`Again`): on its store.
        if let again {
            let kept = try keptForSignIn(again)
            // (Its store is opened anew for it: see `putAwayFirst`.)
            await putAwayFirst(again.userId)
            let begun = if again.oauth {
                try await beginOauthAgain(session: kept.session, storeKey: kept.storeKey, storeDir: Self.stores.path,
                                          comesBackTo: BrowserSignIn.redirect, home: BrowserSignIn.clientURI)
            } else {
                try await beginSsoAgain(session: kept.session, storeKey: kept.storeKey, storeDir: Self.stores.path,
                                        comesBackTo: BrowserSignIn.redirect)
            }
            begun.shareRenewals(keeper: KeptSessions())
            inBrowser = (begun, kept.storeKey, false)
            guard let url = URL(string: try begun.url()) else { throw ClientError.Failed(message: t("Something went wrong")) }
            return url
        }
        let storeKey = Self.newStoreKey()
        let begun = switch route {
        case .signup:
            try await beginSignup(storeDir: Self.stores.path, storeKey: storeKey, homeserver: server,
                                  comesBackTo: BrowserSignIn.redirect, home: BrowserSignIn.clientURI)
        case .sso:
            try await beginSso(storeDir: Self.stores.path, storeKey: storeKey, homeserver: server,
                               comesBackTo: BrowserSignIn.redirect, deviceName: Self.deviceName)
        case .oauth:
            try await beginOauth(storeDir: Self.stores.path, storeKey: storeKey, homeserver: server,
                                 comesBackTo: BrowserSignIn.redirect, home: BrowserSignIn.clientURI)
        }
        begun.shareRenewals(keeper: KeptSessions())
        inBrowser = (begun, storeKey, true)
        UserDefaults.standard.set(server, forKey: "lastServer")
        guard let url = URL(string: try begun.url()) else { throw ClientError.Failed(message: t("Something went wrong")) }
        return url
    }

    /// The browser was left without an answer: the sign-in that waited for one is let go of.
    func leaveBrowser() { inBrowser = nil }

    /// The browser has come back from the server's page: finishes the sign-in with what it
    /// brought, where that is its answer (`OAuthSignIn.answers`). Any page the browser was
    /// sent on to can send it to this app's address, with an answer of another sign-in (one
    /// that signs the user in to someone else's account): that is passed over, the sign-in
    /// left waiting, and the user told (the security sweep of December 2026).
    func cameBack(with url: URL) async throws {
        guard let (begun, storeKey, newDevice) = inBrowser else { return }
        guard BrowserSignIn.matches(url), begun.answers(cameBackWith: url.absoluteString) else {
            NSLog("smaltino: the browser came back with an address that does not answer this sign-in")
            throw ClientError.Failed(message: t("The page came back with an answer that was not for this sign-in. Try again."))
        }
        inBrowser = nil
        let client = try await begun.finish(cameBackWith: url.absoluteString)
        try await took(client, storeKey: storeKey, newDevice: newDevice)
    }

    /// Signs in by a QR code, as a new device (QrSignIn.swift): with `code`, scanned from a
    /// device that is signed in, at the server the code names; without, by a code shown
    /// here for such a device to scan, at `server`. `listener` hears each step of it.
    func signInByQr(_ login: QrLogin, code: Data?, server: String?, listener: QrStepListener) async throws {
        let storeKey = Self.newStoreKey()
        login.shareRenewals(keeper: KeptSessions())
        let client = if let code {
            try await login.signInScanned(storeDir: Self.stores.path, storeKey: storeKey, code: code,
                                          home: Build.home, listener: listener)
        } else {
            try await login.signInShowing(storeDir: Self.stores.path, storeKey: storeKey, homeserver: server ?? "",
                                          home: Build.home, listener: listener)
        }
        if let server { UserDefaults.standard.set(server, forKey: "lastServer") }
        try await took(client, storeKey: storeKey, newDevice: true)
    }

    /// Keeps a client that has just signed in, with the key of its store, among the
    /// accounts, and puts it on screen. Signed in again to an account that is here already,
    /// the new device takes the place of the one it had here, which is signed out. As a
    /// `newDevice`, not again as the one from before, it is to be confirmed first.
    private func took(_ client: Client, storeKey: Data?, newDevice: Bool) async throws {
        let userId = client.userId()
        // What is kept here, read now: a sign-in is kept only where that can be read, and
        // never in the place of one of the same account that was not signed out first.
        guard let here = AccountsHere.allIfOpen() else { try await notKept(client) }
        let again = AccountsHere.toSignInAgain.contains(userId)
        if again {
            // One that was to sign in again. As its device, it goes on with its store; as a new
            // one, the store of the one before is of no more use, and its server refuses it.
            let kept = here.first { $0.userId == userId }?.kept
            if let before = kept.flatMap(Self.store(of:)),
               before.standardizedFileURL.path != URL(fileURLWithPath: client.storeDir()).standardizedFileURL.path {
                await putAwayFirst(userId)
                try? FileManager.default.removeItem(at: before)
            }
        } else if accounts.contains(userId) || clients[userId] != nil || here.contains(where: { $0.userId == userId }) {
            await leave(userId, atServer: true, notice: nil, then: false)
        }
        do {
            try Keychain.keep(Kept(session: client.session(), storeKey: storeKey), for: userId)
        } catch {
            try await notKept(client)
        }
        adopt(client)
        // (One that signed in again keeps its place among the accounts.)
        if again {
            AccountsHere.toSignInAgain.remove(userId)
            puttingAway[userId] = nil
        } else {
            AccountsHere.added(userId)
        }
        accounts = AccountsHere.userIdsIfOpen() ?? accounts
        if let session = await session(for: userId) {
            if newDevice { session.confirming = true }
            present(session)
        }
    }

    /// A client that signed in and could not be kept: it would be lost at the next start, so
    /// no device is left behind for it.
    private func notKept(_ client: Client) async throws -> Never {
        try? await client.logout()
        try? FileManager.default.removeItem(atPath: client.storeDir())
        throw ClientError.Failed(message: t("This device could not keep the sign-in. Try again."))
    }

    /// Shows the sign-in form for a further account, with a way back to the one on screen,
    /// which goes on as it was meanwhile.
    func add() {
        guard let shown else { return }
        adding = shown
        stage = .signedOut(notice: nil)
    }

    /// Back from the sign-in form to the account it was opened from, without adding one.
    func back() async {
        guard let adding else { return }
        if AccountsHere.toSignInAgain.contains(adding) { return showAgainForm(adding, back: nil) }
        // (One that could not be brought back: its form.)
        guard let session = await session(for: adding) else { return showUnreadForm(adding, back: nil) }
        present(session)
    }

    /// Puts another of the accounts that are signed in on screen; the one that was lets go
    /// of its stores. Brought back first, if it was not yet since the app started.
    func show(_ userId: String) async {
        guard accounts.contains(userId), shown != userId, switching == nil else { return }
        // Not during a call: the account shown would be put aside, its core paused, and
        // the call ended with it (Calls.swift). A touched notification of another account
        // opens nothing meanwhile; the way to switch (AccountsSection.swift) is off.
        guard !Calls.shared.going else { return }
        // One that is to sign in again: the form for that, with the way back to the one on screen.
        if AccountsHere.toSignInAgain.contains(userId) {
            if let before = awake, let client = clients[before] { putAside(client) }
            awake = nil
            return showAgainForm(userId, back: shown)
        }
        switching = userId
        defer { switching = nil }
        guard let session = await session(for: userId) else {
            // One that could not be brought back: its form, with the way back to the one on
            // screen, as for one that is to sign in again.
            let before = shown
            if let awake, let client = clients[awake] { putAside(client) }
            awake = nil
            return showUnreadForm(userId, back: before)
        }
        present(session)
    }

    /// Opens the room of a notification that was touched, in the account it was for: that
    /// account comes on screen first, if another is. Where the notification does not say
    /// (its words were not the extension's), in the account whose rooms hold it.
    func open(_ roomId: String, for userId: String?) async {
        // (After a start of the app for it, once the accounts are back; and after a switch
        // that is under way.)
        while switching != nil || starting { try? await Task.sleep(for: .milliseconds(100)) }
        if let whose = userId.flatMap({ accounts.contains($0) ? $0 : nil }) ?? owner(of: roomId), whose != shown {
            await show(whose)
            // (Not shown after all, as during a call: the room is not opened as another.)
            guard shown == whose else { return }
        }
        Push.shared.opened = roomId
    }

    /// The account to do what was chosen on a notification of `roomId` as ("Reply", "Mark as
    /// read": NotificationActions.swift): the one the extension read it as (`userId`); where
    /// the notification does not say (its words were not the extension's, or it came before
    /// there could be several accounts), the one whose rooms hold the room, as `open` has
    /// it, else the one awake. Nil where it names an account that is no longer signed in
    /// here (an answer is not to go out as anyone else), or where the accounts are not back
    /// by `until`: after a start of the app for it they are waited for, and a switch that is
    /// under way too. Without a room (Siri, reading out what is new: Siri.swift), the one awake.
    func whose(_ roomId: String?, said userId: String?, until: Date) async -> String? {
        while switching != nil || starting, Date() < until { try? await Task.sleep(for: .milliseconds(100)) }
        guard !starting else { return nil }
        if let userId { return accounts.contains(userId) ? userId : nil }
        return roomId.flatMap(owner(of:)) ?? awake
    }

    /// The account a room is likely to be of: the one on screen if it holds it, else the
    /// first whose rooms do, as the app last had them.
    private func owner(of roomId: String) -> String? {
        let order = (shown.map { [$0] } ?? []) + accounts.filter { $0 != shown }
        return order.first { userId in
            sessions[userId]?.rooms.contains { $0.id == roomId } == true
                || AccountsHere.rooms(of: userId).contains(roomId)
        }
    }

    /// Signs the account of `session` out on the server and forgets this device's keys and
    /// cache; another account, if one is left, comes on screen.
    func signOut(_ session: Session) async {
        await leave(session.userId, atServer: true, notice: nil)
    }

    /// Signs every account here out: the way out of a forgotten code of the app's lock.
    func signOutEveryone() async {
        // (The one on screen last: it stays there until no other is left to show.)
        for userId in accounts.filter({ $0 != shown }) + accounts.filter({ $0 == shown }) {
            await leave(userId, atServer: true, notice: nil)
        }
    }

    /// Has `work` done with the client of an account, whichever is on screen: one that is not
    /// is brought back if it was not yet, has its stores opened for the while, and lets go of
    /// them again after. For what is done for every account at once: the homeserver of each
    /// told how to wake this device, or no longer (Push.swift); and what is chosen on a
    /// notification of an account that is not on screen (`actAside`). Gives what `work`
    /// gave; nothing is done for an account that cannot be brought back, and that gives nil.
    /// Nor are the stores of an account in a call let go of after: the call goes on through
    /// its core, which is never paused while it lasts (Background.swift).
    @discardableResult
    func aside<T: Sendable>(_ userId: String, _ work: @escaping @MainActor (Client) async -> T) async -> T? {
        if awake == userId, let client = clients[userId] {
            return await work(client)
        }
        let before = asideWork[userId]
        let task = Task { @MainActor () -> T? in
            await before?.value
            guard let client = await self.client(for: userId) else { return nil }
            let time = TimeAsked("aside")
            if self.awake != userId { try? await client.resume() }
            let done = await work(client)
            let inCall = Calls.shared.going && Calls.shared.state?.account == userId
            if self.awake != userId, !inCall { try? await client.pause() }
            time.done()
            return done
        }
        asideWork[userId] = Task { _ = await task.value }
        return await task.value
    }

    /// Has `work` done as an account that is not on screen, for what is chosen on one of its
    /// notifications (NotificationActions.swift), as `aside` does it: its stores opened for
    /// the while, and let go of again after; the account on screen stays as it is. With the
    /// account's session, which syncs meanwhile, so that what came while it slept comes in
    /// and the work can wait for it: begun here where it had not been since the app started,
    /// as if the account had been on screen once (shown later, it goes on from there, as one
    /// that was on screen and put aside does). Nil for an account that cannot be brought back.
    func actAside<T: Sendable>(_ userId: String, _ work: @escaping @MainActor (Session) async -> T) async -> T? {
        let done: T?? = await aside(userId) { _ in
            guard let session = await self.session(for: userId) else { return nil }
            if self.started.insert(userId).inserted { session.start() }
            return await work(session)
        }
        return done ?? nil
    }

    /// The session of an account, made the first time it is asked for: with its client
    /// brought back, if it was not yet. Nothing if it cannot be.
    private func session(for userId: String) async -> Session? {
        if let session = sessions[userId] { return session }
        guard let client = await client(for: userId) else { return nil }
        if let session = sessions[userId] { return session }
        let session = Session(client: client)
        session.whenSignedOut = { [weak self, weak session] in
            guard let self, let session, self.sessions[session.userId] === session else { return }
            Task { await self.leave(session.userId, atServer: false, notice: t("This device was signed out. Sign in again to go on.")) }
        }
        session.whenSignInAgain = { [weak self, weak session] in
            guard let self, let session, self.sessions[session.userId] === session else { return }
            self.setAside(session.userId)
        }
        sessions[userId] = session
        return session
    }

    /// The client of an account, brought back from what was kept of it if it was not yet:
    /// its store looked for below the folder as it is now (see `stores`). Its tokens are
    /// renewed as the extension renews them too, each renewal kept by the core itself in
    /// that account's `Kept` (`KeptSessions`), whichever account is on screen. Nothing if it
    /// cannot be brought back.
    private func client(for userId: String) async -> Client? {
        if let client = clients[userId] { return client }
        if let underway = opening[userId] { return await underway.value }
        // (Not one that is to sign in again: its server refuses what was kept.)
        if AccountsHere.toSignInAgain.contains(userId) { return nil }
        let task = Task<Client?, Never> { @MainActor in
            // (Read right before: the core may have kept a renewal since.)
            guard let kept = AccountsHere.all().first(where: { $0.userId == userId })?.kept else { return nil }
            do {
                #if DEBUG
                try KeptReading.failForTests()
                #endif
                let client = try await Client.restoreShared(session: kept.session, storeKey: kept.storeKey,
                                                            storeDir: Self.stores.path, keeper: KeptSessions())
                self.notSecure.remove(userId)
                self.adopt(client)
                return client
            } catch {
                NSLog("smaltino: an account could not be brought back: \(said(error))")
                if said(error) == t("This server doesn't use a secure connection") {
                    self.notSecure.insert(userId)
                } else {
                    self.notSecure.remove(userId)
                }
                return nil
            }
        }
        opening[userId] = task
        let client = await task.value
        opening[userId] = nil
        return client
    }

    /// Takes a client among the accounts' own. (What it renews of its tokens the core keeps
    /// through `KeptSessions`, given at the sign-in or the restore: nothing to follow here.)
    private func adopt(_ client: Client) {
        clients[client.userId()] = client
    }

    /// Puts `session` on screen, the account that was awake before letting go of its stores.
    private func present(_ session: Session) {
        let userId = session.userId
        if let before = awake, before != userId, let client = clients[before] { putAside(client) }
        awake = userId
        adding = nil
        AccountsHere.shown = userId
        stage = .signedIn(session)
        // Its stores were let go of if another was shown since, or something was done with
        // it aside: taken up again, and it syncs from where it stood. (Nothing is done where
        // they are open.) Its session begins the first time it is shown.
        let begins = started.insert(userId).inserted
        let client = session.client
        let new = session.confirming
        Task {
            try? await client.resume()
            guard begins else { return }
            session.start()
            await client.nameDevice(name: Self.deviceName, new: new)
        }
        Push.shared.begin(session)
        Background.shared.begin(session)
        // Being called, while the app is on screen (Ringing.swift): as the account shown.
        Ringing.shared.watch(session)
        learnName(of: session.client)
    }

    /// An account that goes off the screen lets go of its stores, as it does when the app
    /// leaves the screen, in time asked of iOS for it.
    private func putAside(_ client: Client) {
        let time = TimeAsked("aside")
        Task {
            do {
                try await client.pause()
            } catch {
                NSLog("smaltino: an account put aside could not pause: \(said(error))")
            }
            time.done()
        }
    }

    /// Lets go of an account: signed out at the server first where `atServer` (else the server
    /// did it), and what was kept of it here forgotten. Where it was on screen, and `then`,
    /// another account, if one is left, comes on screen in its place, else the sign-in form,
    /// with `notice`.
    private func leave(_ userId: String, atServer: Bool, notice: String?, then: Bool = true) async {
        let wasShown = shown == userId
        if adding == userId { adding = nil }
        sessions[userId]?.stop()
        // A call it is in is left (Calls.swift); the account shown is the one that is rung,
        // and the next one shown is watched instead (`present`).
        Calls.shared.forget(userId)
        if wasShown { Ringing.shared.stop() }
        if awake == userId { awake = nil }
        let client = atServer ? await client(for: userId) : clients[userId]
        if atServer, let client {
            // (One put aside has its stores closed, and the core then refuses most calls.)
            try? await client.resume()
            await Push.shared.end(client, of: userId)
            do {
                try await client.logout()
            } catch {
                // Gone here all the same: the server forgets the device when its token lapses.
            }
        }
        forget(userId, store: client?.storeDir())
        guard wasShown, then else { return }
        // Signed out by the server: the form says so, with the way back to another account.
        if let notice {
            adding = accounts.first { !AccountsHere.toSignInAgain.contains($0) }
            stage = .signedOut(notice: notice)
            return
        }
        await showNext()
    }

    /// Lets go of an account whose server ended its sign-in but kept its device: what brings
    /// it back and its store stay, for signing in again (`signInAgain`), also over a start of
    /// the app. Where it was on screen, the form for that comes, with the way back to another
    /// account.
    private func setAside(_ userId: String) {
        let wasShown = shown == userId
        AccountsHere.toSignInAgain.insert(userId)
        if adding == userId { adding = nil }
        sessions[userId]?.stop()
        Calls.shared.forget(userId)
        if wasShown { Ringing.shared.stop() }
        if awake == userId { awake = nil }
        // Its stores closed for good: signed in again, the device opens them anew.
        if let client = clients[userId] { putAway(userId, client) }
        clients[userId] = nil
        sessions[userId] = nil
        started.remove(userId)
        if wasShown { showAgainForm(userId, back: nil) }
    }

    /// Puts away the client of an account that is to sign in again (`puttingAway`): begun
    /// now, in time asked of iOS for it, in half a second as a rule. The client is let go of
    /// already; it could still write to its store (a page of a room's events on its way), as
    /// the device does again once it signs in again.
    private func putAway(_ userId: String, _ client: Client) {
        let time = TimeAsked("put away")
        puttingAway[userId] = Task {
            let began = Date()
            do {
                try await client.putAway()
                NSLog("smaltino: an account to sign in again was put away, in \(Int(Date().timeIntervalSince(began) * 1000)) ms")
            } catch {
                // (Not seen to happen: the core closes the stores without ever being refused.)
                NSLog("smaltino: an account to sign in again could not be put away: \(said(error))")
            }
            time.done()
        }
    }

    /// Waits until the client of `userId`, set aside to sign in again, is put away
    /// (`puttingAway`), before its store is opened anew or deleted: done long before, as a
    /// rule; else within the core's own limits for it (`App::put_away`). At once where there
    /// is none, as after a start of the app.
    private func putAwayFirst(_ userId: String) async {
        guard let putting = puttingAway[userId] else { return }
        let began = Date()
        await putting.value
        NSLog("smaltino: the client of an account to sign in again is put away, its store free (waited \(Int(Date().timeIntervalSince(began) * 1000)) ms)")
    }

    /// Forgets what was kept of an account here: what brings it back, its store (at `store`,
    /// or where what was kept says), and what the app noted of it.
    private func forget(_ userId: String, store: String?) {
        let kept = AccountsHere.all().first { $0.userId == userId }?.kept
        Keychain.forget(userId)
        if let folder = store.map({ URL(fileURLWithPath: $0) }) ?? kept.flatMap(Self.store(of:)) {
            try? FileManager.default.removeItem(at: folder)
        }
        OpenRoom.forget(userId)
        Emojis.forget(userId)
        AccountsHere.removed(userId)
        Push.shared.countWithout()
        names[userId] = nil
        UserDefaults.standard.set(names, forKey: Self.namesKey)
        clients[userId] = nil
        sessions[userId] = nil
        puttingAway[userId] = nil
        started.remove(userId)
        accounts = AccountsHere.userIdsIfOpen() ?? accounts
        // What is kept by room, not by account: only once no account is left.
        if accounts.isEmpty {
            Drafts.forget()
            GivenBack.shared.forget()
            LaidReady.forget()
            Session.clearFetched()
        }
    }

    /// Where the store of what was kept is now, by the name the core gave it: for an account
    /// that could not be brought back to say so itself.
    private static func store(of kept: Kept) -> URL? {
        guard let data = kept.session.data(using: .utf8),
              let session = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let made = session["store"] as? String else { return nil }
        let name = URL(fileURLWithPath: made).lastPathComponent
        guard !name.isEmpty, name != ".", name != "..", name != "/" else { return nil }
        return stores.appending(path: name, directoryHint: .isDirectory)
    }

    private static let namesKey = "account-names"

    /// Asks the server for the name of the account on screen, for the list of accounts.
    private func learnName(of client: Client) {
        let userId = client.userId()
        Task {
            guard let me = try? await client.profile() else { return }
            if names[userId] != me.displayName, accounts.contains(userId) {
                names[userId] = me.displayName
                UserDefaults.standard.set(names, forKey: Self.namesKey)
            }
        }
    }

    private static func newStoreKey() -> Data {
        var key = Data(count: 32)
        let status = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        precondition(status == errSecSuccess, "no random bytes")
        return key
    }
}

/// Time asked of iOS to finish something should the app leave the screen meanwhile (iOS
/// suspends it moments later otherwise), given back with `done`.
@MainActor
final class TimeAsked {
    private var id = UIBackgroundTaskIdentifier.invalid

    init(_ name: String) {
        id = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            // (When iOS says the time is up: what was under way goes on when the app runs again.)
            MainActor.assumeIsolated { self?.done() }
        }
    }

    func done() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

#if DEBUG
/// For the tests (`--keychain-closed`, `--lock-keychain-closed`): opens the keychain that
/// `Keychain.closed` keeps shut, and the lock's item with it (Lock.swift), when the test
/// says so by a notification of the system's, which every process on the device hears.
/// `opens`: as iOS opens it, telling the app so (`protectedDataDidBecomeAvailableNotification`);
/// `opensQuietly`: without a word, as for an app that slept through that, and finds it open
/// when it comes to the front.
enum KeychainOpening {
    static let opens = "net.oele.smaltino.tests.keychain-opens"
    static let opensQuietly = "net.oele.smaltino.tests.keychain-opens-quietly"

    static func listen() {
        for name in [opens, opensQuietly] {
            CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, name, _, _ in
                let told = name.map { $0.rawValue as String } == KeychainOpening.opens
                onMain {
                    NSLog("smaltino: (for the tests) the keychain opens%@", told ? "" : ", quietly")
                    Keychain.closed = false
                    AppLock.keychainOpensForTests()
                    guard told else { return }
                    NotificationCenter.default.post(name: UIApplication.protectedDataDidBecomeAvailableNotification,
                                                    object: UIApplication.shared)
                }
            }, name as CFString, nil, .deliverImmediately)
        }
    }
}

/// For the tests (`--kept-unreadable N`): the next N times a kept session is brought back,
/// it fails, as where its store cannot be opened just then. As Android's `Kept.readForTests`.
@MainActor
enum KeptReading {
    private static var failures: Int = {
        let arguments = ProcessInfo.processInfo.arguments
        guard let at = arguments.firstIndex(of: "--kept-unreadable") else { return 0 }
        return at + 1 < arguments.count ? Int(arguments[at + 1]) ?? 1 : 1
    }()

    static func failForTests() throws {
        guard failures > 0 else { return }
        failures -= 1
        throw ClientError.Failed(message: "(for the tests) the store could not be opened")
    }
}
#endif

extension ClientError {
    /// What went wrong, in words for the user: the core's own, except where one of the
    /// account's own actions (its password, deleting it, signing devices out, its email
    /// addresses, its recovery) or joining a room did not reach the server, or the server
    /// refused it, which the core tells apart (`NoConnection`, `Refused`). Those are said in the app's own plain
    /// words: never the core's, which name the request's address and the system's words for a
    /// broken connection ("error sending request for url (…/account/deactivate): … os error
    /// 54"), and which go to the log. A refusal says what the server said in its own words,
    /// where it said something. As Android's and the web's `errorWords`.
    var said: String {
        switch self {
        case .Failed(let message), .AddressTaken(let message), .AddressInvalid(let message), .MemberNotSecure(let message), .PackTooLarge(let message),
             .PictureRefused(let message), .CallNotBegun(let message):
            return message
        case .NoConnection(let message):
            NSLog("smaltino: the server was not reached: %@", message)
            return t("Smaltino could not reach your server. Try again.")
        case .Refused(let words):
            NSLog("smaltino: the server refused: %@", words)
            return words.isEmpty ? t("Your server refused this.") : t("Your server refused this. It said: {words}", ["words": words])
        }
    }
}

/// What went wrong, in words for the user, whatever threw it.
func said(_ error: Error) -> String {
    (error as? ClientError)?.said ?? error.localizedDescription
}
