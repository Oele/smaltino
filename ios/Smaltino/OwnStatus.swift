import SwiftUI

/// A status as one line: its emoji and its words, whichever there are. (Others' too:
/// TheirStatus.swift.)
func statusLine(_ status: Status?) -> String? {
    guard let status else { return nil }
    let line = [status.emoji, status.text].filter { !$0.isEmpty }.joined(separator: " ")
    return line.isEmpty ? nil : line
}

/// How long a status's words may be, as on Android and the web.
private let statusLimit = 80

/// Statuses offered to choose from, as Element and Slack offer some: or one's own.
private var suggested: [(emoji: String, words: String)] {
    [
        ("📅", t("In a meeting")),
        ("🏠", t("Working from home")),
        ("🚆", t("Travelling")),
        ("🤒", t("Off sick")),
        ("🌴", t("On holiday")),
    ]
}

/// A status of one's own (MSC4426): an emoji and a few words beside one's name, for all who
/// share a room with one. Set from suggestions or written, and taken away. A row of the
/// account's list, under the name and picture; a touch opens it to be changed. As on Android
/// (ui/Account.kt, `OwnStatus`) and the web.
struct OwnStatus: View {
    let session: Session
    /// What the server has, as far as it has said.
    @State private var status: Status?
    @State private var editing = false

    var body: some View {
        Button { editing = true } label: {
            HStack {
                Text(t("Status")).foregroundStyle(Theme.onSurface)
                Spacer()
                Text(statusLine(status) ?? t("No status"))
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .lines(1)
            }
        }
        .accessibilityIdentifier("own-status")
        .task { status = try? await session.client.statusOf(userId: session.userId) }
        .sheet(isPresented: $editing) {
            StatusSheet(status: status, cancel: { editing = false }) { chosen in
                try await session.client.setStatus(status: chosen)
                status = chosen
                editing = false
            }
        }
    }
}

/// The status being written: a suggestion taken, or an emoji and words of one's own; and
/// the one there is, taken away. `save` is given the new one, or nil to have none.
private struct StatusSheet: View {
    let had: Bool
    let cancel: () -> Void
    let save: (Status?) async throws -> Void
    @State private var emoji: String
    @State private var text: String
    @State private var problem: String?
    @FocusState private var writing: Bool
    @Environment(\.verticalSizeClass) private var height

    init(status: Status?, cancel: @escaping () -> Void, save: @escaping (Status?) async throws -> Void) {
        had = status != nil
        self.cancel = cancel
        self.save = save
        _emoji = State(initialValue: status.flatMap { $0.emoji.isEmpty ? nil : $0.emoji } ?? "💬")
        _text = State(initialValue: status?.text ?? "")
    }

    private static let entry = "status-entry"

    var body: some View {
        ScrollViewReader { page in form(page) }
    }

    private func form(_ page: ScrollViewProxy) -> some View {
        Asked(title: t("Your status"), cancel: cancel,
              answer: SheetAnswer(title: t("Save"), id: "save-status", enabled: !text.trimmed.isEmpty) {
                  attempt(Status(emoji: emoji.isEmpty ? "💬" : emoji, text: text.trimmed))
              }) {
            // iOS brings the focused field above the keyboard, but leaves its footer
            // under it if the suggestions come first.
            Section {
                HStack(spacing: Space.m) {
                    // One emoji, from the keyboard's own: what is written last is the one.
                    TextField("💬", text: $emoji)
                        .multilineTextAlignment(.center)
                        .frame(width: 44)
                        .accessibilityLabel(t("Emoji: {emoji}", ["emoji": emoji]))
                        .accessibilityIdentifier("status-emoji")
                        .onChange(of: emoji) { _, written in
                            if written.count > 1, let last = written.last { emoji = String(last) }
                        }
                    Divider()
                    Field(t("Status"), text: $text, prompt: t("What are you up to?"), id: "status-text", limit: statusLimit, row: true,
                          focus: $writing)
                        .focusedAtOnce($writing)
                }
                .id(Self.entry)
            } footer: {
                // (How much of a status is typed, at the end, from 80% of what it may be.)
                HStack(alignment: .firstTextBaseline, spacing: Space.l) {
                    Text(t("Everyone who shares a room with you can see your status. It is not encrypted."))
                        .formNote()
                        .lineLimit(nil)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let count = FieldCount.shown(text, of: statusLimit) {
                        FieldCount(typed: count.typed, limit: count.limit)
                    }
                }
            }
            if let problem { ErrorText(problem, id: "status-problem") }
            // (Taking it away can be done again, as a status can be set again: no danger.)
            if had {
                Section {
                    Button(t("Clear status")) { attempt(nil) }
                        .accessibilityIdentifier("clear-status")
                }
            }
            Section {
                ForEach(suggested, id: \.emoji) { one in
                    Button("\(one.emoji) \(one.words)") {
                        emoji = one.emoji
                        text = one.words
                        // A suggestion near the end may have taken the field and its note out of sight.
                        page.scrollTo(Self.entry, anchor: .top)
                    }
                    .foregroundStyle(Theme.onSurface)
                }
            }
        }
        // On a phone on its side the form's top margin pushes the audience
        // under the keyboard's predictions. Keep the whole note and the row's
        // usual touch area, starting just below the bar.
        .contentMargins(.top, height == .compact ? 0 : nil, for: .scrollContent)
    }

    private func attempt(_ chosen: Status?) {
        problem = nil
        Task {
            do {
                try await save(chosen)
            } catch {
                problem = said(error)
            }
        }
    }
}
