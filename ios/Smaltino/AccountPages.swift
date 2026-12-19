import Observation
import SwiftUI

/// What the server says of the account itself, asked when the account's screen opens: the
/// server's own page for an account that signs in there, and the email addresses.
@Observable @MainActor
final class AccountFacts {
    /// The server's own page, for an account that signs in there; until that is known, and
    /// for any other, the password's ways are offered.
    private(set) var page: String?
    private(set) var emails: EmailAddresses?
    /// What went wrong asking for the addresses, or changing them.
    var problem: String?
    /// Whether that was asking for them: they can be asked for again.
    private(set) var unasked = false

    func ask(_ client: Client) async {
        page = await client.accountPage()
        await askForEmails(client)
    }

    func askForEmails(_ client: Client) async {
        do {
            emails = try await client.emailAddresses()
            unasked = false
        } catch {
            problem = said(error)
            unasked = true
        }
    }

    /// Asks the server again for the addresses, which it could not be asked for.
    func askAgain(_ client: Client) async {
        problem = nil
        unasked = false
        await askForEmails(client)
    }
}

/// The account itself, as Element has it and as on Android and the web: its password
/// changed and the account deleted, each after the password; or, for an account that signs
/// in at its server's own page, the way to that page, where those are done. And its email
/// addresses. Sections of the account's list, what can be done in them rows with their
/// drawings (`ListRow`), deleting the account in the error colour, as on Android.
struct AccountItself: View {
    @Environment(Account.self) private var account
    @Environment(\.openURL) private var openURL
    let session: Session
    let facts: AccountFacts

    @State private var changing = false
    @State private var deleting = false
    @State private var outcome: String?

    var body: some View {
        Section {
            if let page = facts.page {
                Quiet(t("Your account is managed at your server's own page: its password, its sessions, and deleting it."))
                Button(t("Manage account")) {
                    if let address = URL(string: page) { openURL(address) }
                }
                .accessibilityIdentifier("manage-account")
            } else {
                ListRow(t("Change password"), leading: .icon("key"), density: .oneLine, highlight: .card) { changing = true }
                    .accessibilityIdentifier("change-password")
                    .sheet(isPresented: $changing) {
                        ChangePassword(session: session) { changed in
                            changing = false
                            if changed { outcome = t("Password changed.") }
                        }
                    }
                // (What came of it right under it, where the eye is when its sheet closes.)
                if let outcome { Quiet(outcome).accessibilityIdentifier("account-said") }
                ListRow(t("Delete account"), leading: .icon("trash"), density: .oneLine, highlight: .card, danger: true) {
                    deleting = true
                }
                .accessibilityIdentifier("delete-account")
                .sheet(isPresented: $deleting) {
                    DeleteAccount(session: session, cancel: { deleting = false }) {
                        // The session is no more: the app forgets it and asks for a sign-in.
                        Task { await account.signOut(session) }
                    }
                }
            }
        } header: {
            SettingsHeader(t("Account"), id: "account-head")
        }
        EmailAddressList(session: session, facts: facts)
    }
}

/// The account's password, changed after the one it has now; the new one given twice.
private struct ChangePassword: View {
    let session: Session
    let done: (Bool) -> Void
    @State private var old = ""
    @State private var password = ""
    @State private var again = ""
    @State private var busy = false
    @State private var problem: String?
    @FocusState private var typing: Bool

    var body: some View {
        // The full question fits above the fields, where it can wrap even on a narrow sheet.
        Asked(title: "", cancel: { done(false) },
              answer: SheetAnswer(title: busy ? t("Saving…") : t("Save"), id: "password-change",
                                  enabled: !(busy || old.isEmpty || password.isEmpty || password != again), action: change)) {
            Section {
                // (Each with its eye, to see what was typed: Fields.swift.)
                Field(t("Current password"), text: $old, id: "password-old", kind: .password, row: true, focus: $typing)
                    .focusedAtOnce($typing)
                Field(t("New password"), text: $password, id: "password-new", kind: .password, row: true)
                Field(t("New password again"), text: $again, id: "password-again", kind: .password, row: true)
            } header: {
                SectionHeader(tone: .primary, atTop: true, inCards: true) {
                    Text(t("Change password")).lineLimit(nil).fixedSize(horizontal: false, vertical: true)
                }
            } footer: {
                // (Under the field it is about: the section's footer.)
                if !again.isEmpty && again != password {
                    ErrorText(t("The two new passwords are not the same."), kind: .field, id: "password-differ")
                }
            }
            if let problem { ErrorText(problem, id: "password-problem") }
        }
    }

    private func change() {
        busy = true
        problem = nil
        // (Emptied where the tests keep iOS's offer to keep a password away: `PasswordOffer`.)
        let given = [PasswordOffer.taken($old), PasswordOffer.taken($password), PasswordOffer.taken($again)]
        Task {
            do {
                try await session.client.changePassword(old: given[0].typed, new: given[1].typed)
                done(true)
            } catch {
                problem = said(error)
                busy = false
                for field in given { field.back() }
            }
        }
    }
}

/// The account deleted for good, after its password and once more asked. Afterwards the
/// session is no more, and `deleted` has the app go back to signing in.
private struct DeleteAccount: View {
    let session: Session
    let cancel: () -> Void
    let deleted: () -> Void
    @State private var password = ""
    @State private var erase = false
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        Asked(title: t("Delete your account?"), cancel: cancel) {
            Text(t("This cannot be undone: nobody can sign in to it again, and its name cannot be used again. What you sent stays with those who received it."))
            Field(t("Password"), text: $password, id: "delete-password", kind: .password, row: true)
            // (A row the whole of which turns it, its words where the field's begin.)
            ListRow(t("Also ask the server to forget what you sent"), trailing: .toggle(erase, change: { erase = $0 }), highlight: .card, wrap: true)
                .accessibilityIdentifier("delete-erase")
            if let problem { ErrorText(problem, id: "delete-problem") }
            Button(role: .destructive) {
                busy = true
                problem = nil
                let password = PasswordOffer.taken($password)
                Task {
                    do {
                        try await session.client.deleteAccount(password: password.typed, erase: erase)
                        deleted()
                    } catch {
                        problem = said(error)
                        busy = false
                        password.back()
                    }
                }
            } label: {
                DangerWords(busy ? t("Deleting…") : t("Delete account"))
            }
            .disabled(busy || password.isEmpty)
            .accessibilityIdentifier("delete-confirm")
        }
    }
}

/// The account's email addresses, as Element lists them and as on Android and the web: each
/// with a way to take it off, and a way to add one, where the server lets them be changed.
/// Nothing is shown where there is neither.
private struct EmailAddressList: View {
    let session: Session
    let facts: AccountFacts
    @State private var adding = false
    @State private var removing: String?
    @State private var busy = false
    @State private var outcome: String?

    var body: some View {
        if let emails = facts.emails, emails.canChange || !emails.addresses.isEmpty {
            Section {
                if emails.addresses.isEmpty {
                    // (As high as it is rounded up to a whole point: its line of type is a
                    // fraction of one, which put the row under it on a fraction, and iOS's
                    // list drew that row, the card's last, a pixel lower, with a line of the
                    // page's ground between the two, until 2026-12-03. As in RoomInfo.swift.)
                    WholePoints {
                        EmptyState(text: t("No email address is on your account yet."))
                    }
                    .stateRow()
                }
                ForEach(emails.addresses, id: \.self) { address in
                    // Each a row, with the way to take it off at its end (a button of its own).
                    let remove = Button(role: .destructive) { removing = address } label: { DangerWords(t("Remove")) }
                        .buttonStyle(.borderless)
                        .disabled(busy)
                        .accessibilityLabel(t("Remove {address}", ["address": address]))
                        .accessibilityIdentifier("email-remove")
                    ListRow(address, trailing: emails.canChange ? .control(AnyView(remove)) : .none, highlight: .card)
                        .accessibilityIdentifier("email-\(address)")
                }
                if emails.canChange {
                    ListRow(t("Add an email address"), leading: .icon("plus"), density: .oneLine, highlight: .card) { adding = true }
                        .accessibilityIdentifier("add-email")
                        .sheet(isPresented: $adding) {
                            AddEmail(session: session) { added in
                                adding = false
                                guard let added else { return }
                                outcome = t("{address} is on your account now.", ["address": added])
                                Task { await facts.askForEmails(session.client) }
                            }
                        }
                        .alert(t("Remove this email address?"),
                               isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
                               presenting: removing) { address in
                            Button(t("Remove"), role: .destructive) { remove(address) }
                            Button(t("Cancel"), role: .cancel) {}
                        } message: { address in
                            Text(t("{address} will no longer be on your account.", ["address": address]))
                        }
                }
                if let outcome { Quiet(outcome).accessibilityIdentifier("email-said") }
                if let problem = facts.problem { ErrorText(problem, id: "emails-problem", retry: again) }
            } header: {
                SettingsHeader(t("Email addresses"), id: "emails-head")
            }
        } else if let problem = facts.problem {
            // (They could not be had: said under their header, with the way to ask again.)
            Section {
                ErrorText(problem, id: "emails-problem", retry: again)
            } header: {
                SettingsHeader(t("Email addresses"), id: "emails-head")
            }
        } else if facts.emails == nil {
            // While they are asked for.
            Section {
                LoadingInline(words: t("Loading…")).frame(minHeight: Touch.least).stateRow()
            } header: {
                SettingsHeader(t("Email addresses"), id: "emails-head")
            }
        }
    }

    /// "Try again", where the addresses could not be had: the server asked again.
    private var again: (() -> Void)? {
        guard facts.unasked else { return nil }
        return { Task { await facts.askAgain(session.client) } }
    }

    private func remove(_ address: String) {
        busy = true
        facts.problem = nil
        Task {
            do {
                try await session.client.removeEmail(address: address)
                outcome = t("{address} was removed.", ["address": address])
                await facts.askForEmails(session.client)
            } catch {
                facts.problem = said(error)
            }
            busy = false
        }
    }
}

/// An email address added, as on Android and the web: the server mails a code to it, which
/// is given here (or the link in the mail is opened instead), and the password says it is
/// the user. `done` is given the address that was added, or nil when it was left.
private struct AddEmail: View {
    let session: Session
    let done: (String?) -> Void
    @State private var address = ""
    @State private var mailed = false
    @State private var code = ""
    @State private var password = ""
    @State private var again = false
    @State private var busy = false
    @State private var problem: String?
    @FocusState private var typingAddress: Bool
    @FocusState private var typingCode: Bool

    var body: some View {
        Asked(title: "", cancel: { done(nil) }, answer: answer) {
            Section {
                if !mailed {
                    // What it shows while empty in the quiet role, as SearchField's: iOS's own
                    // grey for it was 1.7:1 to 2.4:1 on the row (ThemesTests). Named for
                    // VoiceOver too: given a prompt, iOS's field has no name of its own.
                    let label = t("Email address")
                    TextField(label, text: $address, prompt: Text(label).foregroundStyle(Theme.onSurfaceVariant))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.emailAddress)
                        .focused($typingAddress)
                        .focusedAtOnce($typingAddress)
                        .accessibilityLabel(label)
                        .accessibilityIdentifier("email-address")
                } else {
                    Text(t("A mail is on its way to {address}. Give the code from it here, or open the link in it and leave the code empty.", ["address": address.trimmed]))
                    TextField(t("Code from the mail"), text: $code)
                        .keyboardType(.numberPad)
                        .focused($typingCode)
                        .focusedAtOnce($typingCode)
                        .accessibilityIdentifier("email-code")
                    Field(t("Password"), text: $password, id: "email-password", kind: .password, row: true)
                    if again { Quiet(t("Another mail is on its way.")) }
                    Button(t("Send again")) {
                        attempt({ try await session.client.sendEmailCode(address: address) }) { again = true }
                    }
                    .disabled(busy)
                    .accessibilityIdentifier("email-again")
                }
            } header: {
                SectionHeader(tone: .primary, atTop: true, inCards: true) {
                    Text(t("Add an email address")).lineLimit(nil).fixedSize(horizontal: false, vertical: true)
                }
            } footer: {
                if !mailed {
                    Text(t("Your server mails a code to it, to be sure it is yours.")).formNote()
                }
            }
            if let problem { ErrorText(problem, id: "email-problem") }
        }
    }

    /// The step's answer, at the sheet's bar: the code sent for, then the address added.
    private var answer: SheetAnswer {
        if !mailed {
            return SheetAnswer(title: busy ? t("Sending…") : t("Send code"), id: "email-send", enabled: !busy && address.contains("@")) {
                attempt({ try await session.client.sendEmailCode(address: address) }) { mailed = true }
            }
        }
        return SheetAnswer(title: busy ? t("Adding…") : t("Add"), id: "email-add", enabled: !busy && !password.isEmpty) {
            let code = code.trimmed
            let password = PasswordOffer.taken($password)
            attempt({
                do {
                    try await session.client.addEmail(address: address, code: code.isEmpty ? nil : code, password: password.typed)
                } catch {
                    await MainActor.run { password.back() }
                    throw error
                }
            }) {
                done(address.trimmed)
            }
        }
    }

    private func attempt(_ work: @escaping () async throws -> Void, then: @escaping () -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await work()
                busy = false
                then()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}
