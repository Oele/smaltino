import SwiftUI

// Leaving a space, and with it those of its rooms the user ticks; as the web's LeaveSpace.tsx
// and Android's ui/LeaveSpace.kt. Nothing is ticked beforehand, and nothing is left before the
// last question, which says what cannot be undone: which rooms take an invitation to come back
// to, and which nobody can run any more.

/// What it costs to leave a room, with the other rooms that are left too.
private struct Costs {
    /// Nobody else is in it: there is no way back.
    let gone: Bool
    /// An invitation is the only way back.
    let invited: Bool
    /// Others stay behind with nobody who can run it.
    let onlyAdmin: Bool

    /// Along with the rooms and spaces `chosen`: one that lets in the members of a space inside
    /// the space takes an invitation too, once that space is left as well.
    init(_ room: LeavingRoom, chosen: Set<String>) {
        let shut = !room.through.isEmpty && room.through.allSatisfy(chosen.contains)
        gone = room.wayBack == .gone
        invited = room.wayBack == .invited || (room.wayBack == .open && shut)
        onlyAdmin = room.onlyAdmin
    }

    var none: Bool { !gone && !invited && !onlyAdmin }
}

/// What a room is called in these questions.
private func called(_ room: LeavingRoom) -> String {
    room.name.isEmpty ? (room.isSpace ? t("Unnamed space") : t("Unnamed room")) : room.name
}

/// Asks whether to leave `space`, and which of its rooms with it.
struct LeaveSpaceSheet: View {
    let session: Session
    let space: RoomSummary
    /// Called with what was left, also where that was not all of it.
    let left: (SpaceDeparture) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var leaving: SpaceLeaving?
    @State private var chosen: Set<String> = []
    /// The last question, once the rooms are ticked.
    @State private var asking = false
    @State private var busy = false
    @State private var problem: String?
    /// Why what can be left could not be told, and asking for it again.
    @State private var failed: String?
    @State private var attempts = 0
    @State private var stuck: SpaceDeparture?

    private var name: String { space.name.isEmpty ? t("Unnamed space") : space.name }
    private var rooms: [LeavingRoom] { leaving?.rooms ?? [] }
    private var ticked: [LeavingRoom] { rooms.filter { chosen.contains($0.id) } }

    var body: some View {
        NavigationStack {
            Group {
                if let stuck { remains(stuck) } else { choosing }
            }
            .surfaces()
            .navigationTitle(t("Leave space"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(stuck == nil ? t("Cancel") : t("Close")) { dismiss() }.onGlass()
                        .disabled(busy)
                        .accessibilityIdentifier("leave-space-cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    if stuck != nil {
                        Button(t("Try again"), action: again).onGlass().accessibilityIdentifier("leave-space-again")
                    } else if !ticked.isEmpty {
                        // With rooms ticked, a last question first, which names what cannot be undone.
                        Button(t("Next")) {
                            problem = nil
                            asking = true
                        }
                        .onGlass()
                        .accessibilityIdentifier("leave-space-next")
                    } else {
                        leave
                    }
                }
            }
            .navigationDestination(isPresented: $asking) { lastQuestion }
        }
        .interactiveDismissDisabled(busy)
        .task(id: attempts) { await ask() }
    }

    /// The question at the head of each of these pages, whole: a bar would cut it short.
    private func question(_ words: String) -> some View {
        Text(words).font(.titleLarge)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier("leave-space-question")
    }

    /// The button that leaves the space by itself; with rooms ticked the last question has its own.
    private var leave: some View {
        Button(busy ? t("Leaving…") : t("Leave"), role: .destructive, action: go)
            .tint(Theme.error)
            .disabled(busy || leaving == nil)
            .accessibilityIdentifier("leave-space-confirm")
    }

    /// Which of its rooms to leave as well: each with what that costs.
    private var choosing: some View {
        List {
            Section {
                VStack(alignment: .leading, spacing: Space.s) {
                    question(t("Leave {name}?", ["name": name]))
                    if let leaving {
                        let own = Costs(leaving.space, chosen: chosen)
                        if own.gone { Text(t("Nobody else is in this space: there is no way back.")) }
                        if own.invited { Text(t("You need an invitation to come back to this space.")) }
                        if own.onlyAdmin { Text(t("You are its only admin: nobody can change it once you have left.")) }
                        if !leaving.complete {
                            Text(t("Your server did not say in time what else is in this space, so rooms may be missing here. You stay in those."))
                        }
                        if !rooms.isEmpty { Text(t("You stay in its rooms. Tick those you want to leave as well.")) }
                    }
                }
                .font(.bodyMedium)
                if let problem { ErrorText(problem, id: "leave-space-problem") }
                if let failed {
                    ErrorText(failed, id: "leave-space-failed", retry: again)
                } else if leaving == nil {
                    LoadingInline(words: t("Looking up which of its rooms you are in…"), inset: false)
                }
            }
            .raised()
            if !rooms.isEmpty {
                Section {
                    if rooms.count > 1 {
                        let all = ticked.count == rooms.count
                        ListRow(t("All of them ({n})", ["n": rooms.count]), leading: .check(all), density: .oneLine, highlight: .card) {
                            chosen = all ? [] : Set(rooms.map(\.id))
                        }
                        .accessibilityIdentifier("leave-all")
                    }
                    ForEach(rooms, id: \.id) { room in
                        ListRow(called(room), supporting: costs(room), leading: .check(chosen.contains(room.id)),
                                trailing: room.isSpace ? .meta(t("Space")) : .none, highlight: .card, wrap: true) {
                            if chosen.contains(room.id) { chosen.remove(room.id) } else { chosen.insert(room.id) }
                        }
                        .accessibilityIdentifier("leave-too \(called(room))")
                    }
                }
                .raised()
                .disabled(busy)
            }
        }
    }

    /// Under a room's name, what leaving it costs; else how many are in it.
    private func costs(_ room: LeavingRoom) -> String {
        let costs = Costs(room, chosen: chosen)
        let words = [
            costs.gone ? t("Nobody else is in it: there is no way back.") : nil,
            costs.invited ? t("You need an invitation to come back.") : nil,
            costs.onlyAdmin ? t("You are its only admin.") : nil,
        ].compactMap { $0 }
        return words.isEmpty ? peopleCount(room.members) : words.joined(separator: " ")
    }

    /// What is about to be left, by what that costs: a room can cost more than one thing. The
    /// button that leaves comes after all of it, not in the bar: nothing of it is then out of
    /// sight beside the answer.
    private var lastQuestion: some View {
        let every: [LeavingRoom] = (leaving.map { [$0.space] } ?? []) + ticked
        let all: [(LeavingRoom, Costs)] = every.map { ($0, Costs($0, chosen: chosen)) }
        let groups: [(String, [LeavingRoom])] = [
            (t("No way back, as nobody else is in it"), all.filter { $0.1.gone }.map(\.0)),
            (t("Only an invitation brings you back"), all.filter { $0.1.invited }.map(\.0)),
            (t("Left without an admin, as you are the only one"), all.filter { $0.1.onlyAdmin }.map(\.0)),
            (t("You can come back"), all.filter { $0.1.none }.map(\.0)),
        ]
        return List {
            Section {
                question(ticked.count == 1 ? t("Leave {name} and 1 room?", ["name": name]) : t("Leave {name} and {n} rooms?", ["name": name, "n": ticked.count]))
            }
            .raised()
            ForEach(groups.filter { !$0.1.isEmpty }, id: \.0) { title, inIt in
                Section {
                    ForEach(inIt, id: \.id) { room in
                        Text(called(room)).accessibilityIdentifier("leave-named \(called(room))")
                    }
                } header: {
                    SectionHeader(title, count: inIt.count, inCards: true)
                }
                .raised()
            }
            Section {
                ListRow(busy ? t("Leaving…") : t("Leave"), leading: .icon("rectangle.portrait.and.arrow.right"),
                        density: .oneLine, highlight: .card, danger: true, action: go)
                    .accessibilityIdentifier("leave-space-confirm")
            }
            .raised()
            .disabled(busy)
        }
        .surfaces()
        .navigationTitle(t("Leave space"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(busy)
    }

    /// What could not be left, each with why; the user is still in the space, to try again.
    private func remains(_ departure: SpaceDeparture) -> some View {
        List {
            Section {
                VStack(alignment: .leading, spacing: Space.s) {
                    question(t("You are still in {name}", ["name": name]))
                    if !departure.left.isEmpty {
                        Text(departure.left.count == 1 ? t("You left 1 room.") : t("You left {n} rooms.", ["n": departure.left.count]))
                            .accessibilityIdentifier("leave-space-left")
                    }
                }
                .font(.bodyMedium)
            }
            .raised()
            Section {
                ForEach(departure.notLeft, id: \.id) { room in
                    let what = room.id == space.id ? name : room.name.isEmpty ? t("Unnamed room") : room.name
                    VStack(alignment: .leading, spacing: Space.xs) {
                        Text(what).font(.titleSmall)
                        ErrorText(room.problem)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("not-left \(what)")
                }
            } header: {
                SectionHeader(t("These could not be left:"), inCards: true)
            }
            .raised()
        }
    }

    private func ask() async {
        do {
            let told = try await session.client.spaceLeaving(spaceId: space.id)
            guard !Task.isCancelled else { return }
            leaving = told
            // (What was ticked stays so, as far as it is still there to be left.)
            chosen.formIntersection(told.rooms.map(\.id))
        } catch {
            if !Task.isCancelled { failed = said(error) }
        }
    }

    private func again() {
        stuck = nil
        asking = false
        leaving = nil
        failed = nil
        attempts += 1
    }

    private func go() {
        guard !busy else { return }
        busy = true
        problem = nil
        let ids = ticked.map(\.id)
        Task {
            do {
                let departure = try await session.client.leaveSpace(spaceId: space.id, roomIds: ids)
                // (What lay ready to be sent in them is no longer kept: LaidReady.swift.)
                for room in departure.left { LaidReady.left(room, for: session.userId) }
                busy = false
                if departure.spaceLeft {
                    dismiss()
                } else {
                    stuck = departure
                    chosen = Set(departure.notLeft.map(\.id))
                    asking = false
                }
                left(departure)
            } catch {
                // Nothing was left. What can be left is asked for again: it may have changed.
                busy = false
                let words = said(error)
                again()
                problem = words
            }
        }
    }
}
