import PhotosUI
import SwiftUI

/// Of how many pictures it is said why they did not go into a pack.
private let reasons = 3

/// Puts the pictures chosen from the library into a pack, one after the other (`put`), each named
/// after when it was chosen; then `atEnd`, for a pack that is changed as a whole. One that cannot
/// go into a pack does not keep the others out: thrown at the end is how many are in, and why
/// another is not. The library gives no names, so that one says "This picture". As the web's
/// packPictures.ts and Android's PackPictures.kt.
@MainActor
func putPictures(_ items: [PhotosPickerItem], put: (EmojiFile) async throws -> Void, atEnd: () async throws -> Void = {}) async throws {
    var problems: [String] = []
    var added = 0
    for item in items {
        guard let read = await readForPack(item) else {
            problems.append(t("That picture could not be read."))
            continue
        }
        do {
            try await put(EmojiFile(name: (read.name as NSString).deletingPathExtension, bytes: read.bytes))
            added += 1
        } catch {
            problems.append(said(error))
            // Anything else (no connection, no longer allowed) is as wrong for the next.
            guard case ClientError.PictureRefused = error else { break }
        }
    }
    try await atEnd()
    guard let first = problems.first else { return }
    guard items.count > 1 else { throw PickerProblem(first) }
    let count = t("Pictures added: {n} of {all}.", ["n": added, "all": items.count])
    throw PickerProblem(([count] + problems.prefix(reasons) + (problems.count > reasons ? ["…"] : [])).joined(separator: " "))
}
