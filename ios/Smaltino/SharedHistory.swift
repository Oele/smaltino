import SwiftUI

// Messages the user can read because whoever invited them shared the room's history with
// them then (MSC4268): sent before they were in the room. Marked beside the time, as Element
// X has it; the words are Android's (ui/Identities.kt) and the web's (RoomView.tsx).

/// Why a message the user could read was sent before they were in the room: who shared it
/// with them, by their name and Matrix ID.
func sharedText(_ by: Person) -> String {
    let who = by.displayName.map { "\($0) (\(by.userId))" } ?? by.userId
    return t("{who} shared this message since you were not in the room when it was sent.", ["who": who])
}

extension TimelineItem {
    /// Who shared it with the user as they were invited, where it is such a message.
    var sharedBy: Person? {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, sharedBy, _, _, _, _, _) = self else { return nil }
        return sharedBy
    }
}

/// Who shared which of a conversation's messages, by the message's place in it (`Message.id`):
/// what the conversation hands down to the marks beside its messages' times, as `shields(in:)`.
func sharers(in items: [TimelineItem]) -> [String: Person] {
    var found: [String: Person] = [:]
    for item in items {
        if let by = item.sharedBy { found[item.id] = by }
    }
    return found
}

private struct MessageSharersKey: EnvironmentKey {
    static let defaultValue: [String: Person] = [:]
}

extension EnvironmentValues {
    /// Who shared the messages of the conversation being shown (`sharers(in:)`).
    var messageSharers: [String: Person] {
        get { self[MessageSharersKey.self] }
        set { self[MessageSharersKey.self] = newValue }
    }
}

/// A shared message's mark beside its time, in the time's colour: a clock turned back. A touch
/// says who shared it. Nothing for any other message. As Android's `SharedMark`.
struct SharedMark: View {
    /// The message, by its place in the conversation (`Message.id`).
    let of: String
    let colour: Color
    @Environment(\.messageSharers) private var sharers
    @State private var asking = false

    var body: some View {
        if let by = sharers[of] {
            Button { asking = true } label: {
                Image(systemName: "clock.arrow.circlepath")
                    .foregroundStyle(colour)
                    .touchArea(rising: Space.s)
            }
            .buttonStyle(.pressed)
            .accessibilityLabel(sharedText(by))
            .accessibilityIdentifier("shared-history")
            .alert(t("Shared history"), isPresented: $asking) {
                Button(t("OK"), role: .cancel) {}
            } message: {
                Text(sharedText(by))
            }
        }
    }
}
