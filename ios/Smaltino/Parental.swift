import Observation
import SwiftUI

// Parental control: on this device and account, a code of five digits and the rooms and
// people that are allowed. While it holds the core shows and announces only those and
// refuses what would reach anyone else (parental.rs); here the ways to what it refuses are
// left out, and the account's screen asks for the code. As on Android (ui/Account.kt:
// `ParentalSettings`, `CodeWizard`, `AllowedDialog`, `ParentalCodeDialog`), with its words.

/// Parental control as it stands for the account that is signed in, for whatever draws a
/// way to something it refuses: drawn again when it changes.
@Observable @MainActor
final class ParentalControl {
    static let shared = ParentalControl()

    /// Without an account, and until one says otherwise: none.
    static let none = Parental(enabled: false, hasCode: false, locked: false, rooms: [], people: [])

    private(set) var status = ParentalControl.none
    @ObservationIgnored private weak var session: Session?

    /// Whether it holds now: switched on, and not opened with the code.
    var locked: Bool { status.locked }

    /// Goes by what `session`'s account keeps on this device; with nil (signed out), by nothing.
    func follow(_ session: Session?) {
        guard session !== self.session else { return }
        self.session = session
        status = session?.client.parental() ?? Self.none
    }

    /// What the core answered to something done about it here.
    func took(_ status: Parental) { self.status = status }

    /// Locks it again, if it is switched on: its settings are left.
    func lockAgain() {
        guard let session, status.enabled else { return }
        status = session.client.lockParental()
    }
}

/// Has parental control followed from the moment an account is signed in (put on what the
/// app shows first, with the app's lock: `Guarded`).
struct ParentalFollowed: ViewModifier {
    @Environment(Account.self) private var account

    private var session: Session? {
        if case let .signedIn(session) = account.stage { return session }
        return nil
    }

    func body(content: Content) -> some View {
        content.onChange(of: session.map(ObjectIdentifier.init), initial: true) { ParentalControl.shared.follow(session) }
    }
}

extension View {
    /// Not there while parental control holds: a way to something it refuses.
    @ViewBuilder func unlessParental() -> some View {
        if !ParentalControl.shared.locked { self }
    }
}

/// What stands before the account's screen while parental control holds: its code is asked
/// for, and with the right one the screen is open until it is left, which locks it again.
struct ParentalGate<Content: View>: View {
    let session: Session
    @ViewBuilder let content: () -> Content

    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var problem: String?
    @FocusState private var typing: Bool

    var body: some View {
        // (One view that stays, whichever of the two it shows: leaving it is what locks.)
        ZStack {
            if ParentalControl.shared.locked {
                Asked(title: t("Parental control"), cancel: { dismiss() },
                      answer: SheetAnswer(title: t("Open"), id: "parental-open", enabled: code.count == 5, action: unlock)) {
                    Field(t("The code, to open the settings"), text: $code, id: "parental-code",
                          kind: .code(digits: 5, hidden: true), row: true, focus: $typing)
                    if let problem {
                        ErrorText(problem, id: "parental-problem")
                    }
                }
                .onAppear { typing = true }
            } else {
                content()
            }
        }
        .onDisappear { ParentalControl.shared.lockAgain() }
    }

    private func unlock() {
        do {
            ParentalControl.shared.took(try session.client.unlockParental(code: code))
        } catch {
            problem = said(error)
            code = ""
        }
    }
}

/// Parental control in the settings, kept short: the switch, what is allowed, and the ways
/// to the two sheets that do the work: setting the code in steps, and choosing what is
/// allowed from a list that can be searched and ordered. Rows (`ListRow`), as on Android: the
/// switch a setting, what is allowed a row that leads to its sheet with how much is allowed
/// before the chevron, setting it up and changing the code rows with their drawings.
struct ParentalSettings: View {
    let session: Session

    @State private var settingCode = false
    @State private var choosing = false
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        let parental = ParentalControl.shared.status
        Section {
            if !parental.hasCode {
                ListRow(t("Set up parental control"), leading: .icon("lock"), density: .oneLine, highlight: .card) { settingCode = true }
                    .accessibilityIdentifier("parental-setup")
            } else {
                // (Named for what it does, not for one of its states: "Parental control on"
                // read as on while it was off.)
                Setting(t("Use parental control"),
                        parental.enabled ? t("Only what is allowed is shown.") : t("Everything is shown."),
                        on: parental.enabled, id: "parental") { on in
                    attempt { try await session.client.setParental(enabled: on, rooms: parental.rooms, people: parental.people) }
                }
                .disabled(busy)
                ListRow(t("Allowed"), trailing: .chevron(aside: allowedWords(parental)), density: .oneLine, highlight: .card) {
                    choosing = true
                }
                .accessibilityIdentifier("parental-choose")
                ListRow(t("Change the code"), leading: .icon("lock"), density: .oneLine, highlight: .card) { settingCode = true }
                    .accessibilityIdentifier("parental-change-code")
            }
            if let problem {
                ErrorText(problem, id: "parental-settings-problem")
            }
        } header: {
            // (The sheets on what is always there, and on that alone: a section hands them
            // to each of its rows, and two rows that show the same sheet close the
            // account's screen.)
            SettingsHeader(t("Parental control"), id: "parental")
                .sheet(isPresented: $settingCode) {
                    ParentalCodeWizard(session: session) { settingCode = false }
                }
                .sheet(isPresented: $choosing) {
                    ParentalAllowed(session: session, parental: parental) { choosing = false }
                }
        } footer: {
            // What it does: said as what would happen while it is off, as what happens while it is on.
            Text(parental.enabled
                ? t("Parental control is on: on this device, only the rooms and the people allowed here are shown, and only they can call or send notifications. Invitations from anyone else are not shown. New conversations, joining rooms, inviting and searching messages are switched off, and these settings ask for the code.")
                : t("When parental control is on, only the rooms and the people allowed are shown on this device, and only they can call or send notifications. Invitations from anyone else are not shown then. New conversations, joining rooms, inviting and searching messages are switched off, and these settings ask for the code."))
                .formNote()
                .accessibilityIdentifier("parental-means")
        }
    }

    private func allowedWords(_ parental: Parental) -> String {
        let rooms = parental.rooms.count
        let people = parental.people.count
        // (A list of two: no words of its own to translate.)
        return (rooms == 1 ? t("1 room") : t("{n} rooms", ["n": rooms])) + ", "
            + (people == 1 ? t("1 person") : t("{n} people", ["n": people]))
    }

    private func attempt(_ change: @escaping () async throws -> Parental) {
        busy = true
        problem = nil
        Task {
            do {
                ParentalControl.shared.took(try await change())
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// Setting the code, step by step: choosing five digits, typing them again, and a clear
/// word that it is set. Two that differ lead back to the first step.
private struct ParentalCodeWizard: View {
    let session: Session
    let close: () -> Void

    @State private var step = 1
    @State private var code = ""
    @State private var again = ""
    @State private var problem: String?
    @State private var busy = false
    @FocusState private var typing: Bool

    private var title: String {
        switch step {
        case 1: t("Choose a code")
        case 2: t("Confirm code")
        default: t("The code is set")
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    if step < 3 {
                        Section {
                            Field(t("A code of five digits"), text: step == 1 ? $code : $again,
                                  id: step == 1 ? "parental-new-code" : "parental-new-code-again",
                                  kind: .code(digits: 5, hidden: true), row: true, focus: $typing)
                            if let problem {
                                ErrorText(problem, id: "parental-code-problem")
                            }
                        } header: {
                            // (Over the card, as every form's header: titleSmall, quiet.)
                            SectionHeader(t("Step {n} of 2", ["n": step]), inCards: true)
                        } footer: {
                            Text(step == 1 ? t("Five digits that only you know: they open the settings of parental control.")
                                    : t("The same five digits, to be sure of them."))
                                .formNote()
                        }
                    } else {
                        // Done, and clearly so.
                        Section {
                            VStack(spacing: Space.m) {
                                // (A drawing, not words: kept outside the type roles, as large as a
                                // picture: what is done, clearly so.)
                                Image(systemName: "checkmark.circle.fill")
                                    .font(.system(size: 64))
                                    .foregroundStyle(Palette.good)
                                    .accessibilityHidden(true)
                                Text(t("Parental control can be switched on now, and its settings will ask for this code."))
                                    .multilineTextAlignment(.center)
                                    .accessibilityIdentifier("parental-code-set")
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, Space.s)
                        }
                    }
                }
                .raised()
            }
            .surfaces()
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if step == 1 {
                        Button(t("Cancel"), action: close).onGlass().accessibilityIdentifier("cancel")
                    } else if step == 2 {
                        Button(t("Back")) {
                            again = ""
                            step = 1
                            typing = true
                        }
                        .disabled(busy)
                        .onGlass()
                        .accessibilityIdentifier("parental-back")
                    }
                }
                // Each step's answer at the bar's end: on to the second, the code set, and done.
                ToolbarItem(placement: .confirmationAction) {
                    switch step {
                    case 1:
                        SheetAnswer(title: t("Next"), id: "parental-next", enabled: code.count == 5) {
                            problem = nil
                            step = 2
                            typing = true
                        }
                    case 2:
                        SheetAnswer(title: t("Set the code"), id: "parental-set-code", enabled: again.count == 5 && !busy, action: set)
                    default:
                        SheetAnswer(title: t("Done"), id: "parental-done", action: close)
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .interactiveDismissDisabled(busy)
        .onAppear { typing = true }
    }

    private func set() {
        guard again == code else {
            problem = t("The two codes are not the same. Choose one again.")
            code = ""
            again = ""
            step = 1
            typing = true
            return
        }
        busy = true
        problem = nil
        Task {
            do {
                ParentalControl.shared.took(try await session.client.setParentalCode(code: code))
                step = 3
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// In what order the things that can be allowed are listed.
private enum ParentalOrder: String, CaseIterable {
    case roomsFirst = "rooms_first", allowedFirst = "allowed_first", byName = "by_name"

    var name: String {
        switch self {
        case .roomsFirst: t("Rooms first, then people")
        case .allowedFirst: t("Allowed first")
        case .byName: t("By name")
        }
    }
}

/// Something that can be allowed: a room, or a person.
private struct ParentalAllowable: Identifiable {
    let id: String
    let name: String
    let avatarUrl: String?
    let person: Bool
}

/// Choosing what parental control allows, on a sheet of its own: the rooms the user is in
/// and the people in them, in one list that a box at the top narrows down and a button
/// orders. Kept when saved; nothing changes before.
private struct ParentalAllowed: View {
    let session: Session
    let parental: Parental
    let close: () -> Void

    /// The people of the user's rooms; nil while they are asked for.
    @State private var people: [Person]?
    @State private var rooms: Set<String>
    @State private var persons: Set<String>
    @State private var sought = ""
    @State private var order = ParentalOrder.roomsFirst
    @State private var busy = false
    @State private var problem: String?

    init(session: Session, parental: Parental, close: @escaping () -> Void) {
        self.session = session
        self.parental = parental
        self.close = close
        _rooms = State(initialValue: Set(parental.rooms))
        _persons = State(initialValue: Set(parental.people))
    }

    private func allowed(_ thing: ParentalAllowable) -> Bool {
        thing.person ? persons.contains(thing.id) : rooms.contains(thing.id)
    }

    private var shown: [ParentalAllowable] {
        let all = session.rooms.filter { $0.membership == .joined }
            .map { ParentalAllowable(id: $0.id, name: $0.name.isEmpty ? t("Unnamed room") : $0.name, avatarUrl: $0.avatarUrl, person: false) }
            + (people ?? []).map { ParentalAllowable(id: $0.userId, name: $0.displayName ?? localpart($0.userId), avatarUrl: $0.avatarUrl, person: true) }
        let text = sought.trimmed
        let narrowed = all.filter {
            text.isEmpty || $0.name.localizedCaseInsensitiveContains(text) || $0.id.localizedCaseInsensitiveContains(text)
        }
        switch order {
        case .roomsFirst: return narrowed
        // (What is allowed first, each part in the order it had.)
        case .allowedFirst: return narrowed.filter(allowed) + narrowed.filter { !allowed($0) }
        case .byName: return narrowed.sorted { $0.name.lowercased() < $1.name.lowercased() }
        }
    }

    var body: some View {
        NavigationStack {
            List {
                Group {
                    Section {
                        // (A capsule of its own over the cards, as wide as they are.)
                        SearchField(t("Find a room or a person"), text: $sought, id: "parental-find")
                            .listRowInsets(EdgeInsets())
                            .listRowBackground(Color.clear)
                        if let problem {
                            ErrorText(problem, id: "parental-allowed-problem").raised()
                        }
                    }
                    Section {
                        ForEach(shown) { thing in row(thing) }
                        // The people, while they are gathered from the rooms: rows in their
                        // shape after the rooms (which are known already).
                        if people == nil {
                            LoadingRows(shape: .twoLine, words: t("Loading…")).stateRow()
                        }
                    }
                    .raised()
                }
            }
            .surfaces()
            .accessibilityIdentifier("parental-allowables")
            .navigationTitle(t("What is allowed"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel"), action: close).onGlass().accessibilityIdentifier("cancel")
                }
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        ForEach(ParentalOrder.allCases, id: \.self) { which in
                            Button { order = which } label: {
                                if order == which { Label(which.name, systemImage: "checkmark") } else { Text(which.name) }
                            }
                            .accessibilityIdentifier("parental-order-\(which.rawValue)")
                        }
                    } label: {
                        Image(systemName: "arrow.up.arrow.down").accessibilityLabel(t("Order"))
                    }
                    .accessibilityIdentifier("parental-order")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Save"), action: save)
                        .disabled(busy)
                        .onGlass()
                        .accessibilityIdentifier("parental-save")
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .task { people = (try? await session.client.peopleOfRooms()) ?? [] }
    }

    /// Something that can be allowed: a row with its picture at its start and its box at its
    /// end, which the whole row ticks, as on Android.
    private func row(_ thing: ParentalAllowable) -> some View {
        let on = allowed(thing)
        return ListRow(thing.name, supporting: thing.person ? t("Person") : t("Room"),
                       leading: .picture(session, id: thing.id, name: thing.name, mxc: thing.avatarUrl),
                       trailing: .check(on), highlight: .card) {
            if thing.person {
                if on { persons.remove(thing.id) } else { persons.insert(thing.id) }
            } else {
                if on { rooms.remove(thing.id) } else { rooms.insert(thing.id) }
            }
        }
        .accessibilityIdentifier("allow \(thing.id)")
    }

    private func save() {
        busy = true
        problem = nil
        Task {
            do {
                ParentalControl.shared.took(try await session.client.setParental(
                    enabled: parental.enabled, rooms: Array(rooms), people: Array(persons)))
                close()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}
