import ImageIO
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// The account looked at closely, from the person over the rooms: who is signed in, with
/// their name and picture to change; the ways to the settings, the safety of the account
/// and its devices; signing out; the other accounts signed in here, and adding one; the
/// account itself (its password, deleting it, its email addresses); and what this is. As Android's account screen (ui/Account.kt), which has
/// these under four tabs: here each is a page that slides in.
struct AccountView: View {
    @Environment(Account.self) private var account
    @Environment(\.dismiss) private var dismiss
    let session: Session
    /// Whether to open at once at the settings' choice of when pictures show (MediaOffer.swift).
    var atPictures = false
    /// Whether to open at once at the devices: the account's new identity is not the user's (ReplacedView.swift).
    var atDevices = false

    /// The user's own name and picture, as the server has them.
    @State private var me: Person?
    @State private var naming = false
    @State private var photo: PhotosPickerItem?
    @State private var busy = false
    @State private var problem: String?
    @State private var securing = false
    /// Whether the security sheet is to ask at once about starting over with a new identity
    /// (from what to do where somebody else replaced it: ReplacedView.swift).
    @State private var startingOver = false
    @State private var weighing = false
    @State private var leaving = false
    /// The page behind this one that is open.
    @State private var page: AccountPage?
    /// Whether a page was opened at once, as `atPictures` or `atDevices` asks.
    @State private var openedAt = false
    @State private var report: DiagnosticReport?
    /// What signing out would cost, once asked: a question in an alert, or, whether the
    /// user has the recovery key, on a sheet where the key can be checked.
    @State private var question: SignOutRisk?
    /// Recovery set up from that question: the security sheet closes once the key is
    /// saved, and the question comes back.
    @State private var settingUp = false
    @State private var askAgain = false
    /// What the server says of the account itself: its own page, its email addresses.
    @State private var facts = AccountFacts()

    private var name: String { me?.displayName ?? localpart(session.userId) }

    var body: some View {
        NavigationStack {
            List {
                Group {
                    if let problem {
                        ErrorText(problem, id: "account-problem")
                    }
                    profile
                    places
                    Section {
                        Button(role: .destructive) {
                            askToSignOut()
                        } label: {
                            DangerWords(leaving ? t("Signing out…") : t("Sign out"))
                        }
                        .disabled(leaving || weighing)
                        .accessibilityIdentifier("sign-out")
                    }
                    // The other accounts here, and the way to a further one (AccountsSection.swift).
                    AccountsSection(session: session)
                    AccountItself(session: session, facts: facts)
                    Section {
                        Fact(t("Account"), session.userId).accessibilityIdentifier("about-account")
                        Fact(t("This device"), session.client.deviceId()).accessibilityIdentifier("about-device")
                        Fact(t("Version"), version).accessibilityIdentifier("about-version")
                        ListRow(t("Report a problem"), leading: .icon("ladybug"), density: .oneLine, highlight: .card, wrap: true) {
                            report = DiagnosticReport(text: "Smaltino iOS \(version)\n\(session.client.diagnosticLog())")
                        }
                        .accessibilityIdentifier("about-report")
                        // Where to turn, as both app stores ask an app to say in it; as on the web and Android.
                        LinkFact(t("Contact"), ProjectSite.contact, symbol: "envelope",
                                 to: URL(string: "mailto:\(ProjectSite.contact)")!)
                            .accessibilityIdentifier("about-contact")
                        LinkFact(t("Help"), "smaltino.org/help", symbol: "questionmark.circle", to: ProjectSite.help)
                            .accessibilityIdentifier("about-help")
                        LinkFact(t("Community rules"), "smaltino.org/terms", symbol: "book", to: ProjectSite.rules)
                            .accessibilityIdentifier("about-rules")
                        LinkFact(t("Privacy policy"), "smaltino.org/privacy", symbol: "hand.raised", to: ProjectSite.privacy)
                            .accessibilityIdentifier("about-privacy")
                        // What the app holds that others made, and under which licences (Licences.swift).
                        ListRow(t("Open-source licences"), leading: .icon("doc.text"), trailing: .chevron(), density: .oneLine,
                                highlight: .card) { page = .licences }
                            .accessibilityIdentifier("about-licences")
                    } header: {
                        SectionHeader(t("About"), tone: .primary, inCards: true).accessibilityIdentifier("about-head")
                    }
                }
                .raised()
            }
            .surfaces()
            .navigationTitle(t("Account"))
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(item: $page) { page in
                switch page {
                case .settings: SettingsView(session: session, sought: atPictures)
                case .devices:
                    DevicesView(session: session) {
                        startingOver = true
                        securing = true
                    }
                case .licences: LicencesView()
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("account-close")
                }
            }
            .task { me = try? await session.client.profile() }
            .task { await facts.ask(session.client) }
            // (Opened at the choice of pictures: at the settings at once, which back leads from. Or at the devices.)
            .onAppear {
                guard atPictures || atDevices, !openedAt else { return }
                openedAt = true
                var at = Transaction()
                at.disablesAnimations = true
                withTransaction(at) { page = atPictures ? .settings : .devices }
            }
            .sheet(item: $report) { DiagnosticSheet(report: $0) }
            .sheet(isPresented: $naming) {
                NameSheet(name: me?.displayName ?? "") { name in
                    naming = false
                    guard let name else { return }
                    attempt { try await session.client.setDisplayName(name: name) }
                }
            }
            .sheet(isPresented: $securing, onDismiss: {
                settingUp = false
                startingOver = false
                if askAgain {
                    askAgain = false
                    askToSignOut()
                }
            }) {
                SecurityView(session: session, keySaved: settingUp ? {
                    askAgain = true
                    securing = false
                } : nil, startOver: $startingOver)
            }
            // Asked before signing out, always, as on Android and the web: with what it would cost
            // where messages can be lost, as an alert, or the recovery key on a sheet of its own
            // (SignOutKeySheet).
            .alert(signOutTitle(question),
                   isPresented: Binding(get: { question != nil && question != .keyNeeded },
                                        set: { if !$0, question != .keyNeeded { question = nil } })) {
                if question == .lastDevice {
                    Button(t("Set up recovery")) {
                        settingUp = true
                        securing = true
                    }
                    .accessibilityIdentifier("sign-out-set-up")
                    Button(t("Sign out anyway"), role: .destructive) { signOut() }
                        .accessibilityIdentifier("sign-out-anyway")
                } else {
                    Button(t("Sign out")) { signOut() }.accessibilityIdentifier("sign-out-confirm")
                }
                Button(t("Cancel"), role: .cancel) {}.accessibilityIdentifier("sign-out-cancel")
            } message: {
                Text(signOutMessage(question, session))
            }
            .sheet(isPresented: Binding(get: { question == .keyNeeded }, set: { if !$0 { question = nil } })) {
                SignOutKeySheet(session: session, cancel: { question = nil }, signOut: signOut)
            }
            // Comparing emoji, begun from the devices here or asked for by another device,
            // is done on the security screen, over whatever page is open.
            .onChange(of: session.verification != .idle) { _, begun in
                if begun { securing = true }
            }
            .onChange(of: photo) { _, picked in
                guard let picked else { return }
                photo = nil
                attempt {
                    guard let data = try? await picked.loadTransferable(type: Data.self), let picture = ownPicture(data) else {
                        throw ClientError.Failed(message: t("That picture could not be read."))
                    }
                    _ = try await session.client.setAvatar(mime: "image/jpeg", bytes: picture)
                }
            }
        }
    }

    /// The user's own name and picture, and the ways to change them.
    @ViewBuilder private var profile: some View {
        Section {
            HStack(spacing: Space.l) {
                Avatar(session: session, id: session.userId, name: name, mxc: me?.avatarUrl, size: 56)
                VStack(alignment: .leading, spacing: Space.xxs) {
                    Text(name).font(.titleMedium).lines(2).accessibilityIdentifier("own-name-shown")
                    Text(session.userId).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant)
                }
            }
            .padding(.vertical, Space.xs)
            // Suspended: the profile cannot be changed, and it says why (Restricted.swift).
            Group {
                Button(t("Change name")) { naming = true }
                    .accessibilityIdentifier("change-name")
                PhotosPicker(selection: $photo, matching: .images) { Text(t("Change picture")) }
                    .accessibilityIdentifier("change-picture")
                OwnStatus(session: session)
            }
            .disabled(session.account == .suspended)
            if session.account == .suspended { ErrorText(suspendedWords(), id: "profile-suspended") }
        }
        .disabled(busy)
    }

    /// The pages behind this one, each a row with its drawing, as a room's info has its own
    /// (`ListRow`): the settings and the devices slide in, with a chevron; the security is a
    /// sheet of its own, with what the safety of the account asks for (if anything) under it.
    @ViewBuilder private var places: some View {
        Section {
            ListRow(t("Settings"), leading: .icon("gearshape"), trailing: .chevron(), density: .oneLine, highlight: .card) {
                page = .settings
            }
            .accessibilityIdentifier("settings")
            ListRow(t("Security"), supporting: session.security.flatMap(advice)?.text, leading: .icon("lock.shield"),
                    density: .oneLine, highlight: .card, wrap: true) { securing = true }
                .accessibilityIdentifier("security")
            ListRow(t("Devices"), leading: .icon("laptopcomputer.and.iphone"), trailing: .chevron(), density: .oneLine,
                    highlight: .card) { page = .devices }
                .accessibilityIdentifier("devices")
        }
    }

    /// The build number and commit, in the same order as on Android and the web.
    private var version: String {
        guard Build.version != "dev",
              let number = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String,
              !number.isEmpty else { return Build.version }
        return "\(number) (\(Build.version))"
    }

    /// Asks first, with what signing out would cost.
    private func askToSignOut() {
        weighing = true
        Task {
            question = await session.client.signOutRisk()
            weighing = false
        }
    }

    private func signOut() {
        question = nil
        leaving = true
        Task { await account.signOut(session) }
    }

    /// Runs what a button asks of the core, one thing at a time; says what went wrong, and
    /// asks the server for the name and picture again.
    private func attempt(_ action: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await action()
                me = try? await session.client.profile()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// Snapshot the allowlisted entries when the user asks. Later sync changes must
/// never change what is copied or shared from the preview.
private struct DiagnosticReport: Identifiable {
    let id = UUID()
    let text: String
}

private struct DiagnosticSheet: View {
    @Environment(\.dismiss) private var dismiss
    let report: DiagnosticReport
    @State private var copied = false

    /// Both take what is shown, and only when they are touched.
    @ViewBuilder private var actions: some View {
        Button {
            UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: report.text]], options: [.localOnly: true])
            copied = true
            UIAccessibility.post(notification: .announcement, argument: t("Copied"))
        } label: {
            Label(copied ? t("Copied") : t("Copy log"), systemImage: copied ? "checkmark" : "doc.on.doc")
        }
        .buttonStyle(.filledPrimary)
        .accessibilityIdentifier("report-copy")
        ShareLink(item: report.text) { Label(t("Share"), systemImage: "square.and.arrow.up") }
            .buttonStyle(.borderedPrimary)
            .accessibilityIdentifier("report-share")
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Space.l) {
                    Text(t("Only the app version and recent sync status changes are included. Nothing is sent automatically."))
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurface)
                        .accessibilityIdentifier("report-explanation")
                    Text(verbatim: report.text)
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurface)
                        .monospaced()
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(Space.m)
                        .background(Theme.surfaceContainerHighest, in: RoundedRectangle(cornerRadius: Radius.s))
                        .accessibilityIdentifier("report-preview")
                    // Beside each other where both fit, under each other in large text.
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: Space.m) { actions }
                        VStack(alignment: .leading, spacing: Space.m) { actions }
                    }
                }
                .padding(Space.l)
            }
            .background(Theme.surface)
            .navigationTitle(t("Report a problem"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("report-close")
                }
            }
        }
    }
}

/// The pages behind the account's that slide in.
private enum AccountPage: Hashable, Identifiable {
    case settings, devices, licences
    var id: Self { self }
}

/// Something that is so: a row of what it is, with its value under it, to read and to copy.
struct Fact: View {
    let label: String
    let value: String

    init(_ label: String, _ value: String) {
        self.label = label
        self.value = value
    }

    var body: some View {
        ListRow(label, supporting: value, highlight: .card, wrap: true, selectable: true)
    }
}

/// A row that leads out of the app, to a page of the project's site (in the browser) or a mail
/// to it (in the mail app): what it is, and where.
struct LinkFact: View {
    @Environment(\.openURL) private var openURL
    let label: String
    let value: String
    let symbol: String
    let to: URL

    init(_ label: String, _ value: String, symbol: String, to: URL) {
        self.label = label
        self.value = value
        self.symbol = symbol
        self.to = to
    }

    var body: some View {
        ListRow(label, supporting: value, leading: .icon(symbol),
                trailing: .control(AnyView(Image(systemName: "arrow.up.right").foregroundStyle(Theme.onSurfaceVariant)
                    .accessibilityHidden(true))),
                highlight: .card, wrap: true) { openURL(to) }
            .accessibilityAddTraits(.isLink)
    }
}

/// A question asked on a sheet of its own: a form under a title, with a way out of it at its
/// bar's start, and its answer (`answer`, where it has one there) at its end, as iOS's own
/// sheets have them (Buttons.swift). An answer that cannot be undone stays a red row at the
/// form's end, in `content`. Its rows are solid (`solidRows`), also where the sheet stands at
/// half height, which iOS draws as glass.
struct Asked<Content: View>: View {
    let title: String
    let cancel: () -> Void
    var answer: SheetAnswer?
    @ViewBuilder let content: Content

    var body: some View {
        NavigationStack {
            Form {
                Group { content }.solidRows()
            }
            .surfaces()
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel"), action: cancel).onGlass().accessibilityIdentifier("cancel")
                }
                if let answer {
                    ToolbarItem(placement: .confirmationAction) { answer }
                }
            }
        }
    }
}

/// The user's own name, to change: `done` is given the new one, or nil when it was left.
private struct NameSheet: View {
    @State var name: String
    let done: (String?) -> Void
    @FocusState private var naming: Bool

    var body: some View {
        Asked(title: t("Your name"), cancel: { done(nil) },
              answer: SheetAnswer(title: t("Save"), id: "own-name-save", enabled: !name.trimmed.isEmpty) { done(name.trimmed) }) {
            TextField(t("Name"), text: $name, prompt: .quiet(t("Name")))
                .autocorrectionDisabled()
                .focused($naming)
                .focusedAtOnce($naming)
                .accessibilityLabel(t("Name"))
                .accessibilityIdentifier("own-name")
        }
        .presentationDetents([.medium])
    }
}

/// The title of what is asked before signing out, always (chosen on 26 December 2026) and once;
/// under it `signOutMessage`.
func signOutTitle(_ risk: SignOutRisk?) -> String {
    switch risk {
    case .lastDevice: t("Sign out without recovery?")
    case .keyNeeded: t("Do you have your recovery key?")
    default: t("Sign out?")
    }
}

/// What signing out would cost, in the words of Android and the web; where nothing can be lost,
/// only of which account.
@MainActor func signOutMessage(_ risk: SignOutRisk?, _ session: Session) -> String {
    switch risk {
    case .lastDevice: t("This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again.")
    case .otherDevices: t("There is no recovery key, so your encrypted messages stay readable on your other devices only.")
    case .keyNeeded: t("You need it to read your encrypted messages when you sign in again.")
    default: t("You are signing out of {account} on this device.", ["account": session.userId])
    }
}

/// Whether the user has the recovery key, asked before signing out where the account has
/// one, as Android and the web ask it: the key can be typed in and checked right here (by
/// the core, which does not use it), and signing out is the sheet's main action.
private struct SignOutKeySheet: View {
    let session: Session
    let cancel: () -> Void
    let signOut: () -> Void
    /// The key: typed in once asked for, and what the last check of it said.
    @State private var checking = false
    @State private var key = ""
    @State private var busy = false
    @State private var right: Bool?
    @State private var problem: String?
    @FocusState private var typing: Bool

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    Section {
                        Text(signOutTitle(.keyNeeded))
                            .font(.titleMedium)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("sign-out-key-question")
                        Text(signOutMessage(.keyNeeded, session))
                    }
                    Section {
                        if checking {
                            // Hidden as it is typed, until its eye shows it (Fields.swift).
                            Field(t("Recovery key"), text: $key, id: "sign-out-key", kind: .key(lines: 3), row: true, focus: $typing)
                                .disabled(right == true)
                                .onSubmit(check)
                                .onChange(of: key) { right = nil }
                                .onAppear { typing = true }
                        }
                        if right == true {
                            Text(t("That is your recovery key.")).accessibilityIdentifier("sign-out-key-right")
                        } else if right == false {
                            ErrorText(t("That is not your recovery key."), kind: .field, id: "sign-out-key-wrong")
                        }
                        if let problem { ErrorText(problem) }
                        // Asks for the key first, then checks what was typed (as Return does).
                        if right != true {
                            Button(busy ? t("Checking…") : t("Check my key")) {
                                if checking { check() } else { checking = true }
                            }
                            .disabled(busy || (checking && key.trimmed.isEmpty))
                            .accessibilityIdentifier("sign-out-check")
                        }
                    }
                }
                .raised()
            }
            .surfaces()
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel"), action: cancel).onGlass().accessibilityIdentifier("sign-out-cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Sign out"), action: signOut).onGlass().accessibilityIdentifier("sign-out-confirm")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func check() {
        guard checking, !key.trimmed.isEmpty, !busy else { return }
        busy = true
        problem = nil
        right = nil
        Task {
            do {
                right = try await session.client.checkRecoveryKey(recoveryKey: key)
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}
