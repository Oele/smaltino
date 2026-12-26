import AVFoundation
import AVKit
import ImageIO
import SwiftUI

/// The longer side, in pixels, of a picture someone or a room goes by, as it is kept at the
/// server; as on Android.
private let ownSide = 512

/// A picture chosen to be someone's or a room's own, brought down to a size that suits one:
/// a JPEG, upright, `ownSide` pixels at most. Nil for what is no picture.
func ownPicture(_ data: Data) -> Data? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: ownSide,
    ]
    guard let small = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
    return UIImage(cgImage: small).jpegData(compressionQuality: 0.82)
}

/// Someone's or a room's picture where it is told about: a touch shows it by itself, whole
/// and as large as the screen allows. Without a picture there is only the letter, and
/// nothing to touch. As on Android (ui/RoomDetails.kt, OwnPicture).
struct OwnPicture: View {
    let session: Session
    let id: String
    let name: String
    let mxc: String?
    var size: CGFloat = 72
    @State private var large = false

    var body: some View {
        if let mxc {
            ZStack {
                Avatar(session: session, id: id, name: name, mxc: mxc, size: size)
            }
            .contentShape(Circle())
            .onTapGesture { large = true }
            .accessibilityElement()
            .accessibilityLabel(t("Picture of {name}", ["name": name]))
            .accessibilityHint(t("Show picture"))
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("own-picture")
            .fullScreenCover(isPresented: $large) {
                PictureAlone(session: session, shown: .own(mxc: mxc), name: name)
            }
        } else {
            Avatar(session: session, id: id, name: name, mxc: nil, size: size)
        }
    }
}

/// The device's clock and battery in white over a screen that is black whatever the app is: the
/// screen that this stands on, put over the app's own, is told that it is dark, and goes with
/// that. (Not SwiftUI's `preferredColorScheme`, which may tell the app's window as well:
/// Looks.swift says how that one is told.)
private struct DarkScreen: UIViewControllerRepresentable {
    final class Telling: UIViewController {
        override func didMove(toParent parent: UIViewController?) {
            super.didMove(toParent: parent)
            tell()
        }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            tell()
        }

        private func tell() {
            var screen: UIViewController = self
            while let parent = screen.parent { screen = parent }
            // (Never the app's own screen: that one lies over nothing.)
            if screen !== self, screen.presentingViewController != nil { screen.overrideUserInterfaceStyle = .dark }
        }
    }

    func makeUIViewController(context: Context) -> Telling { Telling() }
    func updateUIViewController(_ telling: Telling, context: Context) {}
}

/// What a picture by itself shows: someone's or a room's own picture, by its address at the
/// server; or a message's, by its body as the timeline gave it, with who sent it and when (for
/// its details).
enum Alone {
    case own(mxc: String)
    case media(EventBody, sender: String, sent: UInt64)

    var video: Bool {
        guard case let .media(body, _, _) = self, case .media(.video, _, _, _, _, _, _, _, _, _, _, _, _) = body else { return false }
        return true
    }
}

/// One picture or video in the current conversation, thread or Files page. Identify the
/// message, since two messages can refer to the very same file. Keep only the description
/// until it is actually opened.
struct RoomMedia: Identifiable {
    let id: String
    /// Its message's, once that is at the server: by it the message is found and gone to.
    let eventId: String?
    let shown: Alone
    let name: String
    /// What was said under it, or else under all that were sent with it (`together`).
    let caption: String?
    /// Whether it is all that its message holds: only that can be forwarded from here.
    let alone: Bool

    @MainActor
    init?(id: String, eventId: String? = nil, body: EventBody, words: String?, sender: String, sent: UInt64, own: Bool, roomIsPublic: Bool,
          requested: Bool = false, alone: Bool = true, together: String? = nil) {
        // (Not an SVG drawing that could not be drawn: a file here, Svg.swift.)
        guard case let .media(kind, caption, _, filename, source, thumbnail, mime, _, _, _, _, _, _) = body,
              kind == .image && Svg.shown(mime: mime, thumbnail: thumbnail, source: source) || kind == .video,
              requested || MediaWaiting(body, own: own, roomIsPublic: roomIsPublic) == nil else { return nil }
        self.id = id
        self.eventId = eventId
        shown = .media(body, sender: sender, sent: sent)
        name = words.map(oneLine) ?? (caption.isEmpty ? filename : caption)
        self.caption = caption.isEmpty ? together : name
        self.alone = alone
    }

    /// Its message in `conversation`, for as long as that holds the very file that is looked at:
    /// a room's files are a list from before a message was deleted, or its words corrected.
    @MainActor
    func message(in conversation: Conversation) -> Message? {
        guard let eventId, case let .media(body, _, _) = shown else { return nil }
        return conversation.items.lazy.compactMap(\.message).first { $0.eventId == eventId && holds($0.body, theFileOf: body) && forwardable($0) }
    }
}

/// Whether `body` holds the very file that `seen` does, whatever its words are by now.
private func holds(_ body: EventBody, theFileOf seen: EventBody) -> Bool {
    guard case let .media(kind, _, _, filename, source, _, mime, _, _, _, _, _, _) = body,
          case let .media(seenKind, _, _, seenFilename, seenSource, _, seenMime, _, _, _, _, _, _) = seen else { return false }
    return kind == seenKind && source == seenSource && filename == seenFilename && mime == seenMime
}

/// In chronological order, including when opened from Files. Only the current page is
/// mounted. Its player, download, zoom, rotation and details all belong to that message.
/// The ways to the one before and after stay where they are while it changes, for who does
/// not swipe (VoiceOver stays on the button that moved, and hears what is shown now).
struct RoomMediaViewer: View {
    let session: Session
    let items: [RoomMedia]
    let initial: String
    let backTo: String?
    /// The room they are of; and the conversation, where they are looked at from there.
    let roomId: String?
    var conversation: Conversation?
    /// The message to go to once this is put away: the page it lies over has the way there.
    @Binding var goingTo: String?
    @State private var selected: String?
    /// The one being forwarded, while it is asked where to.
    @State private var forwarding: RoomMedia?
    @Environment(\.showInConversation) private var showInConversation
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        if let index = items.firstIndex(where: { $0.id == (selected ?? initial) }) {
            let item = items[index]
            let previous = move(to: index - 1), next = move(to: index + 1)
            PictureAlone(session: session, shown: item.shown, name: item.name, caption: item.caption, backTo: backTo,
                         previous: previous, next: next, opens: inRoom && item.eventId != nil,
                         forward: mayForward(item) ? { forwarding = item } : nil,
                         showMessage: inRoom && showInConversation != nil && item.eventId != nil ? {
                             goingTo = item.eventId
                             dismiss()
                         } : nil)
                .id(item.id)
                .sheet(item: $forwarding) { item in
                    if let roomId {
                        ForwardMedia(session: session, roomId: roomId, item: item, conversation: conversation, may: { mayForward(item) }) {
                            dismiss()
                            openRoom($0)
                        }
                    }
                }
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if items.count > 1 { pager(previous: previous, next: next) }
                }
        } else {
            // The message was removed or its picture is now hidden.
            Color.black.ignoresSafeArea().onAppear { dismiss() }
        }
    }

    /// Whether the user is in the room, not only looking at one they left.
    private var inRoom: Bool { roomId.map { session.watch($0).room?.membership == .joined } ?? false }

    private func mayForward(_ item: RoomMedia) -> Bool {
        inRoom && item.alone && item.eventId != nil && session.account != .suspended && !destinations(session.rooms, here: roomId).isEmpty
    }

    /// (At either end the way on is dimmed, not gone: VoiceOver keeps its place on it.)
    private func pager(previous: (() -> Void)?, next: (() -> Void)?) -> some View {
        HStack(spacing: Space.xxl) {
            step(t("Previous picture or video"), "chevron.left", id: "media-previous", previous)
            step(t("Next picture or video"), "chevron.right", id: "media-next", next)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity)
        .background(.black)
    }

    private func step(_ label: String, _ symbol: String, id: String, _ action: (() -> Void)?) -> some View {
        Button { action?() } label: { Image(systemName: symbol).toolSized() }
            .disabled(action == nil)
            .opacity(action == nil ? 0.38 : 1)
            .accessibilityLabel(label)
            .accessibilityIdentifier(id)
    }

    private func move(to index: Int) -> (() -> Void)? {
        guard items.indices.contains(index) else { return nil }
        let item = items[index]
        return {
            selected = item.id
            AccessibilityNotification.Announcement(item.name).post()
        }
    }
}

/// Where a picture or video that is looked at is forwarded to: the same choice, and the same word
/// of how it went in each, as from its message's own actions. A room's files may be of messages
/// far from the conversation that is open, if one is: a part of the room around the message is
/// then opened for as long as it is asked where to.
private struct ForwardMedia: View {
    let session: Session
    let roomId: String
    let item: RoomMedia
    let conversation: Conversation?
    /// Whether it may be forwarded still.
    let may: () -> Bool
    let open: (String) -> Void
    @State private var around = Conversation()
    @State private var work = MessageWork()
    @Environment(\.dismiss) private var dismiss

    private var source: Conversation { conversation ?? around }

    /// What is forwarded: nothing any more once it was changed or deleted, or the room left.
    private var message: Message? {
        guard may(), source.isOpen(session, in: roomId) else { return nil }
        return item.message(in: source)
    }

    var body: some View {
        if let sending = work.sending {
            SentSummary(session: session, sending: sending) { room in
                dismiss()
                open(room)
            }
        } else {
            NavigationStack {
                Group {
                    if message != nil {
                        ChooseRooms(session: session, rooms: destinations(session.rooms, here: roomId), way: .forward) { chosen in
                            guard let message else { return }
                            work.open(session, roomId: roomId, conversation: source)
                            work.forward([message.id], to: chosen, summed: true)
                        }
                    } else if may(), conversation == nil, around.failed == nil, !around.isOpen(session, in: roomId) || around.opening {
                        LoadingView(words: t("Loading…"))
                    } else {
                        ErrorText(t("That message cannot be shown."), id: "media-forward-problem").stateInset()
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("forward-cancel")
                    }
                }
            }
            .task {
                if conversation == nil, let eventId = item.eventId { await around.open(session, roomId: roomId, at: eventId) }
            }
        }
    }
}

/// Where iOS's own list of apps that open a file comes from: a place in the bar, which an iPad
/// has it point at.
private struct OpensFrom: UIViewRepresentable {
    let view: UIView
    func makeUIView(context: Context) -> UIView { view }
    func updateUIView(_ view: UIView, context: Context) {}
}

/// Each fetched attachment has its own temporary directory. Clear the decrypted copy
/// when its page goes away, including a download that finished after changing pages.
private final class ViewerFile {
    let url: URL
    init(_ url: URL) { self.url = url }
    deinit { Session.letGo(url) }
}

private struct PictureBackToKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

extension EnvironmentValues {
    /// Where back leads from a message's picture by itself, by name: the conversation it is
    /// in. Set where a room's messages or files are shown.
    var pictureBackTo: String? {
        get { self[PictureBackToKey.self] }
        set { self[PictureBackToKey.self] = newValue }
    }
}

/// A picture by itself, on black, as large as the screen: two fingers make it larger, a
/// double tap makes it larger or brings back the size that fits, one finger moves it about
/// when it is larger, and at the size that fits carries it off the screen, which closes it.
/// The small version that was at hand stands in until the whole picture is there; a picture
/// that moves plays (Moving.swift).
///
/// Over it a bar, as Android's and the web's viewer have it (as in Element X): back, named after
/// where it leads (`backTo`: the conversation, or whose picture it is), a message's by who sent
/// it and when; and what can be done with it: turn it a quarter left or right, and a message's
/// picture also share it (iOS's sheet, which also keeps it among the photos or the files),
/// look at its details, and, under "More", forward it, open it with another app and show its
/// message in the conversation. Turned, it turns in sight (`Motion.standard`), and on its side it is
/// as large as fits that way, as on the web; only as it is shown here, so that it is upright
/// again when it is looked at anew.
struct PictureAlone: View {
    let session: Session
    let shown: Alone
    /// What it is called: its words or file name, or whose picture it is.
    let name: String
    /// What was said under it, which stands at its foot.
    var caption: String?
    /// Where back leads, by name; without it, back to `name`.
    var backTo: String?
    /// Among a room's pictures and videos (`RoomMediaViewer`), the ways to the one before and
    /// after, by a swipe across at the size that fits: newer to the left, older to the right.
    var previous: (() -> Void)?
    var next: (() -> Void)?
    /// Whether its file may be opened with another app; and what else can be done with its message.
    var opens = false
    var forward: (() -> Void)?
    var showMessage: (() -> Void)?
    @Environment(\.dismiss) private var dismiss
    /// Whether the system is asked for less motion: zoomed by a double touch, and put back in
    /// the middle, the picture then is there at once.
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var image: UIImage?
    /// Whether `image` is a picture that moves, and is played.
    @State private var moves = false
    @State private var failed = false
    /// Where the download of a message's whole picture stands, and how many times the user
    /// asked for it again: the small version may stand in meanwhile.
    @State private var whole = PictureLoad.loading
    @State private var attempt = 0
    /// How much larger than fitting it is shown, now and when the fingers last let go.
    @State private var scale: CGFloat = 1
    @State private var settledScale: CGFloat = 1
    /// How far it was moved from the middle, now and when the finger last let go.
    @State private var moved: CGSize = .zero
    @State private var settledMove: CGSize = .zero
    /// Quarter turns, clockwise, from the bar.
    @State private var turns = 0
    /// A message's file, fetched, to be shared.
    @State private var file: ViewerFile?
    @State private var player: AVPlayer?
    @State private var detailing = false
    /// iOS's list of apps that open the file, while it is shown, and where it comes from.
    @State private var apps: UIDocumentInteractionController?
    @State private var opensFrom = UIView()
    @State private var noApp = false

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            DarkScreen().frame(width: 0, height: 0).accessibilityHidden(true)
            if shown.video {
                video
            } else if let image {
                GeometryReader { area in
                    drawn(image, in: area.size)
                        .frame(width: area.size.width, height: area.size.height)
                }
            } else if !whole.troubled {
                Text(failed ? t("This picture could not be loaded.") : t("Loading picture…"))
                    .foregroundStyle(.white)
            }
        }
        // Where the whole picture is taking longer, or did not come: said at the foot, over
        // the small version where that is shown, with a way to try again. As on the web.
        .overlay(alignment: .bottom) {
            if whole.troubled {
                PictureRetry(slow: whole == .slow, again: { attempt += 1 }, onBlack: true)
                    .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: Radius.s))
                    .padding(.bottom, Space.xl)
            }
        }
        .overlay(alignment: .top) { bar }
        .safeAreaInset(edge: .bottom, spacing: 0) { if let caption { PictureCaption(words: caption) } }
        .task(id: attempt) { await load() }
        .onDisappear { player?.pause() }
        .sheet(isPresented: $detailing) {
            if case let .media(body, sender, sent) = shown {
                NavigationStack {
                    MediaDetails(session: session, sender: sender, sent: sent, media: body)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(t("Close")) { detailing = false }.onGlass().accessibilityIdentifier("details-close")
                            }
                        }
                }
            }
        }
    }

    /// The picture, as large as fits in `area` either way up, turned, zoomed and moved.
    private func drawn(_ image: UIImage, in area: CGSize) -> some View {
        Group {
            if moves {
                MovingPicture(image: image, fills: false)
            } else {
                Image(uiImage: image).resizable()
            }
        }
        .aspectRatio(image.size, contentMode: .fit)
        .frame(maxWidth: area.width, maxHeight: area.height)
        .scaleEffect(scale * (turns.isMultiple(of: 2) ? 1 : sidewaysFit(area, image.size)))
        .rotationEffect(.degrees(Double(turns) * 90))
        // (Turned in sight; zoomed and moved by the fingers at once.)
        .motion(Motion.standard(), value: turns)
        .offset(moved)
        // Fainter the further it is carried off.
        .opacity(scale > 1 ? 1 : max(0.3, 1 - abs(moved.height) / 600))
        .gesture(drag.simultaneously(with: magnify))
        .onTapGesture(count: 2) {
            withAnimation(reduced ? nil : .snappy) {
                scale = scale > 1 ? 1 : 2.5
                settledScale = scale
                moved = .zero
                settledMove = .zero
            }
        }
        .accessibilityLabel(t("{name}, full size", ["name": name]))
        .accessibilityAddTraits(.isImage)
        .accessibilityIdentifier("picture-alone")
    }

    /// Back, named after where it leads, and what can be done with the picture, in white on a
    /// dark band over its top.
    private var bar: some View {
        HStack(spacing: 0) {
            Button { dismiss() } label: {
                HStack(spacing: Space.s) {
                    Image(systemName: "chevron.backward").font(.titleLarge.weight(.semibold))
                    if case .own = shown { Text(name).font(.titleMedium).lineLimit(1) }
                }
                .frame(minHeight: Touch.least)
                .padding(.horizontal, Space.s)
                .contentShape(Rectangle())
            }
            .accessibilityLabel(t("Back to {name}", ["name": backTo ?? name]))
            .accessibilityIdentifier("picture-close")
            if case let .media(_, sender, sent) = shown {
                VStack(alignment: .leading, spacing: 0) {
                    Text(sender).font(.titleMedium)
                    Text(readAt(sent)).font(.bodySmall)
                }
                .lineLimit(1)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("picture-from")
            }
            Spacer(minLength: Space.s)
            if !shown.video {
                tool(t("Turn left"), "rotate.left", id: "picture-turn-left") { turns -= 1 }
                tool(t("Turn right"), "rotate.right", id: "picture-turn-right") { turns += 1 }
            }
            if case .media = shown {
                if let file {
                    ShareLink(item: file.url) { Image(systemName: "square.and.arrow.up").toolSized() }
                        .accessibilityLabel(t("Share"))
                        .accessibilityIdentifier("picture-share")
                } else {
                    // (Once its file is here, as the web's Share waits for it.)
                    Image(systemName: "square.and.arrow.up").toolSized().opacity(0.38)
                        .accessibilityLabel(t("Share"))
                        .accessibilityAddTraits(.isButton)
                        .accessibilityIdentifier("picture-share")
                }
                tool(t("Details"), "info.circle", id: "picture-details") { detailing = true }
                if opens || forward != nil || showMessage != nil { more }
            }
        }
        .foregroundStyle(.white)
        .padding(.horizontal, Space.xs)
        .padding(.vertical, Space.xs)
        .background(.black.opacity(0.5))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("picture-bar")
    }

    private var more: some View {
        Menu {
            if let forward {
                Button {
                    player?.pause()
                    forward()
                } label: { Label(t("Forward"), systemImage: "arrowshape.turn.up.right") }
                    .accessibilityIdentifier("picture-forward")
            }
            if let showMessage {
                Button(action: showMessage) { Label(t("Show in conversation"), systemImage: "text.bubble") }
                    .accessibilityIdentifier("picture-in-conversation")
            }
            if opens {
                // (Once its file is here, as Share.)
                Button(action: openWith) { Label(t("Open with another app"), systemImage: "arrow.up.forward.app") }
                    .disabled(file == nil)
                    .accessibilityIdentifier("picture-open-with")
            }
        } label: { Image(systemName: "ellipsis.circle").toolSized() }
            .background { OpensFrom(view: opensFrom).allowsHitTesting(false) }
            .accessibilityLabel(t("More"))
            .accessibilityIdentifier("picture-more")
            .alert(t("No app on this device opens this file."), isPresented: $noApp) { Button(t("OK")) {} }
    }

    /// Hands the file to an app the reader chooses from iOS's own list of those that open it.
    private func openWith() {
        guard let file, opensFrom.window != nil else { return }
        player?.pause()
        let list = UIDocumentInteractionController(url: file.url)
        apps = list
        if !list.presentOpenInMenu(from: opensFrom.bounds, in: opensFrom, animated: true) { noApp = true }
    }

    private func tool(_ label: String, _ symbol: String, id: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: symbol).toolSized() }
            .accessibilityLabel(label)
            .accessibilityIdentifier(id)
    }

    /// The small version first, which the page under this one has shown already; then the
    /// whole of it, as it was given to the server; and a message's file, to be shared.
    private func load() async {
        switch shown {
        case let .own(mxc):
            if image == nil { image = await session.avatar(mxc, size: 88) }
            guard let source = try? JSONSerialization.data(withJSONObject: ["url": mxc]),
                  let whole = await session.picture(String(decoding: source, as: UTF8.self)) else {
                failed = image == nil
                return
            }
            image = whole
        case let .media(body, _, _):
            guard case let .media(kind, _, _, filename, source, thumbnail, mime, _, _, _, _, _, _) = body else { return }
            if kind == .video {
                failed = false
                file = nil
                guard let url = await session.file(source, named: filename) else {
                    failed = true
                    return
                }
                let clip = ViewerFile(url)
                guard !Task.isCancelled else { return }
                file = clip
                // Only play the file fetched from the room, never another resource it refers to.
                var options: [String: Any] = [AVURLAssetReferenceRestrictionsKey: AVAssetReferenceRestrictions.forbidAll.rawValue]
                if url.pathExtension.isEmpty, let mime { options[AVURLAssetOverrideMIMETypeKey] = mime }
                let asset = AVURLAsset(url: url, options: options)
                let playable = try? await asset.load(.isPlayable)
                guard !Task.isCancelled else { return }
                guard playable == true else { failed = true; return }
                player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
                return
            }
            if image == nil, let thumbnail { image = await session.picture(thumbnail) }
            // (An SVG drawing without a small version: as the conversation drew it, Svg.swift.)
            if image == nil, Svg.isSvg(mime) { image = session.drawingAtHand(source, side: Svg.smallSide) }
            guard !Task.isCancelled else { return }
            if Svg.isSvg(mime) {
                // An SVG drawing is drawn here as large as a picture is sent (Svg.swift); where
                // it cannot be, its small version stays, as the conversation showed it. Its
                // file is there to be shared all the same, as the drawing it is.
                let fresh = attempt > 0
                whole = .loading
                let slow = Task {
                    try? await Task.sleep(for: pictureSlowAfter)
                    if !Task.isCancelled, whole == .loading { whole = .slow }
                }
                defer { slow.cancel() }
                if let drawn = await session.drawing(source, side: Svg.wholeSide, fresh: fresh) {
                    guard !Task.isCancelled else { return }
                    image = drawn
                    whole = .ready
                } else {
                    guard !Task.isCancelled else { return }
                    whole = image == nil ? .failed : .ready
                }
                failed = image == nil
                if let url = await session.file(source, named: Svg.named(filename)) {
                    let fetched = ViewerFile(url)
                    if !Task.isCancelled { file = fetched }
                }
                return
            }
            let fresh = attempt > 0
            whole = .loading
            let slow = Task {
                try? await Task.sleep(for: pictureSlowAfter)
                if !Task.isCancelled, whole == .loading { whole = .slow }
            }
            defer { slow.cancel() }
            if mayMove(mime), let playing = await session.moving(source) {
                guard !Task.isCancelled else { return }
                image = playing
                moves = true
            } else if let came = await withTaskCancellationHandler(operation: { await session.picture(source, fresh: fresh) },
                                                                    onCancel: { slow.cancel() }) {
                guard !Task.isCancelled else { return }
                image = came
            } else {
                guard !Task.isCancelled else { return }
                whole = .failed
                return
            }
            whole = .ready
            // (Its file, to be shared, once it is here, as the web's Share waits for it.)
            if let url = await session.file(source, named: filename) {
                let fetched = ViewerFile(url)
                if !Task.isCancelled { file = fetched }
            }
        }
    }

    private var magnify: some Gesture {
        MagnifyGesture()
            .onChanged { scale = min(max(settledScale * $0.magnification, 1), 6) }
            .onEnded { _ in
                settledScale = scale
                if scale <= 1 {
                    withAnimation(reduced ? nil : .snappy) { moved = .zero }
                    settledMove = .zero
                }
            }
    }

    /// Keep the system's playback controls. A drag on the seek bar belongs to the player.
    @ViewBuilder private var video: some View {
        if let player {
            GeometryReader { area in
                VideoPlayer(player: player)
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel(t("Video: {name}", ["name": name]))
                    .accessibilityIdentifier("video-alone")
                    .simultaneousGesture(DragGesture(minimumDistance: Space.xl).onEnded { value in
                        guard value.startLocation.y < area.size.height - 2 * Touch.least else { return }
                        _ = pageOrDismiss(value)
                    })
            }
            .padding(.top, Touch.least + 2 * Space.xs)
        } else if failed {
            VStack(spacing: Space.s) {
                Text(file == nil ? t("This video could not be loaded.") : t("This video could not be played here."))
                // iOS's own bordered button, on purpose: on the viewer's black, outside the
                // theme as the picture is, its words white on the accent's faint tint (12.7:1
                // or more in every theme, ThemesTests), where `.borderedPrimary`'s grey of the
                // theme would stand out as a light pill by day.
                Button(t("Try again")) { attempt += 1 }.buttonStyle(.bordered)
            }
            .foregroundStyle(.white)
        } else {
            ProgressView(t("Loading…")).tint(.white).foregroundStyle(.white)
        }
    }

    /// Newer to the left, older to the right. No wrapping at either end.
    private func pageOrDismiss(_ value: DragGesture.Value) -> Bool {
        let across = value.translation.width
        if abs(value.translation.height) > abs(across),
           abs(value.translation.height) > 120 || abs(value.predictedEndTranslation.height) > 500 {
            dismiss()
            return true
        }
        guard abs(across) > abs(value.translation.height),
              abs(across) >= 70 || abs(value.predictedEndTranslation.width) >= 400,
              let move = across < 0 ? next : previous else { return false }
        player?.pause()
        move()
        return true
    }

    /// (Measured on the screen, not on the picture, which may be turned and zoomed.)
    private var drag: some Gesture {
        DragGesture(coordinateSpace: .global)
            .onChanged { value in
                if scale > 1 {
                    moved = CGSize(width: settledMove.width + value.translation.width,
                                   height: settledMove.height + value.translation.height)
                } else {
                    moved = value.translation
                }
            }
            .onEnded { value in
                if scale > 1 {
                    settledMove = moved
                } else if !pageOrDismiss(value) {
                    withAnimation(reduced ? nil : .snappy) { moved = .zero }
                }
            }
    }
}

/// What was said under a picture or a video, at its foot; all of a long one by scrolling.
private struct PictureCaption: View {
    let words: String
    @State private var high: CGFloat = 0

    var body: some View {
        ScrollView {
            Text(words)
                .font(.bodyMedium)
                .foregroundStyle(.white)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Space.l)
                .padding(.vertical, Space.s)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
                .accessibilityIdentifier("picture-caption")
        }
        .scrollBounceBehavior(.basedOnSize)
        .frame(height: min(high, 140))
        .background(.black)
    }
}

/// How many times its size as it fits upright a picture of `size` is shown on its side, to be
/// as large as fits in `area` that way (as the web's viewer has it, `.sideways`).
func sidewaysFit(_ area: CGSize, _ size: CGSize) -> CGFloat {
    guard size.width > 0, size.height > 0, area.width > 0, area.height > 0 else { return 1 }
    let upright = min(area.width / size.width, area.height / size.height)
    let onItsSide = min(area.width / size.height, area.height / size.width)
    return onItsSide / upright
}

private extension View {
    /// A tool's drawing on the bar over a picture by itself, as large as a touch needs.
    func toolSized() -> some View {
        font(.titleLarge).frame(width: Touch.least, height: Touch.least).contentShape(Rectangle())
    }
}
