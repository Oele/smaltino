import SwiftUI

/// What a message is besides words or a file, in its bubble: a poll, a place, or a place
/// as it changes. Nothing for any other message.
struct MessageCard: View {
    let session: Session
    let message: Message

    var body: some View {
        switch message.body {
        case let .poll(question, answers, maxSelections, showsVotes, ended):
            PollCard(session: session, message: message, question: question, answers: answers,
                     maxSelections: maxSelections, showsVotes: showsVotes, ended: ended)
        case let .location(_, place, description, senderWasThere):
            if let place {
                PlaceCard(place: place, title: placeTitle(description, senderWasThere: senderWasThere))
            }
        case let .liveLocation(place, updated, live, until, description):
            LiveLocationCard(session: session, own: message.isOwn, place: place, updated: updated, live: live,
                             until: until, description: description)
        default:
            EmptyView()
        }
    }
}

/// The same in the reading view, which is for reading: a poll by its question, a place on
/// its card. As on Android (Room.kt, `ReaderRow`).
struct ReaderCard: View {
    let message: Message

    var body: some View {
        switch message.body {
        case let .poll(question, _, _, _, _):
            Text(t("Poll: {question}", ["question": question])).foregroundStyle(InChat.onSurfaceVariant)
        case let .location(_, place, description, senderWasThere):
            if let place {
                PlaceCard(place: place, title: placeTitle(description, senderWasThere: senderWasThere))
            }
        default:
            EmptyView()
        }
    }
}

/// A question with its answers. A touch on an answer votes for it, or takes the vote back;
/// where several may be chosen, each touch adds or takes one. How many chose what is shown
/// once the poll allows it, as a number and as a bar behind the answer. The one who asked
/// may end it. As on Android (ui/Poll.kt) and the web.
struct PollCard: View {
    let session: Session
    let message: Message
    let question: String
    let answers: [PollAnswer]
    let maxSelections: UInt32
    let showsVotes: Bool
    let ended: Bool
    @Environment(Conversation.self) private var conversation: Conversation?

    /// The answers the user chose.
    private var mine: [String] { answers.filter { $0.voters.contains(session.userId) }.map(\.id) }

    var body: some View {
        let mine = mine
        let voters = Set(answers.flatMap(\.voters)).count
        VStack(alignment: .leading, spacing: Space.s) {
            Text(question)
                .fontWeight(.semibold)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("poll-question-asked")
            ForEach(answers, id: \.id) { answer in
                let chosen = mine.contains(answer.id)
                let share = showsVotes && voters > 0 ? Double(answer.voters.count) / Double(voters) : 0
                Button { vote(answer, chosen: chosen, mine: mine) } label: {
                    HStack(spacing: Space.s) {
                        Text(answer.text)
                            .fontWeight(chosen ? .semibold : .regular)
                            .multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if showsVotes {
                            Text("\(answer.voters.count)").monospacedDigit()
                        }
                    }
                    .padding(.horizontal, Space.m)
                    .padding(.vertical, Space.s)
                    .background(alignment: .leading) {
                        GeometryReader { space in
                            Theme.primary.opacity(0.14).frame(width: space.size.width * share)
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: Radius.s))
                    .overlay {
                        RoundedRectangle(cornerRadius: Radius.s)
                            .strokeBorder(chosen ? Theme.primary : InChat.outlineVariant, lineWidth: 1)
                    }
                    .touchArea()
                }
                .buttonStyle(.pressed)
                .disabled(!message.actionable || ended)
                .accessibilityLabel(answer.text)
                .accessibilityValue(showsVotes ? "\(answer.voters.count)" : "")
                .accessibilityHint(t("Vote"))
                .accessibilityAddTraits(chosen ? .isSelected : [])
                .accessibilityIdentifier("vote \(answer.text)")
            }
            Text(state(voters))
                .font(.bodySmall)
                .foregroundStyle(InChat.onSurfaceVariant)
                .accessibilityIdentifier("poll-state")
            if !ended && message.isOwn && message.actionable {
                Button {
                    Task { await conversation?.ask { try await $0.endPoll(id: message.id) } }
                } label: {
                    Text(t("End the poll")).touchArea()
                }
                .buttonStyle(.borderless)
                .accessibilityIdentifier("poll-end")
            }
        }
        .frame(maxWidth: 420, alignment: .leading)
        .padding(.vertical, Space.xs)
    }

    /// How it stands: how many voted, or that this is told when it ends; and how many may
    /// be chosen, where that is more than one.
    private func state(_ voters: Int) -> String {
        let count = switch voters {
        case 0: t("No votes yet.")
        case 1: t("1 person voted.")
        default: t("{n} people voted.", ["n": voters])
        }
        var said = if ended {
            "\(t("The poll has ended.")) \(count)"
        } else if showsVotes {
            count
        } else {
            t("Who chose what is shown when the poll ends.")
        }
        if !ended && maxSelections > 1 { said += " " + t("Choose up to {n}.", ["n": maxSelections]) }
        return said
    }

    private func vote(_ answer: PollAnswer, chosen: Bool, mine: [String]) {
        let now: [String]
        if chosen {
            now = mine.filter { $0 != answer.id }
        } else if maxSelections <= 1 {
            now = [answer.id]
        } else if mine.count < Int(maxSelections) {
            now = mine + [answer.id]
        } else {
            return
        }
        Task { await conversation?.ask { try await $0.vote(id: message.id, answers: now) } }
    }
}

/// A poll asked from the "+" beside the box, as Element X has it and as on the web and
/// Android: the question, two to twenty answers (one more field whenever the last is filled
/// in), and whether several may be chosen and whether who chose what is kept until it has
/// ended.
struct PollSheet: View {
    let conversation: Conversation
    let replyTo: String?
    /// Called when it was asked: the reader is brought to the latest, where it stands.
    let sent: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var question = ""
    @State private var answers = ["", ""]
    @State private var several = false
    @State private var hidden = false
    @State private var busy = false
    @State private var problem: String?
    @FocusState private var asking: Bool

    private var filled: [String] { answers.map(\.trimmed).filter { !$0.isEmpty } }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Question"), text: $question, prompt: .quiet(t("Question")), axis: .vertical)
                        .accessibilityLabel(t("Question"))
                        .focused($asking)
                        .focusedAtOnce($asking)
                        .accessibilityIdentifier("poll-question")
                }
                .raised()
                Section {
                    ForEach(answers.indices, id: \.self) { n in
                        HStack {
                            TextField(t("Answer {n}", ["n": n + 1]), text: Binding(
                                get: { n < answers.count ? answers[n] : "" },
                                set: { now in
                                    guard n < answers.count else { return }
                                    answers[n] = now
                                    // One more field once the last is written in, up to twenty.
                                    if n == answers.count - 1 && !now.trimmed.isEmpty && answers.count < 20 { answers.append("") }
                                }), prompt: .quiet(t("Answer {n}", ["n": n + 1])))
                                .accessibilityLabel(t("Answer {n}", ["n": n + 1]))
                                .accessibilityIdentifier("poll-answer-\(n)")
                            if answers.count > 2 {
                                Button { answers.remove(at: n) } label: {
                                    Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.onSurfaceVariant)
                                }
                                .buttonStyle(.borderless)
                                .accessibilityLabel(t("Remove answer {n}", ["n": n + 1]))
                            }
                        }
                    }
                }
                .raised()
                Section {
                    // Settings of the poll: rows the whole of which turn their switches, their
                    // words where the fields' begin.
                    ListRow(t("Several answers may be chosen"), trailing: .toggle(several, change: { several = $0 }),
                            highlight: .card, wrap: true)
                        .accessibilityIdentifier("poll-several")
                    ListRow(t("Results only when the poll has ended"), supporting: t("Until then everyone sees only their own choice."),
                            trailing: .toggle(hidden, change: { hidden = $0 }), highlight: .card, wrap: true)
                        .accessibilityIdentifier("poll-hidden")
                    if let problem {
                        ErrorText(problem, id: "poll-problem")
                    }
                }
                .raised()
            }
            .surfaces()
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle(t("Poll"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass()
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? t("Asking…") : t("Ask"), action: ask)
                        .disabled(busy || question.trimmed.isEmpty || filled.count < 2)
                        .onGlass()
                        .accessibilityIdentifier("poll-ask")
                }
            }
        }
    }

    private func ask() {
        guard let timeline = conversation.timeline else { return }
        busy = true
        problem = nil
        SendOrder.run(in: conversation.roomId) {
            do {
                try await timeline.sendPoll(question: question.trimmed, answers: filled, several: several, hidden: hidden, replyTo: replyTo)
                sent()
                dismiss()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}
