import SwiftUI

/// The other accounts this app is signed in to, each with a way to put it on screen, and
/// the way to a further one: a section of the account's screen (AccountView.swift). As on
/// Android (ui/Account.kt, `Accounts`), with its words. All of them hear from their servers
/// (through push, where notifications are on); one is on screen at a time.
struct AccountsSection: View {
    @Environment(Account.self) private var account
    /// The account on screen, for the pictures (only their initials: the others' pictures
    /// would be asked of another server, as another account).
    let session: Session

    var body: some View {
        Section {
            ForEach(account.accounts.filter { $0 != session.userId }, id: \.self) { other in
                // Its name as its server gave it when it was last on screen, over its Matrix ID.
                // A row as someone is everywhere (`ListRow`), in the card of the account's page.
                let name = account.names[other]
                let switching = Group {
                    if account.switching == other {
                        ProgressView()
                    } else {
                        Button(t("Switch")) { Task { await account.show(other) } }
                            .buttonStyle(.borderless)
                            // (Not during a call: the account shown would be put aside, and
                            // its core paused, which ends the call. Calls.swift.)
                            .disabled(account.switching != nil || Calls.shared.going)
                            .accessibilityLabel(t("Switch to {name}", ["name": name ?? other]))
                            .accessibilityIdentifier("switch-account \(other)")
                    }
                }
                ListRow(name ?? other, supporting: name == nil ? nil : other,
                        leading: .picture(session, id: other, name: name ?? localpart(other), mxc: nil),
                        trailing: .control(AnyView(switching)), highlight: .card)
                    .accessibilityIdentifier("account \(other)")
            }
            if let problem = account.switchProblem {
                ErrorText(problem, id: "switch-problem")
            }
            Quiet(t("You can be signed in to several accounts here. All of them notify you; one is shown at a time."))
            ListRow(t("Add account"), leading: .icon("person.badge.plus"), density: .oneLine, highlight: .card) { account.add() }
                .disabled(account.switching != nil || Calls.shared.going)
                .accessibilityIdentifier("add-account")
        } header: {
            SettingsHeader(t("Accounts"), id: "accounts-head")
        }
    }
}
