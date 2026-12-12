import SwiftUI

/// The people the user ignores (Settings, "Ignored people"), as Element X lists them: what
/// ignoring means, then each of them by name and Matrix ID, with a way to stop ignoring them.
/// Asked of the core as the page opens and again after each change (`ignoredPeople`, which
/// holds a change once `setIgnored` is done). As Android's and the web's.
struct IgnoredPeopleView: View {
    let session: Session

    /// Who is ignored, once the core has said.
    @State private var people: [Person]?
    /// Whom the user is letting go of now.
    @State private var lettingGo: String?
    @State private var problem: String?

    var body: some View {
        Form {
            Group {
                Section {
                    Text(t("You do not see what the people you ignore write, and they cannot invite you. They are not told."))
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("ignored-means")
                }
                if let problem {
                    Section { ErrorText(problem, id: "ignored-problem") }
                }
                Section {
                    if let people {
                        if people.isEmpty {
                            Text(t("You are not ignoring anyone."))
                                .foregroundStyle(Theme.onSurfaceVariant)
                                .accessibilityIdentifier("ignored-none")
                        }
                        ForEach(people, id: \.userId) { person in
                            row(person)
                        }
                    } else if problem == nil {
                        LoadingInline(words: t("Loading…")).frame(minHeight: Touch.least).stateRow()
                    } else {
                        Button(t("Try again")) { Task { await load() } }
                    }
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("Ignored people"))
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
    }

    /// Someone ignored: their picture, their name (or their Matrix ID where they have none)
    /// with the ID under it, and at the end the way to stop ignoring them.
    private func row(_ person: Person) -> some View {
        let name = person.displayName ?? person.userId
        return ListRow(name, supporting: person.displayName == nil ? nil : person.userId,
                       leading: .picture(session, id: person.userId, name: name, mxc: person.avatarUrl),
                       trailing: .control(AnyView(
                           // (Words a line high, touched over `Touch.least`.)
                           Button { letGo(person.userId) } label: { Text(t("Stop ignoring")).touchArea() }
                               .buttonStyle(.borderless)
                               .disabled(lettingGo != nil)
                               .accessibilityLabel(t("Stop ignoring {name}", ["name": name]))
                               .accessibilityIdentifier("unignore-\(person.userId)")
                       )),
                       highlight: .card, wrap: true)
            .accessibilityIdentifier("ignored \(person.userId)")
    }

    private func load() async {
        problem = nil
        do {
            people = try await session.client.ignoredPeople()
        } catch {
            problem = said(error)
        }
    }

    private func letGo(_ userId: String) {
        lettingGo = userId
        problem = nil
        Task {
            do {
                try await session.client.setIgnored(userId: userId, ignored: false)
                people = try await session.client.ignoredPeople()
            } catch {
                problem = said(error)
            }
            lettingGo = nil
        }
    }
}
