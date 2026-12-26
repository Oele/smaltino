import SwiftUI

/// The settings' subjects, each with a page of its own behind their list (AccountView.swift).
/// The division, the names and the drawings are the same on Android (ui/SettingsList.kt) and the
/// web (SettingsList.tsx); the raw value names them for the tests, `settings-NAME`.
enum SettingsPage: String, CaseIterable, Identifiable {
    case account, devices, security, notifications, privacy, parental, conversations, appearance, language, about

    var id: Self { self }

    /// What it is called, on its row and as its page's title.
    var title: String {
        switch self {
        case .account: t("Account")
        case .devices: t("Devices")
        case .security: t("Security")
        case .notifications: t("Notifications")
        case .privacy: t("Privacy")
        case .parental: t("Parental control")
        case .conversations: t("Conversations")
        case .appearance: t("Appearance")
        case .language: t("Language")
        case .about: t("About and help")
        }
    }

    var symbol: String {
        switch self {
        case .account: "person"
        case .devices: "laptopcomputer.and.iphone"
        case .security: "lock.shield"
        case .notifications: "bell"
        case .privacy: "hand.raised"
        case .parental: "person.2"
        case .conversations: "bubble.left.and.bubble.right"
        case .appearance: "paintpalette"
        case .language: "globe"
        case .about: "questionmark.circle"
        }
    }

    /// The subjects under the account, those that belong together in one card.
    static let groups: [[SettingsPage]] = [
        [.devices, .security],
        [.notifications, .privacy, .parental],
        [.conversations, .appearance, .language],
        [.about],
    ]
}

/// The first page of the settings, in the account's list: who is signed in, then the subjects in
/// groups, each a row with its drawing, its name and, where it says something, how it stands now.
/// A touch leads to its page (`go`).
struct SettingsRows: View {
    let session: Session
    /// The user's own name and picture, as the server has them.
    let me: Person?
    let go: (SettingsPage) -> Void

    var body: some View {
        let name = me?.displayName ?? localpart(session.userId)
        Section {
            ListRow(name, supporting: session.userId,
                    leading: .picture(session, id: session.userId, name: name, mxc: me?.avatarUrl),
                    trailing: .chevron(), highlight: .card, wrap: true) { go(.account) }
                .accessibilityIdentifier("settings-account")
        }
        ForEach(SettingsPage.groups, id: \.self) { group in
            Section {
                ForEach(group) { page in
                    ListRow(page.title, supporting: now(page), leading: .icon(page.symbol), trailing: .chevron(),
                            density: .oneLine, highlight: .card, wrap: true) { go(page) }
                        .accessibilityIdentifier("settings-\(page.rawValue)")
                }
            }
        }
    }

    /// How a subject stands now, in a word or two; nil where there is nothing to say of it, or
    /// it is not known yet.
    private func now(_ page: SettingsPage) -> String? {
        switch page {
        case .security: session.security.flatMap(safety)
        case .notifications: notifications
        case .parental: ParentalControl.shared.status.enabled ? t("On") : t("Off")
        case .appearance: appearance
        case .language: Language.all.first { $0.0 == Language.chosen }?.1 ?? t("As the device has it")
        case .about: installedVersion()
        case .account, .devices, .privacy, .conversations: nil
        }
    }

    private func safety(_ security: Security) -> String? {
        if security.device == .unknown || security.recovery == .unknown { return nil }
        if security.device == .unverified || security.recovery == .incomplete { return t("Not verified") }
        return security.recovery == .disabled ? t("No recovery key") : t("Verified")
    }

    /// Whether notifications are on, and in how many rooms they are not (where the whole list of
    /// rooms is known).
    private var notifications: String {
        guard Push.built, Push.shared.on else { return t("Off") }
        let muted = session.hasMore ? 0 : session.rooms.filter { $0.isMuted && $0.membership == .joined }.count
        return muted == 0 ? t("On") : muted == 1 ? t("On, except 1 room") : t("On, except {n} rooms", ["n": muted])
    }

    /// Light or dark as it is chosen, after the theme's name where that is not smaltino's own.
    private var appearance: String {
        let look = Look.shared
        guard let named = ThemeRoles.offered.first(where: { $0.id == look.theme && look.known }) else { return look.brightness.name }
        // (Black is dark in a known scheme.)
        return named.light ? "\(named.name), \((look.brightness == .black ? Brightness.dark : look.brightness).name)" : named.name
    }
}

/// Over the settings' list, what asks for something to be done: that the account's identity was
/// replaced on another device, this device to be confirmed or recovery to be set up (as over the
/// rooms: RoomsView.swift, `notices`), and that notifications were asked for and do not arrive.
/// Nothing where there is nothing to say.
struct SettingsNotices: View {
    let session: Session
    /// Opens the security of the account, where the first three are done.
    let secure: () -> Void
    let go: (SettingsPage) -> Void
    /// What was found of push (PushStatus.swift); nil until it was looked at.
    let found: PushCheck?

    /// Whether notifications are wanted here and do not arrive: iOS does not let the app show
    /// them, or nothing wakes this device for them. The page of notifications says why.
    private var silent: Bool {
        guard Push.built, Push.shared.wanted == true else { return false }
        return Push.shared.refused || found == .noToken || found == .notKnown
    }

    var body: some View {
        let replaced = session.security?.replaced
        let advised = replaced == nil ? session.security.flatMap(advice) : nil
        if replaced != nil || advised != nil || silent {
            Section {
                VStack(spacing: Space.s) {
                    if let replaced {
                        ReplacedBanner(replaced: replaced, placement: .card, yes: secure, no: { go(.devices) })
                    } else if let advised {
                        Banner(tone: .warning, text: advised.text, symbol: advised.symbol, placement: .card, id: "settings-advice",
                               actions: [BannerAction(title: advised.action, id: "settings-advice-act", main: true, act: secure)])
                    }
                    if silent {
                        Banner(tone: .warning, text: t("Notifications do not arrive on this device."), symbol: "bell.slash",
                               placement: .card, id: "settings-silent",
                               actions: [BannerAction(title: t("See why"), id: "settings-silent-act", main: true) { go(.notifications) }])
                    }
                }
                .listRowInsets(EdgeInsets())
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
            }
        }
    }
}

/// The page Security: the way to verifying this device and the recovery key, with what that asks
/// for (if anything) under it, a sheet of its own (SecurityView.swift); and the lock over the app
/// on this device (Lock.swift).
struct SafetyPage: View {
    let session: Session
    let secure: () -> Void

    var body: some View {
        Form {
            Group {
                Section {
                    ListRow(t("Verification and recovery"), supporting: session.security.flatMap(advice)?.text, leading: .icon("lock.shield"),
                            density: .oneLine, highlight: .card, wrap: true, action: secure)
                        .accessibilityIdentifier("security")
                }
                AppLockSetting()
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(SettingsPage.security.title)
        .navigationBarTitleDisplayMode(.inline)
    }
}
