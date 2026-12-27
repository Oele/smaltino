import SwiftUI

/// What the box is writing: a new message, an answer to one, or new words for one.
enum Draft {
    case new
    case reply(Message)
    case edit(Message)

    var isNew: Bool { if case .new = self { true } else { false } }
    var isEdit: Bool { if case .edit = self { true } else { false } }
    var replyId: String? { if case let .reply(message) = self { message.id } else { nil } }

    /// What is answered or corrected, as the card in the box shows it: a heading, and the words.
    var card: (heading: String, words: String?)? {
        switch self {
        case .new: nil
        case let .reply(to): (to.who, preview(to).isEmpty ? t("a message") : preview(to))
        case .edit: (t("Editing your message"), nil)
        }
    }

    /// What is answered or corrected, as it is read out.
    var line: String? {
        switch self {
        case .new: nil
        case let .reply(to):
            t("Replying to {who}: {text}", ["who": to.who, "text": preview(to).isEmpty ? t("a message") : preview(to)])
        case .edit: t("Editing your message")
        }
    }
}

/// Whether anything can be done with a message: a long press on one that offers nothing
/// does nothing.
func offers(_ message: Message) -> Bool {
    let (text, standIn) = messageText(message.body)
    return message.actionable || message.editable || (!text.isEmpty && !standIn)
}

/// What can be done with one message, offered after a long press on it: react, answer,
/// correct, copy, a link to it, choose it with others, its earlier versions, pin, forward,
/// a picture's or a video's details, report, delete. Only what the core says is possible
/// for this message is there. A flat sheet, as Android's and the other sheets of people and
/// rooms (`ListRow`): which message it is about, the reactions one touch away over a line, then a row of one line for
/// each thing to do, with its drawing; reporting and deleting in the error colour.
struct MessageActions: View {
    let message: Message
    let mayDeleteOthers: Bool
    let react: (String, String?) -> Void
    let reply: () -> Void
    let edit: () -> Void
    let delete: (String) -> Void
    /// What else the conversation does with a message (MessageWork.swift): a link to it,
    /// choosing, versions, pinning, forwarding, reporting. Without it, none of those.
    var work: MessageWork?
    /// What the user may add to the room, by its power levels (`Conversation.posting`):
    /// answering and correcting go with writing, and reacting is offered only where the
    /// user may.
    var posting = Posting(mayPost: true, mayReact: true, heldBack: false)

    @Environment(\.dismiss) private var dismiss
    /// Suspended: what others would see (an answer, a reaction, an edit, a pin, a forward) is
    /// not offered; the rest is (Restricted.swift).
    @Environment(\.suspended) private var suspended
    /// The room and account the message is in, for the emoji picked most often.
    @Environment(\.emojiHome) private var home
    /// Opens the thread under a message, where there are threads (ThreadView.swift).
    @Environment(\.openThread) private var openThread
    /// The emoji picked most often, as they were when this opened (Emojis.kept): the reactions
    /// one touch away come from them. Until the account's are read, this device's own for the
    /// account, as they were when this opened (`home` is not there before).
    @State private var often: [String]?
    @State private var confirming = false
    /// Why the message is deleted, if the user says.
    @State private var deletionReason = ""
    /// What is shown in place of the list of things to do, once one of them asked for it.
    @State private var further: Further?

    /// What takes the place of the list of things to do.
    private enum Further {
        case versions([MessageVersion])
        case forwarding
        case reporting
        case polling
        case details
        case source(EventSource)
    }

    private var words: (text: String, standIn: Bool) { messageText(message.body) }
    private var copiesText: Bool { !words.text.isEmpty && !words.standIn }
    /// The block of code in it, where it holds exactly one: copied by itself, as the button
    /// in the block does (MessageWords.swift, `CopyCode`). Of several, each has only its
    /// button. As on the web and Android.
    private var onlyCode: String? {
        guard copiesText else { return nil }
        let blocks = codeBlocks(message.body)
        return blocks.count == 1 ? blocks[0] : nil
    }
    /// The links in it that can be taken by themselves: each one, when there are a few. Of
    /// what its writer hid, only what is in sight: `message.links` has no others here.
    private var links: [String] {
        words.standIn ? [] : Array((message.links?.map(\.url) ?? addresses(in: words.text).map(\.url.absoluteString)).uniqued().prefix(4))
    }
    /// What the conversation does with a message that is with the server.
    private var more: MessageWork? { message.actionable ? work : nil }
    /// Whether it can be sent on: there is another conversation to send it to.
    private var forwards: Bool { more?.elsewhere.isEmpty == false && forwardable(message) }
    private var editsPoll: Bool { !suspended && more?.mayEditPoll(message) == true }
    /// What is said in it, in the box; a poll has a form of its own.
    private var edits: Bool {
        if case .poll = message.body { return false }
        return message.editable && !suspended && posting.mayPost
    }
    private var versioned: Bool { more != nil && message.edited }
    /// Whether it is pinned, for those who may change that; nil for everyone else.
    private var pinned: Bool? {
        guard let now = more?.pins, now.mayChange, let eventId = message.eventId else { return nil }
        return now.messages.contains { $0.eventId == eventId }
    }
    /// The server takes a report only of a message it has, from someone in the room.
    private var reports: Bool { more?.inRoom == true && !message.isOwn && message.eventId != nil }
    /// A picture or a video, whose details are looked at here (MediaDetails.swift): Quick
    /// Look, which shows a video by itself, has no room for them (a picture's are on the bar
    /// over it by itself as well).
    private var detailed: Bool {
        guard message.actionable, case let .media(kind, _, _, _, _, _, _, _, _, _, _, _, _) = message.body else { return false }
        return kind == .image || kind == .video
    }
    /// One's own, and anyone's for those who keep order in the room.
    private var deletes: Bool { (message.isOwn || mayDeleteOthers) && message.actionable }
    /// With developer mode on (Sources.swift): its source, once it is with the server.
    private var sourced: Bool { more != nil && DeveloperMode.shared.on }

    /// The height of the list of things to do, near enough, in rows of the size the text
    /// is set to: the sheet stands as high as they need, so that all of them are in sight.
    private var fitting: PresentationDetent {
        // (Choosing and forwarding come together; replying in a thread is offered with
        // replying, where there is a thread to reply in.)
        let count = [message.actionable, edits || editsPoll, copiesText, onlyCode != nil, more != nil, forwards, forwards, versioned,
                     pinned != nil, detailed, sourced, reports, deletes, message.actionable && work != nil].filter { $0 }.count + links.count
        let row = UIFontMetrics.default.scaledValue(for: RowDensity.oneLine.height)
        // (Under them, room for the sheet's round corners.)
        return .height(CGFloat(count) * row + (message.actionable ? row + 1 : 0)
            + UIFontMetrics.default.scaledValue(for: RowDensity.twoLine.height) + Space.xl)
    }

    var body: some View {
        Group {
            switch further {
            case nil:
                actions
            case let .versions(versions):
                NavigationStack {
                    EarlierVersions(versions: versions)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("versions-close")
                            }
                        }
                }
            case .forwarding:
                NavigationStack {
                    if let work, let session = work.session {
                        ChooseRooms(session: session, rooms: work.elsewhere, way: .forward) { rooms, words in
                            work.forward([message.id], to: rooms, after: words)
                            dismiss()
                        }
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("forward-cancel")
                            }
                        }
                    }
                }
            case .reporting:
                ReportingMessage(message: message, cancel: { further = nil }) { reason, ignore in
                    work?.report(message, reason: reason, ignore: ignore)
                    dismiss()
                }
            case .polling:
                if let work { PollSheet(changing: message, work: work) }
            case .details:
                NavigationStack {
                    MediaDetails(session: work?.session, sender: message.who, sent: message.timestamp, media: message.body)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("details-close")
                            }
                        }
                }
            case let .source(source):
                NavigationStack {
                    EventSourcePage(source: source)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("source-close")
                            }
                        }
                }
            }
        }
        // As high as what there is to do; all the way up for what takes its place.
        .presentationDetents(further == nil ? [fitting, .large] : [.large])
        .presentationDragIndicator(.visible)
        .onAppear {
            if often == nil { often = Emojis.ownList(of: home?.session) }
        }
        .task { if let more { await more.askPins() } }
        .task { if message.actionable, let kept = await Emojis.kept(by: home?.session) { often = kept } }
    }

    private var actions: some View {
        let text = words.text
        let links = self.links
        let code = onlyCode
        return List {
            Group {
                // Which message it is about: who sent it, when, and its first words.
                if let session = home?.session {
                    ListRow(message.who, supporting: preview(message),
                            leading: .picture(session, id: message.sender, name: message.who, mxc: message.senderAvatar),
                            trailing: .meta(readAt(message.timestamp)), preview: true)
                        .overlay(alignment: .bottom) { VStack(spacing: 0) { Divider() } }
                        .accessibilityIdentifier("actions-about")
                }
                if message.actionable && !suspended && posting.mayReact {
                    HStack(spacing: 0) {
                        // The emoji picked most often, then the usual ones (as on the web and
                        // Android), in title large as Android's (MessageActions.kt): they grow
                        // with the text, as far as six and the way to more fit across a
                        // device.
                        ForEach(Emojis.quickReactions(often ?? Emojis.ownList(of: home?.session)), id: \.self) { key in
                            Button {
                                // Picked, as one from all of them is: counted once more.
                                Emojis.pick(key, by: home?.session)
                                react(key, nil)
                                dismiss()
                            } label: {
                                Text(key).font(.titleLarge)
                                    // (Larger text makes them larger only so far, as a drawing:
                                    // at AX5 each filled its share of the row on the widest
                                    // iPhone, some 47 points of 52, touching the next.)
                                    .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                                    .frame(maxWidth: .infinity, minHeight: Touch.least)
                            }
                            .buttonStyle(.borderless)
                            .accessibilityLabel(t("React with {key}", ["key": key]))
                            .accessibilityIdentifier("react \(key)")
                        }
                        // Every emoji there is, and the room's own (EmojiPicker.swift).
                        MoreReactions { key, shortcode in
                            react(key, shortcode)
                            dismiss()
                        }
                    }
                    // (As high as a row, and a line across the sheet under them, as on Android.)
                    .padding(.horizontal, Space.s)
                    .frame(minHeight: RowDensity.oneLine.height)
                    // (In a stack of its own: in an overlay of a row, a divider stands upright.)
                    .overlay(alignment: .bottom) { VStack(spacing: 0) { Divider() } }
                    .listRowInsets(EdgeInsets())
                    .listRowSeparator(.hidden)
                }
                if message.actionable && !suspended && posting.mayPost {
                    action(t("Reply"), "arrowshape.turn.up.left", "action-reply") {
                        reply()
                        dismiss()
                    }
                }
                if edits {
                    action(t("Edit"), "pencil", "action-edit") {
                        edit()
                        dismiss()
                    }
                } else if editsPoll {
                    action(t("Edit poll"), "pencil", "action-edit-poll") { further = .polling }
                }
                if copiesText {
                    action(t("Copy text"), "doc.on.doc", "action-copy") {
                        // (What it hides with the marks that say so, not in the clear or not at
                        // all: `links` is there then. As on the web and Android.)
                        UIPasteboard.general.string = message.links == nil ? text : message.typed ?? text
                        dismiss()
                    }
                }
                if let code {
                    action(t("Copy code"), "chevron.left.forwardslash.chevron.right", "action-copy-code") {
                        UIPasteboard.general.string = code
                        work?.tell(t("Code copied."))
                        dismiss()
                    }
                }
                // A link in it can be taken by itself: each one, when there are a few.
                ForEach(links, id: \.self) { link in
                    let name = links.count == 1 ? t("Copy link")
                        : t("Copy link: {link}", ["link": String(link.components(separatedBy: "://").last?.prefix(32) ?? "")])
                    action(name, "link", "action-copy-link") {
                        UIPasteboard.general.url = URL(string: link)
                        dismiss()
                    }
                }
                // A link to the message itself, for others to open. (Each thing to do here is a
                // row of its own under an `if` of its own: rows that came from one `if` with
                // several in it, or from a view of its own that may have none, were made anew
                // as the size of text changed, and the accessibility audit at the end of a test,
                // which reads them at one size and looks for them at the others, found them cut
                // off: LargeText.swift, `BesideOrUnder`.)
                if let more {
                    action(t("Copy link to message"), "link.badge.plus", "action-permalink") {
                        Task {
                            if let link = await more.permalink(message) {
                                UIPasteboard.general.string = link
                                more.tell(t("Link copied."))
                            }
                            dismiss()
                        }
                    }
                }
                // Begins choosing several messages to forward together, with this one.
                if forwards && !suspended, let more {
                    action(t("Select"), "checkmark.circle", "action-select") {
                        more.chosen = [message.id]
                        dismiss()
                    }
                }
                // What a corrected message said before.
                if versioned, let more {
                    action(t("Earlier versions"), "clock.arrow.circlepath", "action-versions") {
                        Task {
                            if let versions = await more.versions(of: message) {
                                further = .versions(versions)
                            } else {
                                dismiss()
                            }
                        }
                    }
                }
                // Answering it in a thread of its own under it (ThreadView.swift), begun by the
                // first answer or gone on with, where there is a way into threads: after the
                // earlier versions and before pinning, as Android has it.
                if let openThread, message.actionable, let under = message.eventId {
                    action(t("Reply in thread"), "bubble.left.and.bubble.right", "action-thread") {
                        dismiss()
                        openThread(under)
                    }
                }
                if let more, let pinned, let eventId = message.eventId, !suspended {
                    action(pinned ? t("Unpin") : t("Pin"), pinned ? "pin.slash" : "pin", "action-pin") {
                        more.pin(eventId, !pinned)
                        dismiss()
                    }
                    .disabled(more.changingPins)
                }
                if forwards && !suspended {
                    action(t("Forward"), "arrowshape.turn.up.right", "action-forward") { further = .forwarding }
                }
                // A picture's or a video's details: who sent it and when, its name, kind, size,
                // width and height, a video's length and coding. Last of what leaves it as it is.
                if detailed {
                    action(t("Details"), "info.circle", "action-details") { further = .details }
                }
                // With developer mode on: the event as the server sent it, and decrypted.
                if sourced, let more {
                    action(t("View source"), "chevron.left.forwardslash.chevron.right", "action-source") {
                        Task {
                            if let source = await more.source(of: message) {
                                further = .source(source)
                            } else {
                                dismiss()
                            }
                        }
                    }
                }
                // To those who run the server; only someone else's message. (In the error colour,
                // as every Report is.)
                if reports {
                    action(t("Report"), "exclamationmark.bubble", "action-report", danger: true) {
                        further = .reporting
                    }
                }
                if deletes {
                    action(t("Delete"), "trash", "action-delete", danger: true) {
                        deletionReason = ""
                        confirming = true
                    }
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        // (Clear of the bar to drag it by, at the sheet's top.)
        .contentMargins(.top, Space.l, for: .scrollContent)
        .surfaces()
        .accessibilityLabel(t("Message actions"))
        // (Both of what it does in its title: iOS dims an alert's message by night.)
        .alert(t("Delete this message for everyone?") + "\n" + t("Others in the room can see the reason."), isPresented: $confirming) {
            TextField(t("Reason (optional)"), text: Binding(
                get: { deletionReason },
                set: { deletionReason = String($0.prefix(300)) }
            ))
            Button(t("Delete"), role: .destructive) {
                delete(deletionReason.trimmed)
                dismiss()
            }
            Button(t("Cancel"), role: .cancel) {}
        }
    }

    /// A thing to do: a row of one line with its drawing (`ListRow`), red where `danger`.
    private func action(_ label: String, _ image: String, _ id: String, danger: Bool = false, _ run: @escaping () -> Void) -> some View {
        ListRow(label, leading: .icon(image), density: .oneLine, danger: danger, action: run)
            .accessibilityIdentifier(id)
    }
}

/// Whether to report a message, asked in the place of what can be done with it: with why, and
/// whether to ignore who wrote it as well, which is off each time it is asked. (A sheet, not
/// an alert: an alert has no switch.) `report` is given both; `cancel` leads back.
private struct ReportingMessage: View {
    let message: Message
    let cancel: () -> Void
    let report: (String?, Bool) -> Void
    @State private var reason = ""
    @State private var ignore = false

    var body: some View {
        Asked(title: t("Report this message?"), cancel: cancel) {
            Text(t("It is reported to those who run your server. Nobody in the conversation is told."))
            Field(t("Reason (optional)"), text: $reason, id: "report-reason", limit: 300, row: true)
            ListRow(t("Also ignore this person"), supporting: message.sender,
                    trailing: .toggle(ignore, change: { ignore = $0 }), highlight: .card, wrap: true)
                .accessibilityIdentifier("report-ignore")
            Button(role: .destructive) {
                let why = String(reason.trimmed.prefix(300))
                report(why.isEmpty ? nil : why, ignore)
            } label: { DangerWords(t("Report")) }
                .accessibilityIdentifier("report-confirm")
        }
    }
}

/// What a message answers, at its top: who sent that, over a line or two of it, and its picture
/// small beside them, where it is one.
struct Quote: View {
    let session: Session
    let reply: ReplyPreview

    var body: some View {
        HStack(alignment: .top, spacing: Space.s) {
            InChat.onSurfaceVariant.frame(width: 2)
            if let picture = reply.picture { PictureBeside(session: session, picture: picture) }
            VStack(alignment: .leading, spacing: Space.xxs) {
                if let sender = reply.sender {
                    Text(sender).font(.bodySmall.weight(.semibold))
                }
                Text(reply.text.map(oneLine) ?? t("An earlier message"))
                    .font(.bodySmall)
                    .foregroundStyle(InChat.onSurfaceVariant)
                    .saidPreview(2)
            }
        }
        .padding(.vertical, Space.xxs)
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// The card at the top of the box for what is being answered or corrected: [heading] (who
/// sent it) over up to two lines of [words] (three at an accessibility size of text, where the
/// heading wraps), and a cross that gives it up. As Android's
/// (ui/Room.kt, `DraftCard`): rounded by 20 (the box's 28 less the 8 it stands in), on the
/// conversation's own ground set into the box's filled one (ComposerRow.swift), the words 16
/// points in from its edge, the cross a plain one at its top right, 44 points to touch.
///
/// At an accessibility size of text (LargeText.swift) the cross stands beside the words where
/// the longest word of the heading fits beside it, and over them, at the card's top right,
/// where it does not: the words then take the card's whole width under it, as iOS's large
/// title stands under a sheet's bar, rather than a name breaking beside it ("Bartholome",
/// "w"). And the card is no higher than `draftMostAtLargeText`, its words scrolling within it,
/// so that the box under it keeps room to write in with the keyboard up: at AX5 a name of two
/// lines over its message took that room (a field 27 points high was left in sight; with the
/// cross under the words, as on the web, 5). Below those sizes the cross stands beside the
/// words, at their top right, and the card is as high as they are. The same views at every
/// size, in the one layout (`CrossBesideOrOver`): its words in their scroll view below those
/// sizes too, where it does not scroll (LargeText.swift, `BesideOrUnder`, says why).
struct DraftCard: View {
    let heading: String
    let words: String?
    /// The whole of it, as it is read out.
    let line: String
    let cancel: () -> Void

    @Environment(\.dynamicTypeSize) private var size
    /// Whether the card has no room in the box (ComposerRow.swift).
    @Environment(\.cardDropped) private var dropped

    var body: some View {
        let large = size.isAccessibilitySize
        CrossBesideOrOver(most: draftMostAtLargeText, drawn: crossDrawn, large: large) {
            ScrollView {
                said
            }
            // (That it scrolls, shown as it comes; a card whose words fit does not.)
            .scrollIndicatorsFlash(onAppear: true)
            .scrollBounceBehavior(.basedOnSize)
            .scrollDisabled(!large)
            // (Another answer begins at its top again, and shows that it scrolls.)
            .id(line)
            // (Where the card has no room, its place without the button: hidden with the
            // card, the button was still found, at a place not shown.)
            if dropped {
                Color.clear.frame(width: 44, height: 44)
            } else {
                cross
            }
            HiddenWords(text: heading, font: .labelLarge)
            // (A line of them, hidden: how high one is.)
            Text(verbatim: "X").font(.labelLarge).hidden().accessibilityHidden(true)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.leading, Space.l)
        .padding(.top, Space.s)
        .padding(.bottom, Space.s)
        // The conversation's own ground, set into the box's, as on Android.
        .background(RoundedRectangle(cornerRadius: Radius.xl - Space.s).fill(InChat.surface))
    }

    /// Who sent it over the words, read out as one.
    private var said: some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            // (At an accessibility size of text, LargeText.swift, who sent it wraps, and
            // three lines of the message are kept, as the quote in a message keeps them.)
            Text(heading).font(.labelLarge).lines(1)
            if let words {
                Text(words).font(.bodyMedium).foregroundStyle(InChat.onSurfaceVariant).lines(2, large: previewLines)
            }
        }
        .padding(.top, Space.xxs)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(line)
        .accessibilityIdentifier("drafting")
    }

    /// The cross that gives it up.
    private var cross: some View {
        Button(action: cancel) {
            // (A drawing, not words: kept outside the type roles, as large at every size of
            // text.)
            Image(systemName: "xmark")
                .font(.system(size: crossDrawn))
                .foregroundStyle(InChat.onSurface)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(t("Cancel"))
        .accessibilityIdentifier("draft-cancel")
    }
}

/// How high the card of what is answered or corrected stands inside its edges at an
/// accessibility size of text, at most, in points (`DraftCard`): at AX5 a line and a half of
/// its words in sight, beside the cross or under it. With the keyboard up there is little
/// room: under a room's name of three lines in the band that stood under the bar (until
/// 2026-12-11; now the bar is one row), of each point the card
/// gives up the box under it gains half, and at this height keeps some 54 points of its words
/// in sight on an iPhone (43 at 126 points, 47 at 118).
let draftMostAtLargeText: CGFloat = 104

/// The size of the card's cross, at every size of text.
private let crossDrawn: CGFloat = 15

/// The card's words and its cross at an accessibility size of text (`DraftCard`): the cross
/// beside the words, at their top right, where the longest word of the heading fits beside
/// it, and otherwise over them, at the top right, the words under it across the whole width,
/// from under its drawing (`drawn` high, in the middle of the room it has to be touched in,
/// whose foot, where nothing is drawn, lies over the room above the words' first letters).
/// No higher than `most`: the words (in a scroll view) as high as they are, or as what is left,
/// cut through the middle of a line, which shows that there is more (cut under a line, the
/// words looked whole: "Ada", "The kiln", of a message of three lines). Its four parts, in this
/// order: the words, the cross, the heading's words one by one, hidden (`HiddenWords`,
/// LargeText.swift), whose widest says how wide its longest word is, and a line of the words,
/// hidden, which says how high one is. (The cross is laid over the words, where it is
/// touched.) Below the accessibility sizes (`large` false), the cross beside the words, and
/// the words as high as they are.
private struct CrossBesideOrOver: Layout {
    let most: CGFloat
    let drawn: CGFloat
    /// Whether the text is at an accessibility size.
    var large = true

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil }
            ?? subviews[0].sizeThatFits(.unspecified).width + subviews[1].sizeThatFits(.unspecified).width
        let (words, cross) = arranged(width, subviews)
        return CGSize(width: width, height: max(words.maxY, cross.maxY))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (words, cross) = arranged(bounds.width, subviews)
        subviews[0].place(at: CGPoint(x: bounds.minX + words.minX, y: bounds.minY + words.minY),
                          proposal: ProposedViewSize(words.size))
        subviews[1].place(at: CGPoint(x: bounds.minX + cross.minX, y: bounds.minY + cross.minY),
                          proposal: ProposedViewSize(cross.size))
        // (Drawn nowhere: hidden.)
        subviews[2].place(at: bounds.origin, proposal: .zero)
        subviews[3].place(at: bounds.origin, proposal: .zero)
    }

    /// Where the words and the cross stand in a card `width` wide.
    private func arranged(_ width: CGFloat, _ subviews: Subviews) -> (words: CGRect, cross: CGRect) {
        let cross = subviews[1].sizeThatFits(.unspecified)
        let beside = !large || subviews[2].sizeThatFits(.unspecified).width <= width - cross.width
        let wide = max(0, beside ? width - cross.width : width)
        let top = beside ? 0 : ((cross.height + drawn) / 2).rounded(.up)
        // (As high as all of them: a scroll view asked for its height without a limit.)
        let high = subviews[0].sizeThatFits(ProposedViewSize(width: wide, height: nil)).height
        var shown = max(0, large ? min(high, most - top) : high)
        // Where they do not fit, a whole line or more in sight, and half of the next.
        let line = subviews[3].sizeThatFits(.unspecified).height
        if shown < high, line > 0 {
            let whole = ((shown - Space.xxs) / line - 0.5).rounded(.down)
            if whole >= 1 { shown = Space.xxs + (whole + 0.5) * line }
        }
        return (CGRect(x: 0, y: top, width: wide, height: shown),
                CGRect(origin: CGPoint(x: width - cross.width, y: 0), size: cross))
    }
}

/// The reactions to a message, under it: a touch adds the user's own or takes it back; a
/// long one shows who gave which (`ReactionsList`, as the readers are shown), as Android and
/// the web show them.
struct Reactions: View {
    let session: Session
    let message: Message
    let react: (Message, String) -> Void
    @Environment(\.showReactions) private var showReactions
    /// The reaction being pressed, faded as a button is.
    @State private var pressing: String?

    var body: some View {
        Flow(spacing: Space.s) {
            ForEach(message.reactions, id: \.key) { reaction in
                // A pill: the user's own filled, the others on the conversation's ground;
                // both edged, as they lie over the message's ground and the conversation's
                // at once. As on Android.
                HStack(spacing: Space.xs) {
                    ReactionKey(session: session, key: reaction.key)
                    // (A count that changes rolls over in place.)
                    Text("\(reaction.count)").monospacedDigit()
                        .contentTransition(.numericText(value: Double(reaction.count)))
                }
                .font(.labelLarge)
                .foregroundStyle(reaction.own ? Theme.onSecondaryContainer : InChat.onSurface)
                .padding(.horizontal, Space.m)
                .padding(.vertical, Space.xs)
                .background(Capsule().fill(reaction.own ? Theme.secondaryContainer : InChat.surface))
                .overlay(Capsule().strokeBorder(InChat.outlineVariant, lineWidth: 1))
                .pressedLook(pressing == reaction.key)
                // Touched over 44 points: below it, and above it over the ground's room under
                // the message's words, not over the words themselves.
                .touchArea(rising: MessageMeasure.down)
                // (Not a Button: a button would take its touch as well when a long press is
                // let go.)
                .onTapGesture { if message.actionable { react(message, reaction.key) } }
                .onLongPressGesture(minimumDuration: 0.4) {
                    guard let showReactions else { return }
                    Haptics.opens()
                    showReactions(message.reactions)
                } onPressingChanged: { pressing = $0 ? reaction.key : nil }
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityRespondsToUserInteraction(message.actionable)
                .accessibilityAction { if message.actionable { react(message, reaction.key) } }
                .accessibilityAction(named: t("Reactions")) { showReactions?(message.reactions) }
                .accessibilityLabel(reaction.key.hasPrefix("mxc://") ? "\(reaction.count)" : "\(reaction.key) \(reaction.count)")
                .accessibilityAddTraits(reaction.own ? .isSelected : [])
                .accessibilityIdentifier("reaction")
                // Its count, and whether it is the user's own, change as a state does
                // (`short`); a chip grows in as it comes, and shrinks away as it goes.
                .motion(Motion.standard(Motion.short), value: ReactionState(count: reaction.count, own: reaction.own))
                .transition(.grow, taking: Motion.short)
            }
        }
    }
}

/// Who gave which reaction to a message, in a sheet, as on Android (ui/WhoReacted.kt) and the
/// web (WhoReacted.tsx), as in Slack: a row of chips over it to
/// choose what is listed (a set that grows, with pictures: chips, as the spaces over the room
/// list, not a segmented control), "All" first and then one for each reaction in the
/// message's order, each with how many gave it. "All" has a row for each reaction of each
/// person: the reaction as large as a picture, where a picture stands (`.reaction`), the
/// person's name, and under it what the reaction is called. A reaction's own chip lists who
/// gave it as people are listed everywhere (`PersonRow`): their picture, their name and their
/// address. One's own is marked "You", as the room's people are; a touch on someone leads to
/// who it is (`pick`).
///
/// The sheet stands as high on every chip (asked 2026-12-01: it jumped between them, on the
/// web and Android): as high as "All" needs, its longest list, up to half the screen (where
/// `.medium` had it), from the moment it opens (`stands`); drawn all the way up, it stays up.
/// A reaction's chip keeps the room "All" had, its rows at the top; a list longer than there
/// is room for scrolls under the bar and the chips.
struct ReactionsList: View {
    let session: Session
    let roomId: String
    let reactions: [Reaction]
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    /// The reaction whose people are listed; none for "All".
    @State private var open: String?
    /// What each reaction is called (`reactionNames`), once it is known.
    @State private var names: [String: String] = [:]
    /// How large a reaction is on its chip: as a chip's drawing is, growing with the text.
    @ScaledMetric(relativeTo: .subheadline) private var onChip: CGFloat = 18
    /// Whether the sheet is drawn all the way up.
    @State private var up = false
    /// What the sheet's height holds besides its list: its bar and the chips' row over it (as
    /// iOS 27 has them, measured in the simulator), growing with the text, which is near
    /// enough: as the bar grows less than the text, a larger text has room to spare rather than
    /// a row cut off.
    private static let over: CGFloat = 84

    /// How high the sheet stands until it is drawn up: as "All" needs, a row of two lines for
    /// each reaction of each person (of the size the text is set to) and the room under them
    /// for the sheet's round corners, over them its bar and chips; up to half the screen.
    /// Counted from the reactions alone, so that no chip chosen changes it. (Counted rather
    /// than measured, as `fitting` above: a sheet's list measured as it opens was laid out
    /// at another height first, and a row measured in the list lost its own insets.)
    private var stands: CGFloat {
        let rows = CGFloat(reactions.reduce(0) { $0 + $1.by.count })
        let all = UIFontMetrics.default.scaledValue(for: Self.over + rows * RowDensity.twoLine.height + Space.xl)
        let screen = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.bounds.height ?? 800
        return min(all, screen / 2)
    }

    var body: some View {
        let shown = reactions.first { $0.key == open }
        NavigationStack {
            VStack(spacing: 0) {
                chips(shown)
                List {
                    Group {
                        if let shown {
                            ForEach(shown.by, id: \.userId) { person in
                                PersonRow(session: session, person: person, trailing: marks(person)) { pick(person.userId) }
                                    .accessibilityIdentifier("reactor")
                            }
                        } else {
                            ForEach(reactions, id: \.key) { reaction in
                                ForEach(reaction.by, id: \.userId) { person in
                                    let name = person.displayName ?? localpart(person.userId)
                                    ListRow(name, supporting: nameOf(reaction.key),
                                            leading: .reaction { size in AnyView(ReactionDrawn(session: session, key: reaction.key, size: size)) },
                                            trailing: marks(person), density: .twoLine) { pick(person.userId) }
                                        .accessibilityHint(t("About {sender}", ["sender": name]))
                                        .accessibilityIdentifier("reacted")
                                }
                            }
                        }
                    }
                    // (Its rows on the page's own ground where the app draws it: Looks.swift.)
                    .flat()
                }
                .listStyle(.plain)
                .listOfRows()
                .accessibilityIdentifier("reactions-list")
            }
            .surfaces()
            .navigationTitle(t("Reactions"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("reactions-close")
                }
            }
        }
        .presentationDetents([.height(stands), .large],
                             selection: Binding { up ? .large : .height(stands) } set: { up = $0 == .large })
        .task(id: reactions.map(\.key)) { names = await reactionNames(reactions.map(\.key)) }
    }

    /// "All" and each reaction, to choose what is listed; touched over 44 points without
    /// moving (`SidewaysRow`).
    private func chips(_ shown: Reaction?) -> some View {
        let all = "\(t("All")) \(reactions.reduce(0) { $0 + $1.by.count })"
        return SidewaysRow {
            HStack(spacing: Space.s) {
                Chip(all, chosen: shown == nil) { open = nil }
                    .accessibilityLabel(all)
                    .accessibilityIdentifier("reactions-tab")
                ForEach(reactions, id: \.key) { reaction in
                    let count = reaction.by.count
                    // (An emoji by itself, as it reads; a picture by its name.)
                    let label = "\(reaction.key.hasPrefix("mxc://") ? nameOf(reaction.key) : reaction.key) \(count)"
                    Chip("\(count)", leading: AnyView(ReactionDrawn(session: session, key: reaction.key, size: onChip)),
                         chosen: shown?.key == reaction.key) { open = reaction.key }
                        .accessibilityLabel(label)
                        .accessibilityIdentifier("reactions-tab")
                }
            }
            .padding(.horizontal, Space.l)
        }
        .padding(.vertical, Space.s)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Reactions"))
    }

    private func nameOf(_ key: String) -> String { names[key] ?? reactionName(key) }

    private func marks(_ person: Person) -> Trailing {
        person.userId == session.userId ? .meta(t("You")) : .none
    }

    /// What each reaction is called: an emoji by its name in Unicode's tables, in the app's
    /// language (`Emojis.names`, the picker's list), one of a room's own emoji by its `:name:` in a pack the room or the
    /// user has; else as `reactionName` says it.
    private func reactionNames(_ keys: [String]) async -> [String: String] {
        let emoji = await Emojis.names()
        var byUrl: [String: String] = [:]
        if keys.contains(where: { $0.hasPrefix("mxc://") }) {
            let packs = (try? await session.client.emoticonPacks(roomId: roomId)) ?? []
            for pack in packs {
                for image in pack.images where byUrl[image.url] == nil { byUrl[image.url] = ":\(image.name):" }
            }
        }
        return Dictionary(uniqueKeysWithValues: Set(keys).map { key in
            (key, key.hasPrefix("mxc://") ? byUrl[key] ?? reactionName(key) : emoji.name(key) ?? key)
        })
    }
}

/// What a reaction is called, for what reads it out: an emoji is itself; a room's own one,
/// a picture, is a custom emoji. As on Android and the web.
func reactionName(_ key: String) -> String {
    key.hasPrefix("mxc://") ? t("Custom emoji") : key
}

/// A reaction by itself, `size` square: an emoji drawn across it (`Font.emoji(drawnAt:)`), or
/// the picture of one of a room's own filling it. Drawn only: what stands beside it says what
/// it is.
struct ReactionDrawn: View {
    let session: Session
    let key: String
    let size: CGFloat
    @State private var image: UIImage?

    var body: some View {
        Group {
            if key.hasPrefix("mxc://") {
                if let image {
                    Image(uiImage: image).resizable().scaledToFit()
                } else {
                    Color.clear
                }
            } else {
                Text(key).font(.emoji(drawnAt: size)).lineLimit(1).fixedSize()
            }
        }
        .frame(width: size, height: size)
        // (The whole picture, as the room's emoji are drawn in the picker: a thumbnail of the
        // size of a picture of 40 came cut to four by three.)
        .task(id: key) {
            if key.hasPrefix("mxc://") {
                image = await session.picture(mediaSource(key), atMost: Int((size * 3 * UIScreen.main.scale).rounded(.up)))
            }
        }
        .accessibilityHidden(true)
    }
}

private struct ShowReactionsKey: EnvironmentKey {
    static let defaultValue: (([Reaction]) -> Void)? = nil
}

extension EnvironmentValues {
    /// Shows who gave which of a message's reactions (`ReactionsList`): a conversation sets
    /// it (MessageWork.swift). Where none is set, a long press on a reaction does nothing.
    var showReactions: (([Reaction]) -> Void)? {
        get { self[ShowReactionsKey.self] }
        set { self[ShowReactionsKey.self] = newValue }
    }
}

/// What of a reaction's chip changes as a state does.
private struct ReactionState: Equatable {
    let count: UInt32
    let own: Bool
}

/// A reaction as it is shown: an emoji, words, or a room's own picture.
struct ReactionKey: View {
    let session: Session
    let key: String
    @State private var image: UIImage?

    var body: some View {
        if key.hasPrefix("mxc://") {
            Group {
                if let image {
                    Image(uiImage: image).resizable().scaledToFit()
                } else {
                    Color.clear
                }
            }
            .frame(width: 20, height: 20)
            .task(id: key) { image = await session.avatar(key, size: 20) }
        } else {
            Text(key)
        }
    }
}

/// Lays its parts out in lines, as words are: on to the next line when one is full.
struct Flow: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let lines = arrange(subviews, within: proposal.width ?? .infinity)
        let width = lines.map { $0.width }.max() ?? 0
        let height = lines.map(\.height).reduce(0, +) + spacing * CGFloat(max(lines.count - 1, 0))
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for line in arrange(subviews, within: bounds.width) {
            var x = bounds.minX
            for index in line.members {
                let size = subviews[index].sizeThatFits(.unspecified)
                subviews[index].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += line.height + spacing
        }
    }

    private struct Line {
        var members: [Int] = []
        var width: CGFloat = 0
        var height: CGFloat = 0
    }

    private func arrange(_ subviews: Subviews, within width: CGFloat) -> [Line] {
        var lines = [Line()]
        for (index, subview) in subviews.enumerated() {
            let size = subview.sizeThatFits(.unspecified)
            let needed = lines[lines.count - 1].members.isEmpty ? size.width : lines[lines.count - 1].width + spacing + size.width
            if needed > width && !lines[lines.count - 1].members.isEmpty {
                lines.append(Line())
            }
            var line = lines[lines.count - 1]
            line.width = line.members.isEmpty ? size.width : line.width + spacing + size.width
            line.height = max(line.height, size.height)
            line.members.append(index)
            lines[lines.count - 1] = line
        }
        return lines
    }
}

extension Sequence where Element: Hashable {
    /// Each element once, where it first came.
    func uniqued() -> [Element] {
        var seen = Set<Element>()
        return filter { seen.insert($0).inserted }
    }
}
