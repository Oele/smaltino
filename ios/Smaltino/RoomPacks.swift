import PhotosUI
import SwiftUI

/// How many pictures a pack holds, in words.
func pictureCount(_ n: Int) -> String {
    if n == 0 { return t("No pictures yet") }
    return n == 1 ? t("1 picture") : t("{n} pictures", ["n": n])
}

/// What a pack can be for, by the word for it, in the order of the choice.
func packUses() -> [(use: PackUse, word: String)] {
    [(.both, t("Emoji and stickers")), (.emoji, t("Emoji")), (.sticker, t("Stickers"))]
}

/// What stands under a pack's name: how much is in it, what it is for where that is one thing,
/// and whom it is owed to.
func packAbout(_ pack: ImagePack) -> String {
    let use = pack.usage == .both ? nil : packUses().first { $0.use == pack.usage }?.word
    return [pictureCount(pack.images.count), use, pack.attribution].compactMap { $0 }.joined(separator: " · ")
}

/// Where a pack comes from, in words, where that is a space of the room's and not the room or its reader.
func packOrigin(_ pack: ImagePack) -> String? {
    pack.space.map { t("From the space {name}", ["name": $0]) }
}

/// `packOrigin` as it stands under a pack's name in the pickers.
struct PackOrigin: View {
    let words: String
    let colour: Color

    var body: some View {
        Text(words).font(.bodySmall).foregroundStyle(colour).accessibilityIdentifier("pack-origin")
    }
}

/// The picture that stands for a pack: one it has at the server.
struct PackFace: View {
    let session: Session
    let url: String

    var body: some View {
        PackPicture(session: session, image: PackImage(name: "", url: url, body: "", mime: nil, width: nil, height: nil, size: nil))
            .frame(width: 40, height: 40)
            .accessibilityHidden(true)
    }
}

/// The room's own packs of pictures (MSC2545), on a page behind its info, as on Android and the
/// web: each under its name, with how many pictures it holds (and whom they are owed to, if the
/// pack says), the switch that takes it along to every room of the user's, as the sticker
/// picker has it, and its pictures, each over its name as it is written (`:name:`). Whoever may
/// change the room's packs makes a new one here, puts pictures in, says what a pack is, and
/// deletes it; taking a picture out stays in the picker. The link to the room is how its packs
/// are given to others. Asked of the server as it opens: packs do not come with sync. A space's
/// are the same: they are offered in its rooms as well, and its link is shared from its info.
struct RoomPacksPage: View {
    let session: Session
    let roomId: String
    var isSpace = false

    /// The packs; nil until the server has answered.
    @State private var held: HeldPacks?
    @State private var problem: String?
    /// The pack being taken along, or left, while that is under way.
    @State private var changing: String?
    @State private var savingPack: String?
    /// The link to the room, to give its packs to others.
    @State private var link: URL?
    /// The pack that pictures are chosen for, by its key.
    @State private var addingTo: String?
    @State private var choosing = false
    @State private var chosen: [PhotosPickerItem] = []
    /// The form for a new pack, or for one there is.
    @State private var form: PackToForm?
    @State private var deleting: ImagePack?

    private var packs: [ImagePack]? { held?.packs }
    /// (Not while parental control holds: the core refuses it then.)
    private var mayChange: Bool { held?.mayChange == true && !ParentalControl.shared.locked }

    private let columns = [GridItem(.adaptive(minimum: 72), spacing: Space.xs)]

    var body: some View {
        List {
            if let problem {
                ErrorText(problem, id: "packs-problem") { Task { await load() } }
                    .stateInset()
                    .listRowSeparator(.hidden)
            }
            if packs == nil && problem == nil {
                LoadingRows(shape: .oneLine, words: t("Loading the emoji and stickers…")).stateRow()
            }
            if mayChange || (link != nil && packs?.contains { !$0.images.isEmpty } == true) {
                Section {
                    if mayChange {
                        ListRow(t("New pack"), leading: .icon("plus"), density: .oneLine, highlight: .card) { form = PackToForm(pack: nil) }
                            .accessibilityIdentifier("pack-new")
                    }
                    if let link, packs?.contains(where: { !$0.images.isEmpty }) == true {
                        ShareLink(item: link) {
                            ListRow(t("Share these packs"), supporting: t("Give others the link to this room."),
                                    leading: .icon("square.and.arrow.up"), highlight: .card, wrap: true)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("packs-share")
                    }
                } footer: {
                    if mayChange { Text(packPictureNotice).formNote().accessibilityIdentifier("packs-notice") }
                }
                .raised()
            }
            if isSpace, packs != nil {
                Section {
                    Text(t("The rooms made in this space offer its packs too, to those who are in the space."))
                        .formNote()
                        .accessibilityIdentifier("packs-of-space")
                }
                .listRowBackground(Color.clear)
            }
            ForEach(packs ?? [], id: \.key) { pack in
                Section {
                    if !pack.images.isEmpty {
                        ListRow(t("Use in every room"), leading: .icon("face.smiling"),
                                trailing: .toggle(pack.everywhere, change: { on in takeAlong(pack, on) }),
                                density: .oneLine, highlight: .card)
                            .accessibilityIdentifier("pack-everywhere")
                    }
                    if !pack.images.isEmpty, !ParentalControl.shared.locked {
                        ListRow(savingPack == pack.key ? t("Preparing ZIP…") : t("Save as ZIP"),
                                leading: .icon("square.and.arrow.down"), density: .oneLine, highlight: .card, wrap: true) {
                            if savingPack == nil { savingPack = pack.key }
                        }
                        .disabled(savingPack != nil)
                        .accessibilityValue(pack.name)
                        .accessibilityIdentifier("pack-save")
                    }
                    if pack.mayChange, mayChange {
                        ListRow(t("Add pictures"), leading: .icon("photo"), density: .oneLine, highlight: .card) {
                            addingTo = pack.key
                            choosing = true
                        }
                        .disabled(changing != nil)
                        .accessibilityValue(pack.name)
                        .accessibilityHint(packPictureNotice)
                        .accessibilityIdentifier("pack-add")
                        ListRow(t("Edit pack"), leading: .icon("pencil"), density: .oneLine, highlight: .card) { form = PackToForm(pack: pack) }
                            .disabled(changing != nil)
                            .accessibilityValue(pack.name)
                            .accessibilityIdentifier("pack-edit")
                    }
                    if !pack.images.isEmpty { pictures(of: pack) }
                } header: {
                    HStack(spacing: Space.m) {
                        if let url = pack.picture { PackFace(session: session, url: url) }
                        VStack(alignment: .leading, spacing: Space.xxs) {
                            SectionHeader(pack.name, inCards: true)
                            Text(packAbout(pack))
                                .font(.bodySmall)
                                .foregroundStyle(Theme.onSurfaceVariant)
                                .textCase(nil)
                        }
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("room-pack")
                }
                .raised()
            }
        }
        // (Cards, as the info has its rows; on pure black where black was chosen: Looks.swift.)
        .surfaces()
        // None: a page that says so.
        .emptyPage(packs?.isEmpty == true && problem == nil,
                   isSpace ? t("This space has no emoji or stickers of its own.") : t("This room has no emoji or stickers of its own."),
                   symbol: "face.smiling", id: "packs-none")
        .navigationTitle(t("Emoji and stickers"))
        .navigationBarTitleDisplayMode(.inline)
        .modifier(PackExport(session: session, roomId: roomId, key: $savingPack))
        .photosPicker(isPresented: $choosing, selection: $chosen, maxSelectionCount: 10, matching: .images)
        .onChange(of: chosen) {
            let items = chosen
            guard !items.isEmpty, let key = addingTo else { return }
            chosen = []
            add(items, to: key)
        }
        .sheet(item: $form) { asked in
            PackForm(session: session, roomId: roomId, pack: asked.pack, saved: { Task { await load() } }, delete: { deleting = asked.pack })
        }
        .alert(t("Delete {name}?", ["name": deleting?.name ?? ""]), isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
            Button(t("Delete"), role: .destructive) {
                guard let pack = deleting else { return }
                change(pack.key) { try await session.client.deletePack(roomId: roomId, key: pack.key) }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(isSpace
                ? t("The pack goes for everyone in this space and its rooms. Messages sent with its pictures keep them.")
                : t("The pack goes for everyone in this room. Messages sent with its pictures keep them."))
        }
        .task { await load() }
        .task { if !isSpace, let made = try? await session.client.roomLink(roomId: roomId) { link = URL(string: made) } }
    }

    /// A pack's pictures side by side, each over its name as it is written (`:name:`).
    private func pictures(of pack: ImagePack) -> some View {
        LazyVGrid(columns: columns, spacing: Space.s) {
            ForEach(pack.images, id: \.name) { image in
                VStack(spacing: Space.xxs) {
                    PackPicture(session: session, image: image)
                        .frame(width: 56, height: 56)
                    Text(":\(image.name):")
                        .font(.labelSmall)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(image.body)
                .accessibilityIdentifier("pack-picture")
            }
        }
        .padding(.vertical, Space.s)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Pictures in {name}", ["name": pack.name]))
    }

    private func load() async {
        do {
            held = try await session.client.roomPacks(roomId: roomId)
            problem = nil
        } catch {
            guard !Task.isCancelled else { return }
            problem = said(error)
            if held == nil { held = HeldPacks(mayChange: false, packs: []) }
        }
    }

    /// One change at a time; the packs are asked for again after each.
    private func change(_ key: String, _ what: @escaping () async throws -> Void) {
        guard changing == nil else { return }
        changing = key
        Task {
            do {
                try await what()
                await load()
            } catch {
                // (What was done before it went wrong shows as well.)
                await load()
                problem = said(error)
            }
            changing = nil
        }
    }

    /// Takes a pack along to every room, or keeps it to this one.
    private func takeAlong(_ pack: ImagePack, _ on: Bool) {
        change(pack.key) { try await session.client.setPackEverywhere(roomId: roomId, key: pack.key, on: on) }
    }

    /// Puts pictures into a pack, each named after its file.
    private func add(_ items: [PhotosPickerItem], to key: String) {
        change(key) {
            for item in items {
                guard let read = await readPicked(item)?.attachment else { throw PickerProblem(t("That picture could not be read.")) }
                guard read.mime.hasPrefix("image/") else { throw PickerProblem(t("{name} is not a picture.", ["name": read.filename])) }
                let name = (read.filename as NSString).deletingPathExtension
                _ = try await session.client.fillPack(
                    roomId: roomId, key: key, name: name.isEmpty ? read.filename : name, mime: read.mime, bytes: read.bytes,
                    width: read.width, height: read.height)
            }
        }
    }
}

/// What the form is opened for: a pack there is, or none for a new one.
struct PackToForm: Identifiable {
    let pack: ImagePack?
    var id: String { pack.map { "pack \($0.key)" } ?? "new" }
}
