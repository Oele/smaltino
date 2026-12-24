import SwiftUI

// Links that lead into Matrix rather than to a page (`https://matrix.to/#/…`, the project's
// own `https://links.smaltino.org/#/…`, which are read as matrix.to's, and `matrix:…`): to a
// room, to a message in one, or to a person. They are followed in the app: a room the user is
// in is gone to, and the message in it; a room they are not in is joined after asking, with
// what the server tells of it. Where such a link leads is the core's to say (`linkTarget`);
// the following itself is `MessageWork.follow` in a conversation, and the rooms' screen's for
// a link the app was opened at from outside (OutsideLinks.swift). As on Android
// (MainActivity.kt, `follow`).

/// The beginnings of links into Matrix on the web: matrix.to's, and the project's own.
private let matrixLinkStarts = ["https://matrix.to/#/", "https://links.smaltino.org/#/", "https://links.smaltino.org#/"]

/// Whether a link leads into Matrix rather than to a page.
func intoMatrix(_ url: URL) -> Bool {
    let link = url.absoluteString
    return url.scheme?.lowercased() == "matrix" || matrixLinkStarts.contains { link.hasPrefix($0) }
}

private struct FollowLinkKey: EnvironmentKey {
    static let defaultValue: (URL) -> Bool = { _ in false }
}

extension EnvironmentValues {
    /// Follows a link in a message inside the app, if it is one into Matrix: true where
    /// it was taken care of. A conversation sets it; elsewhere links are just links.
    var followLink: (URL) -> Bool {
        get { self[FollowLinkKey.self] }
        set { self[FollowLinkKey.self] = newValue }
    }
}

/// A room that a link leads to and the user is not in: what to join it by, and the message
/// in it that the link names, if it names one.
struct LinkedRoom: Identifiable, Equatable {
    let address: String
    let eventId: String?
    var id: String { address + " " + (eventId ?? "") }
}

/// A message that a link names in another room than the one the link was touched in: kept
/// for the moment it takes that room to open, which then goes to it.
@MainActor
enum LinkedMessage {
    private static var kept: (roomId: String, eventId: String, since: Date)?

    static func keep(_ eventId: String, in roomId: String) {
        kept = (roomId, eventId, .now)
    }

    /// The message to go to in the room that is opening, once.
    static func take(for roomId: String) -> String? {
        guard let waiting = kept, waiting.roomId == roomId else { return nil }
        kept = nil
        // (A room that did not open then is not gone to a message in when it opens later.)
        return Date.now.timeIntervalSince(waiting.since) < 30 ? waiting.eventId : nil
    }
}

/// The question before a room that a link leads to is joined: what the room is, as far as
/// the server can tell, and the way in. A room that lets in only those who ask is asked,
/// with why if the user says. Joined, the room is opened, at the message the link names.
struct LinkJoining: View {
    let session: Session
    let asked: LinkedRoom
    @Environment(\.dismiss) private var dismiss
    /// Whether the room lets in only those who ask; and why the user asks.
    @State private var asking = false
    @State private var reason = ""
    @State private var joining = RoomJoin()
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    // What the room is, before it is joined; and where the link leads.
                    RoomPreviewCard(session: session, address: asked.address) { asking = $0?.access == .asking }
                    Text(t("The link leads to {address}, a room you are not in.", ["address": asked.address]))
                        .font(.bodySmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .accessibilityIdentifier("link-leads")
                }
                .raised()
                // (Suspended: that, in place of the refusal itself, which says the same.)
                if session.account == .suspended {
                    ErrorText(suspendedWords(), id: "suspended").raised()
                } else if let problem {
                    ErrorText(problem, id: "problem").raised()
                }
                if joining.joining {
                    Section { JoiningView(join: joining, fill: false).padding(.vertical, Space.s) }.raised()
                } else if asking {
                    Section {
                        TextField(t("Why you ask (optional)"), text: $reason, prompt: .quiet(t("Why you ask (optional)")))
                            .accessibilityLabel(t("Why you ask (optional)"))
                            .accessibilityIdentifier("knock-reason")
                    }
                    .raised()
                }
            }
            .surfaces()
            .navigationTitle(t("Join this room?"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    // (Closing does not cancel a join, so it is not called that.)
                    Button(joining.joining ? t("Close") : t("Cancel")) {
                        joining.close()
                        dismiss()
                    }
                    .onGlass().accessibilityIdentifier("link-cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    // (Suspended: joining is refused, and said so in the sheet: Restricted.swift.)
                    SheetAnswer(title: asking ? t("Ask to join") : t("Join"), id: "link-join",
                                enabled: !joining.joining && session.account != .suspended, action: join)
                }
            }
        }
        .onDisappear { joining.close() }
    }

    private func join() {
        problem = nil
        let why = reason.trimmed
        let client = session.client
        joining.join(asked.address, ask: {
            if asking { return try await client.knock(address: asked.address, reason: why.isEmpty ? nil : why) }
            return try await client.join(address: asked.address)
        }, failed: { problem = $0 }, joined: { roomId in
            if !asking, let event = asked.eventId { LinkedMessage.keep(event, in: roomId) }
            dismiss()
            openRoom(roomId)
        })
    }
}
