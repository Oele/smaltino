import Darwin
import Foundation

/// Keep access only while reading. Count every entry we encounter, including
/// unrelated files. A provider error must never turn into a partial preview.
func readEmojiFolder(_ root: URL, limit: Int) throws -> [EmojiFile] {
    try Task.checkCancellation()
    guard root.isFileURL else { throw CocoaError(.fileReadUnsupportedScheme) }
    let access = root.startAccessingSecurityScopedResource()
    defer { if access { root.stopAccessingSecurityScopedResource() } }

    let keys: Set<URLResourceKey> = [.fileResourceTypeKey, .isHiddenKey, .isPackageKey, .isAliasFileKey]
    let info = try root.resourceValues(forKeys: keys)
    guard info.fileResourceType == .directory, info.isPackage != true, info.isHidden != true, info.isAliasFile != true,
          safeEmojiComponent(root.lastPathComponent), let resolved = realpath(root.path, nil) else {
        throw CocoaError(.fileReadNoPermission)
    }
    defer { free(resolved) }
    let base = String(cString: resolved)
    // Files can give us /var while enumeration reports /private/var.
    // Keep the scope on the picked URL and compare only physical paths.
    let folder = URL(fileURLWithPath: base, isDirectory: true)
    let prefix = folder.pathComponents
    var failure: Error?
    guard let entries = FileManager.default.enumerator(
        at: folder, includingPropertiesForKeys: Array(keys), options: [.skipsPackageDescendants],
        errorHandler: { _, error in failure = error; return false }
    ) else { throw CocoaError(.fileReadNoPermission) }

    var remaining = limit
    var files: [EmojiFile] = []
    var count = 0
    for entry in entries {
        try Task.checkCancellation()
        count += 1
        guard count <= 2048 else { throw CocoaError(.fileReadTooLarge) }
        guard let url = entry as? URL, url.isFileURL else { throw CocoaError(.fileReadUnknown) }
        let parts = url.pathComponents
        guard parts.count > prefix.count, parts.starts(with: prefix) else { throw CocoaError(.fileReadNoPermission) }
        let relative = parts.dropFirst(prefix.count)
        let name = relative.joined(separator: "/")
        let values = try url.resourceValues(forKeys: keys)
        guard let type = values.fileResourceType else { throw CocoaError(.fileReadUnknown) }
        guard name.utf8.count <= 1024, relative.allSatisfy(safeEmojiComponent),
              values.isHidden != true, values.isPackage != true, values.isAliasFile != true else {
            // Calling this on a leaf can skip the next directory's children.
            if type == .directory { entries.skipDescendants() }
            continue
        }
        guard type == .regular else { continue }
        let ext = url.pathExtension
        guard ext.utf8.allSatisfy({ $0 < 128 }), ["png", "jpg", "jpeg", "gif", "webp"].contains(ext.lowercased()) else {
            continue
        }
        let bytes = try readEmojiRegularFile(base + "/" + name, limit: remaining)
        remaining -= bytes.count
        files.append(EmojiFile(name: name, bytes: bytes))
    }
    if let failure { throw failure }
    return files.sorted { $0.name.utf8.lexicographicallyPrecedes($1.name.utf8) }
}

private func safeEmojiComponent(_ part: String) -> Bool {
    !part.isEmpty && part.utf8.first != UInt8(ascii: ".") && part != "__MACOSX" &&
        part.rangeOfCharacter(from: CharacterSet(charactersIn: "/\\:\0")) == nil
}

/// The selected root's ancestors may have aliases such as /var. From its
/// physical path, refuse links in *any* component even if an entry changed
/// since enumeration. Check the opened file and bound the stream as well.
func readEmojiRegularFile(_ path: String, limit: Int) throws -> Data {
    let fd = Darwin.open(path, O_RDONLY | O_NOFOLLOW_ANY | O_NONBLOCK | O_CLOEXEC)
    guard fd >= 0 else { throw CocoaError(.fileReadUnknown) }
    let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    defer { try? file.close() }
    var status = stat()
    guard fstat(fd, &status) == 0, status.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG) else {
        throw CocoaError(.fileReadUnknown)
    }
    guard status.st_size <= limit else { throw CocoaError(.fileReadTooLarge) }
    let bytes = try readEmojiBytes(file, limit: limit)
    guard bytes.count == status.st_size else { throw CocoaError(.fileReadCorruptFile) }
    return bytes
}

#if DEBUG && targetEnvironment(simulator)
/// Replace the system picker only. The reader sees an actual tree, removed
/// before preview, including a link to a picture outside the selected folder.
func sampleEmojiFolder(_ fixture: String, limit: Int) throws -> [EmojiFile] {
    let manager = FileManager.default
    let temporary = manager.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? manager.removeItem(at: temporary) }
    let root = temporary.appending(path: "Private folder")
    for path in ["a", "Z/sets", "__MACOSX", ".hidden"] {
        try manager.createDirectory(at: root.appending(path: path), withIntermediateDirectories: true)
    }
    if fixture == "too-large" {
        for path in ["a/one.jpg", "Z/sets/two.gif"] {
            let url = root.appending(path: path)
            try Data().write(to: url)
            let file = try FileHandle(forWritingTo: url)
            defer { try? file.close() }
            try file.truncate(atOffset: 8 * 1024 * 1024 + 1)
        }
        return try readEmojiFolder(root, limit: limit)
    }
    let samples = try JSONDecoder().decode([Data].self, from: Data(fixture.utf8))
    if let first = samples.first, let last = samples.last {
        try last.write(to: root.appending(path: "a/clay.png"))
        try first.write(to: root.appending(path: "Z/sets/clay.PNG"))
        try Data([0]).write(to: root.appending(path: "broken.jpeg"))
        try (first + Data(repeating: 0, count: 1024 * 1024)).write(to: root.appending(path: "large.png"))
        for path in ["pack.json", ".private.png", ".hidden/ignored.jpg", "__MACOSX/copy.gif"] {
            try first.write(to: root.appending(path: path))
        }
        let outside = temporary.appending(path: "outside.png")
        try first.write(to: outside)
        try manager.createSymbolicLink(at: root.appending(path: "link.png"), withDestinationURL: outside)
    }
    return try readEmojiFolder(root, limit: limit)
}
#endif
