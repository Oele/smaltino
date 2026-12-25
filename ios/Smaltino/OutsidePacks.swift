import SwiftUI

// Pictures of other services made a pack here: the emoji of a Mastodon server, and a sticker
// pack of Signal's. Such a service sees who asks it (this device's network address), so each
// page first says whom it will ask, and asks nothing before the button is pressed. Asking,
// and all that is distrusted of the answer, is the core's (`outside.rs`). As the web's
// OutsidePacks.tsx and Android's OutsidePacks.kt.

/// As many as go into packs at once (the core's `TAKEN_AT_MOST`).
private let takenAtMost = 1000

/// How high the pictures stand in the page, in a list of their own that scrolls.
private let listHeight: CGFloat = 300

/// A picture that the core fetches from outside; an empty place until it has come, or where it does not.
private struct OutsidePicture: View {
    let address: String
    let load: () async throws -> Data

    @State private var picture: UIImage?

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFit()
            } else {
                RoundedRectangle(cornerRadius: Radius.s).fill(Theme.surfaceVariant)
            }
        }
        .accessibilityHidden(true)
        // (Never decoded larger than it can be shown: whoever made it chose its size.)
        .task(id: address) {
            guard picture == nil, let data = try? await load() else { return }
            picture = await Task.detached { smallPicture(data, atMost: 256) }.value
        }
    }
}

/// Where the pictures go: with the user in every room, or for everyone in this room, a pack
/// of its own there, with a name; the latter only offered to who may make one (`mayMake`).
private struct Target {
    var mayMake = false
    var inRoom = false
    var name: String

    var title: String { name.trimmed }
    var tooLong: Bool { title.unicodeScalars.count > 80 }
    var ready: Bool { !inRoom || (!title.isEmpty && !tooLong) }
}

private struct TargetSections: View {
    let session: Session
    let roomId: String
    let disabled: Bool
    @Binding var target: Target

    var body: some View {
        Group {
            if target.mayMake {
                Section {
                    ChoiceRow(label: t("Me, in every room"), chosen: !target.inRoom, id: "outside-mine") { target.inRoom = false }
                    ChoiceRow(label: t("Everyone in this room"), chosen: target.inRoom, id: "outside-room") { target.inRoom = true }
                } header: {
                    SettingsHeader(t("For whom"), id: "outside-for-whom-head")
                }
                .raised()
            }
            if target.mayMake, target.inRoom {
                Section {
                    TextField(t("Pack name"), text: $target.name, prompt: .quiet(t("Pack name")))
                        .submitLabel(.done)
                        .accessibilityLabel(t("Pack name"))
                        .accessibilityIdentifier("outside-name")
                    if target.tooLong { ErrorText(t("Use up to 80 characters."), kind: .field) }
                } header: {
                    SettingsHeader(t("Pack name"), id: "outside-name-head")
                }
                .raised()
            }
            Section {
                EmptyView()
            } footer: {
                VStack(alignment: .leading, spacing: Space.xxs) {
                    Text(packPictureNotice).accessibilityIdentifier("outside-notice")
                    Text(t("Others made these pictures: add them only if you may use them.")).accessibilityIdentifier("outside-owner")
                }
                .formNote().lineLimit(nil).fixedSize(horizontal: false, vertical: true)
                .accessibilityElement(children: .contain)
            }
        }
        .disabled(disabled)
        .task { target.mayMake = (try? await session.client.emojiPermissions(roomId: roomId))?.mayImport == true }
    }
}

/// What is asked for first: a name or a link, whom that asks and what they see.
private struct AskSection: View {
    let label: String
    let prompt: String
    let note: String
    let id: String
    let busy: Bool
    @Binding var typed: String
    let ask: () -> Void

    @FocusState private var writing: Bool

    var body: some View {
        Section {
            TextField(label, text: $typed, prompt: .quiet(prompt))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .focused($writing)
                .focusedAtOnce($writing)
                .submitLabel(.go)
                .onSubmit(ask)
                .accessibilityLabel(label)
                .accessibilityIdentifier(id)
        } header: {
            SettingsHeader(label, id: "\(id)-head")
        } footer: {
            Text(note).formNote().accessibilityIdentifier("\(id)-note")
        }
        .raised()
        if busy { Section { LoadingInline(words: t("Asking the server…")) }.raised() }
    }
}

/// The sentence about what came to stand in the pack, where not every picture could be had.
private func partly(_ brought: Brought) -> String {
    t("Added {added}. {left} could not be had or used.", ["added": brought.added, "left": brought.leftOut])
}

/// The emoji of a Mastodon server: asked by its name, looked through, and some or all of them
/// taken along. A page of the sheet that adds an emoji (EmojiPicker.swift).
struct AddServerEmoji: View {
    let session: Session
    let roomId: String
    let added: () -> Void

    @State private var typed = ""
    @State private var list: ServerEmojiList?
    /// Those chosen, by the address of their picture: the name need not be only one's.
    @State private var chosen: Set<String> = []
    @State private var sought = ""
    @State private var target = Target(name: "")
    @State private var busy = false
    @State private var problem: String?
    @State private var brought: Brought?

    /// The server that is meant, as the core reads it: named before it is asked.
    private var server: String? { session.client.emojiServer(typed: typed) }

    private var shown: [ServerEmojiGroup] {
        let words = Emojis.folded(sought).split(separator: " ").map(String.init)
        return (list?.groups ?? []).compactMap { group in
            let some = group.emoji.filter { one in
                let name = Emojis.folded(one.name)
                return words.allSatisfy { name.contains($0) }
            }
            return some.isEmpty ? nil : ServerEmojiGroup(name: group.name, emoji: some)
        }
    }

    var body: some View {
        Form {
            if let brought {
                Section { Text(partly(brought)).accessibilityIdentifier("outside-partly") }.raised()
            } else if let list {
                choosing(list)
            } else {
                AskSection(label: t("Name of the server"), prompt: "example.social", note: note, id: "emoji-server", busy: busy,
                           typed: $typed, ask: ask)
                    .onChange(of: typed) { problem = nil }
            }
            if let problem {
                Section { ErrorText(problem, id: "outside-problem") }.raised()
            }
        }
        .surfaces()
        .navigationTitle(list.map { t("Emoji of {server}", ["server": $0.server]) } ?? t("Emoji of a Mastodon server"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(busy && list != nil)
        .interactiveDismissDisabled(busy && list != nil)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                if brought != nil {
                    SheetAnswer(title: t("Close"), id: "outside-close", action: added)
                } else if list != nil {
                    SheetAnswer(title: t("Add"), id: "outside-add",
                                enabled: !busy && !chosen.isEmpty && chosen.count <= takenAtMost && target.ready, action: bring)
                } else {
                    SheetAnswer(title: t("Show emoji"), id: "emoji-server-ask", enabled: server != nil && !busy, action: ask)
                }
            }
        }
    }

    private var note: String {
        guard let server else { return t("The server you name sees your network address. It is asked once you choose Show emoji.") }
        return t("{server} sees your network address, and so does the server that keeps its pictures. It is asked once you choose Show emoji.",
                 ["server": server])
    }

    @ViewBuilder private func choosing(_ list: ServerEmojiList) -> some View {
        let shown = shown
        let inSight = shown.flatMap(\.emoji).map(\.url)
        let wholly = !inSight.isEmpty && inSight.allSatisfy(chosen.contains)
        if list.groups.isEmpty {
            Section { Text(t("This server has no emoji of its own.")).accessibilityIdentifier("outside-none") }.raised()
        } else {
            Section {
                SearchField(t("Search emoji"), text: $sought, id: "outside-search", size: .compact)
                HStack {
                    Text(chosen.isEmpty ? t("None chosen") : t("{n} chosen", ["n": chosen.count]))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityIdentifier("outside-chosen")
                    Button {
                        if wholly { chosen.subtract(inSight) } else { chosen.formUnion(inSight) }
                    } label: { Text(wholly ? t("Choose none") : t("Choose all")).touchArea() }
                        .buttonStyle(.borderless)
                        .disabled(inSight.isEmpty || busy)
                        .accessibilityIdentifier("outside-all")
                }
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: Space.xxs)], alignment: .leading, spacing: Space.xxs) {
                        ForEach(Array(shown.enumerated()), id: \.offset) { _, group in
                            Section {
                                ForEach(group.emoji, id: \.self) { tile($0) }
                            } header: {
                                Text(group.name ?? t("Other emoji"))
                                    .font(.labelMedium)
                                    .foregroundStyle(Theme.onSurfaceVariant)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(.top, Space.s)
                                    .accessibilityAddTraits(.isHeader)
                            }
                        }
                    }
                    if shown.isEmpty { Text(t("No emoji by that name.")).formNote().padding(.top, Space.s) }
                }
                .frame(height: listHeight)
                .accessibilityIdentifier("outside-list")
            } footer: {
                if chosen.count > takenAtMost {
                    ErrorText(t("Choose at most {most} emoji at a time.", ["most": takenAtMost]), kind: .field)
                } else if list.cut {
                    Text(t("The server has more emoji than fit here.")).formNote()
                }
            }
            .raised()
            TargetSections(session: session, roomId: roomId, disabled: busy, target: $target)
        }
        if busy { Section { LoadingInline(words: t("Importing emoji…")) }.raised() }
        Section {
            Button(t("Another server")) {
                self.list = nil
                chosen = []
                sought = ""
                problem = nil
            }
            .disabled(busy)
            .accessibilityIdentifier("outside-another")
        }
        .raised()
    }

    /// One of a server's emoji, to choose or not: on the chosen colour, with an edge, where it is.
    private func tile(_ emoji: ServerEmoji) -> some View {
        let on = chosen.contains(emoji.url)
        let edge = RoundedRectangle(cornerRadius: Radius.s)
        return Button {
            if on { chosen.remove(emoji.url) } else { chosen.insert(emoji.url) }
        } label: {
            OutsidePicture(address: emoji.url) { [client = session.client] in try await client.serverEmojiPicture(url: emoji.url) }
                .frame(width: 28, height: 28)
                .frame(maxWidth: .infinity, minHeight: 44)
                .background(on ? Theme.secondaryContainer : .clear, in: edge)
                .overlay { if on { edge.strokeBorder(Theme.primary, lineWidth: 2) } }
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .disabled(busy)
        .accessibilityLabel(":\(emoji.name):")
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier("server-emoji")
    }

    private func attempt(_ what: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        problem = nil
        Task {
            do { try await what() } catch { problem = said(error) }
            busy = false
        }
    }

    private func ask() {
        guard server != nil else { return }
        let asked = typed
        attempt {
            let told = try await session.client.serverEmoji(server: asked)
            target.name = told.server
            list = told
        }
    }

    private func bring() {
        guard let list else { return }
        // (One picture under two names goes along once.)
        var left = chosen
        let emoji = list.groups.flatMap(\.emoji).filter { left.remove($0.url) != nil }
        attempt {
            let done = try await session.client.bringServerEmoji(roomId: target.inRoom ? roomId : nil, title: target.title,
                                                                 server: list.server, emoji: emoji)
            if done.leftOut > 0 { brought = done } else { added() }
        }
    }
}

/// A sticker pack of Signal's, by the link that shares it: shown first, and made a pack here
/// once that is wanted. A sheet of the composer's stickers (ComposerPicker.swift).
struct AddSignalStickers: View {
    let session: Session
    let roomId: String

    @Environment(\.dismiss) private var dismiss
    @State private var link = ""
    @State private var pack: SignalPack?
    /// The link `pack` was asked by: the field may say another by the time it comes.
    @State private var from = ""
    @State private var target = Target(name: "")
    @State private var busy = false
    @State private var problem: String?
    @State private var brought: Brought?

    var body: some View {
        NavigationStack {
            Form {
                if let brought {
                    Section { Text(partly(brought)).accessibilityIdentifier("outside-partly") }.raised()
                } else if let pack {
                    seen(pack)
                } else {
                    AskSection(label: t("Link to a sticker pack"), prompt: "https://signal.art/addstickers/#pack_id=…",
                               note: t("Signal's server sees your network address and which sticker pack it is. It is asked once you choose Show stickers."),
                               id: "signal-link", busy: busy, typed: $link, ask: ask)
                        .onChange(of: link) { problem = nil }
                }
                if let problem {
                    Section { ErrorText(problem, id: "outside-problem") }.raised()
                }
            }
            .surfaces()
            .navigationTitle(t("Stickers from Signal"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if brought == nil { Button(t("Cancel")) { dismiss() }.disabled(busy && pack != nil).onGlass() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if brought != nil {
                        SheetAnswer(title: t("Close"), id: "outside-close") { dismiss() }
                    } else if pack != nil {
                        SheetAnswer(title: t("Add"), id: "outside-add", enabled: !busy && target.ready, action: bring)
                    } else {
                        SheetAnswer(title: t("Show stickers"), id: "signal-link-ask", enabled: !link.trimmed.isEmpty && !busy, action: ask)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy && pack != nil)
    }

    @ViewBuilder private func seen(_ pack: SignalPack) -> some View {
        Section {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(pack.title ?? t("Stickers")).font(.titleMedium).accessibilityAddTraits(.isHeader).accessibilityIdentifier("signal-title")
                Text([pictureCount(pack.stickers.count), pack.author].compactMap { $0 }.joined(separator: " · "))
                    .formNote()
                    .accessibilityIdentifier("signal-author")
            }
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 64), spacing: Space.xs)], spacing: Space.xs) {
                    ForEach(pack.stickers, id: \.id) { sticker in
                        OutsidePicture(address: "\(sticker.id)") { [client = session.client, from] in try await client.signalSticker(link: from, id: sticker.id) }
                            .frame(height: 64)
                            .accessibilityElement()
                            .accessibilityLabel(sticker.emoji ?? t("Sticker"))
                            .accessibilityIdentifier("signal-sticker")
                    }
                }
            }
            .frame(height: listHeight)
        }
        .raised()
        TargetSections(session: session, roomId: roomId, disabled: busy, target: $target)
        if busy { Section { LoadingInline(words: t("Importing stickers…")) }.raised() }
        Section {
            Button(t("Another link")) {
                self.pack = nil
                problem = nil
            }
            .disabled(busy)
            .accessibilityIdentifier("outside-another")
        }
        .raised()
    }

    private func attempt(_ what: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        problem = nil
        Task {
            do { try await what() } catch { problem = said(error) }
            busy = false
        }
    }

    private func ask() {
        guard !link.trimmed.isEmpty else { return }
        let asked = link
        attempt {
            let told = try await session.client.signalPack(link: asked)
            target.name = told.title ?? t("Stickers")
            from = asked
            pack = told
        }
    }

    private func bring() {
        attempt {
            let done = try await session.client.bringSignalPack(roomId: target.inRoom ? roomId : nil, title: target.title, link: from)
            if done.leftOut > 0 { brought = done } else { dismiss() }
        }
    }
}
