import SwiftUI

// The messages a room keeps pinned: a bar over the conversation says how many there are,
// for everyone; a touch lists them, and a touch on one goes to it, wherever it is. Those
// who may pin and unpin: from what can be done with a message, and unpin from the list.
// As on Android (ui/Room.kt), where the bar is a button over the conversation.

/// Over a conversation whose room keeps messages pinned: how many, and the way to them.
struct PinnedBar: View {
    let count: Int
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            // (The pin and the chevron: drawings, not words, kept outside the type roles.)
            HStack(spacing: Space.s) {
                Image(systemName: "pin.fill").font(.footnote).foregroundStyle(Theme.primary)
                Text(count == 1 ? t("1 pinned message") : t("{n} pinned messages", ["n": count]))
                    .font(.bodySmall)
                    .foregroundStyle(Theme.onSurface)
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.caption2).foregroundStyle(Theme.onSurfaceVariant)
            }
            .padding(.horizontal, Space.l)
            .padding(.vertical, Space.s)
            // Its whole touch area within the bar: one reaching past it would take the top of
            // the way up to what is new under it (ConversationFurniture.swift, `UnreadAbove`).
            .frame(minHeight: Touch.least)
            .touchArea()
        }
        .buttonStyle(.lit())
        // Keep the button's accessibility frame below the navigation bar.
        .background(.bar, ignoresSafeAreaEdges: [])
        .overlay(alignment: .bottom) { Divider() }
        .accessibilityIdentifier("pinned-open")
    }
}

private struct PinnedMessagesKey: EnvironmentKey {
    static let defaultValue: Set<String> = []
}

extension EnvironmentValues {
    /// What the room of the conversation being shown keeps pinned, by event ID.
    var pinnedMessages: Set<String> {
        get { self[PinnedMessagesKey.self] }
        set { self[PinnedMessagesKey.self] = newValue }
    }
}

extension Message {
    /// Whether it is one of `pinned`, and still says something.
    func isPinned(among pinned: Set<String>) -> Bool {
        if case .redacted = body { return false }
        return eventId.map(pinned.contains) ?? false
    }
}

/// A small pin beside the time of a message the room keeps pinned, in the time's colour. As on
/// Android and the web.
struct PinMark: View {
    let of: Message
    @Environment(\.pinnedMessages) private var pinned

    var body: some View {
        if of.isPinned(among: pinned) {
            Image(systemName: "pin.fill").accessibilityLabel(t("Pinned"))
        }
    }
}

/// The light row in this sheet needs a stronger accent for small text.
private struct UnpinLabel: View {
    @Environment(\.isEnabled) private var enabled
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let title = Text(t("Unpin"))
        if enabled && scheme == .light && !Look.shared.known {
            title.foregroundStyle(Theme.onPrimaryContainer)
        } else {
            title
        }
    }
}

/// What the room keeps pinned, the one pinned last first: a touch leads to the message,
/// and who may takes one off the pinned ones.
struct PinnedPage: View {
    let session: Session
    let work: MessageWork

    var body: some View {
        NavigationStack {
            List {
                if let pins = work.pins, !pins.messages.isEmpty {
                    ForEach(pins.messages, id: \.eventId) { pinned in
                        HStack(spacing: Space.m) {
                            Button {
                                work.showingPinned = false
                                work.go(to: pinned.eventId)
                            } label: {
                                HStack(alignment: .top, spacing: Space.m) {
                                if let picture = pinned.picture { PictureBeside(session: session, picture: picture) }
                                VStack(alignment: .leading, spacing: Space.xxs) {
                                    // As it reads now, marked beside its sender when it was corrected,
                                    // as in the conversation (where a long one is cut short, the mark stays).
                                    HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                                        Text(pinned.sender ?? t("Someone")).font(.labelLarge)
                                        if pinned.edited {
                                            Text(t("(edited)"))
                                                .font(.labelSmall)
                                                .foregroundStyle(Theme.onSurfaceVariant)
                                        }
                                    }
                                    Text(pinned.text.map(oneLine) ?? t("A message that cannot be fetched"))
                                        .lineLimit(3)
                                        .foregroundStyle(pinned.text == nil ? Theme.onSurfaceVariant : Theme.onSurface)
                                    if let sent = pinned.timestamp {
                                        Text(readAt(sent)).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant)
                                    }
                                }
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                            }
                            .accessibilityHint(t("Go to the message"))
                            .accessibilityIdentifier("pinned-message")
                            if pins.mayChange {
                                // (Words a line high, touched over `Touch.least`.)
                                Button { work.pin(pinned.eventId, false) } label: { UnpinLabel().touchArea() }
                                    .buttonStyle(.borderless)
                                    // (One change at a time: MessageWork.changingPins.)
                                    .disabled(work.changingPins)
                                    .accessibilityIdentifier("pinned-unpin")
                            }
                        }
                        .pressedRow()
                    }
                    .raised()
                } else if work.pins == nil {
                    // (While they are fetched, as on Android.)
                    LoadingInline().frame(minHeight: Touch.least).raised()
                } else {
                    EmptyState(text: t("Nothing is pinned here any more."), id: "pinned-none").stateRow().raised()
                }
            }
            .surfaces()
            .navigationTitle(t("Pinned messages"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { work.showingPinned = false }.onGlass().accessibilityIdentifier("pinned-close")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
