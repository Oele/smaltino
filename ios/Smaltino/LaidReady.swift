import CryptoKit
import Foundation
import UIKit

/// What was laid ready above the box of a conversation and not sent: files and stickers,
/// there again when one comes back to the conversation, in the same order, and also after a
/// new start of the app. As on Android (`LaidReadyKept`) and the web (drafts.ts).
///
/// Each file's bytes, and those of its small version, are kept in Application Support, in a
/// folder for its conversation (drafts/<hash of the conversation>/<the file's id>): the bytes
/// read when it was chosen, not the address it was chosen by, which iOS lends only for a
/// while. What lies ready in each conversation, in order, with all else a file and a sticker
/// carry, is in drafts/index.json. Written as it changes, on a queue of its own, one thing
/// after the other; read back the first time a conversation is opened in a run of the app.
/// Not in the device's backups: it is a draft.
///
/// At most `cap` of files is kept, the newest first: what does not fit lies ready for as
/// long as the app runs, as everything did before. Sent, taken out, or in a room that was
/// left, a thing is no longer kept; once no account is left, none of it is.
@MainActor
enum LaidReady {
    /// How much of the files laid ready is kept, in all. A homeserver takes a file of up to
    /// 50 or 100 MB (Synapse's default is 50 MB): this holds several of the largest a server
    /// takes, across all conversations, and is a small part of a device's storage. As on
    /// Android and the web.
    static let cap: Int64 = 500 * 1024 * 1024

    /// What lies ready, by conversation: what the boxes show.
    private static var all: [String: (files: [Picked], stickers: [PackImage])] = [:]
    /// When each file that lies ready was laid ready, and its size: the newest are kept
    /// within the cap.
    private static var laid: [UUID: (at: Date, size: Int64)] = [:]
    /// What the device keeps, by conversation; read once a run, when first wanted.
    private static var kept: [String: KeptList]?
    /// The conversations whose kept things are taken up into what lies ready: of those, what
    /// lies ready says what is to be kept. Of the others, what was kept stays as it is.
    private static var takenUp: Set<String> = []
    /// Raised when all is forgotten: what was being read before that is let go of.
    private static var era = 0
    private static let disk = DispatchQueue(label: "laid-ready")
    private static let folder = URL.applicationSupportDirectory.appending(path: "drafts", directoryHint: .isDirectory)
    private static let index = folder.appending(path: "index.json")

    fileprivate struct KeptThumbnail: Codable {
        var mime: String
        var width: UInt32
        var height: UInt32
    }

    fileprivate struct KeptFile: Codable {
        var id: String
        var laid: Date
        var size: Int64
        var filename: String
        var mime: String
        var width: UInt32?
        var height: UInt32?
        var duration: UInt64?
        var caption: String?
        var voice: [Float]?
        var thumbnail: KeptThumbnail?
        /// Whether the sound as iOS recorded it is kept too (`Picked.recorded`).
        var recorded: Bool?
    }

    fileprivate struct KeptSticker: Codable {
        var name: String
        var url: String
        var body: String
        var mime: String?
        var width: UInt32?
        var height: UInt32?
        var size: UInt64?
    }

    fileprivate struct KeptList: Codable {
        var files: [KeptFile]
        var stickers: [KeptSticker]
    }

    private static func key(_ roomId: String, _ userId: String) -> String { "\(userId) \(roomId)" }

    /// What lies ready in a conversation, as far as this run of the app knows it yet: what
    /// was kept from an earlier one comes with `restored`.
    static func of(_ roomId: String, for userId: String) -> (files: [Picked], stickers: [PackImage]) {
        all[key(roomId, userId)] ?? ([], [])
    }

    static func keep(_ files: [Picked], _ stickers: [PackImage], in roomId: String, for userId: String) {
        all[key(roomId, userId)] = files.isEmpty && stickers.isEmpty ? nil : (files, stickers)
        for file in files where laid[file.id] == nil {
            laid[file.id] = (.now, size(of: file))
        }
        bringInLine()
    }

    /// What was kept of a conversation from an earlier run of the app, read back: to come
    /// before whatever was laid ready there since. Nothing after the first time in a run.
    static func restored(_ roomId: String, for userId: String) async -> (files: [Picked], stickers: [PackImage]) {
        let conversation = key(roomId, userId)
        guard !takenUp.contains(conversation) else { return ([], []) }
        let list = listed()[conversation]
        let began = era
        let dir = place(of: conversation)
        // (On the queue that writes: after whatever is being written now.)
        let files: [Picked] = await withCheckedContinuation { done in
            disk.async { done.resume(returning: list.map { readBack($0.files, from: dir) } ?? []) }
        }
        guard era == began, !takenUp.contains(conversation) else { return ([], []) }
        takenUp.insert(conversation)
        for file in files {
            if let one = list?.files.first(where: { $0.id == file.id.uuidString }) { laid[file.id] = (one.laid, one.size) }
        }
        let stickers = list?.stickers.map {
            PackImage(name: $0.name, url: $0.url, body: $0.body, mime: $0.mime, width: $0.width, height: $0.height, size: $0.size)
        } ?? []
        let now = all[conversation] ?? ([], [])
        let both = (files: files + now.files.filter { one in !files.contains { $0.id == one.id } }, stickers: stickers + now.stickers)
        all[conversation] = both.files.isEmpty && both.stickers.isEmpty ? nil : both
        // (What was laid ready before this is written now; what could not be read back is
        // taken out of the list.)
        bringInLine()
        return (files, stickers)
    }

    /// Forgets what lies ready in a room and in its threads: the room was left.
    static func left(_ roomId: String, for userId: String) {
        let room = key(roomId, userId)
        for conversation in Set(all.keys).union(listed().keys) where conversation == room || conversation.hasPrefix("\(room) ") {
            all[conversation] = nil
            takenUp.insert(conversation)
        }
        bringInLine()
    }

    /// Forgets all that lies ready: nobody is signed in any more.
    static func forget() {
        era += 1
        all = [:]
        laid = [:]
        takenUp = []
        kept = [:]
        let folder = folder
        disk.async { try? FileManager.default.removeItem(at: folder) }
    }

    private static func size(of file: Picked) -> Int64 {
        Int64(file.attachment.bytes.count + (file.attachment.thumbnail?.bytes.count ?? 0) + (file.recorded?.count ?? 0))
    }

    /// The folder of a conversation's files.
    private static func place(of conversation: String) -> URL {
        let hash = SHA256.hash(data: Data(conversation.utf8)).map { String(format: "%02x", $0) }.joined()
        return folder.appending(path: String(hash.prefix(32)), directoryHint: .isDirectory)
    }

    /// What the device keeps, read once a run. The first time, whatever is in the folder that
    /// no list knows of is cleared away: a file written just before the app was stopped, and
    /// not yet in its list.
    private static func listed() -> [String: KeptList] {
        if let kept { return kept }
        let read = (try? Data(contentsOf: index)).flatMap { try? JSONDecoder().decode([String: KeptList].self, from: $0) } ?? [:]
        kept = read
        let known = Dictionary(read.map { (place(of: $0.key).lastPathComponent, Set($0.value.files.map(\.id))) }) { one, _ in one }
        let folder = folder
        disk.async {
            let manager = FileManager.default
            for dir in (try? manager.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
            where dir.lastPathComponent != "index.json" {
                guard let ids = known[dir.lastPathComponent] else {
                    try? manager.removeItem(at: dir)
                    continue
                }
                for file in (try? manager.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
                where !ids.contains(file.deletingPathExtension().lastPathComponent) {
                    try? manager.removeItem(at: file)
                }
            }
        }
        return read
    }

    /// Writes what is to be kept, and takes out what is not, in each conversation where that
    /// changed. Files the newest first, as long as they fit; one too large for what room is
    /// left is passed over for older, smaller ones. Stickers are kept as they are: only their
    /// address and words.
    private static func bringInLine() {
        var lists = listed()
        // What is to be kept of each conversation: as it lies ready, where that is known in
        // this run; else as it was kept.
        var known: [String: (files: [Picked], stickers: [PackImage])] = [:]
        for conversation in Set(all.keys).union(lists.keys) where takenUp.contains(conversation) || lists[conversation] == nil {
            known[conversation] = all[conversation] ?? ([], [])
        }
        let lying = Set(all.values.flatMap { $0.files.map(\.id) })
        laid = laid.filter { lying.contains($0.key) }
        var sizes: [(id: String, at: Date, size: Int64)] = []
        for (conversation, list) in lists where known[conversation] == nil {
            sizes += list.files.map { ($0.id, $0.laid, $0.size) }
        }
        for both in known.values {
            sizes += both.files.compactMap { file in laid[file.id].map { (file.id.uuidString, $0.at, $0.size) } }
        }
        var room = cap
        var fits: Set<String> = []
        for one in sizes.sorted(by: { $0.at > $1.at }) where one.size <= room {
            room -= one.size
            fits.insert(one.id)
        }

        var toWrite: [(dir: URL, id: String, bytes: Data, thumbnail: Data?, recorded: Data?)] = []
        var toTakeOut: [(dir: URL, id: String)] = []
        var toEmpty: [URL] = []
        var changed = false
        for conversation in Set(lists.keys).union(known.keys) {
            let were = lists[conversation]
            let dir = place(of: conversation)
            let now: KeptList
            if let both = known[conversation] {
                let files = both.files.filter { fits.contains($0.id.uuidString) }
                now = KeptList(
                    files: files.map { file in
                        were?.files.first { $0.id == file.id.uuidString } ?? entry(file, at: laid[file.id]?.at ?? .now)
                    },
                    stickers: both.stickers.map(entry))
                for file in files where !(were?.files.contains { $0.id == file.id.uuidString } ?? false) {
                    toWrite.append((dir, file.id.uuidString, file.attachment.bytes, file.attachment.thumbnail?.bytes, file.recorded))
                }
            } else if let were {
                now = KeptList(files: were.files.filter { fits.contains($0.id) }, stickers: were.stickers)
            } else {
                continue
            }
            let nowIds = now.files.map(\.id)
            let wereIds = were?.files.map(\.id) ?? []
            let empty = now.files.isEmpty && now.stickers.isEmpty
            if let were, nowIds == wereIds, were.stickers.map(\.url) == now.stickers.map(\.url) { continue }
            if were == nil && empty { continue }
            changed = true
            toTakeOut += wereIds.filter { !nowIds.contains($0) }.map { (dir, $0) }
            if empty {
                lists[conversation] = nil
                toEmpty.append(dir)
            } else {
                lists[conversation] = now
            }
        }
        guard changed else { return }
        kept = lists
        let snapshot = try? JSONEncoder().encode(lists)
        let (folder, index) = (folder, index)
        let (writes, gone, emptied) = (toWrite, toTakeOut, toEmpty)
        disk.async {
            let manager = FileManager.default
            do {
                try manager.createDirectory(at: folder, withIntermediateDirectories: true)
                var notBackedUp = URLResourceValues()
                notBackedUp.isExcludedFromBackup = true
                var marked = folder
                try? marked.setResourceValues(notBackedUp)
                // The files before the list that names them: a list never names a file that
                // is not there yet.
                for one in writes {
                    try manager.createDirectory(at: one.dir, withIntermediateDirectories: true)
                    try one.bytes.write(to: one.dir.appending(path: one.id), options: .atomic)
                    try one.thumbnail?.write(to: one.dir.appending(path: "\(one.id).thumb"), options: .atomic)
                    try one.recorded?.write(to: one.dir.appending(path: "\(one.id).caf"), options: .atomic)
                }
                try snapshot?.write(to: index, options: .atomic)
                for one in gone {
                    try? manager.removeItem(at: one.dir.appending(path: one.id))
                    try? manager.removeItem(at: one.dir.appending(path: "\(one.id).thumb"))
                    try? manager.removeItem(at: one.dir.appending(path: "\(one.id).caf"))
                }
                for dir in emptied { try? manager.removeItem(at: dir) }
            } catch {
                // The device is full, perhaps: what lies ready lasts as long as the app runs.
                NSLog("smaltino: what lies ready could not be kept: %@", error.localizedDescription)
            }
        }
    }

    private static func entry(_ file: Picked, at: Date) -> KeptFile {
        let a = file.attachment
        return KeptFile(id: file.id.uuidString, laid: at, size: size(of: file), filename: a.filename, mime: a.mime,
                        width: a.width, height: a.height, duration: a.duration, caption: a.caption, voice: a.voice,
                        thumbnail: a.thumbnail.map { KeptThumbnail(mime: $0.mime, width: $0.width, height: $0.height) },
                        recorded: file.recorded == nil ? nil : true)
    }

    private static func entry(_ sticker: PackImage) -> KeptSticker {
        KeptSticker(name: sticker.name, url: sticker.url, body: sticker.body, mime: sticker.mime,
                    width: sticker.width, height: sticker.height, size: sticker.size)
    }

    /// The files kept of a conversation, as they were chosen; any that cannot be read back
    /// left out.
    nonisolated private static func readBack(_ files: [KeptFile], from dir: URL) -> [Picked] {
        files.compactMap { one in
            guard let id = UUID(uuidString: one.id), let bytes = try? Data(contentsOf: dir.appending(path: one.id)) else { return nil }
            let thumbnail = one.thumbnail.flatMap { small in
                (try? Data(contentsOf: dir.appending(path: "\(one.id).thumb"))).map {
                    Thumbnail(mime: small.mime, bytes: $0, width: small.width, height: small.height)
                }
            }
            let attachment = Attachment(filename: one.filename, mime: one.mime, bytes: bytes, width: one.width, height: one.height,
                                        duration: one.duration, caption: one.caption, thumbnail: thumbnail, voice: one.voice)
            let preview = one.mime.hasPrefix("image/") || thumbnail != nil ? UIImage(data: thumbnail?.bytes ?? bytes) : nil
            let recorded = one.recorded == true ? try? Data(contentsOf: dir.appending(path: "\(one.id).caf")) : nil
            return Picked(id: id, attachment: attachment, preview: preview, recorded: recorded)
        }
    }
}
