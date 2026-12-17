import SwiftUI

// Knocking: asking to join a room whose rule is that anyone may ask and someone in it lets
// them in (the rule is one of the room's settings, RoomSettingsPage.swift; the asking is
// from "Join a room" or a link, NewChat.swift and MatrixLinks.swift); a room asked to join
// standing as asked for, to be withdrawn; and, in such a room, those who may invite letting
// in or refusing who asked. As on Android (ui/Knocking.kt).

final class JoinRequestsHeard: JoinRequestsListener, @unchecked Sendable {
    private let heard: @Sendable ([JoinRequest]) -> Void
    init(_ heard: @escaping @Sendable ([JoinRequest]) -> Void) { self.heard = heard }
    func onUpdate(requests: [JoinRequest]) { heard(requests) }
}

/// A room that is opened from the list, the search, a notification or a link, as it stands for
/// the user: while they asked to join it, what happens next and the way to withdraw; an
/// invitation (also the one being let in is, where they asked), what the room is and who
/// invited, to be answered (Invitation.swift); else `room`, the room itself (an invitation
/// accepted here too). A room asked for, or invited to, that is gone again (refused, withdrawn
/// or declined elsewhere) leads back to the list (`back`), as on Android and the web.
struct AskedOrRoom<Room: View>: View {
    let session: Session
    let roomId: String
    let back: () -> Void
    @ViewBuilder let room: () -> Room
    /// Whether the user stood as asking to join while this was shown.
    @State private var asked = false
    /// Whether the user stood as invited while this was shown.
    @State private var invited = false

    /// The room as the list has it (only its own changes heard here, not every change of the
    /// list, which would have the conversation in it evaluated again: `RoomWatch`).
    private var summary: RoomSummary? { session.watch(roomId).room }

    var body: some View {
        Group {
            if let summary, summary.membership == .knocked {
                AskedToJoin(session: session, room: summary, withdrawn: back)
            } else if let summary, summary.membership == .invited {
                InvitationView(session: session, room: summary, back: back)
            } else {
                room()
            }
        }
        .onChange(of: summary?.membership, initial: true) { _, now in
            if now == .knocked { asked = true }
            if now == .invited { invited = true }
        }
        // Asked for or invited to, and then no longer in the list at all: refused, or
        // withdrawn or declined elsewhere.
        .task(id: (asked || invited) && summary == nil) {
            guard (asked || invited) && summary == nil else { return }
            // (Not at once: the list can be without it for a moment as it changes.)
            try? await Task.sleep(for: .seconds(2))
            if !Task.isCancelled && summary == nil { back() }
        }
    }
}

/// In place of a room the user asked to join: what happens next, and the way to withdraw.
struct AskedToJoin: View {
    let session: Session
    let room: RoomSummary
    let withdrawn: () -> Void
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        VStack(spacing: Space.m) {
            Avatar(session: session, id: room.id, name: room.name, mxc: room.avatarUrl, size: 72)
                .accessibilityHidden(true)
            Text(t("You asked to join {room}.", ["room": room.name.isEmpty ? t("this room") : room.name]))
                .font(.titleMedium)
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("asked-to-join")
            Text(t("Someone in it will let you in, or not. You will see it here."))
                .font(.bodyMedium)
                .foregroundStyle(Theme.onSurfaceVariant)
                .multilineTextAlignment(.center)
            if let problem {
                ErrorText(problem, id: "knock-problem", centred: true)
            }
            // (Not danger: one can ask again. A plain button, as on Android and the web.)
            Button(busy ? t("Withdrawing…") : t("Withdraw request"), action: withdraw)
                .buttonStyle(.borderless)
                .disabled(busy)
                .padding(.top, Space.s)
                .accessibilityIdentifier("withdraw-request")
        }
        .padding(Space.xl)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationTitle(room.name)
        .navigationBarTitleDisplayMode(.inline)
    }

    private func withdraw() {
        busy = true
        problem = nil
        Task {
            do {
                try await session.client.leaveRoom(roomId: room.id)
                withdrawn()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}

/// Those asking to join a room, kept as they change, and whether the user may let them in:
/// the server tells only those who may invite.
@Observable @MainActor
final class JoinRequests {
    private(set) var requests: [JoinRequest] = []
    private(set) var mayInvite = false
    @ObservationIgnored private var client: Client?
    @ObservationIgnored private var roomId: String?
    @ObservationIgnored private var requestTask: Task<Void, Never>?
    @ObservationIgnored private var detailTask: Task<Void, Never>?
    @ObservationIgnored private var appearance = 0

    deinit {
        requestTask?.cancel()
        detailTask?.cancel()
    }

    fileprivate func matches(_ session: Session, roomId: String) -> Bool {
        client === session.client && self.roomId == roomId
    }

    func open(_ session: Session, roomId: String) {
        guard !Task.isCancelled else { return }
        let client = session.client
        if !matches(session, roomId: roomId) {
            requestTask?.cancel()
            detailTask?.cancel()
            requestTask = nil
            detailTask = nil
            requests = []
            mayInvite = false
            self.client = client
            self.roomId = roomId
        }
        // Keep both watches through another appearance. If registration fails
        // after one or more such appearances, give just that watch one more try.
        appearance += 1
        if requestTask == nil { watchRequests(client, roomId: roomId) }
        if detailTask == nil { watchDetails(client, roomId: roomId) }
    }

    private func watchRequests(_ client: Client, roomId: String) {
        let started = appearance
        requestTask = Self.listen { send in
            try client.subscribeJoinRequests(roomId: roomId, listener: JoinRequestsHeard(send))
        } update: { [weak self] (now: [JoinRequest]) in
            self?.requests = now
        } failed: { [weak self] in
            guard let self else { return }
            self.requestTask = nil
            if self.appearance != started { self.watchRequests(client, roomId: roomId) }
        }
    }

    private func watchDetails(_ client: Client, roomId: String) {
        let started = appearance
        detailTask = Self.listen { send in
            try client.subscribeRoomDetails(roomId: roomId, listener: RoomDetailsHeard(send))
        } update: { [weak self] (details: RoomDetails) in
            self?.mayInvite = details.canInvite
        } failed: { [weak self] in
            guard let self else { return }
            self.detailTask = nil
            if self.appearance != started { self.watchDetails(client, roomId: roomId) }
        }
    }

    // Installing a handler can wait on sync in the SDK. Keep that synchronous call off
    // the main actor. Each update is a complete snapshot, including the first one which
    // can arrive before the subscription returns.
    private nonisolated static func listen<Value: Sendable>(
        _ subscribe: @escaping @Sendable (@escaping @Sendable (Value) -> Void) throws -> Subscription,
        update: @escaping @MainActor @Sendable (Value) -> Void,
        failed: @escaping @MainActor @Sendable () -> Void
    ) -> Task<Void, Never> {
        Task.detached(priority: .medium) {
            guard !Task.isCancelled else { return }
            let (values, send) = AsyncStream.makeStream(of: Value.self, bufferingPolicy: .bufferingNewest(1))
            defer { send.finish() }
            guard let subscription = try? subscribe({ send.yield($0) }) else {
                await MainActor.run { if !Task.isCancelled { failed() } }
                return
            }
            defer { subscription.cancel() }
            guard !Task.isCancelled else { return }
            for await value in values {
                guard !Task.isCancelled else { break }
                await MainActor.run { if !Task.isCancelled { update(value) } }
            }
        }
    }
}

/// Over a conversation, for those who may invite: how many ask to join, leading to the list
/// of them, each with why they ask, to let in or refuse (with why, if wanted).
struct JoinRequestsBar: View {
    let session: Session
    let roomId: String
    @State private var asking = JoinRequests()
    @State private var open = false

    var body: some View {
        let count = asking.requests.count
        // (Of no height while nobody asks: what is not there hears nothing. The banner comes
        // and goes in it as a bar does, `BarOf`.)
        BarOf(.top, asking.mayInvite && count > 0 ? count : nil) { count in
            Banner(tone: .info, text: count == 1 ? t("1 person asks to join") : t("{n} people ask to join", ["n": count]),
                   symbol: "person.badge.plus", id: "join-requests",
                   actions: [BannerAction(title: t("View"), id: "join-requests-view", main: true) { open = true }])
        }
        .task { asking.open(session, roomId: roomId) }
        .onChange(of: count) { if count == 0 { open = false } }
        .sheet(isPresented: $open) { JoinRequestsList(session: session, roomId: roomId, asking: asking) }
    }
}

/// Those who ask to join, each with who they are and why they ask: let in, or refused with
/// why if the user says. From the bar over the conversation, which closes it as the last is
/// answered; and from the room's info, which keeps it open (`keptWhenEmpty`) and says when
/// nobody asks.
struct JoinRequestsList: View {
    let session: Session
    let roomId: String
    let asking: JoinRequests
    var keptWhenEmpty = false
    @Environment(\.dismiss) private var dismiss
    /// Whose answer is on its way.
    @State private var busy: String?
    /// Who is being refused, while why is asked; and why.
    @State private var refusing: String?
    @State private var why = ""
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            List {
                if let problem {
                    ErrorText(problem, id: "join-requests-problem").raised()
                }
                if keptWhenEmpty && asking.requests.isEmpty {
                    EmptyState(text: t("Nobody is asking to join right now."), id: "join-requests-none").stateRow()
                }
                ForEach(asking.requests, id: \.userId) { request in row(request) }
                    .raised()
            }
            .surfaces()
            // (One let in or refused goes, and one who asks comes, as rows do: `listMotion`.)
            .listMotion(asking.requests.map(\.userId))
            .navigationTitle(t("Asking to join"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("join-requests-close")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func row(_ request: JoinRequest) -> some View {
        let name = request.displayName ?? localpart(request.userId)
        // Who asks, as someone is everywhere (a row of two lines); why and the answers under
        // it, in line with its words. In iOS's own card (the design inventory's 6.4): each
        // asks for answers, as a form does.
        return VStack(alignment: .leading, spacing: 0) {
            ListRow(name, supporting: request.userId,
                    leading: .picture(session, id: request.userId, name: name, mxc: request.avatarUrl), highlight: .card)
                .accessibilityIdentifier("asking \(name)")
            VStack(alignment: .leading, spacing: Space.s) {
                answers(request, name)
            }
            .padding(.leading, RowDensity.twoLine.words)
            .padding(.bottom, Space.m)
        }
        .cardRowInsets()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("join-request")
    }

    /// Why they ask, and the ways to let them in or refuse them.
    @ViewBuilder private func answers(_ request: JoinRequest, _ name: String) -> some View {
        if let reason = request.reason {
            Text("“\(reason)”").italic().accessibilityIdentifier("join-request-reason")
        }
        if refusing == request.userId {
            Field(t("Why (optional)"), text: $why, id: "refuse-why")
            HStack(spacing: Space.l) {
                Spacer(minLength: 0)
                Button(t("Cancel")) { refusing = nil }
                    .buttonStyle(.borderless)
                Button(role: .destructive) {
                    answer(request.userId, letIn: false, why: why.trimmed.isEmpty ? nil : why.trimmed)
                } label: {
                    DangerWords(t("Refuse"))
                }
                .buttonStyle(.borderless)
                .disabled(busy != nil)
                .accessibilityIdentifier("refuse-confirm")
            }
        } else {
            HStack(spacing: Space.m) {
                Spacer(minLength: 0)
                // (Red words, never a red ground: Buttons.swift.)
                Button(role: .destructive) {
                    why = ""
                    refusing = request.userId
                } label: {
                    // (Words a line high, touched over `Touch.least`.)
                    DangerWords(t("Refuse")).touchArea()
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(t("Refuse {name}", ["name": name]))
                .accessibilityIdentifier("refuse")
                Button(t("Let in")) { answer(request.userId, letIn: true) }
                    .buttonStyle(.filledPrimary)
                    .accessibilityLabel(t("Let {name} in", ["name": name]))
                    .accessibilityIdentifier("let-in")
            }
            .disabled(busy != nil)
        }
    }

    private func answer(_ userId: String, letIn: Bool, why: String? = nil) {
        guard asking.matches(session, roomId: roomId) else { return }
        busy = userId
        problem = nil
        Task {
            do {
                try await session.client.answerJoinRequest(roomId: roomId, userId: userId, letIn: letIn, reason: why)
                refusing = nil
            } catch {
                problem = said(error)
            }
            busy = nil
        }
    }
}
