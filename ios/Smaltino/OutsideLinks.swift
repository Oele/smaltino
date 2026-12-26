import Observation
import SwiftUI

// Links into Matrix that the app is opened at from outside: by another app or a page, as
// `matrix:` addresses (Smaltino-Info.plist), and, in the build that has the project's link
// host (applinks:links.smaltino.org, scripts/ios-sign-in-entitlements.py), as
// `https://links.smaltino.org/#/…`. They are followed as a link in a message is (MatrixLinks.swift):
// a room the user is in opens, at the message the link names; a room they are not in is
// joined after asking, with what the server tells of it (`LinkJoining`); a person is shown,
// with the way to write to them (`LinkedPerson`). As on Android (MainActivity.kt) and the web
// (Chat.tsx). So are the links in what a room or a space is about (`FoldedTopic`). Followed by
// the rooms' screen (RoomsView.swift), once the user is signed in and
// the list of rooms has come: one opened before that waits, a sign-in included.

/// The link the app was opened at, until it is followed.
@Observable @MainActor
final class OutsideLinks {
    static let shared = OutsideLinks()

    /// The link that waits to be followed, as it came.
    private(set) var waiting: String?

    /// The app was opened at `url`: kept to be followed where it leads into Matrix. Says
    /// whether it did.
    func opened(_ url: URL) -> Bool {
        guard intoMatrix(url) else { return false }
        waiting = url.absoluteString
        return true
    }

    /// The link to follow now, once: it no longer waits.
    func take() -> String? {
        defer { waiting = nil }
        return waiting
    }
}

/// Someone a link names, to look at before anything is done: who they are, as their server
/// tells it, and the way to write to them. A sheet as the question before a room is joined
/// (`LinkJoining`), in iOS's own cards. As on Android and the web, where a link from outside
/// names a person.
struct LinkedPerson: View {
    let session: Session
    let userId: String
    @Environment(\.dismiss) private var dismiss
    /// Them as their server knows them; nil until it has answered, or where it knows no one.
    @State private var person: Person?
    @State private var looked = false
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        let name = person?.displayName ?? localpart(userId)
        NavigationStack {
            Form {
                Section {
                    WholePoints {
                        VStack(spacing: Space.s) {
                            OwnPicture(session: session, id: userId, name: name, mxc: person?.avatarUrl, size: 88)
                            Text(name).font(.titleLarge).multilineTextAlignment(.center)
                                .accessibilityIdentifier("linked-person-name")
                            Text(userId).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant).lines(2)
                                .multilineTextAlignment(.center)
                                .textSelection(.enabled)
                                .accessibilityIdentifier("linked-person-id")
                        }
                        .frame(maxWidth: .infinity)
                    }
                    .listRowBackground(Color.clear)
                }
                if nobody {
                    ErrorText(t("Nobody has that address."), id: "linked-person-nobody").raised()
                } else if let problem {
                    ErrorText(problem, id: "linked-person-problem").raised()
                }
            }
            .surfaces()
            .accessibilityIdentifier("linked-person")
            .modifier(PersonSharing(userId: person == nil ? nil : userId))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("linked-person-close")
                }
                // (Not to oneself, nor to someone their server does not know.)
                if userId != session.userId && !nobody {
                    ToolbarItem(placement: .confirmationAction) {
                        SheetAnswer(title: t("Message"), id: "linked-person-message",
                                    enabled: !busy && looked && session.account != .suspended, action: message)
                    }
                }
            }
        }
        .task(id: userId) {
            do {
                person = try await session.client.findPerson(userId: userId)
            } catch {
                problem = said(error)
            }
            looked = true
        }
    }

    /// Whether their server answered, and knows no one by that address.
    private var nobody: Bool { looked && person == nil && problem == nil }

    /// The conversation with them, found or begun, opened.
    private func message() {
        busy = true
        problem = nil
        Task {
            do {
                let talk = try await session.client.startDirectChat(userId: userId)
                dismiss()
                openRoom(talk)
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}

/// A person a link from outside names, as a sheet is shown for.
struct LinkedUser: Identifiable, Equatable {
    let userId: String
    var id: String { userId }
}
