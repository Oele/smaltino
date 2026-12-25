import SwiftUI
import UniformTypeIdentifiers

/// Pass the core's ZIP straight to Files. The proposed name never identifies the
/// account or room, even when the pack is named after one of them.
private struct PackArchive: FileDocument {
    static let readableContentTypes: [UTType] = [.zip]
    let bytes: Data

    init(_ bytes: Data) { self.bytes = bytes }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else { throw CocoaError(.fileReadCorruptFile) }
        bytes = data
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: bytes)
    }
}

/// One export at a time for the whole page, independent of which rows are on screen.
/// A nil key is idle. The empty key selects the default room pack or, without a room,
/// the account's own pack.
struct PackExport: ViewModifier {
    let session: Session?
    let roomId: String?
    @Binding var key: String?
    @Environment(Account.self) private var account
    @State private var archive: PackArchive?
    @State private var saving = false
    @State private var failed = false
    @State private var tooLarge: String?

    private var allowed: Bool {
        guard let session, case let .signedIn(current) = account.stage, current === session,
              account.switching == nil, !AppLock.shared.locked, !ParentalControl.shared.locked,
              session.sync != .signedOut, session.sync != .signInAgain else { return false }
        if case .locked = session.account { return false }
        return true
    }

    func body(content: Content) -> some View {
        content
            .task(id: key) {
                guard let selected = key, let session, archive == nil else { return }
                guard allowed else { clear(); return }
                do {
                    let data = try await session.client.exportEmojiZip(roomId: roomId, key: selected)
                    guard !Task.isCancelled, key == selected, allowed else { return }
                    archive = PackArchive(data)
                    saving = true
                } catch {
                    guard !Task.isCancelled, key == selected else { return }
                    key = nil
                    // (Trying again would end the same way: the core says so.)
                    if case let ClientError.PackTooLarge(message) = error { tooLarge = message } else { tooLarge = nil }
                    failed = allowed && !(error is CancellationError)
                }
            }
            .fileExporter(isPresented: $saving, document: archive, contentType: .zip, defaultFilename: "emoji.zip") { result in
                if case let .failure(error) = result, allowed, (error as? CocoaError)?.code != .userCancelled {
                    tooLarge = nil
                    failed = true
                }
            }
            .alert(tooLarge ?? t("Could not save this pack. Try again."), isPresented: $failed) {
                Button(t("OK"), role: .cancel) {}
            }
            // Files also dismisses without a completion when the user cancels.
            .onChange(of: saving) { if !saving { clear() } }
            .onChange(of: allowed) { if !allowed { clear(); failed = false } }
            .onDisappear { if !saving { clear() } }
    }

    private func clear() {
        saving = false
        archive = nil
        key = nil
    }
}

/// The same compact action beside the personal pack in both pickers.
struct SaveOwnPack: View {
    @Binding var key: String?

    var body: some View {
        if !ParentalControl.shared.locked {
            Button {
                if key == nil { key = "" }
            } label: {
                Group {
                    if key == nil {
                        Image(systemName: "square.and.arrow.down")
                    } else {
                        ProgressView()
                    }
                }
                .touchArea()
            }
            .disabled(key != nil)
            .accessibilityLabel(key == nil ? t("Save as ZIP") : t("Preparing ZIP…"))
            .accessibilityIdentifier("own-pack-save")
        }
    }
}

var emojiZipReadError: String {
    t("Could not read the ZIP. Check the format and size (up to 16 MiB).")
}

var emojiPicturesReadError: String {
    t("Could not read the pictures. Check the format and size (up to 16 MiB in total).")
}

var emojiFolderReadError: String {
    t("Could not read the folder. Check access and select up to 16 MiB of pictures.")
}

enum EmojiImportSource: Hashable, Sendable {
    case zip(URL)
    case pictures([URL])
    case folder(URL)
    case paste(EmojiPaste)
    #if DEBUG && targetEnvironment(simulator)
    case samplePictures(String)
    case sampleFolder(String)
    #endif

    var isZip: Bool {
        if case .zip = self { return true }
        return false
    }

    var isFolder: Bool {
        if case .folder = self { return true }
        #if DEBUG && targetEnvironment(simulator)
        if case .sampleFolder = self { return true }
        #endif
        return false
    }

    var title: String {
        if case .paste = self { return t("Paste pictures") }
        if isFolder { return t("Import folder") }
        return isZip ? t("Import ZIP") : t("Import pictures")
    }

    var empty: String {
        if case .paste = self { return t("No usable pictures on the clipboard.") }
        if isFolder { return t("No usable pictures in this folder.") }
        return isZip ? t("No usable pictures in this ZIP.") : t("No usable pictures selected.")
    }

    var readError: String {
        if case .paste = self { return t("Could not paste pictures. Check access and copy up to 16 MiB of pictures.") }
        if isFolder { return emojiFolderReadError }
        return isZip ? emojiZipReadError : emojiPicturesReadError
    }
}

/// Keep the original bytes and order, including skipped files. The core applies
/// the 1 MiB per-picture limit and resolves duplicate names on both calls.
private enum EmojiContents {
    case zip(Data)
    case pictures([EmojiFile])

    static func read(_ source: EmojiImportSource) async throws -> Self {
        var remaining = 16 * 1024 * 1024
        let urls: [URL]
        switch source {
        case .zip(let url):
            return .zip(try readEmojiFile(url, limit: remaining))
        case .paste(let paste):
            return .pictures(try await paste.pictures(limit: remaining))
        case .pictures(let selected):
            urls = selected
        case .folder(let root):
            return .pictures(try readEmojiFolder(root, limit: remaining))
        #if DEBUG && targetEnvironment(simulator)
        case .sampleFolder(let fixture):
            return .pictures(try sampleEmojiFolder(fixture, limit: remaining))
        case .samplePictures(let fixture):
            // Same basename in different folders. Remove the originals before preview.
            let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
            defer { try? FileManager.default.removeItem(at: folder) }
            let samples = try JSONDecoder().decode([Data].self, from: Data(fixture.utf8))
            let picks = try samples.enumerated().map { index, bytes in
                let directory = folder.appending(path: String(index))
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
                let url = directory.appending(path: "clay.png")
                try bytes.write(to: url)
                return url
            }
            return try await read(.pictures(picks))
        #endif
        }
        guard (1...2048).contains(urls.count) else { throw CocoaError(.fileReadTooLarge) }
        var files: [EmojiFile] = []
        for url in urls {
            let bytes = try readEmojiFile(url, limit: remaining)
            remaining -= bytes.count
            files.append(EmojiFile(name: url.lastPathComponent, bytes: bytes))
        }
        return .pictures(files)
    }
}

/// Read no more than one byte past the limit, including from a file provider that
/// doesn't report the size in advance. The preview and the upload use these same bytes.
private func readEmojiFile(_ url: URL, limit: Int) throws -> Data {
    try Task.checkCancellation()
    guard url.isFileURL else { throw CocoaError(.fileReadUnsupportedScheme) }
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    let file = try FileHandle(forReadingFrom: url)
    defer { try? file.close() }
    return try readEmojiBytes(file, limit: limit)
}

func readEmojiBytes(_ file: FileHandle, limit: Int) throws -> Data {
    var bytes = Data()
    while let part = try file.read(upToCount: min(64 * 1024, limit + 1 - bytes.count)), !part.isEmpty {
        try Task.checkCancellation()
        guard part.count <= limit - bytes.count else { throw CocoaError(.fileReadTooLarge) }
        bytes.append(part)
    }
    return bytes
}

/// The room's new emoji from Files or a paste. Until the user confirms, no picture
/// leaves the device. Back discards the preview and returns to adding a single emoji.
struct EmojiZipImport: View {
    let session: Session
    let roomId: String
    let source: EmojiImportSource
    let finished: () -> Void

    @State private var name = ""
    @State private var contents: EmojiContents?
    @State private var preview: EmojiZipPreview?
    @State private var importing = false
    @State private var problem: String?

    private var warning: String { t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them.") }
    private var tooLong: Bool { name.trimmed.unicodeScalars.count > 80 }
    private var ready: Bool {
        preview?.images.isEmpty == false && !name.trimmed.isEmpty && !tooLong && problem == nil && !importing
    }

    var body: some View {
        Form {
            if let problem {
                Section { ErrorText(problem, id: "emoji-zip-problem") }
                    .raised()
            } else if importing {
                Section { LoadingInline(words: t("Importing emoji…"), inset: false) }
                    .raised()
            } else if let preview {
                Section {
                    TextField(t("Pack name"), text: $name, prompt: .quiet(t("Pack name")))
                        .autocorrectionDisabled()
                        .accessibilityLabel(t("Pack name"))
                        .accessibilityIdentifier("emoji-zip-name")
                    if tooLong {
                        ErrorText(t("Use up to 80 characters."), kind: .field)
                    }
                    Text(t("Ready to import {count} emoji. Skipped {skipped}.",
                           ["count": preview.images.count, "skipped": preview.skipped]))
                        .accessibilityIdentifier("emoji-zip-count")
                } header: {
                    SettingsHeader(t("Pack name"), id: "emoji-zip-name-head")
                } footer: {
                    Text(warning)
                        .formNote().lineLimit(nil).fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("emoji-zip-warning")
                }
                .raised()
                Section {
                    ForEach(preview.images, id: \.name) { image in
                        EmojiZipRow(image: image)
                    }
                } header: {
                    SettingsHeader(t("Emoji preview"), id: "emoji-zip-preview-head")
                }
                .raised()
            } else {
                Section { LoadingInline(words: source.isZip ? t("Reading ZIP…") : t("Reading pictures…"), inset: false) }
                    .raised()
            }
        }
        .surfaces()
        .navigationTitle(source.title)
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(importing)
        .interactiveDismissDisabled(importing)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(t("Import")) { if ready { importing = true } }
                    .disabled(!ready)
                    .onGlass()
                    .accessibilityHint(warning)
                    .accessibilityIdentifier("emoji-zip-import")
            }
        }
        .task {
            guard preview == nil, problem == nil else { return }
            do {
                let reader = Task.detached(priority: .userInitiated) { [source] in try await EmojiContents.read(source) }
                let data = try await withTaskCancellationHandler { try await reader.value } onCancel: { reader.cancel() }
                try Task.checkCancellation()
                let read: EmojiZipPreview
                switch data {
                case .zip(let bytes):
                    read = try await session.client.previewEmojiZip(roomId: roomId, bytes: bytes)
                case .pictures(let files):
                    guard !files.isEmpty else { problem = source.empty; return }
                    read = try await session.client.previewEmojiFiles(roomId: roomId, files: files)
                }
                guard !Task.isCancelled else { return }
                guard !read.images.isEmpty else {
                    problem = source.empty
                    return
                }
                contents = data
                if case .zip(let url) = source {
                    name = url.deletingPathExtension().lastPathComponent.trimmed
                } else {
                    name = t("Emoji")
                }
                preview = read
            } catch {
                if !Task.isCancelled { problem = source.readError }
            }
        }
        .task(id: importing) {
            guard importing, let preview, let contents, !Task.isCancelled else { return }
            do {
                let names = preview.images.map(\.name)
                switch contents {
                case .zip(let bytes):
                    _ = try await session.client.importEmojiZip(roomId: roomId, packName: name.trimmed,
                                                                bytes: bytes, names: names)
                case .pictures(let files):
                    _ = try await session.client.importEmojiFiles(roomId: roomId, packName: name.trimmed,
                                                                  files: files, names: names)
                }
                if !Task.isCancelled { finished() }
            } catch {
                guard !Task.isCancelled else { return }
                // A part may already be in the room. Don't offer another tap to upload it again.
                problem = t("Could not finish importing. Check the room’s emoji before trying again.")
                importing = false
            }
        }
    }
}

/// Decode just the thumbnail, and only as a row comes into view.
private struct EmojiZipRow: View {
    let image: EmojiZipImage
    @State private var picture: UIImage?

    var body: some View {
        HStack(spacing: Space.m) {
            Group {
                if let picture {
                    Image(uiImage: picture).resizable().scaledToFit()
                } else {
                    Image(systemName: "photo")
                }
            }
            .frame(width: 40, height: 40)
            .accessibilityHidden(true)
            Text(":\(image.name):")
        }
        .task {
            let encoded = image.base64
            picture = await Task.detached {
                Data(base64Encoded: encoded).flatMap { smallPicture($0, atMost: 120) }
            }.value
        }
    }
}
