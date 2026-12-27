import SwiftUI

/// An explicit alternative to declining or ignoring. Reporting names the room, never the
/// person. Keep the optional reason only while asking about this invitation.
struct DeclineAndReport: View {
    let session: Session
    let room: RoomSummary
    /// Set where a menu asks for it (the row in the list); else a button of its own does.
    var asked: Binding<Bool>?
    @Environment(Account.self) private var account
    @State private var own = false
    @State private var reason = ""
    @State private var problem: String?

    private var name: String { room.name.isEmpty ? t("Unnamed room") : room.name }
    private var asking: Binding<Bool> { asked ?? $own }

    /// Whether the row's menu has it: not once the room was reported, nor while locked.
    static func offered(_ room: RoomSummary, in session: Session) -> Bool {
        if case .locked = session.account { return false }
        return !ParentalControl.shared.locked && session.watch(room.id).invitationReport == nil
    }

    private func allowed(_ watch: RoomWatch) -> Bool {
        guard case let .signedIn(current) = account.stage, current === session,
              !AppLock.shared.locked, !ParentalControl.shared.locked,
              let invitation = watch.room, invitation.membership == .invited,
              invitation.inviter?.userId == room.inviter?.userId else { return false }
        if case .locked = session.account { return false }
        return true
    }

    var body: some View {
        let watch = session.watch(room.id)
        let ready = allowed(watch) && watch.invitationReport == nil
        if watch.invitationReport == .unconfirmed {
            ErrorText(t("The room was reported. The invitation may still be open."), id: "invitation-report-unconfirmed")
        } else {
            Group {
                if asked == nil {
                    Button(role: .destructive) { own = true } label: {
                        DangerWords(t("Decline and report")).frame(minHeight: Touch.least)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("invitation-decline-report")
                    .disabled(!ready)
                } else {
                    // (What the question hangs on: a view of its own, though nothing is drawn.)
                    Color.clear.frame(height: 0).padding(.top, -Space.s).accessibilityHidden(true)
                }
            }
            .onChange(of: asking.wrappedValue) { _, now in
                if now { problem = nil; reason = "" }
            }
            .alert(t("Decline and report {name}?", ["name": name]), isPresented: asking) {
                TextField(t("Reason (optional)"), text: $reason)
                Button(t("Decline and report"), role: .destructive) {
                    submit(watch)
                }
                Button(t("Cancel"), role: .cancel) { reason = "" }
            } message: {
                Text(t("It is reported to those who run your server. Nobody in it is told."))
            }
            .onChange(of: ready) { _, now in
                if !now { asking.wrappedValue = false; reason = ""; problem = nil }
            }
            if let problem { ErrorText(problem, id: "invitation-report-problem") }
        }
    }

    private func submit(_ watch: RoomWatch) {
        let why = String(reason.trimmed.prefix(300))
        reason = ""
        guard allowed(watch), watch.invitationReport == nil else { return }
        // A later invitation to the same room must not inherit the outcome of this one.
        let request = RoomWatch.InvitationReport.sending(UUID())
        watch.invitationReport = request
        Task {
            guard watch.invitationReport == request else { return }
            guard allowed(watch) else {
                watch.invitationReport = nil
                return
            }
            do {
                let declined = try await session.client.reportAndDecline(roomId: room.id, reason: why)
                // AskedOrRoom returns to the list when this invitation goes away.
                if watch.invitationReport == request {
                    watch.invitationReport = declined ? .sent : .unconfirmed
                }
            } catch {
                guard watch.invitationReport == request else { return }
                watch.invitationReport = nil
                if allowed(watch) { problem = said(error) }
            }
        }
    }
}

/// An invitation opened from its row in the list (or from a notification, or a link): what the
/// room is, so that the user can decide, and who invited them, as Element X shows one. The
/// room's picture, its name, how many are in it (not for a conversation of two) and what it is
/// about, as the room's summary tells the one invited (asked of the server once: the device
/// holds neither for a room it is only invited to; what the list knows stands meanwhile); then
/// "Invited by", with their picture, name and Matrix ID, which a look-alike name cannot borrow
/// (copied with a long press); and the answers, as the row has them. Accepted, the room is
/// shown in its place (`AskedOrRoom`); a space is chosen above the list instead. Declined, back
/// to the list (`back`). As on Android (ui/Room.kt, `Invitation`) and the web (Invitation.tsx).
struct InvitationView: View {
    let session: Session
    let room: RoomSummary
    /// Back to the list: declined, or a space accepted (it is chosen above the list).
    let back: () -> Void
    /// What the room's summary says, once the server has answered.
    @State private var seen: RoomPreview?
    /// Whether the server has answered, or could not tell.
    @State private var asked = false
    /// The answer on its way, if one is: "join", "decline" or "ignore".
    @State private var busy: String?
    @State private var problem: String?
    /// Whether declining and ignoring was chosen, and is asked once more.
    @State private var ignoring = false
    @Environment(\.dynamicTypeSize) private var typeSize

    private var name: String { room.name.isEmpty ? t("Unnamed room") : room.name }
    private var topic: String? { seen?.topic ?? room.topic.flatMap { $0.isEmpty ? nil : $0 } }
    /// How many are in it, where that is known.
    private var members: UInt64? {
        if let seen, seen.members > 0 { return seen.members }
        return room.memberCount > 0 ? room.memberCount : nil
    }
    private var inviterName: String? { room.inviter.map { $0.displayName ?? localpart($0.userId) } }

    var body: some View {
        ScrollView {
            VStack(spacing: Space.m) {
                // (Its picture only where the account lets invitations show one: PictureRules.swift.)
                Avatar(session: session, id: room.pictureId, name: name, mxc: Shown.shared.invitationPicture(room.avatarUrl), size: 72)
                    .accessibilityHidden(true)
                Text(name)
                    .font(.titleLarge)
                    .multilineTextAlignment(.center)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("invitation-name")
                // (Its line is kept while the summary is asked, so that the answers under it do
                // not move from under a finger as it comes.)
                if !room.isDirect, members != nil || !asked {
                    Text(members.map(peopleCount) ?? " ")
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .accessibilityHidden(members == nil)
                        .accessibilityIdentifier("invitation-members")
                }
                if let topic {
                    // (Kept to the limit a topic has in a room's preview: docs/STYLE.md.)
                    Text(topic)
                        .font(.bodyMedium)
                        .multilineTextAlignment(.center)
                        .lineLimit(4)
                        .accessibilityIdentifier("invitation-topic")
                }
                invitedBy
                    .padding(.top, Space.s)
                // Suspended: accepting is joining, which is refused; declining still works. (In
                // place of the refusal itself, which says the same.)
                if session.account == .suspended {
                    ErrorText(suspendedWords(), id: "invitation-suspended", centred: true)
                } else if let problem {
                    ErrorText(problem, id: "invitation-problem", centred: true)
                }
                answers
                    .padding(.top, Space.s)
            }
            .frame(maxWidth: 480)
            .padding(Space.xl)
            .frame(maxWidth: .infinity)
        }
        .surfaces()
        .accessibilityIdentifier("invitation-view")
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        .task(id: room.id) {
            // (Where the server cannot tell, what the list knows stands.)
            let found = try? await session.client.roomPreview(address: room.id)
            guard !Task.isCancelled else { return }
            if let found { seen = found }
            asked = true
        }
        .alert(t("Decline and ignore {name}?", ["name": inviterName ?? ""]), isPresented: $ignoring) {
            Button(t("Decline and ignore"), role: .destructive) {
                answer("ignore") {
                    try await session.client.declineAndIgnore(roomId: room.id)
                    back()
                }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Nothing they write is shown to you any more, in any room, and they cannot invite you again. They are not told."))
        }
    }

    /// Who invited: under its heading, their picture (as the account lets an invitation show
    /// one), their name, and under it their Matrix ID. Where that is not known, that the user
    /// is invited.
    @ViewBuilder private var invitedBy: some View {
        if let inviter = room.inviter, let inviterName {
            VStack(alignment: .leading, spacing: 0) {
                Text(t("Invited by"))
                    .font(.labelLarge)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .padding(.bottom, Space.xs)
                ListRow(inviterName, supporting: inviter.userId,
                        leading: .picture(session, id: inviter.userId, name: inviterName,
                                          mxc: Shown.shared.invitationPicture(inviter.avatarUrl)),
                        density: .twoLine, selectable: true)
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("invited-by")
        } else {
            Text(room.isDirect ? t("You are invited to talk.")
                               : t("You are invited to {room}.", ["room": room.name.isEmpty ? t("this room") : room.name]))
                .font(.bodyMedium)
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("invited-by")
        }
    }

    /// Declining and accepting side by side (one under the other where they do not fit, at the
    /// accessibility sizes of text), the main answer last, as a dialog's answers are; under
    /// them, declining with who sent it ignored from then on, as Element's "decline and block".
    private var answers: some View {
        let large = typeSize.isAccessibilitySize
        let layout = large ? AnyLayout(VStackLayout(spacing: Space.s)) : AnyLayout(HStackLayout(spacing: Space.l))
        return VStack(spacing: Space.m) {
            layout {
                // (Not danger: the room can invite again.)
                Button { answer(join: false) } label: { Text(busy == "decline" ? t("Declining…") : t("Decline")).touchArea() }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("invitation-decline")
                Button { answer(join: true) } label: { Text(busy == "join" ? t("Joining…") : t("Accept")) }
                    .buttonStyle(.filledPrimary)
                    .disabled(session.account == .suspended)
                    .accessibilityIdentifier("invitation-accept")
            }
            if room.inviter != nil {
                Button(role: .destructive) { ignoring = true } label: { DangerWords(t("Decline and ignore")).touchArea() }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("invitation-decline-ignore")
            }
            DeclineAndReport(session: session, room: room)
                .id([room.id, room.inviter?.userId ?? ""])
        }
        .disabled(busy != nil || session.watch(room.id).decliningWithReport)
    }

    private func answer(join: Bool) {
        answer(join ? "join" : "decline") {
            if join {
                try await session.client.joinRoom(roomId: room.id)
                // A space is no conversation to show: chosen above the list, once the list has
                // it. (A room is shown here once the list says it is joined.)
                if room.isSpace {
                    session.listState.awaited = room.id
                    back()
                }
            } else {
                try await session.client.leaveRoom(roomId: room.id)
                back()
            }
        }
    }

    private func answer(_ which: String, _ how: @escaping () async throws -> Void) {
        busy = which
        problem = nil
        Task {
            do {
                try await how()
            } catch {
                problem = said(error)
            }
            busy = nil
        }
    }
}
