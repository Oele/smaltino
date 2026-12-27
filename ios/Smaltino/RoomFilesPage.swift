import QuickLook
import SwiftUI

/// What a file of a room is, by name: the core's `EventBody.media`.
private struct Shared: Identifiable {
    let file: RoomFile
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

    var id: String { file.id }
    /// Whether it is a picture or a video: among those alone, and looked at in the app's viewer.
    var seen: Bool { kind == .image || kind == .video }

    @MainActor
    init?(_ file: RoomFile) {
        guard case let .media(kind, _, _, filename, source, thumbnail, mime, size, _, _, _, voice, _) = file.body else { return nil }
        self.file = file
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

/// What was sent in one month, as the clock of this device has it, with its year.
private struct FileMonth: Identifiable {
    /// When it began.
    let id: Date
    let files: [Shared]

    var title: String {
        id.formatted(Date.FormatStyle().month(.wide).year().locale(Locale(identifier: Language.current)))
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
    var id: String { file.id }
}

/// Every picture, video, sound and file sent into the room, latest first, as the core finds
/// them (in an encrypted room it looks through what the device holds): a page of history at
/// a time, and further back when asked. A touch opens the same viewer as the conversation.
/// "Show in conversation" beside a file goes to the message it came with. As on
/// Android (ui/RoomDetails.kt, RoomFiles): by the month they were sent in, all of them in a flat
/// list, as the room's people are, each file a row of two lines (`ListRow`) with its thumbnail,
/// and the way to its message under its words; or the pictures and videos alone, as squares. A
/// long press on a picture or a video offers its details (MediaDetails.swift), as its
/// message's actions do.
struct RoomFilesPage: View {
    let session: Session
    let roomId: String
    @Environment(\.showInConversation) private var showInConversation

    /// Whether the pictures and videos alone are shown, as squares.
    @State private var squares = false
    /// The files found so far; nil until the first were looked for.
    @State private var files: [RoomFile]?
    /// What the core wants back to look for older ones; nil at the room's beginning.
    @State private var more: String?
    @State private var busy = false
    @State private var problem: String?
    /// The file that is being fetched.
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

    /// What is shown of what was found so far, each month once, also where a message reached the
    /// server late; within it, as the server has them.
    private var months: [FileMonth] {
        let shown = (files ?? []).compactMap { Shared($0) }.filter { !squares || $0.seen }
        let sent = Dictionary(grouping: shown) { shared in
            let at = Date(timeIntervalSince1970: Double(shared.file.timestamp) / 1000)
            return Calendar.current.dateInterval(of: .month, for: at)?.start ?? at
        }
        return sent.map { FileMonth(id: $0.key, files: $0.value) }.sorted { $0.id > $1.id }
    }

    var body: some View {
        let months = months
        VStack(spacing: 0) {
            Picker(t("Files"), selection: $squares) {
                Text(t("All")).tag(false)
                Text(t("Pictures and videos")).tag(true)
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("files-which")
            .chipsAtLargeText(t("Files"), id: "files-which", options: [(false, t("All")), (true, t("Pictures and videos"))],
                              chosen: squares) { squares = $0 }
            .padding(.horizontal, Space.l)
            .padding(.vertical, Space.s)
            Group {
                if squares { grid(months) } else { list(months) }
            }
            // None (among the latest, or at all): a page that says so, with the way further back
            // where there is more.
            .emptyPage(files != nil && months.isEmpty && problem == nil,
                       files?.isEmpty == true && more == nil ? t("Nothing has been shared here yet.")
                           : squares ? t("No pictures or videos among the latest messages.")
                           : t("No files among the latest messages."),
                       symbol: squares ? "photo.on.rectangle" : "doc.on.doc",
                       action: further,
                       id: "files-none")
        }
        .background(PageGround().ignoresSafeArea(edges: .vertical))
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

    /// (Could not be had: said, with the way to ask the server again; a file that could not be
    /// fetched, with the way to fetch it again.)
    @ViewBuilder private var trouble: some View {
        if let problem {
            ErrorText(problem, id: "files-problem") { Task { await again() } }
                .stateInset()
                .listRowSeparator(.hidden)
        }
    }

    @ViewBuilder private var older: some View {
        if files?.isEmpty == false, let further {
            Button(further.title, action: further.act)
                .disabled(busy)
                .frame(minHeight: Touch.least)
                .listRowInsets(EdgeInsets(top: 0, leading: Space.l, bottom: 0, trailing: Space.l))
                .listRowSeparator(.hidden)
                .accessibilityIdentifier("files-further")
        }
    }

    private func list(_ months: [FileMonth]) -> some View {
        let offeredBy = offerBy
        return List {
            Group {
                trouble
                // While they are looked for: rows with a small square picture, as the files' are,
                // under the place of the first month, so that they do not move as they come.
                if files == nil && problem == nil {
                    Section {
                        LoadingRows(shape: .thumbnail, words: t("Looking for files…")).stateRow()
                    } header: {
                        SectionHeader(" ").accessibilityHidden(true)
                    }
                }
                ForEach(months) { month in
                    Section {
                        ForEach(month.files) { shared in
                            row(shared)
                            // The choice of when pictures show, by the latest that waits (MediaOffer.swift).
                            if shared.id == offeredBy {
                                MediaOffer(session: session)
                                    .padding(.horizontal, Space.l)
                                    .padding(.vertical, Space.xs)
                                    .listRowInsets(EdgeInsets())
                                    .listRowSeparator(.hidden)
                            }
                        }
                    } header: {
                        SectionHeader(month.title).accessibilityIdentifier("files-month")
                    }
                }
                older
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        // (More files, from further back, come in as rows do: `listMotion`.)
        .listMotion((files ?? []).map(\.id))
    }

    /// The pictures and videos in squares, in one lazy grid: a month with many of them fetches
    /// only what comes in sight.
    private func grid(_ months: [FileMonth]) -> some View {
        let offeredBy = offerBy
        return ScrollView {
            trouble.padding(.horizontal, Space.l)
            if files == nil && problem == nil { LoadingRows(shape: .thumbnail, words: t("Looking for files…")) }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 96), spacing: Space.xs)], spacing: Space.xs) {
                ForEach(months) { month in
                    Section {
                        ForEach(month.files) { square($0) }
                    } header: {
                        VStack(alignment: .leading, spacing: 0) {
                            SectionHeader(month.title)
                                .padding(.horizontal, -Space.l)
                                .accessibilityIdentifier("files-month")
                            // (Over the month of the one that waits: a square has no room for it,
                            // nor does iOS's grid have rows of another kind among its squares.)
                            if month.files.contains(where: { $0.id == offeredBy }) {
                                MediaOffer(session: session).padding(.vertical, Space.xs)
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, Space.l)
            if !months.isEmpty { older }
        }
        .surfaces()
    }

    private func thumbnail(_ shared: Shared) -> FileThumbnail {
        FileThumbnail(session: session, shared: shared, fetching: fetching == shared.id,
                      hidden: MediaWaiting(shared.file.body, own: shared.file.sender.userId == session.userId, roomIsPublic: isPublic) != nil)
    }

    private func details(_ shared: Shared) -> some View {
        Button { detailing = Detailing(file: shared.file) } label: { Label(t("Details"), systemImage: "info.circle") }
            .accessibilityIdentifier("file-details")
    }

    /// A picture or video as a square among the others: a touch shows it by itself, a long press
    /// offers its details and the way to its message.
    private func square(_ shared: Shared) -> some View {
        let sender = shared.file.sender.displayName ?? localpart(shared.file.sender.userId)
        return Button { look(at: shared) } label: {
            Color.clear.aspectRatio(1, contentMode: .fit)
                .overlay { thumbnail(shared) }
                .clipShape(RoundedRectangle(cornerRadius: Radius.s))
                .overlay(alignment: .bottomTrailing) {
                    if shared.kind == .video {
                        Image(systemName: "play.circle.fill")
                            .font(.titleLarge)
                            .foregroundStyle(Theme.onSurface, Theme.surface)
                            .padding(Space.xs)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel("\(shared.called), \(shared.filename), \(sender), \(dayLabel(shared.file.timestamp))")
        .accessibilityHint(t("Look at it by itself"))
        .accessibilityIdentifier("file-square")
        .contextMenu {
            details(shared)
            if let showInConversation {
                Button { showInConversation(shared.file.eventId) } label: { Label(t("Show in conversation"), systemImage: "text.bubble") }
                    .accessibilityIdentifier("file-in-conversation")
            }
        }
    }

    /// One file: a row of two lines, with its thumbnail and what is known of it (what it is,
    /// how large, who sent it and when); a touch shows it by itself. At its end the way to
    /// the message it came with, in the conversation, as on Android.
    private func row(_ shared: Shared) -> some View {
        let file = shared.file
        let sender = file.sender.displayName ?? localpart(file.sender.userId)
        let size = shared.size.map { ", \(fileSize($0))" } ?? ""
        let way = showInConversation.map { show in
            AnyView(Button { show(file.eventId) } label: { Image(systemName: "text.bubble").touchArea() }
                .buttonStyle(.borderless)
                .accessibilityLabel("\(t("Show in conversation")): \(shared.filename)")
                .accessibilityIdentifier("file-in-conversation"))
        }
        return ListRow(shared.filename, supporting: "\(shared.called)\(size) · \(sender) · \(dayLabel(file.timestamp))",
                       leading: .thumbnail(AnyView(thumbnail(shared))), trailing: way.map { .control($0) } ?? .none, density: .twoLine) { look(at: shared) }
            .accessibilityHint(t("Look at it by itself"))
            .accessibilityIdentifier("room-file")
            // A picture's or a video's details, after a long press (as from its message).
            .contextMenu {
                if shared.seen { details(shared) }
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
            Shared(file)?.seen == true && MediaWaiting(file.body, own: file.sender.userId == session.userId, roomIsPublic: isPublic) != nil
        }?.id
    }

    /// Files are listed newest first. Show only those already listed: the oldest message first,
    /// and several of one message in the order they were sent in. A tap requests
    /// that file, without also revealing any other picture that waits to be asked for.
    private func media(including id: String) -> [RoomMedia] {
        var messages: [[RoomFile]] = []
        for file in files ?? [] {
            if messages.last?.first?.eventId == file.eventId { messages[messages.count - 1].append(file) } else { messages.append([file]) }
        }
        return messages.reversed().joined().compactMap { file in
            RoomMedia(id: file.id, eventId: file.eventId, body: file.body, words: file.words, sender: file.sender.displayName ?? localpart(file.sender.userId),
                      sent: file.timestamp, own: file.sender.userId == session.userId, roomIsPublic: isPublic,
                      requested: file.id == id, together: file.together.map(oneLine))
        }
    }

    /// The way further back, where there is more: under what is shown, and as the empty page's
    /// action.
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
            if let shared = Shared(failed) { look(at: shared) }
            return
        }
        await load(from: files == nil ? nil : asked)
    }

    private func load(from: String?) async {
        guard !busy else { return }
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

    private func look(at shared: Shared) {
        let file = shared.file
        // A touch on a picture or video that waits to be asked for is the asking: it shows from
        // then on, here and in the conversation, as one asked for there does (PictureRules.swift).
        if shared.seen { Shown.shared.ask(for: shared.source) }
        if shared.kind == .image && !shared.undrawn || shared.kind == .video {
            alone = Detailing(file: file)
            return
        }
        guard fetching == nil else { return }
        fetching = file.id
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

/// The small picture of a file of the room, at the start of its row or as its square: of the
/// picture itself, or a drawing of what kind of file it is; with a spinner over it while it is fetched.
private struct FileThumbnail: View {
    let session: Session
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
        .task(id: hidden ? nil : shared.id) {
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
