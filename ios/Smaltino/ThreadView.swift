import SwiftUI

// Threads: the answers given under one message, apart from the rest of its room's
// conversation. A thread is a conversation of its own (`RoomView`, told which message it
// hangs under: its messages, its box, answers, reactions and corrections as in the room),
// pushed over the room's; the room's own conversation leaves those answers out and says
// under the message how many there are and what the latest is, which leads into it. A
// thread is begun from what can be done with a message. As on Android (ui/Room.kt, where
// the thread takes the conversation's place; here it lies on top, and back leads from it).

/// A thread to show, by the message it hangs under; and the message to go to in it, when
/// it is opened for one that a search found.
struct OpenThread: Identifiable, Hashable {
    /// The event ID of the message the thread hangs under.
    let under: String
    var sought: String?

    var id: String { under }
}

/// A thread as a conversation of its own: the message it hangs under and the answers given
/// there, oldest first, with a box that writes into it.
struct ThreadView: View {
    let session: Session
    let roomId: String
    let thread: OpenThread

    var body: some View {
        RoomView(session: session, roomId: roomId, sought: thread.sought, thread: thread.under)
            // (A conversation of its own for each: nothing of one thread is left in another.)
            .id(thread.under)
    }
}

/// Where what is written and not sent is kept (Drafts.swift): a thread keeps its own, apart
/// from its room's. As on Android.
func draftPlace(_ roomId: String, thread: String?) -> String {
    thread.map { "\(roomId) \($0)" } ?? roomId
}

extension TimelineItem {
    /// The thread under this message, if answers were given in one.
    var threadUnder: ThreadSummary? {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, thread, _, _, _, _, _, _, _) = self else { return nil }
        return thread
    }
}

/// "1 reply", "3 replies".
func repliesWords(_ count: UInt32) -> String {
    count == 1 ? t("1 reply") : t("{n} replies", ["n": count])
}

private struct OpenThreadKey: EnvironmentKey {
    static let defaultValue: ((String) -> Void)? = nil
}

extension EnvironmentValues {
    /// Opens the thread under a message of the conversation being shown, by that message's
    /// event ID. None where there is no way into one: in a thread, which has none of its own.
    var openThread: ((String) -> Void)? {
        get { self[OpenThreadKey.self] }
        set { self[OpenThreadKey.self] = newValue }
    }
}

/// What a room's conversation needs to lead into its threads: the way in, for the line
/// under a message and for what can be done with one (`openThread`), and the thread itself,
/// which comes in over the conversation. A thread (`enabled` false) leads into none.
struct LeadsToThreads: ViewModifier {
    let session: Session
    let roomId: String
    let enabled: Bool
    @State private var open: OpenThread?

    func body(content: Content) -> some View {
        content
            .navigationDestination(item: $open) { ThreadView(session: session, roomId: roomId, thread: $0) }
            .environment(\.openThread, enabled ? { open = OpenThread(under: $0) } : nil)
    }
}

/// Over a thread, in the bar: that it is one, and of which room.
struct ThreadTitle: View {
    let room: String

    var body: some View {
        // From the start of the bar, as the room's own title (RoomTitle.swift) and Android's.
        VStack(alignment: .leading, spacing: 0) {
            Text(t("Thread")).font(.titleMedium).lineLimit(1)
            if !room.isEmpty {
                Text(room).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).lineLimit(1)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("thread-title")
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension ToolbarContent {
    /// Something in the bar that is the room's and not a thread's (its search, its reading
    /// view, its info): there over the room's own conversation, not over a thread of it.
    @ToolbarContentBuilder func ofTheRoom(_ thread: String?) -> some ToolbarContent {
        if thread == nil { self }
    }
}

/// Among what can be done with a message: answering it in a thread of its own, which is
/// begun by the first answer, or gone on with. Offered for a message that is with the
/// server, where there is a way into threads. A row of one line with its drawing, as the
/// others there (`ListRow`).
struct ThreadAction: View {
    let message: Message
    @Environment(\.openThread) private var openThread
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        if let openThread, message.actionable, let under = message.eventId {
            ListRow(t("Reply in thread"), leading: .icon("bubble.left.and.bubble.right"), density: .oneLine) {
                dismiss()
                openThread(under)
            }
            .accessibilityIdentifier("action-thread")
        }
    }
}

/// The thread under a message, at the foot of the message's ground (MessageView), as on
/// Android and the web: how many answers, and who gave the latest and what it says, once
/// that is known, in a frame of a thin line. A touch opens the thread. None in a thread.
struct ThreadUnder: View {
    let thread: ThreadSummary
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: Space.s) {
                Text(repliesWords(thread.replies))
                    .font(.bodySmall.weight(.semibold))
                    .foregroundStyle(Theme.primary)
                    .fixedSize()
                if let latest = thread.latestText {
                    Text([thread.latestSender, oneLine(latest)].compactMap { $0 }.joined(separator: ": "))
                        .font(.bodySmall)
                        .foregroundStyle(InChat.onSurfaceVariant)
                        .lineLimit(1)
                }
            }
            .padding(.horizontal, Space.s)
            .padding(.vertical, Space.xs)
            .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(InChat.outlineVariant, lineWidth: 1))
            // Touched over 44 points: under it, and above it no further than the room between
            // it and the message's words.
            .touchArea(rising: Space.xs)
        }
        .buttonStyle(.lit(RoundedRectangle(cornerRadius: Radius.s)))
        .padding(.top, Space.xs)
        .accessibilityElement(children: .combine)
        .accessibilityHint(t("Open the thread"))
        .accessibilityIdentifier("thread-under")
    }
}
