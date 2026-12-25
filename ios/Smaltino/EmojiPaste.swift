import Darwin
import Foundation
import UniformTypeIdentifiers

/// A new navigation identity for every paste. Keep the system's providers on
/// the main actor and ask for one representation per picture, in paste order.
@MainActor final class EmojiPaste: Hashable {
    static let types: [UTType] = [.png, .gif, .jpeg, .webP]

    private let providers: [NSItemProvider]
    private var pending: Progress?

    init(_ providers: [NSItemProvider]) { self.providers = providers }

    nonisolated static func == (lhs: EmojiPaste, rhs: EmojiPaste) -> Bool { lhs === rhs }
    nonisolated func hash(into hasher: inout Hasher) { hasher.combine(ObjectIdentifier(self)) }

    func pictures(limit: Int) async throws -> [EmojiFile] {
        guard providers.count <= 2048 else { throw CocoaError(.fileReadTooLarge) }
        var remaining = limit
        var pictures: [EmojiFile] = []
        for provider in providers {
            try Task.checkCancellation()
            // Never request a link, HTML, text, or a conversion through UIImage.
            let kinds = provider.registeredTypeIdentifiers.compactMap { UTType($0) }.filter { Self.types.contains($0) }
            guard let kind = kinds.first(where: { $0 == .gif }) ?? kinds.first else { continue }
            let name = Self.filename(provider.suggestedName, type: kind)
            let bytes = try await read(provider, kind, limit: remaining)
            try Task.checkCancellation()
            remaining -= bytes.count
            pictures.append(EmojiFile(name: name, bytes: bytes))
        }
        return pictures
    }

    /// The provider's temporary filename can contain private or random identifiers.
    /// Use only a suggested picture basename whose stem can make a shortcode.
    private static func filename(_ suggested: String?, type: UTType) -> String {
        let fallback = "emoji." + (type.preferredFilenameExtension ?? "png")
        guard let suggested, suggested.utf8.count <= 255,
              let name = suggested.split(omittingEmptySubsequences: false, whereSeparator: { $0 == "/" || $0 == "\\" }).last,
              name.first != ".", let dot = name.lastIndex(of: "."),
              ["png", "jpg", "jpeg", "gif", "webp"].contains(name[name.index(after: dot)...].lowercased()),
              !name.contains(":"), !name.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains) else {
            return fallback
        }
        let stem = name[..<dot]
        guard stem.unicodeScalars.count <= 100,
              stem.contains(where: { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }) else {
            return fallback
        }
        return String(name)
    }

    private func read(_ provider: NSItemProvider, _ kind: UTType, limit: Int) async throws -> Data {
        defer { pending = nil }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { done in
                pending = provider.loadFileRepresentation(forTypeIdentifier: kind.identifier) { url, error in
                    // The URL expires on return. Read this regular file here, bounded
                    // by the remaining budget, before asking for the next picture.
                    guard error == nil, let url, url.isFileURL, (url.host ?? "").isEmpty || url.host == "localhost" else {
                        done.resume(throwing: CocoaError(.fileReadUnknown))
                        return
                    }
                    do {
                        // Foundation can shorten /private/var to /var, a link.
                        // Resolve the parent physically, never the offered file.
                        guard let parent = realpath(url.deletingLastPathComponent().path, nil) else {
                            throw CocoaError(.fileReadNoPermission)
                        }
                        defer { free(parent) }
                        let path = String(cString: parent) + "/" + url.lastPathComponent
                        done.resume(returning: try readEmojiRegularFile(path, limit: limit))
                    } catch {
                        done.resume(throwing: error)
                    }
                }
            }
        } onCancel: {
            Task { @MainActor in self.pending?.cancel() }
        }
    }

    #if DEBUG && targetEnvironment(simulator)
    /// Substitute the system paste action only. Exercise the real asynchronous
    /// provider path, including a failed item after a successful one.
    static func sample(_ fixture: String, step: Int) -> EmojiPaste {
        let samples = try? JSONDecoder().decode([[Data]].self, from: Data(fixture.utf8))
        let words = NSItemProvider(item: "ignored" as NSString, typeIdentifier: UTType.plainText.identifier)
        guard let samples, samples.indices.contains(step) else { return EmojiPaste([words]) }
        var providers = [words]
        for (index, bytes) in samples[step].enumerated() {
            let item = NSItemProvider()
            item.suggestedName = index == 2 ? "🍵.png" : "clay.png"
            item.registerDataRepresentation(forTypeIdentifier: UTType.png.identifier, visibility: .all) { offer in
                if bytes.isEmpty { offer(nil, CocoaError(.fileReadNoPermission)) }
                else { offer(bytes, nil) }
                return nil
            }
            providers.append(item)
        }
        return EmojiPaste(providers)
    }
    #endif
}
