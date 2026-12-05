import SwiftUI

/// What someone's page is opened to do at once, from their menu in the conversation: ask
/// whether to take them out of the room, ban them or report them, or ask them to verify.
enum PersonAsk: String {
    case remove, ban, report, verify
}

/// What a person's menu in a conversation knows the moment it opens: a context menu is laid
/// out from what is known then, not asked for. The room's people, how each sender in sight
/// stands to the room, and whether the user may give roles here; asked for as their names
/// come into sight, and kept for as long as the conversation is open.
@Observable @MainActor
final class PersonMenuFacts {
    let info = RoomInfo()
    private(set) var standings: [String: Standing] = [:]
    private(set) var mayGiveRoles = false
    @ObservationIgnored private var asked: Set<String> = []
    @ObservationIgnored private var settingsAsked = false

    /// Asks what the menu of `userId` needs, once.
    func want(_ userId: String, session: Session, roomId: String) async {
        info.open(session, roomId: roomId)
        if !settingsAsked {
            settingsAsked = true
            mayGiveRoles = (try? await session.client.roomSettings(roomId: roomId).maySetLevels) ?? false
        }
        guard !asked.contains(userId) else { return }
        asked.insert(userId)
        await refresh(userId, session: session, roomId: roomId)
    }

    /// Asks again how `userId` stands to the room: after something was done about them here.
    func refresh(_ userId: String, session: Session, roomId: String) async {
        if let now = try? await session.client.standing(roomId: roomId, userId: userId) { standings[userId] = now }
    }
}

/// What a person's menu does beyond the core's calls, which the conversation provides:
/// show them on their page (with something asked or done there at once), name them in the box
/// to write in (only where there is one), and say what went wrong.
struct PersonWays {
    var roomId = ""
    var facts: PersonMenuFacts?
    var show: (String, PersonAsk?) -> Void = { _, _ in }
    var mention: ((String, String) -> Void)?
    var problem: (String) -> Void = { _ in }
}

private struct PersonWaysKey: EnvironmentKey {
    static let defaultValue = PersonWays()
}

extension EnvironmentValues {
    /// The ways of a person's menu, where a conversation sets them.
    var personWays: PersonWays {
        get { self[PersonWaysKey.self] }
        set { self[PersonWaysKey.self] = newValue }
    }
}

extension View {
    /// Someone's menu on their name or picture beside a message: what their page offers, in
    /// its order, as on Android and the web, for a long press. Nothing where no conversation
    /// set the ways for it.
    func personMenu(session: Session, userId: String, name: String) -> some View {
        modifier(PersonMenuHold(session: session, userId: userId, name: name))
    }
}

private struct PersonMenuHold: ViewModifier {
    let session: Session
    let userId: String
    let name: String
    @Environment(\.personWays) private var ways

    @ViewBuilder
    func body(content: Content) -> some View {
        if let facts = ways.facts {
            content
                .contextMenu { PersonMenuItems(session: session, ways: ways, facts: facts, userId: userId, name: name) }
                .task(id: userId) { await facts.want(userId, session: session, roomId: ways.roomId) }
        } else {
            content
        }
    }
}

/// What someone's menu offers: as their page has it, in its order; done at once, but
/// taking them out of the room, banning them, reporting them and verifying them, which open
/// their page with that asked or begun there. iOS's own menu, as a context menu is (the
/// design inventory's 6.4), its items that take someone out or report them in its red.
private struct PersonMenuItems: View {
    let session: Session
    let ways: PersonWays
    let facts: PersonMenuFacts
    let userId: String
    let name: String

    var body: some View {
        let member = facts.info.details?.members.first { $0.userId == userId }
        let standing = facts.standings[userId]
        let isOwn = userId == session.userId
        let invited = member?.membership == .invited
        let room = session.watch(ways.roomId).room
        Section {
            Button { ways.show(userId, nil) } label: {
                Label(t("About {name}", ["name": name]), systemImage: "person.crop.circle")
            }
            if !isOwn, let mention = ways.mention {
                Button { mention(userId, member?.displayName ?? name) } label: { Label(t("Mention"), systemImage: "at") }
            }
            // In a conversation between two, this is that conversation already.
            if !isOwn && !(room?.isDirect == true && member?.membership == .joined) {
                Button {
                    attempt {
                        let talk = try await session.client.startDirectChat(userId: userId)
                        openRoom(talk)
                    }
                } label: {
                    Label(t("Message"), systemImage: "bubble.left")
                }
            }
            // Someone whose keys are known and who has not been verified yet: the comparing
            // follows on their page, as it does from there.
            if member?.verified == false && !isOwn && !invited {
                Button { ways.show(userId, .verify) } label: { Label(t("Verify"), systemImage: "checkmark.shield") }
            }
            // The trout, as mIRC had it, for someone who is in this room to feel it.
            if !isOwn && member != nil && !invited {
                Button {
                    attempt { try await session.client.slap(roomId: ways.roomId, userId: userId) }
                } label: {
                    Label(t("Slap"), systemImage: "fish")
                }
            }
        }
        // Their role, for those who may give roles: not one's own, and not the creator's.
        if let member, !isOwn, !invited, member.role != .creator, facts.mayGiveRoles {
            Section {
                ForEach([Role.member, .moderator, .admin], id: \.self) { role in
                    Button {
                        if member.role != role { attempt { try await session.client.setRole(roomId: ways.roomId, userId: userId, role: role) } }
                    } label: {
                        if member.role == role { Label(roleWord(role), systemImage: "checkmark") } else { Text(roleWord(role)) }
                    }
                }
            }
        }
        Section {
            if member?.removable == true {
                Button(role: .destructive) { ways.show(userId, .remove) } label: {
                    Label { Text(invited ? t("Take back invitation") : t("Remove from room")) } icon: { dangerDrawing("person.badge.minus") }
                }
            }
            // Also for someone who has left: banned, they cannot come back.
            if standing?.canBan == true {
                Button(role: .destructive) { ways.show(userId, .ban) } label: {
                    Label { Text(t("Ban from room")) } icon: { dangerDrawing("nosign") }
                }
            }
            if standing?.canUnban == true {
                Button {
                    attempt { try await session.client.unbanMember(roomId: ways.roomId, userId: userId) }
                } label: {
                    Label(t("Unban"), systemImage: "lock.open")
                }
            }
            // Nothing they write is shown any more, in any room; they are not told.
            if !isOwn, let standing {
                Button {
                    attempt { try await session.client.setIgnored(userId: userId, ignored: !standing.ignored) }
                } label: {
                    Label(standing.ignored ? t("Stop ignoring") : t("Ignore"), systemImage: "eye.slash")
                }
            }
            // To those who run the server, with why: asked on their page, as there. (In iOS's
            // red, as every Report is: on their page in the error colour.)
            if !isOwn {
                Button(role: .destructive) { ways.show(userId, .report) } label: {
                    Label { Text(t("Report")) } icon: { dangerDrawing("exclamationmark.bubble") }
                }
            }
        }
    }

    /// A role in a word, as the page's choice of one has it.
    private func roleWord(_ role: Role) -> String {
        switch role {
        case .moderator: t("Moderator")
        case .admin: t("Admin")
        default: t("Member")
        }
    }

    /// Does it, says so in the conversation if it could not be done, and asks again how they
    /// stand to the room either way.
    private func attempt(_ work: @escaping () async throws -> Void) {
        let facts = facts
        let ways = ways
        let session = session
        let userId = userId
        Task {
            do {
                try await work()
            } catch {
                ways.problem(said(error))
            }
            await facts.refresh(userId, session: session, roomId: ways.roomId)
        }
    }
}
