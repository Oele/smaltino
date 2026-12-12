import SwiftUI

/// The polls asked in the room, on a page behind its info, as Element X lists them: those still
/// open, then those that have ended, each the latest first, with who asked and when; a touch
/// goes to the poll in the conversation. As the files are found (RoomFilesPage.swift): a page
/// of history at a time, and further back when asked, with the way to that at the end while
/// there is more. As on Android (ui/RoomDetails.kt, RoomPolls): a flat list, each poll a row of
/// two lines (`ListRow`), under a header for those still open and one for those ended.
struct RoomPollsPage: View {
    let session: Session
    let roomId: String
    @Environment(\.showInConversation) private var showInConversation

    /// The polls found so far; nil until the first were looked for.
    @State private var polls: [RoomPoll]?
    /// What the core wants back to look for older ones; nil at the room's beginning.
    @State private var more: String?
    @State private var busy = false
    @State private var problem: String?
    /// Where the polls were last looked for from (nil: the latest): what "Try again" does again.
    @State private var asked: String?

    /// Those still open, and those ended, each with its header's words.
    private var groups: [(String, [RoomPoll])] {
        let all = polls ?? []
        return [(t("Ongoing"), all.filter { !$0.ended }), (t("Ended"), all.filter(\.ended))]
    }

    var body: some View {
        let shown = groups.filter { !$0.1.isEmpty }
        List {
            Group {
                // (Could not be had: said, with the way to ask the server again, from where it was.)
                if let problem {
                    ErrorText(problem, id: "polls-problem") { Task { await load(from: polls == nil ? nil : asked) } }
                        .stateInset()
                        .listRowSeparator(.hidden)
                }
                // While they are looked for: rows of two lines, as the polls' are.
                if polls == nil && problem == nil {
                    LoadingRows(shape: .twoLine, words: t("Looking for polls…")).stateRow()
                }
                ForEach(shown, id: \.0) { group, inIt in
                    Section {
                        ForEach(inIt, id: \.eventId) { poll in row(poll) }
                    } header: {
                        SectionHeader(group, count: inIt.count)
                    }
                }
                if let polls, !polls.isEmpty, let more {
                    Button(busy ? t("Looking…") : t("Look further back")) { Task { await load(from: more) } }
                        .disabled(busy)
                        .frame(minHeight: Touch.least)
                        .listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
                        .listRowSeparator(.hidden)
                        .accessibilityIdentifier("polls-further")
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        // None (among the latest, or at all): a page that says so, with the way further back
        // where there is more.
        .emptyPage(polls?.isEmpty == true && problem == nil,
                   more != nil ? t("No polls among the latest messages.") : t("No polls in this room yet."),
                   symbol: "chart.bar",
                   action: further,
                   id: "polls-none")
        // (More polls, from further back, come in as rows do: `listMotion`.)
        .listMotion(shown.flatMap { [$0.0] + $0.1.map(\.eventId) })
        .navigationTitle(t("Polls"))
        .navigationBarTitleDisplayMode(.inline)
        .task { if polls == nil { await load(from: nil) } }
    }

    /// One poll: what it asks, and who asked it and when; a touch goes to it in the conversation.
    private func row(_ poll: RoomPoll) -> some View {
        let sender = poll.sender.displayName ?? localpart(poll.sender.userId)
        return ListRow(poll.question, supporting: "\(sender) · \(dayLabel(poll.timestamp))", leading: .icon("chart.bar"),
                       density: .twoLine) { showInConversation?(poll.eventId) }
            .accessibilityHint(t("Show in conversation"))
            .accessibilityIdentifier("room-poll")
    }

    /// The way further back, as the empty page's action, where there is more.
    private var further: (title: String, act: () -> Void)? {
        guard let more else { return nil }
        return (title: busy ? t("Looking…") : t("Look further back"), act: { Task { await load(from: more) } })
    }

    private func load(from: String?) async {
        busy = true
        problem = nil
        asked = from
        do {
            let found = try await session.client.roomPolls(roomId: roomId, more: from)
            polls = from == nil ? found.polls : (polls ?? []) + found.polls
            more = found.more
        } catch {
            problem = said(error)
        }
        busy = false
    }
}
