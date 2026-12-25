import SwiftUI

/// How many pictures a pack holds, in words.
func pictureCount(_ n: Int) -> String {
    n == 1 ? t("1 picture") : t("{n} pictures", ["n": n])
}

/// The room's own packs of pictures (MSC2545), on a page behind its info, as on Android and the
/// web: each under its name, with how many pictures it holds (and whom they are owed to, if the
/// pack says), the switch that takes it along to every room of the user's, as the sticker
/// picker has it, and its pictures, each over its name as it is written (`:name:`). Adding and
/// taking out stays in the picker, for whoever may change the room. Asked of the server as it
/// opens: packs do not come with sync.
struct RoomPacksPage: View {
    let session: Session
    let roomId: String

    /// The packs; nil until the server has answered.
    @State private var packs: [ImagePack]?
    @State private var problem: String?
    /// The pack being taken along, or left, while that is under way.
    @State private var changing: String?
    @State private var savingPack: String?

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
            ForEach(packs ?? [], id: \.key) { pack in
                Section {
                    ListRow(t("Use in every room"), leading: .icon("face.smiling"),
                            trailing: .toggle(pack.everywhere, change: { on in takeAlong(pack, on) }),
                            density: .oneLine, highlight: .card)
                        .accessibilityIdentifier("pack-everywhere")
                    if !pack.images.isEmpty, !ParentalControl.shared.locked {
                        ListRow(savingPack == pack.key ? t("Preparing ZIP…") : t("Save as ZIP"),
                                leading: .icon("square.and.arrow.down"), density: .oneLine, highlight: .card, wrap: true) {
                            if savingPack == nil { savingPack = pack.key }
                        }
                        .disabled(savingPack != nil)
                        .accessibilityValue(pack.name)
                        .accessibilityIdentifier("pack-save")
                    }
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
                } header: {
                    VStack(alignment: .leading, spacing: Space.xxs) {
                        SectionHeader(pack.name, inCards: true)
                        Text([pictureCount(pack.images.count), pack.attribution].compactMap { $0 }.joined(separator: " · "))
                            .font(.bodySmall)
                            .foregroundStyle(Theme.onSurfaceVariant)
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
        .emptyPage(packs?.isEmpty == true && problem == nil, t("This room has no emoji or stickers of its own."),
                   symbol: "face.smiling", id: "packs-none")
        .navigationTitle(t("Emoji and stickers"))
        .navigationBarTitleDisplayMode(.inline)
        .modifier(PackExport(session: session, roomId: roomId, key: $savingPack))
        .task { await load() }
    }

    private func load() async {
        do {
            packs = try await session.client.roomPacks(roomId: roomId)
            problem = nil
        } catch {
            guard !Task.isCancelled else { return }
            problem = said(error)
            if packs == nil { packs = [] }
        }
    }

    /// Takes a pack along to every room, or keeps it to this one; then asks for the packs again.
    private func takeAlong(_ pack: ImagePack, _ on: Bool) {
        guard changing == nil else { return }
        changing = pack.key
        Task {
            do {
                try await session.client.setPackEverywhere(roomId: roomId, key: pack.key, on: on)
                await load()
            } catch {
                problem = said(error)
            }
            changing = nil
        }
    }
}
