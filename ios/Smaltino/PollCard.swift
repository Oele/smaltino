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
    @Environment(\.heldMessage) private var held

    /// The answers the user chose.
    private var mine: [String] { answers.filter { $0.voters.contains(session.userId) }.map(\.id) }

    var body: some View {
        let mine = mine
        let voters = Set(answers.flatMap(\.voters)).count
        VStack(alignment: .leading, spacing: Space.s) {
            Text(question)
                .fontWeight(.semibold)
                // A long press of its own: the card's is not seen between its buttons, which
                // keep their taps.
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
                .highPriorityGesture(LongPressGesture(minimumDuration: 0.4).onEnded { _ in held?() })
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
/// Android, or one's own changed from its message before anyone voted, which leaves what is in
/// the box as it is: the question, two to twenty answers (one more field whenever the last is filled
/// in), and whether several may be chosen and whether who chose what is kept until it has
/// ended.
struct PollSheet: View {
    private enum Purpose {
        case ask(Conversation, replyTo: String?, sent: () -> Void)
        case change(Message, MessageWork)
    }
    private let purpose: Purpose
    private let roomId: String

    @Environment(\.dismiss) private var dismiss
    @Environment(\.suspended) private var suspended
    @State private var question = ""
    @State private var answers = ["", ""]
    @State private var several = false
    @State private var hidden = false
    @State private var busy = false
    /// Whether the poll could not be changed any more while the form was open.
    @State private var withdrawn = false
    @State private var problem: String?
    @FocusState private var asking: Bool

    /// `sent`: called when it was asked: the reader is brought to the latest, where it stands.
    init(conversation: Conversation, replyTo: String?, sent: @escaping () -> Void) {
        purpose = .ask(conversation, replyTo: replyTo, sent: sent)
        roomId = conversation.roomId
    }

    init(changing message: Message, work: MessageWork) {
        purpose = .change(message, work)
        roomId = work.roomId
        guard case let .poll(question, answers, maximum, showsVotes, _) = message.body else { return }
        _question = State(initialValue: question)
        let texts = answers.map(\.text)
        _answers = State(initialValue: texts.count < 20 ? texts + [""] : texts)
        _several = State(initialValue: maximum > 1)
        _hidden = State(initialValue: !showsVotes)
    }

    private var filled: [String] { answers.map(\.trimmed).filter { !$0.isEmpty } }
    private var changing: Bool { if case .change = purpose { true } else { false } }
    /// Whether it may still be changed: a vote, its end or a change from another device can
    /// come in while the form is open.
    private var allowed: Bool {
        guard case let .change(message, work) = purpose else { return true }
        return !suspended && work.mayEditPoll(message)
    }
    /// (Nothing changed: nothing to save.)
    private var changed: Bool {
        guard case let .change(message, _) = purpose, case let .poll(was, options, maximum, showsVotes, _) = message.body else { return true }
        return question.trimmed != was || filled != options.map(\.text) || several != (maximum > 1) || hidden == showsVotes
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Question"), text: $question, prompt: .quiet(t("Question")), axis: .vertical)
                        .accessibilityLabel(t("Question"))
                        .focused($asking)
                        .focusedAtOnce($asking, !changing)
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
                                Button {
                                    let taken = answers.remove(at: n)
                                    // (Out of the full twenty: again a field to fill in.)
                                    if !taken.trimmed.isEmpty, answers.last?.trimmed.isEmpty == false { answers.append("") }
                                } label: {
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
            .disabled(changing && busy)
            .surfaces()
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle(changing ? t("Edit poll") : t("Poll"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass()
                        .disabled(changing && busy)
                        .accessibilityIdentifier("poll-cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(changing ? (busy ? t("Saving…") : t("Save")) : (busy ? t("Asking…") : t("Ask")), action: send)
                        .disabled(busy || !allowed || !changed || question.trimmed.isEmpty || filled.count < 2)
                        .onGlass()
                        .accessibilityIdentifier(changing ? "poll-save" : "poll-ask")
                }
            }
        }
        .interactiveDismissDisabled(changing && busy)
        // (Its own change comes in before the server's answer to it: that closes it as well.)
        .onChange(of: allowed, initial: true) { _, now in
            guard !now else { return }
            withdrawn = true
            dismiss()
        }
    }

    private func send() {
        busy = true
        problem = nil
        let question = question.trimmed, answers = filled, several = several, hidden = hidden
        SendOrder.run(in: roomId) {
            do {
                switch purpose {
                case let .ask(conversation, replyTo, sent):
                    // (Asked before the conversation was open: it goes once it is.)
                    guard let timeline = await conversation.atHand() else {
                        problem = t("Could not open the conversation")
                        busy = false
                        return
                    }
                    try await timeline.sendPoll(question: question, answers: answers, several: several, hidden: hidden, replyTo: replyTo)
                    sent()
                case let .change(message, work):
                    // (Gone meanwhile, behind what was still being sent: nothing goes.)
                    guard !withdrawn else { return }
                    _ = try await work.editPoll(message, question, answers, several: several, hidden: hidden)
                }
                if !withdrawn { dismiss() }
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}
