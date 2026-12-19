import SwiftUI

var emojiZipReadError: String {
    t("Could not read the ZIP. Check the format and size (up to 16 MiB).")
}

/// Read no more than one byte past the limit, including from a file provider that
/// doesn't report the size in advance. The preview and the upload use these same bytes.
private func readEmojiZip(_ url: URL) async throws -> Data {
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    let file = try FileHandle(forReadingFrom: url)
    defer { try? file.close() }
    let limit = 16 * 1024 * 1024
    var bytes = Data()
    while let part = try file.read(upToCount: limit + 1 - bytes.count), !part.isEmpty {
        try Task.checkCancellation()
        bytes.append(part)
        guard bytes.count <= limit else { throw CocoaError(.fileReadTooLarge) }
    }
    return bytes
}

/// The room's new emoji from a ZIP of pictures. Until the user confirms, no picture
/// leaves the device. Back discards the preview and returns to adding a single emoji.
struct EmojiZipImport: View {
    let session: Session
    let roomId: String
    let url: URL
    let finished: () -> Void

    @State private var name = ""
    @State private var bytes = Data()
    @State private var preview: EmojiZipPreview?
    @State private var importing = false
    @State private var problem: String?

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
                    Text(t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them."))
                        .formNote().accessibilityIdentifier("emoji-zip-warning")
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
                Section { LoadingInline(words: t("Reading ZIP…"), inset: false) }
                    .raised()
            }
        }
        .surfaces()
        .navigationTitle(t("Import ZIP"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(importing)
        .interactiveDismissDisabled(importing)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(t("Import")) { if ready { importing = true } }
                    .disabled(!ready)
                    .onGlass()
                    .accessibilityIdentifier("emoji-zip-import")
            }
        }
        .task {
            guard preview == nil, problem == nil else { return }
            do {
                let data = try await readEmojiZip(url)
                try Task.checkCancellation()
                let read = try await session.client.previewEmojiZip(roomId: roomId, bytes: data)
                guard !Task.isCancelled else { return }
                guard !read.images.isEmpty else {
                    problem = t("No usable pictures in this ZIP.")
                    return
                }
                bytes = data
                name = url.deletingPathExtension().lastPathComponent.trimmed
                preview = read
            } catch {
                if !Task.isCancelled { problem = emojiZipReadError }
            }
        }
        .task(id: importing) {
            guard importing, let preview, !Task.isCancelled else { return }
            do {
                _ = try await session.client.importEmojiZip(roomId: roomId, packName: name.trimmed, bytes: bytes,
                                                            names: preview.images.map(\.name))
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
