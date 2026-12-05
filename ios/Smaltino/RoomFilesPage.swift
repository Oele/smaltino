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

    init?(_ body: EventBody) {
        guard case let .media(kind, _, _, filename, source, thumbnail, _, size, _, _, _, voice, _) = body else { return nil }
        self.kind = kind
        self.filename = filename
        self.source = source
        self.thumbnail = thumbnail
        self.size = size
        self.voice = voice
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
    /// Goes to a message of the conversation that the room's info was opened from, by its
    /// event ID, leaving the info: there however far back it lies, or in its thread. Set
    /// where the info is opened over a conversation; none elsewhere.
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
/// a time, and further back when asked. A touch on a picture shows it by itself in the app's
/// own viewer, as one in the conversation (OwnPicture.swift, `PictureAlone`); on anything
/// else it fetches it and shows it as the system shows such a file, by itself, to share or
/// keep from there; "Show in conversation" under it goes to the message it came with. As on
/// Android (ui/RoomDetails.kt, RoomFiles): a flat list, as the room's people are, each file a
/// row of two lines (`ListRow`) with its thumbnail, and the way to its message under its
/// words. A long press on a picture or a video offers its details (MediaDetails.swift), as
/// its message's actions do: Quick Look, which shows a video by itself, has no room for them.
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
                ForEach(files ?? [], id: \.eventId) { file in
                    if let shared = Shared(file.body) {
                        row(file, shared)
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
        .fullScreenCover(item: $alone) { alone in
            let file = alone.file
            PictureAlone(session: session,
                         shown: .media(file.body, sender: file.sender.displayName ?? localpart(file.sender.userId), sent: file.timestamp),
                         name: pictureName(file.body), backTo: roomName)
        }
        .sheet(item: $detailing) { detailing in
            let file = detailing.file
            NavigationStack {
                MediaDetails(session: session, sender: file.sender.displayName ?? localpart(file.sender.userId),
                             sent: file.timestamp, media: file.body)
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(t("Close")) { self.detailing = nil }.accessibilityIdentifier("details-close")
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
        let thumbnail = FileThumbnail(session: session, file: file, shared: shared, fetching: fetching == file.eventId)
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

    /// What a picture is called: its words, else its file name.
    private func pictureName(_ body: EventBody) -> String {
        guard case let .media(_, text, _, filename, _, _, _, _, _, _, _, _, _) = body else { return "" }
        return text.isEmpty ? filename : text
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
        if shared.kind == .image {
            alone = Detailing(file: file)
            return
        }
        guard fetching == nil else { return }
        fetching = file.eventId
        Task {
            looking = await session.file(shared.source, named: shared.filename)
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
    @State private var picture: UIImage?

    var body: some View {
        // (Kept outside the roles: iOS's own fill under a file's picture, as the system's grounds
        // are kept (design step 9, Q1), and the drawing of a file without one, not words.)
        ZStack {
            Color(.tertiarySystemFill)
            if let picture {
                Image(uiImage: picture).resizable().scaledToFill()
            } else {
                Image(systemName: symbol).font(.title3).foregroundStyle(Theme.onSurfaceVariant)
            }
            if fetching { ProgressView() }
        }
        .accessibilityHidden(true)
        .task(id: file.eventId) {
            guard let small = shared.thumbnail ?? (shared.kind == .image ? shared.source : nil) else { return }
            picture = await session.picture(small)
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
