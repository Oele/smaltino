import CommonCrypto
import LocalAuthentication
import Observation
import Security
import SwiftUI

/// A lock over the whole app, with a code of its own and, where the device has one, Face ID
/// or Touch ID, as on Android (AppLock.kt, ui/Lock.kt): asked when the app is started, and
/// when it comes back after more than a minute away. It is the device's, not an account's.
/// The code itself is never kept, only what it makes when stretched with a salt (PBKDF2), so
/// that it cannot be read back; and that in the keychain, in the app's own part of it (what
/// brings the account back is in the part shared with the extension for notifications,
/// which has no use for the lock). Too many wrong codes make the next one wait, longer each
/// time. A forgotten code is got out of by signing out of every account here.
///
/// The keychain outlives the app: one that is deleted and put back is still locked, as it
/// still has its sign-in.
@Observable @MainActor
final class AppLock {
    static let shared = AppLock()

    /// How many digits the code has.
    static let digits = 4

    /// Wrong codes allowed before the next one has to wait.
    private static let freeTries = 5

    /// How long the next code waits after the last of the free tries, in seconds.
    private static let firstWait: UInt64 = {
        #if DEBUG
        // For the tests, which cannot be sure to start the app again within half a minute
        // on a busy machine.
        let arguments = ProcessInfo.processInfo.arguments
        if let at = arguments.firstIndex(of: "--lock-wait"), at + 1 < arguments.count, let seconds = UInt64(arguments[at + 1]) {
            return seconds
        }
        #endif
        return 30
    }()

    /// How long the app may be away before it is locked again, in seconds: a moment in
    /// another app is not leaving it.
    private static let away: UInt64 = {
        #if DEBUG
        // For the tests, which cannot wait a minute for every look at it.
        let arguments = ProcessInfo.processInfo.arguments
        if let at = arguments.firstIndex(of: "--lock-away"), at + 1 < arguments.count, let seconds = UInt64(arguments[at + 1]) {
            return seconds
        }
        #endif
        return 60
    }()

    /// Whether there is a lock.
    private(set) var on = false
    /// Whether the face or the fingerprint opens it too.
    private(set) var biometry = false
    /// Whether the app is locked now.
    private(set) var locked = false
    /// Whether the app is in front. While it is not and has a lock, it is covered: what iOS
    /// shows of it among the recent apps is the cover.
    private(set) var inFront = true

    /// What is kept; nil without a lock.
    @ObservationIgnored private var kept: LockKept?
    /// Whether what is kept could not be read (the keychain is closed until the device was
    /// unlocked once after it started): locked then, and read again once it may be read
    /// (`readAgainIfUnread`).
    @ObservationIgnored private var unread = false
    /// When the app was last left, by the clock that counts sleep too; nil while it is in front.
    @ObservationIgnored private var leftAt: UInt64?
    /// Whether the face or the fingerprint was asked for since the app was locked: asked by
    /// itself once, and after that when the user says so.
    @ObservationIgnored private var asked = false
    @ObservationIgnored private var listening = false
    @ObservationIgnored private let cover = LockCover()

    private init() {
        #if DEBUG
        // The tests start from nothing: no lock either.
        if ProcessInfo.processInfo.arguments.contains("--forget-everything") { LockKeychain.forget() }
        #endif
        read()
        locked = on || unread
    }

    /// Reads what was kept.
    private func read() {
        switch LockKeychain.read() {
        case let .found(found):
            kept = found
            unread = false
        case .none:
            kept = nil
            unread = false
        case .unreadable:
            unread = true
        }
        on = kept != nil
        biometry = kept?.biometry ?? false
    }

    /// Seconds since the device started, sleep counted: a clock the user cannot set.
    private static var now: UInt64 { clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) / 1_000_000_000 }

    /// Begins to watch the app leave and come back, and covers it while it is locked: called
    /// once there is a window to cover (`Guarded`).
    func begin(_ account: Account) {
        cover.account = account
        if !listening {
            listening = true
            let center = NotificationCenter.default
            let heard: [(Notification.Name, @MainActor () -> Void)] = [
                (UIApplication.didEnterBackgroundNotification, { AppLock.shared.left() }),
                (UIApplication.willEnterForegroundNotification, { AppLock.shared.came() }),
                (UIApplication.willResignActiveNotification, { AppLock.shared.front(false) }),
                (UIApplication.didBecomeActiveNotification, { AppLock.shared.front(true) }),
                (UIScene.didActivateNotification, { AppLock.shared.show() }),
                (UIApplication.protectedDataDidBecomeAvailableNotification, { AppLock.shared.keychainOpened() }),
            ]
            for (name, work) in heard {
                center.addObserver(forName: name, object: nil, queue: .main) { _ in MainActor.assumeIsolated(work) }
            }
        }
        show()
    }

    /// Has the cover be there or not, as things are now.
    private func show() {
        cover.show(locked: locked, covered: locked || (on && !inFront))
    }

    /// Locks the app with `code` from now on (it is open now).
    func set(_ code: String) {
        var salt = Data(count: 16)
        let status = salt.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 16, $0.baseAddress!) }
        precondition(status == errSecSuccess, "no random bytes")
        let new = LockKept(salt: salt, hash: Self.stretched(code, salt), biometry: false, failures: 0, waitUntil: nil)
        guard LockKeychain.keep(new) else { return }
        kept = new
        on = true
        biometry = false
        locked = false
        show()
    }

    /// Takes the lock away.
    func clear() {
        LockKeychain.forget()
        kept = nil
        unread = false
        on = false
        biometry = false
        locked = false
        show()
    }

    /// Chooses whether the face or the fingerprint opens the lock too: those the device knows
    /// now, and no other. iOS tells what it knows as a whole (`evaluatedPolicyDomainState`),
    /// which changes when a face or a finger is added or taken away; that is kept, and the
    /// face opens the lock only while it is still the same. One added later (by whoever has
    /// the device's own code) opens nothing: the face is switched off, the code opens the lock,
    /// and the face can be chosen again after it. As Element X has it.
    func chooseBiometry(_ use: Bool) {
        guard var now = kept else { return }
        let faces = use ? Self.facesKnown() : nil
        guard !use || faces != nil else { return }
        now.biometry = use
        now.faces = faces
        guard LockKeychain.keep(now) else { return }
        kept = now
        biometry = use
    }

    /// What the device knows its owner by now, as iOS tells it; nil where it knows nothing.
    private static func facesKnown() -> Data? {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return nil }
        return faces(context)
    }

    /// What `context` says the device knows its owner by. (For the tests, started with
    /// `--faces-added-since` in a build for testing: as if a face was added since, which the
    /// simulator cannot be made to tell.)
    nonisolated private static func faces(_ context: LAContext) -> Data? {
        let said = context.evaluatedPolicyDomainState
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--faces-added-since") { return said.map { $0 + Data([1]) } }
        #endif
        return said
    }

    /// Whether the device still knows the faces (or fingers) it knew when the face was chosen.
    /// A lock whose face was chosen before this was kept (builds before December 2026) takes
    /// what the device knows now as what it knew.
    private func sameFaces(_ known: Data?) -> Bool {
        guard var now = kept, let known else { return false }
        guard let faces = now.faces else {
            now.faces = known
            if LockKeychain.keep(now) { kept = now }
            return true
        }
        return faces == known
    }

    /// The device's faces changed since the face was chosen: it opens nothing any more.
    private func facesChanged() {
        guard var now = kept else { return }
        now.biometry = false
        now.faces = nil
        if LockKeychain.keep(now) { kept = now }
        biometry = false
    }

    /// How a code that was tried went.
    enum Tried: Equatable {
        case right
        /// Wrong; so many more may be tried before one has to wait.
        case wrong(left: Int)
        /// Too many wrong ones: the next may be tried after so many seconds.
        case wait(seconds: UInt64)
    }

    /// Tries a code; the right one opens the app.
    func tryCode(_ code: String) -> Tried {
        if unread { read() }
        guard var now = kept else {
            // No lock after all (or none that can be read yet: then it stays shut).
            if !unread { unlock() }
            return unread ? .wrong(left: Self.freeTries) : .right
        }
        let clock = Self.now
        // (A wait from before the device was restarted is over: that clock began again, and
        // what is left of a wait is then more than the wait was long.)
        if let until = now.waitUntil, until > clock, until - clock <= Self.wait(after: now.failures) {
            return .wait(seconds: until - clock)
        }
        if matches(code) {
            now.failures = 0
            now.waitUntil = nil
            if LockKeychain.keep(now) { kept = now }
            unlock()
            return .right
        }
        now.failures += 1
        defer {
            if LockKeychain.keep(now) { kept = now }
        }
        if now.failures < Self.freeTries {
            now.waitUntil = nil
            return .wrong(left: Self.freeTries - now.failures)
        }
        let seconds = Self.wait(after: now.failures)
        now.waitUntil = clock + seconds
        return .wait(seconds: seconds)
    }

    /// How long the next code has to wait after so many wrong ones, in seconds: thirty
    /// after the fifth, and twice as long after each one more.
    private static func wait(after failures: Int) -> UInt64 {
        firstWait << UInt64(min(max(failures - freeTries, 0), 10))
    }

    /// Whether `code` is the code, without opening anything: to take the lock away, say.
    func matches(_ code: String) -> Bool {
        guard let kept else { return false }
        let tried = Self.stretched(code, kept.salt)
        // (Every byte looked at, however early they differ.)
        guard tried.count == kept.hash.count else { return false }
        return zip(tried, kept.hash).reduce(UInt8(0)) { $0 | ($1.0 ^ $1.1) } == 0
    }

    /// Opens the app: the right code was given, or the face or the fingerprint.
    func unlock() {
        locked = false
        show()
    }

    /// The app was left (it is no longer on screen).
    private func left() {
        leftAt = Self.now
    }

    /// Reads again what could not be read when the app was started, where it still was not:
    /// the app stays locked if there is a lock, and opens if there is none. iOS keeps the
    /// keychain closed until the device was unlocked once after it started, and may start
    /// the app before that, to have it ready. Read when iOS says the keychain is open, and
    /// whenever the app comes back or becomes active: after such a start, the first time the
    /// app is opened need not come with "coming back" (willEnterForeground), and a cover for
    /// a lock that does not exist stood until any code was typed.
    private func readAgainIfUnread(_ why: String) {
        guard unread else { return }
        read()
        guard !unread else { return }
        NSLog("smaltino: what the lock keeps can be read now (%@): %@", why, on ? "there is a lock" : "there is none")
        locked = on
    }

    /// iOS says that the keychain is open: the device was unlocked since it started.
    private func keychainOpened() {
        readAgainIfUnread("the keychain opened")
        show()
    }

    /// The app is coming back: locked if it was away long enough.
    private func came() {
        readAgainIfUnread("the app came back")
        if on, !locked, let leftAt, Self.now - leftAt >= Self.away {
            locked = true
            asked = false
        }
        leftAt = nil
        show()
    }

    /// The app is in front, or no longer is (something of iOS's is over it, or it is on its
    /// way out): covered meanwhile, where it has a lock.
    private func front(_ now: Bool) {
        inFront = now
        if now { readAgainIfUnread("the app became active") }
        show()
        // Locked, and opened with the face or the fingerprint too: asked at once.
        if now, locked, biometry, !asked { askBiometry() }
    }

    /// What this device knows its owner by, as iOS names it ("Face ID"), if it knows them
    /// by something and they have set it up.
    static var biometryName: String? {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return nil }
        switch context.biometryType {
        case .faceID: return "Face ID"
        case .touchID: return "Touch ID"
        case .opticID: return "Optic ID"
        default: return nil
        }
    }

    /// Asks iOS for the face or the fingerprint; the right one opens the app.
    func askBiometry() {
        asked = true
        let context = LAContext()
        context.localizedFallbackTitle = t("Use the code")
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return }
        // (Not asked at all where the device's faces changed since the face was chosen.)
        let known = Self.faces(context)
        guard sameFaces(known) else { return facesChanged() }
        context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: t("Unlock Smaltino")) { right, _ in
            // (What the device knew as it said yes: the same as before it was asked.)
            let after = AppLock.faces(context)
            onMain {
                // (Only what it was asked for: a lock that the code opened meanwhile, or
                // that was taken away, is not this one's to open.)
                guard right, AppLock.shared.locked, AppLock.shared.biometry else { return }
                guard after == known else { return AppLock.shared.facesChanged() }
                AppLock.shared.unlock()
            }
        }
    }

    private static func stretched(_ code: String, _ salt: Data) -> Data {
        var derived = [UInt8](repeating: 0, count: 32)
        let password = Array(code.utf8CString.dropLast())
        let status = salt.withUnsafeBytes { salt in
            CCKeyDerivationPBKDF(
                CCPBKDFAlgorithm(kCCPBKDF2), password, password.count,
                salt.bindMemory(to: UInt8.self).baseAddress, salt.count,
                CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256), 120_000, &derived, derived.count)
        }
        precondition(status == kCCSuccess, "PBKDF2 failed")
        return Data(derived)
    }
}

/// What the lock keeps: the salt and what the code makes with it, whether the face or the
/// fingerprint opens it too and what the device knew as such when that was chosen
/// (`AppLock.chooseBiometry`), and the wrong codes so far with the wait they led to (in
/// seconds since the device started).
private struct LockKept: Codable {
    var salt: Data
    var hash: Data
    var biometry: Bool
    var faces: Data?
    var failures: Int
    var waitUntil: UInt64?
}

/// The lock's place in the keychain: the app's own part of it (no group is named), for this
/// device only.
private enum LockKeychain {
    private static let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "net.oele.smaltino.lock",
        kSecAttrAccount as String: "lock",
    ]

    enum Read {
        case found(LockKept)
        case none
        /// There may be one, which cannot be read now.
        case unreadable
    }

    static func read() -> Read {
        #if DEBUG
        if closed { return .unreadable }
        #endif
        var asking = query
        asking[kSecReturnData as String] = true
        asking[kSecMatchLimit as String] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(asking as CFDictionary, &found)
        if status == errSecItemNotFound { return .none }
        guard status == errSecSuccess, let data = found as? Data else { return .unreadable }
        // (What cannot be made sense of is no lock that any code would open: without it
        // the app would be shut for good, so it counts as none.)
        guard let kept = try? JSONDecoder().decode(LockKept.self, from: data) else { return .none }
        return .found(kept)
    }

    static func keep(_ kept: LockKept) -> Bool {
        #if DEBUG
        if closed { return false }
        #endif
        guard let data = try? JSONEncoder().encode(kept) else { return false }
        let changed = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if changed == errSecSuccess { return true }
        guard changed == errSecItemNotFound else { return false }
        var adding = query
        adding[kSecValueData as String] = data
        // Readable once the device was unlocked after starting: the app can be started
        // before its owner looks at it, and must know then that it has a lock.
        adding[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(adding as CFDictionary, nil) == errSecSuccess
    }

    static func forget() {
        #if DEBUG
        if closed { return }
        #endif
        SecItemDelete(query as CFDictionary)
    }

    #if DEBUG
    /// For the tests (`--lock-keychain-closed`): the lock's item as iOS has it before the
    /// device was unlocked once after it started, which refuses every read and write, until
    /// the test opens it (`KeychainOpening`, in Account.swift). As `Keychain.closed` for what
    /// brings the accounts back, which `--keychain-closed` closes. (Asked and changed on the
    /// main thread only, as the lock is.)
    nonisolated(unsafe) static var closed = ProcessInfo.processInfo.arguments.contains("--lock-keychain-closed")
    #endif
}

#if DEBUG
extension AppLock {
    /// For the tests: the lock's item in the keychain opens with the rest (`KeychainOpening`).
    static func keychainOpensForTests() {
        LockKeychain.closed = false
    }
}
#endif

/// What covers the app while it is locked, and while it has a lock and is not in front: a
/// window of its own over each of the app's windows, above whatever they show (a sheet, a
/// question), so that nothing under it is seen, touched or read out.
@MainActor
private final class LockCover {
    /// For signing out, where the code is forgotten.
    weak var account: Account?
    private var windows: [ObjectIdentifier: UIWindow] = [:]

    func show(locked: Bool, covered: Bool) {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        for scene in scenes {
            let id = ObjectIdentifier(scene)
            if covered, windows[id] == nil, let account {
                let window = UIWindow(windowScene: scene)
                window.windowLevel = .alert + 1
                let page = UIHostingController(rootView: LockCovering().environment(account))
                window.rootViewController = page
                window.isHidden = false
                windows[id] = window
                // (Light or dark, and the size of its text, as the rest of the app.)
                Look.shared.show()
            }
            let over = windows[id]
            for window in scene.windows where window !== over {
                // What is under a lock is not read out either; and what was being written
                // there gives up the keyboard, which is the lock's now.
                window.accessibilityElementsHidden = locked
                if locked { window.endEditing(true) }
            }
            if covered {
                if locked, let over, !over.isKeyWindow { over.makeKey() }
            } else if let over {
                over.isHidden = true
                windows[id] = nil
                scene.windows.first { $0 !== over && !$0.isHidden }?.makeKey()
            }
        }
        // (A window of the app's that is gone takes its cover with it.)
        let there = Set(scenes.map(ObjectIdentifier.init))
        for id in windows.keys where !there.contains(id) {
            windows[id]?.isHidden = true
            windows[id] = nil
        }
    }
}

/// What the cover shows: the lock, or, while the app is only out of sight, its name. In the
/// theme's accent, here where a change of theme is seen (as `Chosen` has it): one chosen on
/// another device while the app is locked comes to the lock's words too.
private struct LockCovering: View {
    var body: some View {
        ZStack {
            Palette.page.ignoresSafeArea()
            if AppLock.shared.locked {
                LockScreen()
            } else {
                // (The wordmark, as on the sign-in page: headline medium, as Android's.)
                Text("Smaltino")
                    .font(.headlineMedium)
                    .foregroundStyle(Theme.primary)
            }
        }
        .tint(Theme.primary)
    }
}

/// What the app shows while it is locked, in place of everything else: the code, or the
/// face or the fingerprint (asked at once where it is used), and a way out for a forgotten
/// code.
struct LockScreen: View {
    @Environment(Account.self) private var account
    @State private var code = ""
    @State private var problem: String?
    @State private var forgetting = false
    @State private var leaving = false
    @FocusState private var typing: Bool

    var body: some View {
        let lock = AppLock.shared
        let biometry = lock.biometry ? AppLock.biometryName : nil
        VStack(spacing: Space.l) {
            Text(t("Smaltino is locked"))
                .font(.headlineSmall)
                .accessibilityAddTraits(.isHeader)
            // (A wrong code is the field's error, under it.)
            Field(t("Code"), text: $code, id: "lock-code", kind: .code(digits: AppLock.digits, hidden: true),
                  error: problem, errorId: "lock-problem", focus: $typing)
                .frame(maxWidth: 280)
            if let biometry {
                Button(t("Use {biometry}", ["biometry": biometry])) { lock.askBiometry() }
                    .buttonStyle(.borderedPrimary)
                    .accessibilityIdentifier("lock-biometry")
            }
            Button(t("Forgot the code?")) { forgetting = true }
                .accessibilityIdentifier("lock-forgotten")
        }
        .padding(Space.xl)
        .disabled(leaving)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("app-locked")
        .onAppear { takeKeyboard() }
        // (The cover's window takes the keyboard a moment after it is shown.)
        .onReceive(NotificationCenter.default.publisher(for: UIWindow.didBecomeKeyNotification)) { _ in takeKeyboard() }
        .onChange(of: code) { _, typed in
            if typed.count == AppLock.digits { tryIt(typed) }
        }
        .alert(t("Sign out of every account here?"), isPresented: $forgetting) {
            Button(t("Sign out"), role: .destructive) { signOut() }
                .accessibilityIdentifier("lock-sign-out")
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Without the code Smaltino cannot be opened. Signing out takes the lock away with the accounts; your messages come back when you sign in again with your recovery key."))
        }
    }

    /// Has the field take the keyboard, anew: focus asked for before the cover's window
    /// could take it counts as asked, and asking again would change nothing (at a new start
    /// of the app the keyboard did not come until the field was touched).
    private func takeKeyboard() {
        typing = false
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            typing = true
        }
    }

    private func tryIt(_ typed: String) {
        switch AppLock.shared.tryCode(typed) {
        case .right: problem = nil
        case let .wrong(left): problem = t("That is not the code. {n} more tries before a wait.", ["n": left])
        case let .wait(seconds): problem = t("Too many wrong codes: try again in {seconds} seconds.", ["seconds": seconds])
        }
        code = ""
    }

    /// The way out for a forgotten code: every account here signed out, and the lock gone
    /// with them.
    private func signOut() {
        leaving = true
        Task {
            // (An account that is still being brought back is waited for: it is to go too.)
            while case .starting = account.stage { try? await Task.sleep(for: .milliseconds(100)) }
            await account.signOutEveryone()
            AppLock.shared.clear()
            leaving = false
        }
    }
}

/// The lock in the settings: on with a new code, off after the code; the face or the
/// fingerprint beside it, where the device knows its owner by one.
struct AppLockSetting: View {
    @State private var setting = false
    @State private var removing = false

    var body: some View {
        let lock = AppLock.shared
        Section {
            Setting(t("App lock"),
                    lock.on ? t("On: Smaltino asks for its code when it is opened, and when it comes back after more than a minute away.")
                        : t("Off: whoever has this device unlocked can read your conversations."),
                    on: lock.on, id: "app-lock") { on in
                if on { setting = true } else { removing = true }
            }
            // (The sheets on one row, not on the section: a section hands them to each of
            // its rows, and two rows that show the same sheet close the account's screen.)
            .sheet(isPresented: $setting) { NewLockCode { setting = false } }
            .sheet(isPresented: $removing) { RemoveLock { removing = false } }
            if lock.on, let biometry = AppLock.biometryName {
                // (Read here, not only in the switch's binding: what this view reads is what
                // draws it again when it changes.)
                let chosen = lock.biometry
                ListRow(t("Open it with {biometry} too", ["biometry": biometry]),
                        trailing: .toggle(chosen, change: { lock.chooseBiometry($0) }), highlight: .card, wrap: true)
                    .accessibilityIdentifier("app-lock-biometry")
            }
        }
    }
}

/// Choosing the lock's code: typed, then typed again; two that differ lead back to the first.
private struct NewLockCode: View {
    let done: () -> Void
    @State private var first: String?
    @State private var code = ""
    @State private var differed = false
    @FocusState private var typing: Bool

    var body: some View {
        Asked(title: first == nil ? t("Choose a code") : t("Type the code again"), cancel: done,
              answer: SheetAnswer(title: first == nil ? t("Next") : t("Lock"), id: "lock-next",
                                  enabled: code.count == AppLock.digits, action: next)) {
            Section {
                Field(t("A code of {n} digits", ["n": AppLock.digits]), text: $code,
                      id: first == nil ? "lock-new-code" : "lock-new-code-again",
                      kind: .code(digits: AppLock.digits, hidden: true), row: true, focus: $typing)
            } footer: {
                // (What was wrong with the field under it, before what it is for.)
                VStack(alignment: .leading, spacing: Space.s) {
                    if differed {
                        ErrorText(t("The two were not the same: choose it again."), kind: .field, id: "lock-differ")
                    }
                    Text(t("{n} digits that only you know: Smaltino asks for them to be opened.", ["n": AppLock.digits]))
                        .formNote()
                }
            }
        }
        .presentationDetents([.medium])
        .onAppear { typing = true }
    }

    /// On to typing it again; or, typed again, the lock set, or the first step again where
    /// the two differ.
    private func next() {
        if let chosen = first {
            if chosen == code {
                AppLock.shared.set(code)
                done()
            } else {
                first = nil
                differed = true
            }
        } else {
            first = code
            differed = false
        }
        code = ""
        typing = true
    }
}

/// Taking the lock away, after its code.
private struct RemoveLock: View {
    let done: () -> Void
    @State private var code = ""
    @State private var wrong = false
    @FocusState private var typing: Bool

    var body: some View {
        // (No danger: the lock can be set again. Its answer at the bar's end, then, as any
        // sheet's.)
        Asked(title: t("Take the lock away?"), cancel: done,
              answer: SheetAnswer(title: t("Take away"), id: "lock-remove", enabled: code.count == AppLock.digits) {
                  if AppLock.shared.matches(code) {
                      AppLock.shared.clear()
                      done()
                  } else {
                      wrong = true
                      code = ""
                  }
              }) {
            Section {
                Field(t("A code of {n} digits", ["n": AppLock.digits]), text: $code, id: "lock-remove-code",
                      kind: .code(digits: AppLock.digits, hidden: true), row: true, focus: $typing)
            } footer: {
                // (Under the field it is about.)
                if wrong {
                    ErrorText(t("That is not the code."), kind: .field, id: "lock-wrong")
                }
            }
        }
        .presentationDetents([.medium])
        .onAppear { typing = true }
    }
}

/// What guards the app, put on what it shows first (SmaltinoApp.swift): it is covered while
/// it is locked, from the moment it has a window; and parental control is followed from
/// the moment an account is signed in (Parental.swift).
struct Guarded: ViewModifier {
    @Environment(Account.self) private var account

    func body(content: Content) -> some View {
        content
            .onAppear { AppLock.shared.begin(account) }
            .modifier(ParentalFollowed())
    }
}
