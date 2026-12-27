import SwiftUI

// The messages a room keeps pinned: a bar over the conversation shows them one at a time,
// for everyone; a touch goes to the one it shows, wherever it is, and "View all" lists them.
// Those who may pin and unpin: from what can be done with a message, and unpin from the list.
// As on Android (ui/PinnedBar.kt) and the web (PinnedBar.tsx).

/// Which of the pinned messages the bar shows: the one pinned last first, and after every touch
/// the one before it, around again after the oldest; from the one pinned last again where
/// others are pinned. Kept for one stay in the room (`RoomStay`), also in a part of it that a
/// touch on the bar opened over the conversation.
@Observable @MainActor
final class PinWalk {
    private var step = 0
    /// The pins it counts in, by event ID.
    private var among: [String] = []

    /// The one the next touch leads to, with its number in the list of them all, from 1. One
    /// that cannot be shown (an ignored person's, or one that cannot be fetched) is passed
    /// over: the list has it, for those who may unpin it. Nil where none can be shown.
    func next(in pins: Pins) -> (number: Int, pinned: Pinned)? {
        let shown = pins.messages.enumerated().filter { $0.element.text != nil }
        guard !shown.isEmpty else { return nil }
        let at = shown[(among == pins.messages.map(\.eventId) ? step : 0) % shown.count]
        return (at.offset + 1, at.element)
    }

    /// The one it showed was gone to: the one before it is next.
    func went(in pins: Pins) {
        let now = pins.messages.map(\.eventId)
        step = among == now ? step + 1 : 1
        among = now
    }
}

/// Over a conversation whose room keeps messages pinned: the one that a touch leads to
/// (`PinWalk`), and the way to the list of them all. What is shown of a message is the core's
/// line of it, as in the list: what its writer hid stays hidden. On a low window (a device held
/// sideways) it is one line: there is little room for the messages.
struct PinnedBar: View {
    let pins: Pins
    let walk: PinWalk
    let go: (String) -> Void
    let viewAll: () -> Void
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.verticalSizeClass) private var height

    var body: some View {
        if let next = walk.next(in: pins) {
            BesideOrUnder(gap: 0, large: size.isAccessibilitySize) {
                Button {
                    go(next.pinned.eventId)
                    walk.went(in: pins)
                } label: {
                    preview(next.number, next.pinned)
                }
                .buttonStyle(.lit())
                .accessibilityHint(t("Go to the message"))
                .accessibilityIdentifier("pinned-preview")
                Button(action: viewAll) {
                    Text(t("View all"))
                        .font(.labelLarge)
                        .foregroundStyle(BannerTone.info.action)
                        .padding(.horizontal, Space.l)
                        // Its whole touch area within the bar: one reaching past it would take the
                        // top of the way up to what is new under it (ConversationFurniture.swift,
                        // `UnreadAbove`).
                        .frame(minHeight: Touch.least)
                        .touchArea()
                }
                .buttonStyle(.lit())
                .accessibilityLabel("\(t("View all")): \(t("Pinned messages"))")
                .accessibilityIdentifier("pinned-open")
            }
            .background { Rectangle().fill(BannerTone.info.ground) }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("pinned-bar")
        }
    }

    private func preview(_ number: Int, _ pinned: Pinned) -> some View {
        let low = height == .compact && !size.isAccessibilitySize
        let words = low ? AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: Space.s))
            : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
        // (The pin: a drawing, not words, kept outside the type roles.)
        return HStack(spacing: Space.m) {
            Image(systemName: "pin.fill").font(.footnote).foregroundStyle(BannerTone.info.action).accessibilityHidden(true)
            words {
                Text(pins.messages.count == 1 ? t("1 pinned message")
                    : t("Pinned message {n} of {total}", ["n": number, "total": pins.messages.count]))
                    .font(.labelLarge)
                    .foregroundStyle(BannerTone.info.action)
                    .fixedSize(horizontal: low, vertical: true)
                Text("\(pinned.sender ?? t("Someone")): \(oneLine(pinned.text ?? ""))")
                    .font(.bodyMedium)
                    .foregroundStyle(BannerTone.info.ink)
                    .lineLimit(size.isAccessibilitySize ? 2 : 1)
                    .truncationMode(.tail)
                    .accessibilityIdentifier("pinned-words")
            }
        }
        .padding(.leading, Space.l)
        .padding(.vertical, Space.xs)
        .frame(maxWidth: .infinity, minHeight: Touch.least, alignment: .leading)
        .touchArea()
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
