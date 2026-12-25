import AVFoundation
import SwiftUI

// Calling one person, by voice or by video: from the conversation of two, from its info, and from
// the page of whoever is looked at. As Android's ui/Calls.kt and ui/RoomDetails.kt (`PersonCalls`)
// and the web's CallBar.tsx and PersonPanel.tsx.

/// The call a room offers, if any: none while the app is in it, nor to a suspended account, nor
/// where the room keeps calls to others.
enum RoomCall: Equatable {
    /// Begun for all of the room, or joined.
    case start, join
    /// To the one person the room is a conversation with, by voice or by video.
    case person(String)

    @MainActor static func offer(_ room: RoomSummary, in session: Session) -> RoomCall? {
        guard session.account == .usable, room.mayCall, !room.isSpace,
              Calls.shared.state?.roomId != room.id || Calls.shared.state?.over == true else { return nil }
        if !room.inCall.isEmpty { return .join }
        // Whom a call there would reach, and nobody but them: as the core says it, and looks at
        // again before it joins. It takes no other call's place.
        guard let person = room.callPartner else { return .start }
        return Calls.shared.going ? nil : .person(person)
    }

    /// How many buttons it takes.
    var count: Int {
        if case .person = self { return 2 }
        return 1
    }
}

/// One person to call.
struct CallPerson {
    let id: String
    /// What the call is said to be with, there and on iOS's call screen.
    let name: String
    let video: Bool
}

extension Calls {
    /// Whether a call to one person that was asked for is still wanted: not once the page or
    /// the conversation it was asked in is gone (which cancels its task), the app was locked, or
    /// another call was joined or answered meanwhile (`before` is `turn` as it was).
    private func wanted(_ account: Session, since before: Int) -> Bool {
        !Task.isCancelled && !going && joining == 0 && turn == before
            && account.account == .usable && !AppLock.shared.locked
    }

    /// Has iOS ask for the microphone, and for the camera for a video call, where it has not.
    /// Refused, nobody is called, and it is said why: who asks to be seen is not to ring somebody
    /// with sound alone, nor who cannot be heard with nothing.
    private func allowed(video: Bool) async throws {
        guard !Self.standIn else { return }
        guard await AVAudioApplication.requestRecordPermission() else {
            throw ClientError.Failed(message: callProblemWords(.microphone(nil)))
        }
        guard video else { return }
        guard await AVCaptureDevice.requestAccess(for: .video) else {
            throw ClientError.Failed(message: callProblemWords(.camera(nil)))
        }
    }

    /// Calls `person` in the conversation `roomId` of the two, which is open. What it is, and who
    /// is in it, the core looks at once more before anybody is rung.
    func dial(_ account: Session, roomId: String, person: String, video: Bool) async throws {
        guard !dialing else { return }
        dialing = true
        defer { dialing = false }
        let before = turn
        guard wanted(account, since: before) else { return }
        try await allowed(video: video)
        guard wanted(account, since: before), let room = account.watch(roomId).room,
              RoomCall.offer(room, in: account) == .person(person) else { return }
        await join(account, room: room, person: CallPerson(id: person, name: room.name.isEmpty ? localpart(person) : room.name, video: video))
    }

    /// What came of looking for the conversation to call somebody in.
    enum Found {
        /// There is none, and none was made: the user is to say so first.
        case unmade
        /// It is there; this opens it and calls them in it.
        case ready(@MainActor () -> Void)
        /// No longer wanted.
        case dropped
    }

    /// Looks for the encrypted conversation of `person` and the user alone, to call them there,
    /// and with `make` makes one, and invites them, where there is none. The page this is asked
    /// on may lie over all else, so the last step is its own to take, when it goes.
    func find(_ account: Session, _ person: CallPerson, make: Bool) async throws -> Found {
        guard !dialing else { return .dropped }
        dialing = true
        defer { dialing = false }
        let before = turn
        guard wanted(account, since: before) else { return .dropped }
        try await allowed(video: person.video)
        guard wanted(account, since: before) else { return .dropped }
        let id: String?
        do {
            id = try await account.client.directCallRoom(userId: person.id, make: make)
        } catch {
            guard wanted(account, since: before) else { return .dropped }
            throw error
        }
        guard let id else { return wanted(account, since: before) ? .unmade : .dropped }
        // (Just made, the list of rooms may not have it yet, nor say who it is with.)
        let watch = account.watch(id)
        let until = ContinuousClock.now + .seconds(15)
        while watch.room?.callPartner != person.id {
            guard wanted(account, since: before) else { return .dropped }
            guard ContinuousClock.now < until else {
                throw ClientError.Failed(message: t("The conversation could not be opened. Try again."))
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
        guard wanted(account, since: before) else { return .dropped }
        guard watch.room?.mayCall != false else {
            throw ClientError.Failed(message: t("You don’t have permission to start a call in this room."))
        }
        return .ready { [self] in
            openRoom(id)
            Task {
                // The call has the screen: whatever lay over the conversations goes first.
                for _ in 0..<30 where covered { try? await Task.sleep(for: .milliseconds(100)) }
                guard wanted(account, since: before), let room = watch.room,
                      RoomCall.offer(room, in: account) == .person(person.id) else { return }
                await join(account, room: room, person: person)
            }
        }
    }

    /// Whether anything lies over the app's own page: a sheet, a question.
    private var covered: Bool {
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        return window?.rootViewController?.presentedViewController != nil
    }
}

/// The ways into a room's call, as `offer` has them: in the conversation's bar, in its "More", or
/// in the row at the head of the room's info.
struct RoomCallButtons: View {
    enum Place { case bar, more, head }

    let session: Session
    let room: RoomSummary
    let offer: RoomCall
    let place: Place
    /// What was begun, kept by the page this stands on: a menu is gone once something is chosen
    /// in it, and leaving the page is to end it.
    @Binding var pending: Task<Void, Never>?
    let failed: (String) -> Void

    var body: some View {
        if case .person(let person) = offer {
            call(person, video: false)
            call(person, video: true)
        } else {
            let title = offer == .join ? t("Join the call") : t("Start a call")
            let short = offer == .join ? t("Join") : t("Call")
            Button {
                Task { await Calls.shared.join(session, room: room) }
            } label: {
                label(title, short: short, symbol: "video")
            }
            .accessibilityLabel(place == .head ? short : title)
            .accessibilityHint(place == .head ? title : "")
            .accessibilityIdentifier(place == .head ? "head-call" : place == .more ? "more-call" : "call-start")
        }
    }

    private func call(_ person: String, video: Bool) -> some View {
        let title = video ? t("Video call") : t("Voice call")
        let kind = video ? "video" : "voice"
        return Button {
            guard pending == nil else { return }
            pending = Task {
                do {
                    try await Calls.shared.dial(session, roomId: room.id, person: person, video: video)
                } catch {
                    if !Task.isCancelled { failed(said(error)) }
                }
                pending = nil
            }
        } label: {
            label(title, short: title, symbol: video ? "video" : "phone")
        }
        .accessibilityLabel(title)
        .accessibilityIdentifier(place == .head ? "head-\(kind)-call" : place == .more ? "more-\(kind)-call" : "call-\(kind)")
        .disabled(Calls.shared.dialing)
    }

    @ViewBuilder private func label(_ title: String, short: String, symbol: String) -> some View {
        switch place {
        case .bar: Image(systemName: symbol)
        case .more: Label(title, systemImage: symbol)
        case .head: HeadRound(title: short, symbol: symbol)
        }
    }
}

/// What was asked for on the page of whoever is looked at, while it is seen to.
struct PersonCallAsked: Equatable {
    let video: Bool
    /// Whether to make a conversation, and invite them to it, where there is none.
    var make = false
}

/// The two ways to call the one looked at, on their page (PersonPage.swift), which sees to what
/// is asked for (`CallsPerson`).
struct PersonCallButtons: View {
    let session: Session
    let person: String
    @Binding var asked: PersonCallAsked?
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        if session.account == .usable, !ParentalControl.shared.locked, person != session.userId {
            Rounds(spacing: Space.xs, lineSpacing: Space.s, large: typeSize.isAccessibilitySize, most: 2) {
                button(t("Voice call"), "phone", "person-voice-call", video: false)
                button(t("Video call"), "video", "person-video-call", video: true)
            }
            // (As near each other as those at the head of a room's info.)
            .frame(maxWidth: typeSize.isAccessibilitySize ? nil : 220)
            // (In a call, that one is left first.)
            .disabled(asked != nil || Calls.shared.going)
            if asked != nil {
                Text(t("Opening…")).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant)
                    .accessibilityIdentifier("person-calling")
            }
        }
    }

    private func button(_ title: String, _ symbol: String, _ id: String, video: Bool) -> some View {
        Button {
            guard asked == nil, !Calls.shared.going else { return }
            asked = PersonCallAsked(video: video)
        } label: {
            HeadRound(title: title, symbol: symbol)
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(title)
        .accessibilityIdentifier(id)
    }
}

/// Calls the one looked at: in the encrypted conversation with just them, wherever they are looked
/// at. Where there is none, it is said what comes before a call, and only then is one made and are
/// they invited to it. Leaving the page meanwhile ends it.
struct CallsPerson: ViewModifier {
    let session: Session
    let person: String
    let name: String
    @Binding var asked: PersonCallAsked?
    @Binding var problem: String?
    /// The page is done with: the call begins.
    let done: () -> Void

    /// Asked whether to make a conversation, for this.
    @State private var question: PersonCallAsked?

    func body(content: Content) -> some View {
        content
            .task(id: asked) {
                guard let asked else { return }
                problem = nil
                await call(asked)
                if !Task.isCancelled { self.asked = nil }
            }
            .alert(t("Call {name}?", ["name": name]), isPresented: Binding(get: { question != nil }, set: { if !$0 { question = nil } }),
                   presenting: question) { question in
                Button(t("Invite and call")) { asked = PersonCallAsked(video: question.video, make: true) }
                Button(t("Cancel"), role: .cancel) {}
            } message: { _ in
                Text(t("You have no encrypted conversation with {name} yet. One is made, and {name} is invited to it. They can answer once they have accepted the invitation.",
                       ["name": name]))
            }
    }

    private func call(_ asked: PersonCallAsked) async {
        do {
            switch try await Calls.shared.find(session, CallPerson(id: person, name: name, video: asked.video), make: asked.make) {
            case .unmade: question = asked
            case .ready(let begin):
                done()
                begin()
            case .dropped: break
            }
        } catch {
            if !Task.isCancelled { problem = said(error) }
        }
    }
}
