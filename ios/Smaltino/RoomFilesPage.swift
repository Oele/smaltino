import QuickLook
import SwiftUI

/// What a file of a room is, by name: the core's `EventBody.media`.
private struct Shared {
    let kind: MediaKind
    let filename: String
    let source: String
    let thumbnail: String?
    let size: UInt64?
    let voice: Bool
    /// Whether it is an SVG drawing without a small version, which is drawn here; and whether
    /// it is one that could not be drawn, a file here (Svg.swift).
    let drawn: Bool
    let undrawn: Bool

    @MainActor
    init?(_ body: EventBody) {
        guard case let .media(kind, _, _, filename, source, thumbnail, mime, size, _, _, _, voice, _) = body else { return nil }
        self.kind = kind
        self.filename = filename
        self.source = source
        self.thumbnail = thumbnail
        self.size = size
        self.voice = voice
        drawn = kind == .image && thumbnail == nil && Svg.isSvg(mime)
        undrawn = kind == .image && !Svg.shown(mime: mime, thumbnail: thumbnail, source: source)
    }

    /// What kind of thing it is, in a word.
    var called: String {
        switch kind {
        case .image: t("Picture")
        case .video: t("Video")
        case .audio: voice ? t("Voice message") : t("Sound")
        case .file: t("File")
        }
    }
}

private struct ShowInConversationKey: EnvironmentKey {
    static let defaultValue: ((String) -> Void)? = nil
}

extension EnvironmentValues {
    /// Opens an event in its conversation. Room info dismisses itself before following it.
    var showInConversation: ((String) -> Void)? {
        get { self[ShowInConversationKey.self] }
        set { self[ShowInConversationKey.self] = newValue }
    }
}

/// A file of the room whose details are looked at.
private struct Detailing: Identifiable {
    let file: RoomFile
    var id: String { file.eventId }
}

/// Every picture, video, sound and file sent into the room, latest first, as the core finds
/// them (in an encrypted room it looks through what the device holds): a page of history at
/// a time, and further back when asked. A touch opens the same viewer as the conversation.
/// "Show in conversation" under a file goes to the message it came with. As on
/// Android (ui/RoomDetails.kt, RoomFiles): a flat list, as the room's people are, each file a
/// row of two lines (`ListRow`) with its thumbnail, and the way to its message under its
/// words. A long press on a picture or a video offers its details (MediaDetails.swift), as
/// its message's actions do.
struct RoomFilesPage: View {
    let session: Session
    let roomId: String
    @Environment(\.showInConversation) private var showInConversation

    /// The files found so far; nil until the first were looked for.
    @State private var files: [RoomFile]?
    /// What the core wants back to look for older ones; nil at the room's beginning.
    @State private var more: String?
    @State private var busy = false
    @State private var problem: String?
    /// The message whose file is being fetched.
    @State private var fetching: String?
    /// A file, fetched, while it is looked at.
    @State private var looking: URL?
    /// Where the files were last looked for from (nil: the latest), and the file that could
    /// not be fetched last: what "Try again" does again.
    @State private var asked: String?
    @State private var failedFile: RoomFile?
    /// The picture or video whose details are open.
    @State private var detailing: Detailing?
    /// The picture shown by itself.
    @State private var alone: Detailing?
    /// The message to go to once the picture is put away ("Show in conversation" over it).
    @State private var goingTo: String?

    var body: some View {
        List {
            Group {
                // (Could not be had: said, with the way to ask the server again; a file that could
                // not be fetched, with the way to fetch it again.)
                if let problem {
                    ErrorText(problem, id: "files-problem") { Task { await again() } }
                        .stateInset()
                        .listRowSeparator(.hidden)
                }
                // While they are looked for: rows with a small square picture, as the files' are.
                if files == nil && problem == nil {
                    LoadingRows(shape: .thumbnail, words: t("Looking for files…")).stateRow()
                }
                let offeredBy = offerBy
                ForEach(files ?? [], id: \.eventId) { file in
                    if let shared = Shared(file.body) {
                        row(file, shared)
                        // The choice of when pictures show, by the latest that waits (MediaOffer.swift).
                        if file.eventId == offeredBy {
                            MediaOffer(session: session)
                                .padding(.horizontal, Space.l)
                                .padding(.vertical, Space.xs)
                                .listRowInsets(EdgeInsets())
                                .listRowSeparator(.hidden)
                        }
                    }
                }
                if let files, !files.isEmpty, let more {
                    Button(busy ? t("Looking…") : t("Look further back")) { Task { await load(from: more) } }
                        .disabled(busy)
                        .frame(minHeight: Touch.least)
                        .listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
                        .listRowSeparator(.hidden)
                        .accessibilityIdentifier("files-further")
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        // None (among the latest, or at all): a page that says so, with the way further back
        // where there is more.
        .emptyPage(files?.isEmpty == true && problem == nil,
                   more != nil ? t("No files among the latest messages.") : t("Nothing has been shared here yet."),
                   symbol: "doc.on.doc",
                   action: further,
                   id: "files-none")
        // (More files, from further back, come in as rows do: `listMotion`.)
        .listMotion((files ?? []).map(\.eventId))
        .navigationTitle(t("Files"))
        .navigationBarTitleDisplayMode(.inline)
        .task { if files == nil { await load(from: nil) } }
        .looksAtFile($looking)
        .fullScreenCover(item: $alone, onDismiss: {
            if let goingTo { showInConversation?(goingTo) }
            goingTo = nil
        }) { alone in
            RoomMediaViewer(session: session, items: media(including: alone.id), initial: alone.id, backTo: roomName,
                            roomId: roomId, goingTo: $goingTo)
        }
        .sheet(item: $detailing) { detailing in
            let file = detailing.file
            NavigationStack {
                MediaDetails(session: session, sender: file.sender.displayName ?? localpart(file.sender.userId),
                             sent: file.timestamp, media: file.body)
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(t("Close")) { self.detailing = nil }.onGlass().accessibilityIdentifier("details-close")
                        }
                    }
            }
        }
    }

    /// One file: a row of two lines, with its thumbnail and what is known of it (what it is,
    /// how large, who sent it and when); a touch shows it by itself. Under its words the way to
    /// the message it came with, in the conversation, as on Android.
    private func row(_ file: RoomFile, _ shared: Shared) -> some View {
        let sender = file.sender.displayName ?? localpart(file.sender.userId)
        let size = shared.size.map { ", \(fileSize($0))" } ?? ""
        let hidden = MediaWaiting(file.body, own: file.sender.userId == session.userId, roomIsPublic: isPublic) != nil
        let thumbnail = FileThumbnail(session: session, file: file, shared: shared, fetching: fetching == file.eventId, hidden: hidden)
        return VStack(alignment: .leading, spacing: 0) {
            ListRow(shared.filename, supporting: "\(shared.called)\(size) · \(sender) · \(dayLabel(file.timestamp))",
                    leading: .thumbnail(AnyView(thumbnail)), density: .twoLine) { look(at: shared, of: file) }
                .accessibilityHint(t("Look at it by itself"))
                .accessibilityIdentifier("room-file")
                // A picture's or a video's details, after a long press (as from its message).
                .contextMenu {
                    if shared.kind == .image || shared.kind == .video {
                        Button { detailing = Detailing(file: file) } label: { Label(t("Details"), systemImage: "info.circle") }
                            .accessibilityIdentifier("file-details")
                    }
                }
            if let showInConversation {
                Button { showInConversation(file.eventId) } label: { Text(t("Show in conversation")).touchArea(rising: Space.xxs) }
                    .buttonStyle(.borderless)
                    .font(.labelLarge)
                    .padding(.leading, Space.l + Leading.thumbnailSize + Space.l)
                    .padding(.bottom, Space.s)
                    .accessibilityLabel("\(t("Show in conversation")): \(shared.filename)")
                    .accessibilityIdentifier("file-in-conversation")
            }
        }
        .listRowInsets(EdgeInsets())
        .listRowSeparator(.hidden)
    }

    /// The room's name, which back from a picture by itself leads to.
    private var roomName: String? {
        session.rooms.first { $0.id == roomId }.map { $0.name.isEmpty ? t("Unnamed room") : $0.name }
    }

    private var isPublic: Bool { session.watch(roomId).room?.isPublic ?? true }

    /// The file the choice of when pictures show is offered by, while it is offered: the
    /// latest picture or video that waits (files are listed newest first). As on Android and
    /// the web.
    private var offerBy: String? {
        guard mediaOffered() else { return nil }
        return files?.first { file in
            guard case let .media(kind, _, _, _, _, _, _, _, _, _, _, _, _) = file.body, kind == .image || kind == .video else { return false }
            return MediaWaiting(file.body, own: file.sender.userId == session.userId, roomIsPublic: isPublic) != nil
        }?.eventId
    }

    /// Files are listed newest first. Show only those already listed. A tap requests
    /// that file, without also revealing any other picture that waits to be asked for.
    private func media(including id: String) -> [RoomMedia] {
        return (files ?? []).reversed().compactMap { file in
            RoomMedia(id: file.eventId, eventId: file.eventId, body: file.body, words: file.words, sender: file.sender.displayName ?? localpart(file.sender.userId),
                      sent: file.timestamp, own: file.sender.userId == session.userId, roomIsPublic: isPublic,
                      requested: file.eventId == id)
        }
    }

    /// The way further back, as the empty page's action, where there is more.
    private var further: (title: String, act: () -> Void)? {
        guard let more else { return nil }
        return (title: busy ? t("Looking…") : t("Look further back"), act: { Task { await load(from: more) } })
    }

    /// Does again what could not be done: a file that could not be fetched is fetched again
    /// (the one last touched); otherwise the server is asked again, from where it was.
    private func again() async {
        if let failed = failedFile {
            problem = nil
            failedFile = nil
            if let shared = Shared(failed.body) { look(at: shared, of: failed) }
            return
        }
        await load(from: files == nil ? nil : asked)
    }

    private func load(from: String?) async {
        busy = true
        problem = nil
        failedFile = nil
        asked = from
        do {
            let found = try await session.client.roomFiles(roomId: roomId, more: from)
            files = from == nil ? found.files : (files ?? []) + found.files
            more = found.more
        } catch {
            problem = said(error)
        }
        busy = false
    }

    private func look(at shared: Shared, of file: RoomFile) {
        // A touch on a picture or video that waits to be asked for is the asking: it shows from
        // then on, here and in the conversation, as one asked for there does (PictureRules.swift).
        if shared.kind == .image || shared.kind == .video { Shown.shared.ask(for: shared.source) }
        if shared.kind == .image && !shared.undrawn || shared.kind == .video {
            alone = Detailing(file: file)
            return
        }
        guard fetching == nil else { return }
        fetching = file.eventId
        Task {
            looking = await session.file(shared.source, named: shared.undrawn ? Svg.named(shared.filename) : shared.filename)
            if looking == nil {
                problem = t("The file could not be fetched.")
                failedFile = file
            }
            fetching = nil
        }
    }
}

/// The small picture of a file of the room, at the start of its row: of the picture itself,
/// or a drawing of what kind of file it is; with a spinner over it while it is fetched.
private struct FileThumbnail: View {
    let session: Session
    let file: RoomFile
    let shared: Shared
    let fetching: Bool
    let hidden: Bool
    @State private var picture: UIImage?

    var body: some View {
        // (Kept outside the roles: iOS's own fill under a file's picture, as the system's grounds
        // are kept (design step 9, Q1), and the drawing of a file without one, not words.)
        ZStack {
            Color(.tertiarySystemFill)
            if !hidden, let picture {
                Image(uiImage: picture).resizable().scaledToFill()
            } else {
                Image(systemName: symbol).font(.title3).foregroundStyle(Theme.onSurfaceVariant)
            }
            if fetching { ProgressView() }
        }
        .accessibilityHidden(true)
        .task(id: hidden ? nil : file.eventId) {
            guard !hidden, let small = shared.thumbnail ?? (shared.kind == .image && !shared.undrawn ? shared.source : nil) else { return }
            // (An SVG drawing without a small version, drawn as the conversation draws it.)
            picture = shared.drawn ? await session.drawing(small, side: Svg.smallSide) : await session.picture(small)
        }
    }

    private var symbol: String {
        switch shared.kind {
        case .image: "photo"
        case .video: "film"
        case .audio: "waveform"
        case .file: "doc"
        }
    }
}
