import PhotosUI
import SwiftUI

/// As long as the core lets them be (stickers/manage.rs).
private let nameLimit = 80
private let creditLimit = 200

/// A new pack of a room, or what one says of itself: its name, its picture, whom it is owed to
/// and what it is for. Only for who may change the room's packs. The pictures in it are not
/// changed here; from here it can be deleted, which is asked about first (`delete`). As the
/// web's PackDialog.tsx and Android's PackDialog.kt.
struct PackForm: View {
    let session: Session
    let roomId: String
    /// The pack to change; a new one without it.
    let pack: ImagePack?
    let saved: () -> Void
    let delete: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var name: String
    @State private var credit: String
    @State private var usage: PackUse
    /// The picture it has, or one chosen now, which goes up when it is saved.
    @State private var kept: String?
    @State private var picture: Attachment?
    @State private var choosing = false
    @State private var chosen: [PhotosPickerItem] = []
    @State private var busy = false
    @State private var problem: String?

    init(session: Session, roomId: String, pack: ImagePack?, saved: @escaping () -> Void, delete: @escaping () -> Void) {
        self.session = session
        self.roomId = roomId
        self.pack = pack
        self.saved = saved
        self.delete = delete
        _name = State(initialValue: pack?.name ?? "")
        _credit = State(initialValue: pack?.attribution ?? "")
        _usage = State(initialValue: pack?.usage ?? .both)
        _kept = State(initialValue: pack?.picture)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("Name"), text: limited($name, to: nameLimit), prompt: .quiet(t("Name")))
                        .submitLabel(.done)
                        .accessibilityLabel(t("Name"))
                        .accessibilityIdentifier("pack-name")
                } footer: {
                    if let count = FieldCount.shown(name, of: nameLimit) { FieldCount(typed: count.typed, limit: count.limit) }
                }
                .raised()
                Section {
                    HStack(spacing: Space.m) {
                        if picture == nil, let kept { PackFace(session: session, url: kept) }
                        Button(picture?.filename ?? t("Picture (optional)")) { choosing = true }
                            .accessibilityHint(packPictureNotice)
                            .accessibilityIdentifier("pack-picture-pick")
                    }
                    if picture != nil || kept != nil {
                        Button(t("Remove picture"), role: .destructive) {
                            picture = nil
                            kept = nil
                        }
                        .accessibilityIdentifier("pack-picture-remove")
                    }
                } header: {
                    // (Before the picture is chosen: words over the group, not its name.)
                    Text(packPictureNotice)
                        .formNote()
                        .textCase(nil)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("pack-picture-notice")
                }
                .raised()
                Section {
                    TextField(t("Credit (optional)"), text: limited($credit, to: creditLimit), prompt: .quiet(t("Credit (optional)")))
                        .submitLabel(.done)
                        .accessibilityLabel(t("Credit (optional)"))
                        .accessibilityIdentifier("pack-credit")
                } footer: {
                    HStack(alignment: .top) {
                        Text(t("Who made the pictures, or where they are from.")).formNote()
                        Spacer()
                        if let count = FieldCount.shown(credit, of: creditLimit) { FieldCount(typed: count.typed, limit: count.limit) }
                    }
                }
                .raised()
                Section {
                    ForEach(packUses(), id: \.use) { choice in
                        ChoiceRow(label: choice.word, chosen: usage == choice.use, id: "pack-use-\(choice.use)") { usage = choice.use }
                    }
                } header: {
                    SettingsHeader(t("What it is for"), id: "pack-use-head")
                }
                .raised()
                if pack != nil {
                    Section {
                        Button(t("Delete pack"), role: .destructive) {
                            dismiss()
                            delete()
                        }
                        .accessibilityIdentifier("pack-delete")
                    }
                    .raised()
                }
                if let problem {
                    Section { ErrorText(problem, id: "pack-problem") }.raised()
                }
            }
            .disabled(busy)
            .surfaces()
            .navigationTitle(pack == nil ? t("New pack") : t("Edit pack"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("Cancel")) { dismiss() }.onGlass().disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    SheetAnswer(title: pack == nil ? t("Make") : t("Save"), id: "pack-form-save", enabled: !name.trimmed.isEmpty && !busy, action: save)
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .photosPicker(isPresented: $choosing, selection: $chosen, maxSelectionCount: 1, matching: .images)
        .onChange(of: chosen) {
            guard let item = chosen.first else { return }
            chosen = []
            problem = nil
            Task {
                guard let read = await readPicked(item)?.attachment else {
                    problem = t("That picture could not be read.")
                    return
                }
                guard read.mime.hasPrefix("image/") else {
                    problem = t("{name} is not a picture.", ["name": read.filename])
                    return
                }
                picture = read
            }
        }
    }

    /// Typing stops at the limit.
    private func limited(_ text: Binding<String>, to limit: Int) -> Binding<String> {
        Binding(get: { text.wrappedValue }, set: { text.wrappedValue = String($0.prefix(limit)) })
    }

    private func save() {
        guard !busy else { return }
        busy = true
        problem = nil
        let client = session.client
        Task {
            do {
                var url = kept
                if let picture { url = try await client.uploadPackPicture(roomId: roomId, bytes: picture.bytes) }
                let owed = credit.trimmed
                let details = PackDetails(name: name, attribution: owed.isEmpty ? nil : owed, usage: usage, picture: url)
                if let pack {
                    try await client.changePack(roomId: roomId, key: pack.key, details: details)
                } else {
                    _ = try await client.makePack(roomId: roomId, details: details)
                }
                saved()
                dismiss()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}
