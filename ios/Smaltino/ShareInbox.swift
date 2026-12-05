import Observation
import SwiftUI
import UIKit

/// What was shared to the app from another one ("Share" there, smaltino chosen), while it
/// waits for the user to say which conversation it is for. As on Android (Sharing.kt): the
/// rooms' screen shows the list, whatever was open, with a notice that it waits; the
/// conversation that is opened next takes it, the words into its box and the file as one
/// picked to go with the next message, where it can still be changed or left unsent.
///
/// The app's extension for sharing (ios/SmaltinoShare) hands it over in the folder the two
/// share (`AppGroup`): a folder `shared`, with the file and a note of what came (its
/// `Handover`, which this reads the same way), and then opens the app at its address for it.
/// It is looked for there whenever the app comes on screen, and when it is opened at that
/// address (and for a while after, should it come later than the app); taken, it is moved
/// among the app's own passing files, out of the next one's way.
///
/// Only a conversation opened once the list, with the notice, has been on screen takes it:
/// not the one a new start of the app comes back to (`OpenRoom`), which it did on a device
/// (2026-11-23), nor one that was open when it came.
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
    /// How many shares came: at each, the rooms' screen shows the list.
    private(set) var arrivals = 0
    /// Whether the list, with the notice, has been on screen since what waits came.
    @ObservationIgnored private var offered = false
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

    /// The notice that something waits is on screen, above the list: the conversation opened
    /// next takes it.
    func shown() {
        if waiting != nil { offered = true }
    }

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
        let file = handed.file.map { mine.appending(path: ($0 as NSString).lastPathComponent) }
        waiting = Waiting(text: handed.text, file: file, folder: mine)
        offered = false
        arrivals += 1
        NSLog("smaltino: something was shared to the app (words: %@, a file: %@)",
              handed.text == nil ? "no" : "yes", handed.file == nil ? "no" : "yes")
        return true
    }

    /// "Cancel" on the notice: nothing is shared.
    func cancel() {
        waiting?.done()
        waiting = nil
        offered = false
    }

    /// The conversation opened takes what waits, if the list with the notice was on screen
    /// since it came; it calls `done` once it has read it.
    func take() -> Waiting? {
        // (Set only when something waited: setting it at all tells every screen that shows
        // it to draw itself anew, the list of rooms among them, at every conversation opened.)
        guard offered, let taken = waiting else { return nil }
        waiting = nil
        offered = false
        return taken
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
            if (try? Data("kept by smaltino itself".utf8).write(to: file)) != nil { items.append(file) }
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

/// The notice that something shared from another app waits for a conversation, with
/// "Cancel": above the list of rooms, wherever that is scrolled to, while it waits (as on
/// Android, above the list). Its being on screen lets the conversation opened next take it;
/// it is drawn anew for each share, so that a newer one is shown before it is taken.
struct SharedWaits: View {
    /// Which of the shares that came it is about (`ShareInbox.arrivals`).
    let arrival: Int

    /// Which share waits for a conversation, if one does.
    @MainActor static var waiting: Int? { ShareInbox.shared.waiting != nil ? ShareInbox.shared.arrivals : nil }

    var body: some View {
        // (A banner as a card, as the notices in the list are: Banner.swift.)
        Banner(tone: .info, text: t("Choose the conversation to share to."), symbol: "square.and.arrow.up", placement: .card,
               actions: [BannerAction(title: t("Cancel"), id: "notice Cancel") { ShareInbox.shared.cancel() }])
            .padding(.horizontal, Space.l)
            .padding(.vertical, Space.xs)
            // (Behind it only: a colour would otherwise reach up over the list's title.)
            .background(Palette.page, ignoresSafeAreaEdges: [])
            .id(arrival)
            .onAppear { ShareInbox.shared.shown() }
    }
}

/// A conversation takes what was shared from another app, if something waits: the words
/// into its box (after what is there), the file as one picked for the next message. Not in
/// a thread, which is not a conversation chosen from the list.
struct TakesShared: ViewModifier {
    let enabled: Bool
    @Binding var words: String
    @Binding var picked: [Picked]
    @Binding var preparing: Int
    let tell: (String) -> Void

    func body(content: Content) -> some View {
        content.onAppear {
            guard enabled, let shared = ShareInbox.shared.take() else { return }
            if let text = shared.text { words += text }
            guard let file = shared.file else { return shared.done() }
            preparing += 1
            Task {
                if let read = await readPicked(file) {
                    picked.append(read)
                } else {
                    tell(t("What was shared could not be read."))
                }
                shared.done()
                preparing -= 1
            }
        }
    }
}
