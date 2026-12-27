import Observation
import SwiftUI
import UIKit

/// What was shared to the app from another one ("Share" there, smaltino chosen), while it
/// waits for the user to say which conversations it is for. As on Android (Sharing.kt): the
/// rooms' screen shows the list, whatever was open, with the conversations to send it to
/// over it, several of which can be chosen (SendTo.swift, `SharesToRooms`). To several, it
/// is sent at once; to one, that conversation opens with it laid ready (`lay`): the words in
/// its box, the file as one picked for the next message, where it can still be changed or
/// left unsent (`TakesShared`).
///
/// The app's extension for sharing (ios/SmaltinoShare) hands it over in the folder the two
/// share (`AppGroup`): a folder `shared`, with the file and a note of what came (its
/// `Handover`, which this reads the same way), and then opens the app at its address for it.
/// It is looked for there whenever the app comes on screen, and when it is opened at that
/// address (and for a while after, should it come later than the app); taken, it is moved
/// among the app's own passing files, out of the next one's way.
///
/// A new start of the app for something shared shows the list, not the conversation it
/// would come back to (`OpenRoom`), as it did on a device (2026-11-23).
@Observable @MainActor
final class ShareInbox {
    static let shared = ShareInbox()

    /// What another app shared: words, a file, or both.
    struct Waiting {
        let text: String?
        let file: URL?
        /// Where it was put when it was taken over, to be cleared away once it is read.
        let folder: URL

        /// It was read: what was kept of it goes.
        func done() { try? FileManager.default.removeItem(at: folder) }
    }

    /// What waits for a conversation.
    private(set) var waiting: Waiting?
    /// What waits in the box of the one conversation chosen for it, by its room ID, until
    /// that conversation is open and takes it (`TakesShared`).
    @ObservationIgnored private var laid: (roomId: String, waiting: Waiting)?
    /// How many shares came: at each, the rooms' screen shows the list.
    private(set) var arrivals = 0
    /// The looking for what the app was opened for, while it has not come yet.
    @ObservationIgnored private var awaiting: Task<Void, Never>?
    /// How long that is looked for, and how often.
    private static let awaitedFor = Duration.seconds(120)
    private static let lookEvery = Duration.milliseconds(250)

    /// What the extension's note says.
    private struct Handed: Codable {
        var text: String?
        var file: String?
    }

    /// The app was opened at `url`: at the address for something shared, what was handed
    /// over is looked for until it is there, for a while, and the list is shown once it is.
    /// (The extension opens the app once it has handed everything over; but the app is not to
    /// depend on that order, nor on which of its looks comes first.) Not before: any page or
    /// app may open that address, and the list would close the conversation and whatever
    /// sheet was open (a verification's, say) for nothing (the security sweep of December
    /// 2026). Only the extension can hand something over.
    func opened(_ url: URL) {
        guard url.scheme == Self.scheme else { return }
        if look() { return }
        awaiting?.cancel()
        awaiting = Task { [weak self] in
            let until = ContinuousClock.now + Self.awaitedFor
            while ContinuousClock.now < until {
                try? await Task.sleep(for: Self.lookEvery)
                guard let self, !Task.isCancelled else { return }
                if self.look() {
                    NSLog("smaltino: what was shared came after the app was opened for it")
                    return
                }
            }
        }
    }

    /// The address the extension opens the app at (Smaltino-Info.plist).
    private static let scheme = "net.oele.smaltino.share"

    /// Takes over what the extension handed over, if anything waits there. Says whether
    /// something did.
    @discardableResult
    func look() -> Bool {
        #if DEBUG
        offerForTests()
        #endif
        guard let shared = AppGroup.folder else { return false }
        let files = FileManager.default
        let place = shared.appending(path: "shared", directoryHint: .isDirectory)
        #if DEBUG
        // The tests start from nothing: what an earlier one shared and left is not this one's.
        if !looked, ProcessInfo.processInfo.arguments.contains("--forget-everything") {
            try? files.removeItem(at: place)
            try? files.removeItem(at: shared.appending(path: "share-slowly"))
        }
        looked = true
        #endif
        guard let note = try? Data(contentsOf: place.appending(path: "handed.json")) else { return false }
        let mine = files.temporaryDirectory.appending(path: "shared-\(UUID().uuidString)", directoryHint: .isDirectory)
        guard let handed = try? JSONDecoder().decode(Handed.self, from: note),
              (try? files.moveItem(at: place, to: mine)) != nil else {
            // (What cannot be read now cannot be later either.)
            try? files.removeItem(at: place)
            return false
        }
        awaiting?.cancel()
        awaiting = nil
        // A newer share takes the place of one that still waited, as on Android.
        waiting?.done()
        laid?.waiting.done()
        laid = nil
        let file = handed.file.map { mine.appending(path: ($0 as NSString).lastPathComponent) }
        waiting = Waiting(text: handed.text, file: file, folder: mine)
        arrivals += 1
        NSLog("smaltino: something was shared to the app (words: %@, a file: %@)",
              handed.text == nil ? "no" : "yes", handed.file == nil ? "no" : "yes")
        return true
    }

    /// "Cancel" where the conversations are chosen: nothing is shared.
    func cancel() {
        // (Set only when something waited: setting it at all tells every screen that shows
        // it to draw itself anew.)
        guard let waiting else { return }
        waiting.done()
        self.waiting = nil
    }

    /// The conversations were chosen: what waits is taken, to be sent; whoever takes it calls
    /// `done` once it has read it.
    func take() -> Waiting? {
        guard let taken = waiting else { return nil }
        waiting = nil
        return taken
    }

    /// One conversation was chosen: what waits is laid ready in its box, for the
    /// conversation to take once it is open (`takeLaid`).
    func lay(in roomId: String) {
        guard let taken = take() else { return }
        laid?.waiting.done()
        laid = (roomId, taken)
    }

    /// The conversation `roomId` is open: it takes what was laid ready for it, if anything;
    /// it calls `done` once it has read it.
    func takeLaid(for roomId: String) -> Waiting? {
        guard let laid, laid.roomId == roomId else { return nil }
        self.laid = nil
        return laid.waiting
    }

    #if DEBUG
    /// Whether the tests' sheet was offered already, in this run of the app.
    @ObservationIgnored private var offeredForTests = false
    /// Whether the shared folder was looked at yet, in this run of the app.
    @ObservationIgnored private var looked = false

    /// For the tests: iOS's own "Share" sheet over the app, for a link, words and a picture
    /// made here (`--share-link ADDRESS`, `--share-words WORDS`, `--share-picture NAME`), as
    /// another app would offer them, once; and a file of the app's own in the app group's
    /// folder (`--share-group-file NAME`), by its address. Choosing smaltino in it starts the app's extension
    /// for sharing as any app does. With `--share-slowly SECONDS` the extension opens the app
    /// first and hands over that long after (ShareViewController.swift, `Slowly`): what is
    /// handed over after the app was opened for it.
    private func offerForTests() {
        guard !offeredForTests else { return }
        let arguments = ProcessInfo.processInfo.arguments
        func after(_ name: String) -> String? {
            guard let at = arguments.firstIndex(of: name), at + 1 < arguments.count else { return nil }
            return arguments[at + 1]
        }
        var items: [Any] = []
        if let link = after("--share-link").flatMap(URL.init(string:)) { items.append(link) }
        if let words = after("--share-words") { items.append(words) }
        if let name = after("--share-picture") {
            let file = FileManager.default.temporaryDirectory.appending(path: name)
            let picture = UIGraphicsImageRenderer(size: CGSize(width: 64, height: 48)).pngData { context in
                UIColor(red: 0.1, green: 0.6, blue: 0.3, alpha: 1).setFill()
                context.fill(CGRect(x: 0, y: 0, width: 64, height: 48))
            }
            if (try? picture.write(to: file)) != nil { items.append(file) }
        }
        // A file of the app's own, in the folder it shares with its extensions, offered by
        // its address: what another app could name too, without being able to read it.
        if let name = after("--share-group-file"), let folder = AppGroup.folder {
            let file = folder.appending(path: name)
            if (try? Data("kept by Smaltino itself".utf8).write(to: file)) != nil { items.append(file) }
        }
        guard !items.isEmpty else { return }
        offeredForTests = true
        if let seconds = after("--share-slowly"), let folder = AppGroup.folder {
            try? seconds.write(to: folder.appending(path: "share-slowly"), atomically: true, encoding: .utf8)
        }
        Task {
            // (Once the rooms are on screen.)
            try? await Task.sleep(for: .seconds(1))
            // (The app's own window: the lock's stands above it, Lock.swift.)
            let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
            guard var top = windows.first(where: { $0.windowLevel == .normal })?.rootViewController else {
                NSLog("smaltino: no window to offer the tests' share sheet in")
                return
            }
            while let above = top.presentedViewController { top = above }
            let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
            sheet.popoverPresentationController?.sourceView = top.view
            top.present(sheet, animated: true)
        }
    }
    #endif
}

/// A conversation takes what was shared from another app and laid ready for it, once it is
/// chosen alone for it (`ShareInbox.lay`): the words into its box (after what is there), the
/// file as one picked for the next message; nothing goes before "Send". Not in a thread,
/// which is not a conversation chosen from the list.
struct TakesShared: ViewModifier {
    let roomId: String
    let enabled: Bool
    @Binding var words: String
    @Binding var picked: [Picked]
    @Binding var preparing: Int
    let tell: (String) -> Void

    func body(content: Content) -> some View {
        content.onAppear {
            guard enabled, let shared = ShareInbox.shared.takeLaid(for: roomId) else { return }
            if let text = shared.text { words += text }
            guard let file = shared.file else { return shared.done() }
            preparing += 1
            Task {
                do {
                    picked.append(try await readPicked(file))
                } catch {
                    tell(notRead(error, t("What was shared could not be read.")))
                }
                shared.done()
                preparing -= 1
            }
        }
    }
}
