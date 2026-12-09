import SwiftUI

/// The room's threads, on a page behind its info: those with the latest answers first, each
/// by the message it hangs under, with how many answers it holds and the latest of them
/// where that can be read here (in an encrypted room the server hands it on encrypted: where
/// the device cannot read it, only the number is said). A touch opens the thread, over this
/// page, where Android opens it in the conversation; the list is asked for again when the
/// way back leads here. As on Android (ui/RoomDetails.kt, RoomThreads): a flat list, as the
/// room's people are, each thread a row of three lines (`ListRow`) with the picture of who
/// began it; and, as a row that leads to a page does on iOS, a chevron at its end, after when.
struct RoomThreadsPage: View {
    let session: Session
    let roomId: String

    /// The room's threads; nil until the server has answered.
    @State private var threads: [RoomThread]?
    @State private var problem: String?
    /// The thread that is looked at.
    @State private var open: OpenThread?

    var body: some View {
        List {
            Group {
                // (Could not be had: said, with the way to ask the server again.)
                if let problem {
                    ErrorText(problem, id: "threads-problem") { Task { await again() } }
                        .stateInset()
                        .listRowSeparator(.hidden)
                }
                // While they come: rows of three lines, as the threads' are.
                if threads == nil && problem == nil {
                    LoadingRows(shape: .threeLine, words: t("Loading threads…")).stateRow()
                }
                ForEach(threads ?? [], id: \.rootEventId) { thread in
                    RoomThreadRow(session: session, thread: thread) { open = OpenThread(under: thread.rootEventId) }
                        .accessibilityHint(t("Open the thread"))
                        .accessibilityIdentifier("room-thread")
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        // None: a page that says so.
        .emptyPage(threads?.isEmpty == true && problem == nil, t("No threads in this room yet."),
                   symbol: "bubble.left.and.text.bubble.right", id: "threads-none")
        // (A thread with a new answer moves up, as rows do: `listMotion`.)
        .listMotion((threads ?? []).map(\.rootEventId))
        .navigationTitle(t("Threads"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(item: $open) { ThreadView(session: session, roomId: roomId, thread: $0) }
        // (Also when a thread that was looked at is left: it may hold more answers now.)
        .task { await load() }
    }

    /// Asks the server again, after it could not be asked: the placeholder rows while it
    /// answers, where there were no threads yet.
    private func again() async {
        problem = nil
        if threads?.isEmpty == true { threads = nil }
        await load()
    }

    private func load() async {
        do {
            threads = try await session.client.roomThreads(roomId: roomId)
            problem = nil
        } catch {
            // (Given up for the next: nothing went wrong.)
            guard !Task.isCancelled else { return }
            problem = said(error)
            if threads == nil { threads = [] }
        }
    }
}

/// One thread of the room: a row of three lines (`ListRow`), the picture of who wrote the
/// message it hangs under and their name, that message, and under it how many answers it has
/// and the latest of them; when it was said at its end, before the chevron. A touch does
/// `open`.
private struct RoomThreadRow: View {
    let session: Session
    let thread: RoomThread
    let open: () -> Void

    var body: some View {
        let name = thread.sender.displayName ?? localpart(thread.sender.userId)
        ListRow(name, supporting: oneLine(thread.text), thirdLine: answers,
                leading: .picture(session, id: thread.sender.userId, name: name, mxc: thread.sender.avatarUrl),
                trailing: .chevron(aside: recency(thread.timestamp)), density: .twoLine, preview: true, action: open)
    }

    /// "2 replies · Ann: the latest of them", or the number alone.
    private var answers: String {
        let latest = thread.latestText.map { text in
            [thread.latestSender.map { $0.displayName ?? localpart($0.userId) }, oneLine(text)]
                .compactMap { $0 }.joined(separator: ": ")
        }
        return [repliesWords(thread.replies), latest].compactMap { $0 }.joined(separator: " · ")
    }
}
