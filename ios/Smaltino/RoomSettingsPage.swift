import SwiftUI

// The choices of a room's settings, in the order they are offered, each with the name the
// tests know it by. As on Android (ui/RoomSettings.kt).

/// Who may join: those the room is offered (the core says which: those for the members of a
/// space where there is a space to name and the room's version knows the rule), and the one
/// it has among them, each with the space it names. Of a space, in words that do not speak of a room.
private func joiningChoices(_ now: RoomSettings, isSpace: Bool) -> [(Joining, String, String)] {
    let space = now.joiningSpace ?? ""
    let all: [(Joining, String, String)] = [
        (.invited, "invited", t("Only people who are invited")),
        (.anyone, "anyone", isSpace ? t("Anyone who has the address or finds the space") : t("Anyone who has the address or finds the room")),
        (.asking, "asking", isSpace ? t("Anyone may ask; someone in the space lets them in") : t("Anyone may ask; someone in the room lets them in")),
        (.spaceMembers, "space-members", t("Members of {space}", ["space": space])),
        (.askingOrSpaceMembers, "asking-space-members", t("Members of {space}; anyone else may ask", ["space": space])),
    ]
    return all.filter { now.joiningChoices.contains($0.0) || now.joining == $0.0 }
}

private func historyChoices() -> [(History, String, String)] {
    [
        (.sinceJoined, "joined", t("Members, from when they joined")),
        (.sinceInvited, "invited", t("Members, from when they were invited")),
        (.everything, "everything", t("Members, all of it")),
        (.anyone, "anyone", t("Anyone, without being in the room")),
    ]
}

/// What each thing in a room takes, in the order it is listed: what it is called, the name
/// the tests know it by, and where it stands among the levels.
private func levelChoices(isSpace: Bool) -> [(String, String, WritableKeyPath<Levels, Role>)] {
    let all: [(String, String, WritableKeyPath<Levels, Role>)] = [
        (t("Write messages"), "say", \.say),
        (t("Invite people"), "invite", \.invite),
        (t("Remove people"), "remove", \.remove),
        (t("Ban people"), "ban", \.ban),
        (t("Delete what others wrote"), "delete", \.delete),
        (t("Change name, topic and picture"), "describe", \.describe),
        (t("Change these settings"), "settings", \.settings),
    ]
    // Nobody writes in a space: what goes for messages says nothing there.
    return isSpace ? all.filter { $0.1 != "say" && $0.1 != "delete" } : all
}

/// The two pages a room's settings are on, as Element X has them: who may come in and read,
/// its address, encryption and version (`security`); and what it takes to do each thing (`roles`).
enum SettingsPart {
    case security, roles
}

/// How a room is run: who may come in, who may read what was said before, its address and
/// whether the server lists it, encryption ("Security & privacy"); or what it takes to do each
/// thing ("Roles & permissions"), as `part` says. Each choice is made at once, and the
/// settings are read again after it; what the user may not change is shown and cannot be
/// touched. A page behind the room's info, as its people and files are; with the room's
/// version, and for those who may the way to a newer one: a new room in its place. As on
/// Android (ui/RoomSettings.kt): the choices rows with their mark where the rows' drawings
/// stand, being listed a setting (a row with its switch), switching encryption on and
/// upgrading rows with their drawings, under headers in the primary colour.
struct RoomSettingsPage: View {
    let session: Session
    let roomId: String
    var part: SettingsPart = .security
    /// Whether it is a space (SpaceInfo.swift), which has no messages: what is about those is left out.
    var isSpace = false

    @State private var settings: RoomSettings?
    @State private var problem: String?
    /// One change at a time.
    @State private var busy = false
    /// The address as it is written in its field.
    @State private var address = ""
    /// Whether switching encryption on is being asked about.
    @State private var encrypting = false
    /// Whether upgrading the room is being asked about.
    @State private var upgrading = false
    /// Whether the system is asked for less motion: the page then goes to what the server
    /// refused at once.
    @Environment(\.accessibilityReduceMotion) private var reduced

    private var client: Client { session.client }

    /// All that is on the page.
    private var form: some View {
        Form {
            // (What the server refused; or, where the settings could not be had, why, with the
            // way to ask again.)
            if let problem {
                ErrorText(problem, id: "settings-problem", retry: settings == nil ? askAgain : nil)
                    .id(Self.problemRow)
                    .raised()
            }
            if let now = settings, part == .roles {
                levels(now)
            } else if let now = settings {
                Section {
                    ForEach(joiningChoices(now, isSpace: isSpace), id: \.1) { joining, name, words in
                        ChoiceRow(label: words, chosen: now.joining == joining, id: "joining-\(name)") {
                            if now.joining != joining { change { try await client.setJoining(roomId: roomId, joining: joining) } }
                        }
                    }
                    if now.joining == .other {
                        Text(t("A rule of another kind, set elsewhere")).foregroundStyle(Theme.onSurfaceVariant)
                    }
                } header: {
                    SettingsHeader(t("Who may join"), id: "joining-head")
                }
                .disabled(busy || !now.maySetJoining)
                .raised()
                if !isSpace {
                    Section {
                        ForEach(historyChoices(), id: \.1) { history, name, words in
                            ChoiceRow(label: words, chosen: now.history == history, id: "history-\(name)") {
                                if now.history != history { change { try await client.setHistory(roomId: roomId, history: history) } }
                            }
                        }
                    } header: {
                        SettingsHeader(t("Who may read what was said before"), id: "history-head")
                    } footer: {
                        Text(t("A change holds for what is said from now on.")).formNote()
                    }
                    .disabled(busy || !now.maySetHistory)
                    .raised()
                }
                Section {
                    TextField(t("Address"), text: $address, prompt: .quiet(verbatim: "#name:your.server"))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.URL)
                        .accessibilityLabel(t("Address"))
                        .accessibilityIdentifier("room-address")
                    let typed = address.trimmed
                    if now.maySetAddress && typed != (now.address ?? "") {
                        Button(typed.isEmpty ? t("Remove address") : t("Save address")) {
                            change { try await client.setAddress(roomId: roomId, address: typed.isEmpty ? nil : typed) }
                        }
                        .accessibilityIdentifier("save-address")
                    }
                    ListRow(t("Listed in the server's room directory"),
                            trailing: .toggle(now.listed, change: { listed in
                                change { try await client.setListed(roomId: roomId, listed: listed) }
                            }),
                            highlight: .card, wrap: true)
                        .accessibilityIdentifier("room-listed")
                } header: {
                    SettingsHeader(t("Address"), id: "address-head")
                }
                .disabled(busy || !now.maySetAddress)
                .raised()
                if !isSpace {
                    Section {
                        if now.encrypted {
                            Text(t("Encrypted end to end. That cannot be switched off."))
                                .accessibilityIdentifier("room-encrypted")
                        } else {
                            Text(t("Not encrypted.")).accessibilityIdentifier("room-not-encrypted")
                            if now.mayEncrypt {
                                ListRow(t("Switch encryption on…"), leading: .icon("lock"), density: .oneLine, highlight: .card, wrap: true) {
                                    encrypting = true
                                }
                                .disabled(busy)
                                .accessibilityIdentifier("encrypt-room")
                            }
                        }
                        if let version = now.version {
                            Text(t("Room version {version}.", ["version": version]))
                                .foregroundStyle(Theme.onSurfaceVariant)
                                .accessibilityIdentifier("room-version")
                            // The way to a newer one, for those who may: a new room in its place.
                            if now.mayUpgrade, let newer = now.upgradeTo {
                                ListRow(t("Upgrade to version {version}…", ["version": newer]), leading: .icon("arrow.up.circle"),
                                        density: .oneLine, highlight: .card, wrap: true) { upgrading = true }
                                    .disabled(busy)
                                    .accessibilityIdentifier("upgrade-room")
                            }
                        }
                    }
                    .raised()
                }
            }
        }
        .surfaces()
        // While the settings come: a spinner over the page.
        .overlay { if settings == nil && problem == nil { LoadingView() } }
    }

    /// What it takes to do each thing: the page "Roles & permissions".
    private func levels(_ now: RoomSettings) -> some View {
        Section {
            ForEach(levelChoices(isSpace: isSpace), id: \.1) { label, name, level in
                Picker(label, selection: Binding(
                    get: { now.levels[keyPath: level] },
                    set: { role in
                        var levels = now.levels
                        levels[keyPath: level] = role
                        change { try await client.setLevels(roomId: roomId, before: now.levels, levels: levels) }
                    })) {
                    Text(t("Everyone")).tag(Role.member)
                    Text(t("Moderators and admins")).tag(Role.moderator)
                    Text(t("Admins only")).tag(Role.admin)
                }
                .accessibilityIdentifier("level-\(name)")
            }
        } header: {
            SettingsHeader(t("Who may…"), id: "levels-head")
        }
        .disabled(busy || !now.maySetLevels)
        .raised()
    }

    /// The name of the line that says what went wrong, to go to it.
    private static let problemRow = "problem"

    var body: some View {
        // What the server refused is said at the top of the page: the page goes there, from
        // wherever on it the choice was made.
        ScrollViewReader { reader in
            form.onChange(of: problem) { _, now in
                if now != nil { withAnimation(reduced ? nil : .default) { reader.scrollTo(Self.problemRow, anchor: .top) } }
            }
        }
        .navigationTitle(part == .roles ? t("Roles & permissions") : t("Security & privacy"))
        .navigationBarTitleDisplayMode(.inline)
        .task {
            do {
                try await load()
            } catch {
                problem = said(error)
            }
        }
        .alert(t("Switch encryption on…"), isPresented: $encrypting) {
            Button(t("Switch on")) { change { try await client.encryptRoom(roomId: roomId) } }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Switch encryption on? It cannot be switched off again, and what was said before stays unencrypted."))
        }
        .alert(t("Upgrade this room?"), isPresented: $upgrading) {
            Button(t("Upgrade"), action: upgrade)
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Upgrade to version {version}? A new room is made in its place, and its members are invited to it. This room stays, with what was said in it, and leads to the new one.",
                   ["version": settings?.upgradeTo ?? ""]))
        }
    }

    /// Asks for the settings again, which could not be had: the spinner while it answers.
    private func askAgain() {
        Task { await again() }
    }

    private func again() async {
        problem = nil
        do {
            try await load()
        } catch {
            problem = said(error)
        }
    }

    private func load() async throws {
        let now = try await client.roomSettings(roomId: roomId)
        settings = now
        address = now.address ?? ""
    }

    /// Moves the room to the newer version, and goes to the room that takes its place.
    private func upgrade() {
        busy = true
        problem = nil
        Task {
            do {
                let newer = try await client.upgradeRoom(roomId: roomId)
                busy = false
                openRoom(newer)
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }

    /// One change at a time, and the settings are read again after each: what the room says
    /// is what is shown.
    private func change(_ what: @escaping () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await what()
            } catch {
                problem = said(error)
            }
            // (If they cannot be read again, what was shown stays.)
            try? await load()
            busy = false
        }
    }
}
