import UIKit
import UniformTypeIdentifiers

/// What iOS starts when smaltino is chosen in another app's "Share": a small process of the
/// app's own, inside the other app's sheet. It hands what was shared to the app and opens it,
/// as Android's ShareActivity hands it to the app's own window at once: the app then shows
/// the list of conversations to choose from, and the one chosen takes the words into its box
/// and the file as one picked to go with the next message (ios/Smaltino/ShareInbox.swift).
/// Nothing is sent before "Send" there.
///
/// It does not send anything itself: that would take the core, its stores and the account in
/// a process with little memory, while the app may be holding them; handing over takes
/// neither. What is handed over: words (what was written, or a link), and one file (a photo,
/// a video, a document), as Android takes one.
///
/// The way over is the folder the app shares with its extensions (the app group): the file is
/// copied there, and a note says what came (`Handover`). Then the app is opened at an address
/// only it answers to. iOS gives an extension of this kind no way of its own to open its app;
/// the app as a whole, which the extension's screen leads up to, opens the address. Should
/// that not be, what was handed over waits there until the app next comes on screen.
final class ShareViewController: UIViewController {
    private var begun = false

    override func viewDidLoad() {
        super.viewDidLoad()
        // Nothing to look at but a moment of waiting, while a large file is copied.
        let waiting = UIActivityIndicatorView(style: .large)
        waiting.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(waiting)
        NSLayoutConstraint.activate([
            waiting.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            waiting.centerYAnchor.constraint(equalTo: view.centerYAnchor),
        ])
        waiting.startAnimating()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !begun else { return }
        begun = true
        let items = extensionContext?.inputItems.compactMap { $0 as? NSExtensionItem } ?? []
        Task { @MainActor in
            #if DEBUG
            // For the tests: the app opened first, and what was shared handed over a while
            // after, as it would come were the app quicker than the handing over.
            if let seconds = Handover.slowly() {
                _ = await openTheApp()
                try? await Task.sleep(for: .seconds(seconds))
                _ = await Handover.write(from: items)
                extensionContext?.completeRequest(returningItems: nil)
                return
            }
            #endif
            // Everything is in place before the app is opened: it looks once it is.
            if await Handover.write(from: items) {
                if !(await openTheApp()) { NSLog("smaltino: the app could not be opened from Share") }
            } else {
                NSLog("smaltino: nothing that was shared could be read")
            }
            extensionContext?.completeRequest(returningItems: nil)
        }
    }

    /// Opens the app at its address for what was shared. Asked of the extension's context
    /// first (which iOS answers for some kinds of extension only), then of the app that the
    /// extension's screen leads up to: by name, as a method an extension is not to call by
    /// its Swift name.
    private func openTheApp() async -> Bool {
        if let context = extensionContext, await context.open(Handover.address) { return true }
        let selector = NSSelectorFromString("openURL:options:completionHandler:")
        var responder: UIResponder? = self
        while let next = responder {
            if let application = next as? UIApplication, application.responds(to: selector) {
                typealias Open = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, AnyObject?) -> Void
                let open = unsafeBitCast(application.method(for: selector), to: Open.self)
                open(application, selector, Handover.address as NSURL, NSDictionary(), nil)
                return true
            }
            responder = next.next
        }
        return false
    }
}

/// What was shared, as it is handed to the app: in the app group's folder, a folder `shared`
/// with the file in it and a note (`handed.json`: the words, and the file's name). The app
/// reads it the same way (ios/Smaltino/ShareInbox.swift), and takes the folder away. A
/// newer share takes the place of one the app has not taken yet, as on Android.
enum Handover {
    /// The app group of SmaltinoShare.entitlements.
    static let group = "group.net.oele.smaltino"
    /// The address the app answers to (Smaltino-Info.plist), for what was shared.
    static let address = URL(string: "net.oele.smaltino.share:/shared")!
    static let folder = "shared"
    static let note = "handed.json"

    /// What the note says.
    struct Handed: Codable {
        var text: String?
        var file: String?
    }

    /// Hands over what `items` hold: the words, and the first file. Says whether anything was.
    static func write(from items: [NSExtensionItem]) async -> Bool {
        let files = FileManager.default
        guard let shared = files.containerURL(forSecurityApplicationGroupIdentifier: group) else { return false }
        // Written aside first, and put in place whole: the app never finds half of it.
        let aside = shared.appending(path: "sharing-\(UUID().uuidString)", directoryHint: .isDirectory)
        guard (try? files.createDirectory(at: aside, withIntermediateDirectories: true)) != nil else { return false }
        var handed = Handed()
        var said: [Said] = []
        for provider in items.flatMap({ $0.attachments ?? [] }) {
            let kind = kind(of: provider)
            // (What came, for a device's log: Console, process SmaltinoShare.)
            NSLog("smaltino: shared: an item of %@, taken as %@",
                  provider.registeredTypeIdentifiers.joined(separator: ", "), "\(kind)")
            // (Whatever kind it is said to be besides: a file named by its address is the
            // file at that address.)
            if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier),
               let named = await address(provider, .fileURL), isTheAppsOwn(named) {
                NSLog("smaltino: shared: a file of the app's own was named, and not taken")
                continue
            }
            switch kind {
            case .file(let type):
                if handed.file == nil { handed.file = await copy(provider, type, into: aside) }
            case .fileAddress:
                if handed.file == nil { handed.file = await copyAddressed(provider, into: aside) }
            case .link:
                if let link = await link(provider) { said.append(.link(link)) }
            case .words:
                if let text = await text(provider) { said.append(.words(text)) }
            case .nothing:
                break
            }
        }
        // Words the other app gave beside its items, where it gave none among them.
        if said.isEmpty, handed.file == nil {
            for item in items {
                if let text = item.attributedContentText?.string.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
                    said.append(.words(text))
                }
            }
        }
        let words = once(said)
        if !words.isEmpty { handed.text = words.joined(separator: "\n") }
        NSLog("smaltino: shared: handed over words: %@, a file: %@",
              handed.text == nil ? "no" : "yes", handed.file == nil ? "no" : "yes")
        guard handed.text != nil || handed.file != nil,
              let note = try? JSONEncoder().encode(handed),
              (try? note.write(to: aside.appending(path: Handover.note))) != nil else {
            try? files.removeItem(at: aside)
            return false
        }
        let place = shared.appending(path: folder, directoryHint: .isDirectory)
        try? files.removeItem(at: place)
        do {
            try files.moveItem(at: aside, to: place)
            return true
        } catch {
            try? files.removeItem(at: aside)
            return false
        }
    }

    private enum Kind: CustomStringConvertible {
        case file(UTType)
        case fileAddress
        case link
        case words
        case nothing

        var description: String {
            switch self {
            case .file(let type): "a file of \(type.identifier)"
            case .fileAddress: "a file's address"
            case .link: "a link"
            case .words: "words"
            case .nothing: "nothing"
            }
        }
    }

    /// Words that came, in the order they came: a link item's address, or words.
    enum Said {
        case link(String)
        case words(String)
    }

    /// What was said, each link once. Safari gives a page as a link and as words that are
    /// nothing but its address again, one of the two with Safari's mark of a share among its
    /// parameters (`utm_…`) and the other without, or written otherwise (`%3A` for `:`):
    /// such words are left out, for the link. A link that words beside it hold already is
    /// left out, for the words; the same link twice is there once.
    static func once(_ said: [Said]) -> [String] {
        let links = said.compactMap { one -> String? in
            if case let .link(link) = one { return link }
            return nil
        }
        let words = said.compactMap { one -> String? in
            if case let .words(text) = one { return text }
            return nil
        }
        var kept: [String] = []
        for one in said {
            switch one {
            case let .words(text):
                if let only = soleAddress(text), links.contains(where: { samePage($0, only) }) { continue }
                kept.append(text)
            case let .link(link):
                let held = words.contains { text in
                    soleAddress(text) == nil && addresses(in: text).contains { samePage($0, link) }
                }
                let before = kept.contains { soleAddress($0).map { samePage($0, link) } ?? false }
                if !held && !before { kept.append(link) }
            }
        }
        return kept
    }

    /// The address `text` is, if it is nothing but one.
    static func soleAddress(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.contains(where: \.isWhitespace),
              let parts = components(trimmed), parts.scheme != nil, parts.host != nil else { return nil }
        return trimmed
    }

    /// The addresses written in `text`, as they are written there.
    static func addresses(in text: String) -> [String] {
        guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return [] }
        return detector.matches(in: text, range: NSRange(text.startIndex..., in: text)).compactMap { match in
            Range(match.range, in: text).map { String(text[$0]) }
        }
    }

    /// Whether two addresses lead to the same page: the same scheme, host, port and path,
    /// and the same parameters but for marks of where a link was shared from (`utm_…`), each
    /// however it is written (`%3A` or `:`). What follows a `#` is not looked at.
    static func samePage(_ one: String, _ other: String) -> Bool {
        guard let a = components(one), let b = components(other) else { return false }
        func path(_ parts: URLComponents) -> String { parts.path.isEmpty ? "/" : parts.path }
        func parameters(_ parts: URLComponents) -> [String] {
            (parts.queryItems ?? [])
                .filter { !$0.name.lowercased().hasPrefix("utm_") }
                .map { "\($0.name)=\($0.value ?? "")" }
                .sorted()
        }
        return a.scheme?.lowercased() == b.scheme?.lowercased() && a.host?.lowercased() == b.host?.lowercased()
            && a.port == b.port && path(a) == path(b) && parameters(a) == parameters(b)
    }

    /// The parts of an address, also of one written with what an address may not hold as such.
    private static func components(_ address: String) -> URLComponents? {
        URLComponents(string: address)
            ?? URL(string: address).flatMap { URLComponents(url: $0, resolvingAgainstBaseURL: false) }
    }

    #if DEBUG
    /// For the tests (ShareInbox.swift, `--share-slowly`): how many seconds the app is to be
    /// opened before what was shared is handed over, once.
    static func slowly() -> Double? {
        guard let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else { return nil }
        let file = shared.appending(path: "share-slowly")
        guard let said = try? String(contentsOf: file, encoding: .utf8) else { return nil }
        try? FileManager.default.removeItem(at: file)
        return Double(said.trimmingCharacters(in: .whitespacesAndNewlines))
    }
    #endif

    /// What an item is: a file (a picture by the first of its kinds that is one, else a
    /// video, else any file), a file named by its address, a link, words, or none of those.
    /// The kinds come best first. Photos offers a Live Photo (`com.apple.live-photo`, or a
    /// package of its picture and video) and kinds of its own (`com.apple.private.…`, which
    /// iOS does not know): never taken, as the app reads neither; the picture that comes with
    /// them is.
    private static func kind(of provider: NSItemProvider) -> Kind {
        let types = provider.registeredTypeIdentifiers
            .filter { !$0.hasPrefix("com.apple.live-photo") && !$0.hasPrefix("com.apple.private.") }
            .compactMap { UTType($0) }
        if types.contains(where: { $0.conforms(to: .fileURL) }) { return .fileAddress }
        if let picture = types.first(where: { $0.conforms(to: .image) }) { return .file(picture) }
        if let video = types.first(where: { $0.conforms(to: .audiovisualContent) }) { return .file(video) }
        // (Words and links are data too, as iOS sees them.)
        if let file = types.first(where: { !$0.conforms(to: .text) && !$0.conforms(to: .url)
            && ($0.conforms(to: .data) || $0.conforms(to: .package)) }) {
            return .file(file)
        }
        if types.contains(where: { $0.conforms(to: .url) }) { return .link }
        if types.contains(where: { $0.conforms(to: .text) }) { return .words }
        return .nothing
    }

    /// Copies the item's file into `folder`, under the name it came with; gives that name.
    /// As a file where the other app gives one; else as what the item holds (the address of
    /// a file, its bytes, or a picture); else as its bytes. Each failure goes to the log.
    private static func copy(_ provider: NSItemProvider, _ type: UTType, into folder: URL) async -> String? {
        let suggested = provider.suggestedName
        let copied: String? = await withCheckedContinuation { done in
            _ = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, error in
                // (The file is iOS's only until this returns.)
                guard let url else {
                    NSLog("smaltino: shared: no file of %@: %@", type.identifier, error.map { "\($0)" } ?? "no reason given")
                    return done.resume(returning: nil)
                }
                done.resume(returning: place(url, named: suggested, type: type, into: folder))
            }
        }
        if let copied { return copied }
        let held: String? = await withCheckedContinuation { done in
            provider.loadItem(forTypeIdentifier: type.identifier, options: nil) { item, error in
                switch item {
                case let url as URL where url.isFileURL:
                    let access = url.startAccessingSecurityScopedResource()
                    defer { if access { url.stopAccessingSecurityScopedResource() } }
                    done.resume(returning: place(url, named: suggested, type: type, into: folder))
                case let data as Data:
                    done.resume(returning: write(data, named: suggested, type: type, into: folder))
                case let picture as UIImage:
                    done.resume(returning: picture.jpegData(compressionQuality: 0.92)
                        .flatMap { write($0, named: suggested, type: .jpeg, into: folder) })
                default:
                    NSLog("smaltino: shared: the item holds no %@ to be read: %@", type.identifier,
                          error.map { "\($0)" } ?? item.map { "\(Swift.type(of: $0))" } ?? "nothing")
                    done.resume(returning: nil)
                }
            }
        }
        if let held { return held }
        // Some give their bytes only (a picture drawn in the other app, say).
        let data: Data? = await withCheckedContinuation { done in
            _ = provider.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, _ in done.resume(returning: data) }
        }
        guard let data, !data.isEmpty else {
            NSLog("smaltino: shared: nothing of %@ could be read", type.identifier)
            return nil
        }
        return write(data, named: suggested, type: type, into: folder)
    }

    /// Whether `url` names a file of the app's own, in the folder it shares with its
    /// extensions (its stores, what it hands over): another app can name such a file by its
    /// address without being able to read it, and this extension can read it. Never taken.
    /// (Android's ShareActivity takes no `file:` address at all, for the same reason.)
    static func isTheAppsOwn(_ url: URL) -> Bool {
        guard url.isFileURL, let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            return false
        }
        let named = url.resolvingSymlinksInPath().standardizedFileURL.path
        let own = shared.resolvingSymlinksInPath().standardizedFileURL.path
        return named == own || named.hasPrefix(own.hasSuffix("/") ? own : own + "/")
    }

    /// Copies the file at `url` into `folder` under the name it came with; gives that name.
    private static func place(_ url: URL, named given: String?, type: UTType?, into folder: URL) -> String? {
        if isTheAppsOwn(url) {
            NSLog("smaltino: shared: a file of the app's own was named, and not taken")
            return nil
        }
        let name = fileName(given, type: type, else: url.lastPathComponent)
        do {
            try FileManager.default.copyItem(at: url, to: folder.appending(path: name))
            return name
        } catch {
            NSLog("smaltino: shared: a file was not copied: %@", "\(error)")
            return nil
        }
    }

    /// Writes `data` into `folder` as a file of `type`; gives its name.
    private static func write(_ data: Data, named given: String?, type: UTType, into folder: URL) -> String? {
        guard !data.isEmpty else { return nil }
        let name = fileName(given, type: type, else: "shared")
        do {
            try data.write(to: folder.appending(path: name))
            return name
        } catch {
            NSLog("smaltino: shared: a file was not written: %@", "\(error)")
            return nil
        }
    }

    /// Copies the file an item names by its address into `folder`; gives its name.
    private static func copyAddressed(_ provider: NSItemProvider, into folder: URL) async -> String? {
        guard let url = await address(provider, UTType.fileURL), url.isFileURL else { return nil }
        if isTheAppsOwn(url) {
            NSLog("smaltino: shared: a file of the app's own was named, and not taken")
            return nil
        }
        let access = url.startAccessingSecurityScopedResource()
        defer { if access { url.stopAccessingSecurityScopedResource() } }
        let name = fileName(nil, type: nil, else: url.lastPathComponent)
        return (try? FileManager.default.copyItem(at: url, to: folder.appending(path: name))) != nil ? name : nil
    }

    /// A link the item holds, as words.
    private static func link(_ provider: NSItemProvider) async -> String? {
        await address(provider, UTType.url)?.absoluteString
    }

    /// The address an item of `type` holds.
    private static func address(_ provider: NSItemProvider, _ type: UTType) async -> URL? {
        await withCheckedContinuation { done in
            provider.loadItem(forTypeIdentifier: type.identifier, options: nil) { item, _ in
                switch item {
                case let url as URL: done.resume(returning: url)
                case let data as Data: done.resume(returning: URL(dataRepresentation: data, relativeTo: nil))
                case let words as String: done.resume(returning: URL(string: words))
                default: done.resume(returning: nil)
                }
            }
        }
    }

    /// The words an item holds.
    private static func text(_ provider: NSItemProvider) async -> String? {
        let said: String? = await withCheckedContinuation { done in
            provider.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) { item, _ in
                switch item {
                case let words as String: done.resume(returning: words)
                case let words as NSAttributedString: done.resume(returning: words.string)
                case let data as Data: done.resume(returning: String(data: data, encoding: .utf8))
                default: done.resume(returning: nil)
                }
            }
        }
        guard let said, !said.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return said
    }

    /// The name a file goes by: the one it was given, with the extension its kind has where
    /// that is missing; else `other`. Never a path.
    private static func fileName(_ given: String?, type: UTType?, else other: String) -> String {
        var name = given?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if name.isEmpty { name = other }
        if (name as NSString).pathExtension.isEmpty, let ext = type?.preferredFilenameExtension {
            name += ".\(ext)"
        }
        name = name.replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: ":", with: "_")
        return name.hasPrefix(".") ? "shared\(name)" : name
    }
}
