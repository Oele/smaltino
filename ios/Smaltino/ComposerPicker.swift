import PhotosUI
import SwiftUI

// One picker for all that goes into a message besides words: emoji, GIFs and stickers, each
// on a tab of its own. It stands under the box, where the keyboard would be, as on Android
// (ui/Stickers.kt, `Picker`) and as WhatsApp has it: what is being written stays in sight,
// and an emoji goes into it with each touch.

/// What the picker holds, each on a tab of its own.
enum PickerTab: String {
    case emoji = "Emoji"
    case gifs = "GIFs"
    case stickers = "Stickers"

    fileprivate static let key = "picker-tab"
}

struct ComposerPicker: View {
    let session: Session
    let roomId: String
    /// Where words only can go, as in a correction: no GIFs and no stickers.
    let onlyEmoji: Bool
    /// An emoji was picked: it goes into what is being written, and the picker stays.
    let emoji: (String) -> Void
    /// What stands before the cursor in it goes, a character at a time.
    let erase: () -> Void
    /// A sticker or a GIF was chosen: the caller's to lay ready, and to put the picker away.
    let sticker: (PackImage) -> Void
    let gif: (Picked) -> Void
    /// Told while one of its searches (emoji, GIFs) has the keyboard.
    var searching: (Bool) -> Void = { _ in }
    /// The conversation it stands in, which its height is measured against (PickerSize.swift).
    var room: PickerRoom?
    let messagePadding: CGFloat

    @State private var tab = PickerTab(rawValue: UserDefaults.standard.string(forKey: PickerTab.key) ?? "") ?? .emoji
    /// How tall it stands: at one of its three heights, which is kept, or where its handle is
    /// being dragged to; as tall as the keyboard was, and at least nearly half the window.
    @State private var stop = PickerStop.kept
    @State private var dragged: CGFloat?
    /// Where it stands in the window, once laid out.
    @State private var placed: CGRect = .zero
    /// Whether the messages stood at their end as its height began to change: they are kept
    /// there while it changes, and for a moment after it was let go of or stepped
    /// (`TellsThePickerTheEnd`, PickerSize.swift).
    @State private var keepsEnd = false
    @State private var keeping: Task<Void, Never>?

    /// One tab for each thing it holds, emoji first; GIFs only where this build may ask Giphy.
    private var tabs: [PickerTab] {
        if onlyEmoji { return [] }
        return GifSearch.key.isEmpty ? [.emoji, .stickers] : [.emoji, .gifs, .stickers]
    }

    /// The tab that is shown: the one used last, if that one is on offer here.
    private var shown: PickerTab { tabs.contains(tab) ? tab : .emoji }

    var body: some View {
        let stops = (room ?? PickerRoom()).stops(picker: placed, messagePadding: messagePadding)
        let height = min(max(dragged ?? stops[stop], 0), stops.high)
        VStack(spacing: 0) {
            Divider()
            PickerHandle(stops: stops, height: height, stop: $stop, dragged: $dragged) { dragging in
                keeping?.cancel()
                keepsEnd = room?.atEnd ?? false
                if !dragging { keepEndAWhile() }
            }
            if !tabs.isEmpty {
                HStack(spacing: 0) {
                    ForEach(tabs, id: \.self) { one in
                        Button {
                            tab = one
                            UserDefaults.standard.set(one.rawValue, forKey: PickerTab.key)
                        } label: {
                            VStack(spacing: Space.xs) {
                                sign(one).frame(height: 24)
                                Rectangle().fill(shown == one ? Theme.primary : .clear).frame(height: 2)
                            }
                            .frame(maxWidth: .infinity)
                            .touchArea()
                        }
                        .buttonStyle(.pressed)
                        .foregroundStyle(shown == one ? Theme.primary : InChat.onSurfaceVariant)
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(t(one.rawValue))
                        .accessibilityAddTraits(shown == one ? [.isButton, .isSelected] : .isButton)
                        .accessibilityIdentifier("tab-\(one.rawValue)")
                    }
                }
                .padding(.top, Space.s)
            }
            Group {
                switch shown {
                case .emoji:
                    EmojiBody(home: EmojiHome(session: session, roomId: roomId), pick: emoji,
                              pickOwn: { emoji(":\($0.name):") }, erase: erase, searching: searching)
                case .gifs:
                    GifBody(session: session, pick: gif, searching: searching)
                case .stickers:
                    StickerBody(session: session, roomId: roomId, pick: sticker)
                }
            }
            .padding(.horizontal, Space.m)
            .padding(.top, Space.s)
            .frame(maxHeight: .infinity, alignment: .top)
        }
        .frame(height: height)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { placed = $0 }
        // Messages that stood at their end stay there as it grows or shrinks.
        .onChange(of: height) { if keepsEnd { room?.toEnd() } }
        // Let go of: kept there as it goes on to the height it comes to rest at, then no longer.
        .onChange(of: dragged == nil) { _, resting in if resting { keepEndAWhile() } }
        // On the bar of the box where dark; pure black where black was chosen, out to the
        // foot of the screen.
        .surfaces()
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Emoji, GIFs and stickers"))
        .accessibilityIdentifier("picker")
    }

    /// Keeps the messages at their end for as long as the picker takes to come to rest at a
    /// height (`Motion.standard()`'s), and a little more; then no longer, so that a later
    /// change of its height (the way up to what is new gone) leaves where the reader is alone.
    private func keepEndAWhile() {
        keeping?.cancel()
        keeping = Task {
            try? await Task.sleep(for: .seconds(Motion.medium + 0.5))
            if !Task.isCancelled { keepsEnd = false }
        }
    }

    /// A drawing of what a tab holds; named for who cannot see it.
    @ViewBuilder private func sign(_ tab: PickerTab) -> some View {
        // (Drawings, not words: kept outside the type roles; the "GIF" mark is drawn as they are.)
        switch tab {
        case .emoji: Image(systemName: "face.smiling").font(.system(size: 20))
        // (The "GIF" mark kept as written: a word in a box, drawn as an icon is.)
        case .gifs: Text("GIF").font(.system(size: 13, weight: .heavy)).padding(.horizontal, 5).padding(.vertical, Space.xxs)
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(lineWidth: 1.5))
        case .stickers: Image(systemName: "seal").font(.system(size: 20))
        }
    }
}

/// Something that went wrong in the picker, in words of its own.
struct PickerProblem: LocalizedError {
    let errorDescription: String?
    init(_ said: String) { errorDescription = said }
}

extension ImagePack {
    /// Whether pictures can be added to it, and taken out of it, in this room's picker.
    func editable(in room: String) -> Bool { mayChange && (roomId == room || roomId == nil) }
}

/// A picture asked about, to take it out of its pack.
struct StickerLeaving {
    let pack: ImagePack
    let image: PackImage
}

/// How many stickers stand side by side.
private let stickerColumns = 4

/// The stickers that can be sent here: the packs of this room and those the user has with
/// them everywhere. A touch on one lays it ready. Who may change the room adds pictures to
/// its pack, and takes one out after a long press on it; anyone has a pack of a room with
/// them in every room, or not; and a pack of one's own, kept with the account.
struct StickerBody: View {
    let session: Session
    let roomId: String
    let pick: (PackImage) -> Void

    @State private var packs: [ImagePack]?
    @State private var problem: String?
    @State private var busy = false
    @State private var leaving: StickerLeaving?
    @State private var fromSignal = false
    @State private var savingPack: String?
    /// The pack that pictures are being chosen for.
    @State private var addingTo: ImagePack?
    @State private var choosing = false
    @State private var chosen: [PhotosPickerItem] = []
    /// How far the stickers that come with the app are, while they are put in.
    @State private var bundling: String?

    /// Whether pictures can be added to this pack, and taken out of it, from here.
    private func canAdd(to pack: ImagePack) -> Bool { pack.editable(in: roomId) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.s) {
                if let problem {
                    ErrorText(problem, id: "sticker-problem")
                }
                if let packs {
                    // Once, before the packs that pictures can be added to: what is chosen goes up at once.
                    if packs.contains(where: canAdd) {
                        Text(packPictureNotice)
                            .font(.bodySmall)
                            .foregroundStyle(InChat.onSurfaceVariant)
                            .fixedSize(horizontal: false, vertical: true)
                            .accessibilityIdentifier("sticker-pack-notice")
                    }
                    Button { fromSignal = true } label: { Text(t("Stickers from Signal")).touchArea() }
                        .font(.bodySmall)
                        .disabled(busy)
                        .accessibilityIdentifier("stickers-from-signal")
                    if packs.isEmpty {
                        EmptyState(text: t("There are no stickers here yet, and this room is not yours to add any to. Make a room of your own (the + under the list, then New room): there this button offers “+ Add”, and “Use in every room” takes what you add along to all your rooms."), inset: false)
                    }
                    ForEach(Array(packs.enumerated()), id: \.offset) { _, pack in shelf(pack) }
                } else if problem == nil {
                    LoadingInline(words: t("Fetching the stickers…"), inset: false)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .task {
            do { packs = try await session.client.imagePacks(roomId: roomId) } catch { problem = said(error) }
        }
        .photosPicker(isPresented: $choosing, selection: $chosen, maxSelectionCount: 10, matching: .images)
        .modifier(PackExport(session: session, roomId: nil, key: $savingPack))
        .sheet(isPresented: $fromSignal, onDismiss: { change {} }) {
            AddSignalStickers(session: session, roomId: roomId).id(roomId).id(ObjectIdentifier(session))
        }
        .onChange(of: chosen) {
            let items = chosen
            guard !items.isEmpty, let pack = addingTo else { return }
            chosen = []
            add(items, to: pack)
        }
        .alert(t("Take this sticker out of the pack?"), isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } })) {
            Button(t("Take out"), role: .destructive) {
                guard let asked = leaving else { return }
                change {
                    if asked.pack.roomId != nil {
                        try await session.client.removeFromPack(roomId: roomId, key: asked.pack.key, name: asked.image.name)
                    } else {
                        try await session.client.removeFromOwnPack(name: asked.image.name)
                    }
                }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Where it was sent before, it stays."))
        }
    }

    /// One pack: its name, what can be done with all of it, and its pictures.
    @ViewBuilder private func shelf(_ pack: ImagePack) -> some View {
        let here = canAdd(to: pack)
        HStack {
            Text(pack.name)
                .font(.titleSmall)
                .foregroundStyle(InChat.onSurfaceVariant)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityAddTraits(.isHeader)
            if pack.roomId == nil, !pack.images.contains(where: { $0.name.hasPrefix("openmoji_") }) {
                // (Words a line high, touched over `Touch.least`.)
                Button(action: addBundled) {
                    Text(bundling.map { t("Adding {bundling}…", ["bundling": $0]) } ?? t("Add the OpenMoji stickers")).touchArea()
                }
                .font(.bodySmall)
                .disabled(busy || savingPack != nil)
                .accessibilityHint(packPictureNotice)
                .accessibilityIdentifier("add-openmoji")
            }
            if pack.roomId == nil, !pack.images.isEmpty {
                SaveOwnPack(key: $savingPack).disabled(busy)
            }
            if let room = pack.roomId, !pack.images.isEmpty {
                // (Taken along: a tick drawn before the words, as on Android and the web.)
                Button {
                    change { try await session.client.setPackEverywhere(roomId: room, key: pack.key, on: !pack.everywhere) }
                } label: {
                    Group {
                        if pack.everywhere {
                            Label(t("In every room"), systemImage: "checkmark")
                        } else {
                            Text(t("Use in every room"))
                        }
                    }
                    .touchArea()
                }
                .font(.bodySmall)
                .disabled(busy)
                .accessibilityIdentifier("pack-everywhere")
            }
        }
        if let origin = packOrigin(pack) { PackOrigin(words: origin, colour: InChat.onSurfaceVariant) }
        // In columns that share the whole width, each picture as large as its place.
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Space.xs), count: stickerColumns), spacing: Space.xs) {
            ForEach(pack.images, id: \.name) { image in
                Button { pick(image) } label: {
                    Color.clear.aspectRatio(1, contentMode: .fit)
                        .overlay { PackPicture(session: session, image: image).padding(Space.xs) }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.pressed)
                .contextMenu {
                    if here {
                        Button(role: .destructive) { leaving = StickerLeaving(pack: pack, image: image) } label: {
                            Label(t("Take out of the pack"), systemImage: "trash")
                        }
                        .accessibilityIdentifier("sticker-take-out")
                    }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(image.body)
                .accessibilityHint(t("Send sticker"))
                .accessibilityAddTraits(.isButton)
                .accessibilityIdentifier("sticker")
            }
            if here {
                Button {
                    addingTo = pack
                    choosing = true
                } label: {
                    Color.clear.aspectRatio(1, contentMode: .fit)
                        .overlay {
                            // A plus drawn over the word, as on Android and the web: no glyph.
                            VStack(spacing: Space.xs) {
                                if busy {
                                    ProgressView()
                                } else {
                                    // (A drawing, not words: kept outside the type roles.)
                                    Image(systemName: "plus").font(.body).accessibilityHidden(true)
                                    Text(t("Add")).font(.bodySmall).lineLimit(1).minimumScaleFactor(0.7)
                                }
                            }
                            .foregroundStyle(InChat.onSurfaceVariant)
                        }
                        .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(InChat.outlineVariant, lineWidth: 1))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.pressed)
                .disabled(busy)
                .accessibilityHint(packPictureNotice)
                .accessibilityIdentifier("sticker-add")
            }
        }
        if let owed = pack.attribution {
            Text(owed).font(.labelSmall).foregroundStyle(InChat.onSurfaceVariant)
        }
    }

    /// One thing at a time, and the packs are read again after each change.
    private func change(_ what: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await what()
                packs = try await session.client.imagePacks(roomId: roomId)
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }

    /// Puts pictures from the library into a pack: a room's, or one's own.
    private func add(_ items: [PhotosPickerItem], to pack: ImagePack) {
        change {
            var own: [PackImage] = []
            var taken = Set(pack.images.map(\.name))
            for item in items {
                guard let read = await readPicked(item)?.attachment else { throw PickerProblem(t("That picture could not be read.")) }
                guard read.mime.hasPrefix("image/") else { throw PickerProblem(t("{name} is not a picture.", ["name": read.filename])) }
                // Named after the file, without what follows its last dot; the library names
                // two photos chosen in one second alike, and a pack has each name once.
                let stem = (read.filename as NSString).deletingPathExtension
                var name = stem.isEmpty ? read.filename : stem
                var number = 2
                while taken.contains(name) {
                    name = "\(stem)_\(number)"
                    number += 1
                }
                taken.insert(name)
                if pack.roomId != nil {
                    _ = try await session.client.addToPack(roomId: roomId, key: pack.key, name: name, mime: read.mime, bytes: read.bytes,
                                                           width: read.width, height: read.height, usage: .both)
                } else {
                    // One's own pack is changed as a whole: the pictures first, then all at once.
                    let url = try await session.client.uploadForPack(mime: read.mime, bytes: read.bytes)
                    own.append(PackImage(name: name, url: url, body: name, mime: read.mime, width: read.width, height: read.height,
                                         size: UInt64(read.bytes.count)))
                }
            }
            if !own.isEmpty { try await session.client.putInOwnPack(images: own, attribution: nil, usage: .both) }
        }
    }

    /// The stickers that come with the app (OpenMoji, the ones the web and Android carry),
    /// put into one's own pack: read from what the app carries, and uploaded once.
    private func addBundled() {
        change {
            defer { bundling = nil }
            guard let folder = Bundle.main.url(forResource: "openmoji", withExtension: nil),
                  let index = try? Data(contentsOf: folder.appending(path: "index.json")),
                  let listed = try? JSONSerialization.jsonObject(with: index) as? [String: Any],
                  let all = listed["images"] as? [[String: Any]] else {
                throw PickerProblem(t("A file could not be read."))
            }
            let size = (listed["size"] as? Int).map { UInt32($0) }
            var images: [PackImage] = []
            for (n, image) in all.enumerated() {
                guard let file = image["file"] as? String, let name = image["name"] as? String,
                      let bytes = try? Data(contentsOf: folder.appending(path: file)) else { continue }
                bundling = "\(n + 1) of \(all.count)"
                let url = try await session.client.uploadForPack(mime: "image/png", bytes: bytes)
                images.append(PackImage(name: name, url: url, body: image["body"] as? String ?? name, mime: "image/png",
                                        width: size, height: size, size: UInt64(bytes.count)))
            }
            try await session.client.putInOwnPack(images: images, attribution: listed["attribution"] as? String, usage: .both)
        }
    }
}
