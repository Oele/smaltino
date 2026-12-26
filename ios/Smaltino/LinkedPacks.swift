import SwiftUI

/// How many of a pack's pictures are shown to choose by.
private let picturesShown = 8

/// Packs of another room, by the link to it, to have in every room: the link shows the room
/// and its packs first, and nothing is added or joined before the user says so. Packs can only
/// be had from a room one is in: where the user is not, it is said that adding them joins the
/// room, and what that means; where they are not shown to those outside, joining comes first
/// and the packs are chosen after it. As the web's LinkedPacks.tsx and Android's
/// LinkedPacks.kt. A page of the sheet that adds an emoji (EmojiPicker.swift).
struct AddLinkedPacks: View {
    let session: Session
    let added: () -> Void

    @State private var link = ""
    @State private var found: LinkedPacks?
    /// The packs not wanted, by key: all of them are taken unless said otherwise.
    @State private var without: Set<String> = []
    @State private var busy = false
    @State private var problem: String?
    @State private var joining = RoomJoin()
    @FocusState private var writing: Bool

    private var title: String { t("Add packs from a link") }
    private var waiting: Bool { busy || joining.joining }
    private var chosen: [String] { (found?.packs ?? []).filter { !$0.everywhere && !without.contains($0.key) }.map(\.key) }

    var body: some View {
        Form {
            HeadTitle(title)
            if let found { seen(found) } else { asking }
            if let problem {
                Section { ErrorText(problem, id: "packs-link-problem") }.raised()
            }
        }
        .surfaces()
        .titled(atHead: title)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) { answer }
        }
        .onDisappear { joining.close() }
    }

    @ViewBuilder private var asking: some View {
        Section {
            TextField(t("Link to a room"), text: $link, prompt: .quiet(t("Link to a room")))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .focused($writing)
                .focusedAtOnce($writing)
                .submitLabel(.go)
                .onSubmit { if !link.trimmed.isEmpty, !waiting { look() } }
                .accessibilityLabel(t("Link to a room"))
                .accessibilityIdentifier("packs-link")
        } footer: {
            Text(t("You see the room and its packs first. Nothing is added or joined yet.")).formNote()
        }
        .raised()
        if busy { Section { LoadingInline(words: t("Looking the room up…")) }.raised() }
    }

    @ViewBuilder private func seen(_ found: LinkedPacks) -> some View {
        Section { RoomSeen(session: session, room: found.room).frame(maxWidth: .infinity) } footer: {
            if let words = joiningWords(found) {
                Text(words).formNote().accessibilityIdentifier("packs-joining")
            }
        }
        .raised()
        if let packs = found.packs {
            if packs.isEmpty {
                Section { Text(t("This room has no emoji or stickers of its own.")).accessibilityIdentifier("packs-none") }.raised()
            } else {
                Section {
                    ForEach(packs, id: \.key) { pack in
                        ListRow(pack.name, supporting: pack.everywhere ? t("You have this pack in every room already.") : packAbout(pack),
                                leading: .check(pack.everywhere || !without.contains(pack.key)), highlight: .card, wrap: true) {
                            if without.contains(pack.key) { without.remove(pack.key) } else { without.insert(pack.key) }
                        }
                        .disabled(pack.everywhere || waiting)
                        .accessibilityIdentifier("linked-pack")
                        .listRowSeparator(.hidden, edges: .bottom)
                        HStack(spacing: Space.xs) {
                            ForEach(pack.images.prefix(picturesShown), id: \.name) { image in
                                PackPicture(session: session, image: image).frame(width: 28, height: 28)
                            }
                        }
                        .accessibilityHidden(true)
                    }
                } header: {
                    SettingsHeader(t("Use in every room"), id: "linked-packs-head")
                }
                .raised()
            }
        }
        if joining.joining {
            Section { JoiningView(join: joining, fill: false).padding(.vertical, Space.s) }.raised()
        }
        if !waiting {
            Section {
                Button(t("Another link")) {
                    self.found = nil
                    problem = nil
                }
                .accessibilityIdentifier("packs-another")
            }
            .raised()
        }
    }

    /// What the sheet's answer is now: to look, to add, or to join first.
    @ViewBuilder private var answer: some View {
        if let found {
            let none = found.packs?.isEmpty == true
            if found.room.joined {
                if !none {
                    SheetAnswer(title: t("Add"), id: "packs-add", enabled: !waiting && !chosen.isEmpty) { add(found.room.id, chosen) }
                }
            } else if mayJoin(found), !none {
                SheetAnswer(title: found.packs == nil ? t("Join and show packs") : t("Join and add"), id: "packs-join",
                            enabled: !waiting && (found.packs == nil || !chosen.isEmpty)) { join(found) }
            }
        } else {
            SheetAnswer(title: t("Show packs"), id: "packs-look", enabled: !link.trimmed.isEmpty && !waiting, action: look)
        }
    }

    private func mayJoin(_ found: LinkedPacks) -> Bool {
        !found.room.joined && found.address != nil && found.room.access != .invited && found.room.access != .asking
    }

    /// What joining means here, said before it is done.
    private func joiningWords(_ found: LinkedPacks) -> String? {
        if found.room.joined || found.packs?.isEmpty == true { return nil }
        if !mayJoin(found) { return t("Its packs can only be used by people in the room.") }
        return found.packs == nil
            ? t("The packs are shown only to people in the room. If you join, the people there can see that you are in it.")
            : t("You are not in this room. Adding its packs joins it first: the people there can see that you are in it.")
    }

    private func attempt(_ what: @escaping () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do { try await what() } catch { problem = said(error) }
            busy = false
        }
    }

    private func look() {
        attempt {
            let seen = try await session.client.packsBehind(link: link)
            without = []
            found = seen
        }
    }

    private func add(_ roomId: String, _ keys: [String]) {
        attempt {
            try await session.client.addPacks(roomId: roomId, keys: keys)
            added()
        }
    }

    private func join(_ found: LinkedPacks) {
        guard let address = found.address else { return }
        problem = nil
        let keys = chosen
        let client = session.client
        joining.join(found.room.name ?? address, ask: { try await client.join(address: address) }, failed: { problem = $0 }, joined: { roomId in
            // Chosen already: added now. Not to be seen from outside: shown now, to choose from.
            if found.packs == nil { look() } else { add(roomId, keys) }
        })
    }
}
