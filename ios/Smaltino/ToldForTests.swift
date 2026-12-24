import CryptoKit
import Network
import SwiftUI

/// For the tests (SweepTests, ChatTests), started with `--tell-storage` in a build for testing: what the
/// app keeps where, as an element no one sees, since a test cannot look into the app's
/// folders. Its words: `drafts-in-defaults=N` (drafts in the settings, which iOS backs up),
/// `drafts-file=none` or `drafts-file=backup:excluded|kept,protection:CLASS` (the file the
/// drafts' words are kept in), `tmp-media=N` (the files fetched to be looked at that are still
/// there), `emoji-pixels=N` (the most pixels across of any emoji of someone's own that was
/// decoded), and `reading-in-defaults=N` (the rooms the reading view, which is gone, kept in
/// the settings), separated by "; ". Started otherwise, and in every build that is not for
/// testing: nothing.
///
/// Also for those tests, before anything else is read: `--draft-in-defaults KEY WORDS` puts a
/// draft where builds before December 2026 kept them (the settings: KEY is "USER ROOM"). And
/// with `--edge-values`, over everything: a numbered list that starts at the largest number
/// there is, and a place that may be off by more than the earth is round, drawn as a message
/// and a place are, which the core never gives (it bounds both) but which are not to stop the
/// app should they come from elsewhere. With `--tell-actions NAME`, the actions VoiceOver
/// offers on the messages in sight, which a test cannot ask for from outside the app
/// (`ActionsToldLabel`), for MessageActionTests. With `--tell-loopback`, what App Transport Security
/// lets the app reach without TLS (`LoopbackToldLabel`), for CallTests.
struct StorageToldForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--tell-storage") {
            content.overlay(alignment: .topLeading) { StorageToldLabel() }
        } else if ProcessInfo.processInfo.arguments.contains("--edge-values") {
            content.overlay { EdgeValues() }
        } else if ProcessInfo.processInfo.arguments.contains("--tell-loopback") {
            content.overlay(alignment: .topLeading) { LoopbackToldLabel() }
        } else if ProcessInfo.processInfo.arguments.contains("--tell-actions") {
            content.overlay(alignment: .leading) { ActionsToldLabel() }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
enum ToldForTests {
    /// The most pixels across of an emoji of someone's own that was decoded.
    nonisolated(unsafe) static var emojiPixels = 0

    /// Where the words of the drafts are kept (Drafts.swift).
    static let draftsFile = URL.applicationSupportDirectory.appending(path: "draft-words.json")

    /// What `--draft-in-defaults` asks for, done once, before the drafts are first read.
    static let oldDraftPut: Void = {
        let arguments = ProcessInfo.processInfo.arguments
        guard let at = arguments.firstIndex(of: "--draft-in-defaults"), at + 2 < arguments.count else { return }
        var kept = UserDefaults.standard.dictionary(forKey: "drafts") as? [String: String] ?? [:]
        kept[arguments[at + 1]] = arguments[at + 2]
        UserDefaults.standard.set(kept, forKey: "drafts")
    }()
}

private struct StorageToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("storage-told")
            .task {
                while !Task.isCancelled {
                    told = Self.now()
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }

    @MainActor private static func now() -> String {
        let defaults = UserDefaults.standard
        let inDefaults = (defaults.dictionary(forKey: "drafts")?.count ?? 0) + (defaults.dictionary(forKey: "draft-mentions")?.count ?? 0)
        let files = FileManager.default
        var file = "none"
        if files.fileExists(atPath: ToldForTests.draftsFile.path) {
            let values = try? ToldForTests.draftsFile.resourceValues(forKeys: [.isExcludedFromBackupKey])
            let said = (try? files.attributesOfItem(atPath: ToldForTests.draftsFile.path))?[.protectionKey]
            let protection = (said as? FileProtectionType)?.rawValue ?? (said as? String) ?? "none"
            file = "backup:\(values?.isExcludedFromBackup == true ? "excluded" : "kept"),protection:\(protection)"
        }
        let media = files.temporaryDirectory.appending(path: "media", directoryHint: .isDirectory)
        let fetched = (try? files.contentsOfDirectory(atPath: media.path))?.count ?? 0
        let reading = defaults.stringArray(forKey: "reading")?.count ?? 0
        return "drafts-in-defaults=\(inDefaults); drafts-file=\(file); tmp-media=\(fetched); emoji-pixels=\(ToldForTests.emojiPixels); reading-in-defaults=\(reading)"
    }
}

private struct EdgeValues: View {
    var body: some View {
        let list = EventBody.text(text: "far", html: "<ol start=\"9223372036854775807\"><li>far</li><li>further</li></ol>")
        let parts = formatted(list, people: [:], me: "", shown: [], size: 17)
        let words = parts.compactMap { part -> String? in
            if case let .words(words) = part.part { return String(words.characters) }
            return nil
        }.joined(separator: "\n")
        let place = Place(latitude: 52.37, longitude: 4.89, uncertainty: 1e300)
        VStack(spacing: Space.s) {
            Text(words).accessibilityIdentifier("edge-list")
            Text(placeDegrees(place)).accessibilityIdentifier("edge-place")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.background)
    }
}

/// The actions VoiceOver offers on the messages in sight, as UIKit has them of each: a line
/// for a message, its words, " -> ", and the names of its actions, apart by " | ". A touch on
/// it does the first action of the name after `--tell-actions`, as VoiceOver would.
private struct ActionsToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 24, height: 24)
            .contentShape(Rectangle())
            .onTapGesture {
                let arguments = ProcessInfo.processInfo.arguments
                guard let at = arguments.firstIndex(of: "--tell-actions"), at + 1 < arguments.count,
                      let action = Self.messages().flatMap(\.actions).first(where: { $0.name == arguments[at + 1] }) else { return }
                if let handler = action.actionHandler {
                    _ = handler(action)
                } else {
                    _ = action.target?.perform(action.selector, with: action)
                }
            }
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none among \(Self.seenLast)" : told)
            .accessibilityIdentifier("actions-told")
            .task {
                while !Task.isCancelled {
                    told = Self.messages().map { "\($0.label) -> \($0.actions.map(\.name).joined(separator: " | "))" }.joined(separator: "\n")
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }

    /// The elements of the app's windows that are a message, with what VoiceOver has of each.
    @MainActor private static func messages() -> [(label: String, actions: [UIAccessibilityCustomAction])] {
        var found: [(label: String, actions: [UIAccessibilityCustomAction])] = []
        var seen: Set<ObjectIdentifier> = []
        let name = #selector(getter: UIAccessibilityIdentification.accessibilityIdentifier)
        func look(_ object: NSObject) {
            guard seen.insert(ObjectIdentifier(object)).inserted else { return }
            // (Asked by its selector: what SwiftUI makes does not say it is a
            // `UIAccessibilityIdentification`.)
            if object.responds(to: name), object.perform(name)?.takeUnretainedValue() as? String == "message" {
                found.append((object.accessibilityLabel ?? "", object.accessibilityCustomActions ?? []))
            }
            // What it holds: as a list, by number, or as the views in it.
            for case let inside as NSObject in object.accessibilityElements ?? [] { look(inside) }
            for case let inside as NSObject in object.automationElements ?? [] { look(inside) }
            let count = object.accessibilityElementCount()
            if count != NSNotFound {
                for index in 0..<max(0, min(count, 1000)) {
                    if let inside = object.accessibilityElement(at: index) as? NSObject { look(inside) }
                }
            }
            (object as? UIView)?.subviews.forEach(look)
        }
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes { scene.windows.forEach(look) }
        seenLast = seen.count
        return found
    }

    /// How many elements were looked at, for a test's message where none was a message.
    @MainActor private static var seenLast = 0
}

/// What iOS's App Transport Security lets the app reach without TLS, where the core takes an
/// SFU on plain WebSocket: on the device itself (transport.rs: `localhost`, `127.0.0.1`, `::1`),
/// as a released app does. LiveKit's library reaches an SFU through URLSession (its
/// signalling, a WebSocket), which App Transport Security keeps to what the app's Info.plist
/// allows; the app's says nothing of it, so a Debug build is as a Release one here. A server of
/// the app's own on the device answers each address (Network's listener, which App Transport
/// Security has no say over): plain HTTP with 204, a WebSocket with the message "ok". Its words,
/// separated by "; ": `http-NAME=STATUS` and `ws-NAME=ws:MESSAGE` for each of the device's
/// names, and for a name elsewhere that never resolves (RFC 2606), `elsewhere`; where a request
/// failed, `error:CODE` (NSURLErrorDomain: -1022 is App Transport Security's refusal).
private struct LoopbackToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("loopback-told")
            .task { told = await LoopbackProbe.run() }
    }
}

private enum LoopbackProbe {
    static func run() async -> String {
        guard let listener = try? NWListener(using: .tcp, on: .any) else { return "no listener" }
        listener.newConnectionHandler = { serve($0) }
        let port = await withCheckedContinuation { (done: CheckedContinuation<UInt16, Never>) in
            let once = Once()
            listener.stateUpdateHandler = { state in
                switch state {
                case .ready: once.run { done.resume(returning: listener.port?.rawValue ?? 0) }
                case .failed, .cancelled: once.run { done.resume(returning: 0) }
                default: break
                }
            }
            listener.start(queue: .global())
        }
        defer { listener.cancel() }
        guard port != 0 else { return "no listener" }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 10
        let session = URLSession(configuration: configuration)
        defer { session.invalidateAndCancel() }
        var said: [String] = []
        for (name, host) in [("localhost", "localhost"), ("127.0.0.1", "127.0.0.1"), ("::1", "[::1]"), ("elsewhere", "smaltino-lab.invalid")] {
            said.append("http-\(name)=\(await http(session, "http://\(host):\(port)/"))")
            said.append("ws-\(name)=\(await webSocket(session, "ws://\(host):\(port)/"))")
        }
        return said.joined(separator: "; ")
    }

    private static func http(_ session: URLSession, _ address: String) async -> String {
        do {
            let (_, response) = try await session.data(from: URL(string: address)!)
            return String((response as? HTTPURLResponse)?.statusCode ?? 0)
        } catch {
            return "error:\((error as NSError).code)"
        }
    }

    private static func webSocket(_ session: URLSession, _ address: String) async -> String {
        let task = session.webSocketTask(with: URL(string: address)!)
        task.resume()
        defer { task.cancel(with: .normalClosure, reason: nil) }
        do {
            switch try await task.receive() {
            case .string(let words): return "ws:\(words)"
            case .data: return "ws:data"
            @unknown default: return "ws:?"
            }
        } catch {
            return "error:\((error as NSError).code)"
        }
    }

    /// Answers one request: a WebSocket's handshake (RFC 6455) and then a text message, "ok";
    /// anything else with 204.
    private static func serve(_ connection: NWConnection) {
        connection.start(queue: .global())
        read(connection, Data())
    }

    private static func read(_ connection: NWConnection, _ had: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, done, error in
            var request = had
            if let data { request.append(data) }
            guard let end = request.range(of: Data("\r\n\r\n".utf8)) else {
                if done || error != nil { connection.cancel() } else { read(connection, request) }
                return
            }
            let head = String(decoding: request[..<end.lowerBound], as: UTF8.self)
            let field = "sec-websocket-key:"
            let key = head.components(separatedBy: "\r\n").first { $0.lowercased().hasPrefix(field) }
                .map { $0.dropFirst(field.count).trimmingCharacters(in: .whitespaces) }
            guard let key else {
                let answer = Data("HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".utf8)
                connection.send(content: answer, completion: .contentProcessed { _ in connection.cancel() })
                return
            }
            let accept = Data(Insecure.SHA1.hash(data: Data((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").utf8))).base64EncodedString()
            var answer = Data("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: \(accept)\r\n\r\n".utf8)
            answer.append(contentsOf: [0x81, 0x02] + Array("ok".utf8))
            connection.send(content: answer, completion: .contentProcessed { _ in
                // Until the client closes.
                connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { _, _, _, _ in connection.cancel() }
            })
        }
    }

    /// Runs what it is given the first time only.
    private final class Once: @unchecked Sendable {
        private let lock = NSLock()
        private var done = false

        func run(_ what: () -> Void) {
            lock.lock()
            defer { lock.unlock() }
            guard !done else { return }
            done = true
            what()
        }
    }
}
#endif
