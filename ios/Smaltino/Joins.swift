import SwiftUI

// Joining a room, the same from wherever one is joined: "Join a room", a link to one, the rooms
// of a space. To join a large room on another server the user's own server can need minutes. So
// after a few seconds it is said that this can take long and need not be waited for, and closing
// what asked for it leaves the join going: the room then comes into the list by itself, and a
// join that fails after all is said in a toast. As Android's ui/Joins.kt and the web's joins.tsx;
// what counts as failed is the core's to say (joins.rs).

/// How long a join goes on before it is said that it can take minutes.
private let joinTakesLong = Duration.seconds(5)

/// How long those words stand in a list's row before the room is no longer gone to by itself:
/// until they can have been read, the user still waits.
private let joinWordsRead = Duration.seconds(3)

/// Joining from one place: a sheet, or (`inList`) a row of a list. That place waits for the room
/// until it is closed (`close`); and in a list, where there is nothing to close, until it was
/// said that nobody needs to wait, and there was time to read that.
@MainActor @Observable
final class RoomJoin {
    /// Whether a room is being joined from here.
    private(set) var joining = false
    /// Whether that has gone on for long enough to say so.
    private(set) var long = false
    @ObservationIgnored private var closed = false
    /// Whether that was said long enough ago to have been read.
    @ObservationIgnored private var read = false
    @ObservationIgnored private let inList: Bool

    init(inList: Bool = false) { self.inList = inList }

    /// What asked for the join is closed: the join goes on.
    func close() { closed = true }

    /// Has `ask` join `room` (what it is called there), and calls `joined` or `failed` while
    /// this place waits.
    func join(_ room: String, ask: @escaping () async throws -> String, failed: @escaping (String) -> Void,
              joined: @escaping (String) -> Void) {
        joining = true
        long = false
        read = false
        let saying = Task {
            try? await Task.sleep(for: joinTakesLong)
            guard !Task.isCancelled else { return }
            long = true
            announce(inList ? joiningLongInList() : joiningLong())
            try? await Task.sleep(for: joinWordsRead)
            guard !Task.isCancelled else { return }
            read = true
        }
        // (A task of its own, which nothing that is closed ends.)
        Task {
            let outcome: Result<String, Error>
            do {
                outcome = .success(try await ask())
            } catch {
                outcome = .failure(error)
            }
            saying.cancel()
            let waitedFor = !closed && !(inList && read)
            joining = false
            long = false
            switch outcome {
            case let .success(roomId):
                if waitedFor { joined(roomId) }
            case let .failure(error):
                let problem = said(error)
                if waitedFor {
                    failed(problem)
                } else {
                    JoinsFailed.shared.tell(t("Could not join {room}: {problem}", ["room": room, "problem": problem]))
                }
            }
        }
    }
}

/// Why a join failed that nothing on the screen waits for any more, or that a space was left
/// whose page is gone with it (LeaveSpace.swift), said for four seconds over the list or the
/// conversation (RoomsView.swift).
@MainActor @Observable
final class JoinsFailed {
    static let shared = JoinsFailed()
    private(set) var told: String?
    @ObservationIgnored private var tellings = 0

    func tell(_ words: String) {
        told = words
        announce(words)
        tellings += 1
        let mine = tellings
        Task {
            try? await Task.sleep(for: .seconds(4))
            if tellings == mine { told = nil }
        }
    }
}

private func joiningLong() -> String {
    t("Joining a large room can take minutes. You can close this: the room comes into your list by itself.")
}

/// The same in a list's row, where there is nothing to close.
func joiningLongInList() -> String {
    t("Joining a large room can take minutes. You don't have to wait: the room comes into your list by itself.")
}

/// What a sheet shows while a room is joined. `fill` as `LoadingView` has it.
struct JoiningView: View {
    let join: RoomJoin
    var fill = true

    var body: some View {
        VStack(spacing: Space.l) {
            LoadingView(words: t("Joining…"), fill: false)
            if join.long {
                Text(joiningLong())
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .transition(.opacity)
                    .accessibilityIdentifier("joining-long")
            }
        }
        .motion(Motion.enter(Motion.short), value: join.long)
        .padding(.top, fill ? Space.xxxl : 0)
        .padding(.horizontal, fill ? Space.xl : 0)
        .frame(maxWidth: .infinity, maxHeight: fill ? .infinity : nil, alignment: .top)
    }
}
