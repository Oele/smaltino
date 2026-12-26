import SwiftUI

/// Someone's presence in a few words; nil where there is nothing to say. As on Android
/// (ui/Presence.kt).
func presenceLine(_ presence: Presence?, now: Date = .now) -> String? {
    switch presence {
    case nil: return nil
    case .online: return t("Online")
    case .away: return t("Away")
    case let .offline(ago):
        guard let ago else { return nil }
        let then = max(0, now.timeIntervalSince1970 * 1000 - Double(ago))
        return t("Last seen {when}", ["when": recency(UInt64(then), now: now)])
    }
}

/// What is asked about before it is done to someone.
private enum Asking: String, Identifiable {
    case remove, ban, report
    var id: String { rawValue }
}

/// Someone in a room, looked at closely, and what can be done about them from here: write
/// to them, verify them, give them a role, take them out of the room, ban them or lift a
/// ban, ignore them, report them. Only what the core says the user may do is offered. Shown
/// as a member of the room if they are one; otherwise as the room last knew them, or as the
/// server knows them. As on Android (ui/RoomDetails.kt, PersonDialog): what can be done, a
/// row of one line each with the drawing of their menu (PersonMenu.swift), taking them out,
/// banning and reporting them in the error colour, as in the menu; in iOS's own cards, as a
/// page of its kind is (the design inventory's 6.4).
struct PersonPage: View {
    let session: Session
    let roomId: String
    let userId: String
    /// The room's details, kept up to date by whoever shows this page.
    let info: RoomInfo
    /// What is asked or begun at once, from their menu in the conversation (PersonMenu.swift).
    var start: PersonAsk?
    /// Whether it is a space they are looked at in, and not a room: the page speaks of that, and
    /// nobody is slapped there (SpaceInfo.swift).
    var inSpace = false
    /// Called when the page is done with: they were taken out, banned, slapped, or written to.
    let done: () -> Void

    /// Them as the server knows them, for someone who is not in the room.
    @State private var stranger: Person?
    /// How they stand to the room, in it or not; nil until the core has said.
    @State private var standing: Standing?
    /// Whether the user may give roles in this room.
    @State private var mayGiveRoles = false
    @State private var presence: Presence?
    @State private var status: Status?
    /// Whether the user ignores them, as last heard or as just chosen here.
    @State private var ignored: Bool?
    /// The role just given here, until the room says the same.
    @State private var given: Role?
    /// Why a role could not be given.
    @State private var roleRefused: String?
    @State private var asking: Asking?
    @State private var reason = ""
    @State private var reported = false
    /// Reported to a server that takes no reports of people (older than Matrix 1.14).
    @State private var notTaken = false
    @State private var problem: String?
    /// The call to them that was asked for here, while it is got ready (PersonCalls.swift).
    @State private var calling: PersonCallAsked?
    /// Whether they were asked to verify from here, and the comparing is followed.
    @State private var verifying = false
    /// Whose identity changed in the room: said of them where the user had verified them.
    @State private var changes = IdentityChanges()

    private var client: Client { session.client }
    private var room: RoomSummary? { session.rooms.first { $0.id == roomId } }

    private var member: Member {
        if let member = info.details?.members.first(where: { $0.userId == userId }) { return member }
        if let banned = info.details?.banned.first(where: { $0.userId == userId }) {
            return Member(userId: userId, displayName: banned.displayName, avatarUrl: banned.avatarUrl,
                          membership: .banned, role: .member, isOwn: false, removable: false, verified: nil)
        }
        // Someone who wrote here once, or is named in a message, need not be in the room.
        return Member(userId: userId, displayName: stranger?.displayName, avatarUrl: stranger?.avatarUrl,
                      membership: .left, role: .member, isOwn: userId == session.userId, removable: false, verified: nil)
    }

    var body: some View {
        let member = member
        let name = member.displayName ?? standing?.displayName ?? localpart(userId)
        let invited = member.membership == .invited
        // (Nothing is said of where they stand before the room's people are known.)
        let absent = info.details != nil && member.membership != .invited && member.membership != .joined
        let banned = standing?.membership == .banned
        let removal = invited ? t("Take back invitation") : inSpace ? t("Remove from space") : t("Remove from room")
        List {
            Section {
                WholePoints {
                    VStack(spacing: Space.s) {
                        OwnPicture(session: session, id: userId, name: name, mxc: member.avatarUrl ?? standing?.avatarUrl, size: 88)
                        Text(name).font(.titleLarge).multilineTextAlignment(.center)
                            .accessibilityIdentifier("person-name")
                        Text(userId).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).lines(2).multilineTextAlignment(.center)
                            .textSelection(.enabled)
                            .accessibilityIdentifier("person-id")
                        // Their status, of their own words (TheirStatus.swift).
                        if let line = statusLine(status) {
                            Text(line).multilineTextAlignment(.center).accessibilityIdentifier("person-status")
                        }
                        if let line = presenceLine(presence) {
                            Text(line).font(.bodyMedium).accessibilityIdentifier("person-presence")
                        }
                        if let marks = marks(member, trust: false) {
                            Text(marks).font(.labelMedium).accessibilityIdentifier("person-marks")
                        }
                        // In the mark that the info of a conversation of two has for it.
                        if member.verified == true {
                            RoomMark(words: t("Verified"), symbol: "checkmark.shield.fill", id: "person-verified")
                        } else if let lost = changes.lost(userId) {
                            LostMark(change: lost, id: "person-lost")
                        }
                        if absent {
                            Text(notHere(banned: banned))
                                .font(.bodySmall)
                                .foregroundStyle(Theme.onSurfaceVariant)
                                .multilineTextAlignment(.center)
                                .accessibilityIdentifier("person-standing")
                        }
                        // By voice or by video, in the conversation with just them (PersonCalls.swift).
                        if !member.isOwn {
                            PersonCallButtons(session: session, person: userId, asked: $calling)
                        }
                    }
                    .frame(maxWidth: .infinity)
                }
                .listRowBackground(Color.clear)
            }
            if let problem {
                ErrorText(problem, id: "person-problem").raised()
            }
            // Their role, for those who may give roles: not one's own, and not the creator's.
            if mayGiveRoles && !member.isOwn && !invited && !absent && member.role != .creator {
                Section {
                    Picker(t("Role"), selection: Binding(get: { given ?? member.role }, set: { give($0) })) {
                        Text(t("Member")).tag(Role.member)
                        Text(t("Moderator")).tag(Role.moderator)
                        Text(t("Admin")).tag(Role.admin)
                    }
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("role")
                    .chipsAtLargeText(t("Role"), id: "role",
                                      options: [(Role.member, t("Member")), (.moderator, t("Moderator")), (.admin, t("Admin"))],
                                      chosen: given ?? member.role) { give($0) }
                    if let roleRefused {
                        ErrorText(roleRefused, id: "role-problem")
                    }
                } header: {
                    SectionHeader(t("Role"), tone: .primary, inCards: true)
                }
                .raised()
            }
            Section {
                // In a conversation between two, this is that conversation already.
                if !member.isOwn && !(room?.isDirect == true && member.membership == .joined) {
                    row(t("Message"), "bubble.left") {
                        attempt {
                            let talk = try await client.startDirectChat(userId: userId)
                            done()
                            openRoom(talk)
                        }
                    }
                    .accessibilityIdentifier("person-message")
                }
                // Someone whose keys are known and who has not been verified yet.
                if member.verified == false && !member.isOwn && !invited {
                    row(changes.lost(userId) != nil ? t("Verify again") : t("Verify"), "checkmark.shield") {
                        attempt {
                            try await client.requestVerificationOfPerson(userId: userId)
                            verifying = true
                        }
                    }
                    .accessibilityIdentifier("person-verify")
                }
                // The trout, as mIRC had it, for someone who is in this room to feel it: an
                // emote that names them, which makes their app ring. As on Android, the page
                // is done with then.
                if !inSpace && !member.isOwn && member.membership == .joined {
                    row(t("Slap"), "fish") {
                        attempt(then: done) { try await client.slap(roomId: roomId, userId: userId) }
                    }
                    .accessibilityIdentifier("person-slap")
                }
            }
            .raised()
            Section {
                if member.removable {
                    row(removal, "person.badge.minus", danger: true) { asking = .remove }
                        .accessibilityIdentifier("person-remove")
                }
                // Also for someone who has left: banned, they cannot come back.
                if standing?.canBan == true {
                    row(inSpace ? t("Ban from space") : t("Ban from room"), "nosign", danger: true) {
                        reason = ""
                        asking = .ban
                    }
                    .accessibilityIdentifier("person-ban")
                }
                if standing?.canUnban == true {
                    row(t("Unban"), "lock.open") {
                        attempt(then: done) { try await client.unbanMember(roomId: roomId, userId: userId) }
                    }
                    .accessibilityIdentifier("person-unban")
                }
                // Nothing they write is shown any more, in any room; they are not told.
                if !member.isOwn, let ignored {
                    row(ignored ? t("Stop ignoring") : t("Ignore"), "eye.slash") {
                        attempt {
                            try await client.setIgnored(userId: userId, ignored: !ignored)
                            self.ignored = !ignored
                        }
                    }
                    .accessibilityIdentifier("person-ignore")
                }
                if !member.isOwn {
                    row(t("Report"), "exclamationmark.bubble", danger: true) {
                        reason = ""
                        asking = .report
                    }
                    .accessibilityIdentifier("report-person")
                }
            } footer: {
                if reported {
                    Text(notTaken ? t("Your server does not take reports of people. Report one of their messages instead.") : t("Reported."))
                        .formNote().accessibilityIdentifier("person-reported")
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("About {name}", ["name": name]))
        .navigationBarTitleDisplayMode(.inline)
        .modifier(PersonSharing(userId: userId))
        .modifier(CallsPerson(session: session, person: userId, name: name, asked: $calling, problem: $problem, done: done))
        .onAppear { changes.open(session, roomId: roomId) }
        .onDisappear { changes.close() }
        .task(id: member.membership) {
            standing = try? await client.standing(roomId: roomId, userId: userId)
            ignored = standing?.ignored
        }
        .task {
            mayGiveRoles = (try? await client.roomSettings(roomId: roomId).maySetLevels) ?? false
        }
        .task {
            if info.details?.members.contains(where: { $0.userId == userId }) != true {
                stranger = try? await client.findPerson(userId: userId)
            }
        }
        .followingStatus(of: userId, in: session, into: $status)
        // Whether they are online, asked now and every minute while this is shown: sync
        // does not bring it.
        .task {
            guard userId != session.userId else { return }
            while !Task.isCancelled {
                presence = try? await client.presenceOf(userId: userId)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        // What their menu in the conversation asked for, once the page is up: a question asked
        // while the sheet still comes up, or the menu still goes, is not shown (seen on the
        // simulator with a fixed 0.6 s).
        .task {
            guard let start else { return }
            try? await Task.sleep(for: .milliseconds(300))
            for _ in 0..<25 where presenting() {
                try? await Task.sleep(for: .milliseconds(200))
            }
            reason = ""
            switch start {
            case .remove: asking = .remove
            case .ban: asking = .ban
            case .report: asking = .report
            case .verify:
                attempt {
                    try await client.requestVerificationOfPerson(userId: userId)
                    verifying = true
                }
            }
        }
        // What the room says of their role now is what holds.
        .onChange(of: member.role) { given = nil }
        .alert("\(removal): \(name)?", isPresented: asked(.remove)) {
            Button(invited ? t("Take back") : t("Remove"), role: .destructive) {
                attempt(then: done) { try await client.removeMember(roomId: roomId, userId: userId) }
            }
            Button(t("Cancel"), role: .cancel) {}
        }
        .alert(inSpace ? t("Ban from space: {name}?", ["name": name]) : t("Ban from room: {name}?", ["name": name]), isPresented: asked(.ban)) {
            TextField(t("Reason (optional)"), text: $reason)
            Button(t("Ban"), role: .destructive) {
                let why = String(reason.trimmed.prefix(200))
                attempt(then: done) { try await client.banMember(roomId: roomId, userId: userId, reason: why.isEmpty ? nil : why) }
            }
            Button(t("Cancel"), role: .cancel) {}
        }
        // To those who run the server, with why; they are not told.
        .alert(t("Report {name}?", ["name": name]), isPresented: asked(.report)) {
            TextField(t("Reason (optional)"), text: $reason)
            Button(t("Report"), role: .destructive) {
                let why = String(reason.trimmed.prefix(300))
                attempt(then: { reported = true }) {
                    // A server older than Matrix 1.14 takes no reports of people: one of their messages then.
                    notTaken = !(try await client.reportPerson(userId: userId, reason: why))
                }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("They are reported to those who run your server. They are not told."))
        }
        // The comparing of emoji, as the security screen has it, for as long as it goes on.
        .sheet(isPresented: Binding(get: { verifying && session.verification != .idle }, set: { if !$0 { verifying = false } })) {
            SecurityView(session: session)
        }
        .onChange(of: session.verification) { before, now in
            if now == .idle && before != .idle { verifying = false }
        }
    }

    /// What is said of someone who is not in the room, or the space.
    private func notHere(banned: Bool) -> String {
        guard banned else { return inSpace ? t("Not in this space.") : t("Not in this room.") }
        guard let reason = standing?.reason else { return inSpace ? t("Banned from this space.") : t("Banned from this room.") }
        return inSpace ? t("Banned from this space. Reason: {reason}", ["reason": reason])
            : t("Banned from this room. Reason: {reason}", ["reason": reason])
    }

    /// A row of what can be done about them, with the drawing their menu has for it.
    private func row(_ words: String, _ symbol: String, danger: Bool = false, _ action: @escaping () -> Void) -> some View {
        ListRow(words, leading: .icon(symbol), density: .oneLine, highlight: .card, danger: danger, action: action)
    }

    /// Whether something is still coming onto the screen or going from it: the topmost of
    /// what is presented, while it moves.
    private func presenting() -> Bool {
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        guard var top = window?.rootViewController else { return false }
        while let next = top.presentedViewController { top = next }
        return top.isBeingPresented || top.isBeingDismissed || top.transitionCoordinator != nil
    }

    /// Whether `what` is being asked about, for the question that asks it.
    private func asked(_ what: Asking) -> Binding<Bool> {
        Binding(get: { asking == what }, set: { if !$0 && asking == what { asking = nil } })
    }

    /// Gives them a role at once; the choice goes back to what it was if the room refuses.
    private func give(_ role: Role) {
        guard role != (given ?? member.role) else { return }
        given = role
        roleRefused = nil
        Task {
            do {
                try await client.setRole(roomId: roomId, userId: userId, role: role)
            } catch {
                given = nil
                roleRefused = said(error)
            }
        }
    }

    /// Does what was asked, and says so here if it could not be done.
    private func attempt(then: @escaping () -> Void = {}, _ work: @escaping () async throws -> Void) {
        problem = nil
        Task {
            do {
                try await work()
                then()
            } catch {
                problem = said(error)
            }
        }
    }
}

/// Someone looked at from the conversation, after a touch on who sent a message: their
/// page, over the conversation, with a way back to it.
struct PersonSheet: View {
    let session: Session
    let roomId: String
    let userId: String
    /// What is asked or begun at once, from their menu in the conversation.
    var start: PersonAsk?
    @Environment(\.dismiss) private var dismiss
    @State private var info = RoomInfo()

    var body: some View {
        NavigationStack {
            PersonPage(session: session, roomId: roomId, userId: userId, info: info, start: start) { dismiss() }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("person-close")
                    }
                }
        }
        .task { info.open(session, roomId: roomId) }
    }
}

private struct ShowPersonKey: EnvironmentKey {
    static let defaultValue: (String) -> Void = { _ in }
}

extension EnvironmentValues {
    /// Shows someone, by their Matrix ID, from where they are named: a conversation sets it.
    var showPerson: (String) -> Void {
        get { self[ShowPersonKey.self] }
        set { self[ShowPersonKey.self] = newValue }
    }
}

/// Sharing someone, in the bar over who they are: the link to them copied, or handed to what the
/// device offers for it, as a room's is from its info (RoomInfo.swift). Their Matrix ID and
/// nothing else, not the room nor the words they were opened from. Not while parental control
/// holds. As on Android (`PersonLinkRow`) and the web (personShare.tsx).
struct PersonSharing: ViewModifier {
    /// Whose; nil where nobody is known by the address.
    let userId: String?
    @State private var copied: UUID?

    /// (The ID is one part of the link, with a slash or a percent sign in it escaped.)
    private var link: URL? {
        let plain = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~@:")
        guard !ParentalControl.shared.locked, let userId, userId.hasPrefix("@"),
              let escaped = userId.addingPercentEncoding(withAllowedCharacters: plain) else { return nil }
        return URL(string: "https://matrix.to/#/" + escaped)
    }

    func body(content: Content) -> some View {
        content
            .toolbar {
                if let link {
                    ToolbarItem(placement: .topBarTrailing) {
                        HStack(spacing: 0) {
                            Button {
                                UIPasteboard.general.string = link.absoluteString
                                copied = UUID()
                            } label: { Image(systemName: "link") }
                                .accessibilityLabel(t("Copy link"))
                                .accessibilityIdentifier("person-copy-link")
                            ShareLink(item: link) { Image(systemName: "square.and.arrow.up") }
                                .accessibilityLabel(t("Share"))
                                .accessibilityIdentifier("person-share")
                        }
                        .buttonStyle(RoomBarButtonStyle())
                    }
                }
            }
            .toast(copied == nil ? nil : t("Link copied."), id: "person-link-copied")
            .task(id: copied) {
                guard copied != nil else { return }
                try? await Task.sleep(for: .seconds(4))
                if !Task.isCancelled { copied = nil }
            }
    }
}
