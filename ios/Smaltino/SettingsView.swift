import SwiftUI

final class HearingHeard: HearingListener, @unchecked Sendable {
    private let heard: @Sendable (Hearing) -> Void
    init(_ heard: @escaping @Sendable (Hearing) -> Void) { self.heard = heard }
    func onUpdate(hearing: Hearing) { heard(hearing) }
}

/// Calls `brought` whenever sync brings the account's rules for what is heard (and once as
/// it starts), until the task that awaits this is cancelled: for a screen that shows how
/// much is heard of a room, which then asks again (a choice made on another device, or one
/// made a moment ago that the core learnt of only after it had answered). As on the web.
func followHearing(_ client: Client, _ brought: @escaping @MainActor () -> Void) async {
    guard !Task.isCancelled else { return }
    // The first update can arrive before the subscription itself. Keep every update in
    // the screen's task so leaving the screen cancels its wait for the next one.
    let (again, ask) = AsyncStream.makeStream(of: Void.self)
    let subscription = await client.subscribeHearing(listener: HearingHeard { _ in ask.yield() })
    defer {
        subscription.cancel()
        ask.finish()
    }
    for await _ in again {
        guard !Task.isCancelled else { break }
        await MainActor.run {
            // The screen may have gone away while we waited for the main actor.
            if !Task.isCancelled { brought() }
        }
    }
}

/// What the user hears of across the account, kept up to date while the settings are open:
/// as it changes too, from another device, and when this one's first sync brings what the
/// account holds.
@Observable @MainActor
final class HearingKept {
    private(set) var hearing: Hearing?
    private(set) var busy = false
    private(set) var problem: String?
    @ObservationIgnored private var heard: Subscription?
    @ObservationIgnored private var listening = false

    func open(_ client: Client) async {
        guard !listening else { return }
        listening = true
        let subscription = await client.subscribeHearing(listener: HearingHeard { [weak self] hearing in
            onMain { self?.hearing = hearing }
        })
        if listening { heard = subscription } else { subscription.cancel() }
    }

    func close() {
        listening = false
        heard?.cancel()
        heard = nil
    }

    /// Changes something on the server, which answers with all of it as it is then.
    func change(_ action: @escaping () async throws -> Hearing) {
        busy = true
        problem = nil
        Task {
            do {
                hearing = try await action()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}

/// A page of the settings, behind their list (AccountView.swift), for the subjects that are
/// switches and choices: notifications (and whether push works, and what is heard of across the
/// account), privacy (what others and servers learn), parental control, conversations (what one
/// sees and sends), how the app looks, and the language. As Android's (ui/Account.kt), with its
/// words; what is kept on the server is the same on every device of the account, the rest is
/// this device's.
struct SettingsView: View {
    let session: Session
    /// Which of them.
    let page: SettingsPage
    /// Whether it was opened for the choice of when pictures show (MediaOffer.swift): that is
    /// brought into sight.
    var sought = false
    /// Whether the choice of when pictures show has been laid out on the page (`sought`).
    @State private var choiceThere = false

    @State private var hearing = HearingKept()
    /// The keyword being written.
    @State private var word = ""
    @State private var privacy: Privacy?
    @State private var privacyProblem: String?
    /// Whether the page of the people the user ignores is open (IgnoredPeople.swift).
    @State private var ignoring = false
    @State private var picturesProblem: String?
    /// Whether the room directory shows rooms marked as for adults, kept with the account.
    @State private var adultRooms: Bool?
    @State private var adultRoomsProblem: String?
    @State private var themeProblem: String?
    /// How much a notification shows on this device (kept where the extension reads it).
    @State private var shows = NotificationShows.chosen
    @AppStorage(NotificationSound.message.rawValue, store: AppGroup.defaults) private var quietMessages = false
    @AppStorage(NotificationSound.call.rawValue, store: AppGroup.defaults) private var quietCalls = false
    @Environment(\.colorScheme) private var scheme
    /// Whether the system is asked for less motion: the page is then brought back to the
    /// sizes of text at once.
    @Environment(\.accessibilityReduceMotion) private var reduced

    private var client: Client { session.client }

    /// Whether the app is dark now (as the device is set, as chosen, or in a scheme that is dark only).
    private var dark: Bool { scheme == .dark }

    /// What `offered` would look like as it is chosen now: light or dark as the app would be in it.
    private func themeSample(_ offered: ThemeRoles.Offered) -> ThemeRoles.Sample {
        // smaltino's own with the accent chosen.
        if offered.id == "smaltino", let accent = ThemeRoles.accents.first(where: { $0.id == Look.shared.accent }) {
            return smaltinoDark ? accent.sampleDark : accent.sampleLight
        }
        guard offered.light, let light = offered.sampleLight else { return offered.sampleDark }
        return wouldBeDark ? offered.sampleDark : light
    }

    /// Whether a theme that has light and dark would be dark, as light or dark is chosen here.
    private var wouldBeDark: Bool {
        switch Look.shared.brightness {
        case .light: false
        case .dark, .black: true
        // (As the device is set: what the window would be without a scheme that is dark only.
        // The device's window, not the car's screen, which may be the first scene.)
        case .system:
            UIApplication.shared.connectedScenes.lazy.compactMap { $0 as? UIWindowScene }.first?
                .screen.traitCollection.userInterfaceStyle == .dark
        }
    }

    /// Whether smaltino's own would be dark.
    private var smaltinoDark: Bool { Look.shared.known ? wouldBeDark : dark }

    /// Chooses the theme for every device of the account; says what went wrong where it was not kept.
    private func chooseTheme(_ theme: String, accent: String) {
        themeProblem = nil
        Task {
            do {
                try await Themed.shared.choose(theme: theme, accent: accent)
            } catch {
                themeProblem = error.localizedDescription
            }
        }
    }

    /// smaltino's accents by their names in the user's language (Theme.swift has them by id).
    private func accentName(_ id: String) -> String {
        switch id {
        case "orange": t("Orange")
        case "rose": t("Rose")
        case "purple": t("Purple")
        case "blue": t("Blue")
        case "teal": t("Teal")
        case "green": t("Green")
        default: t("Gold")
        }
    }

    var body: some View {
        ScrollViewReader { scroll in
            Form {
                Group {
                    switch page {
                    case .notifications:
                        notifications
                        sounds
                        heardOf
                    case .privacy:
                        told
                        SealedRoomSettings()
                        ignored
                    case .parental:
                        // On this device (Parental.swift).
                        ParentalSettings(session: session)
                    case .conversations:
                        pictures
                        shown
                    case .appearance:
                        looks
                        TypefaceSettings()
                    case .language:
                        language
                    // (Pages of their own: AccountView.swift.)
                    case .account, .devices, .security, .about:
                        EmptyView()
                    }
                }
                .raised()
            }
            .surfaces()
            // (Opened for the choice of pictures: that in the middle of the page. Again until
            // the page has laid it out, and once more then: gone to on a page not laid out yet,
            // as the sheet came up late, it went by guessed heights, short of the choice,
            // which stood under the screen (MediaOfferTests, 21 December 2026). As Android
            // brings it into sight again for a second.)
            .task {
                guard sought else { return }
                try? await Task.sleep(for: .milliseconds(350))
                for _ in 0..<12 {
                    let there = choiceThere
                    scroll.scrollTo(Self.showMedia, anchor: .center)
                    if there { return }
                    try? await Task.sleep(for: .milliseconds(250))
                }
            }
            // Another size of text makes all of the page above the choice longer or shorter,
            // and the choice would be gone from under the finger: it is kept in sight.
            .onChange(of: Look.shared.textSize) {
                Task {
                    try? await Task.sleep(for: .milliseconds(350))
                    withAnimation(reduced ? nil : .default) { scroll.scrollTo(Self.sizes, anchor: .bottom) }
                }
            }
        }
        .navigationTitle(page.title)
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(isPresented: $ignoring) { IgnoredPeopleView(session: session) }
        // (Each asked for by the page that shows it.)
        .task {
            switch page {
            case .notifications: await hearing.open(client)
            case .privacy: privacy = await client.privacy()
            case .conversations: adultRooms = await client.adultRoomsShown()
            default: break
            }
        }
        .onDisappear { hearing.close() }
    }

    /// What the row with the sizes of text is known by, to keep it in sight.
    private static let sizes = "text-size"
    /// What the choice of when pictures show is known by, to bring it into sight.
    private static let showMedia = "show-media-choice"

    /// Whether new messages are announced while the app is not on screen, and whether the
    /// homeserver can wake this device for them.
    @ViewBuilder private var notifications: some View {
        let push = Push.shared
        Section {
            if Push.built {
                Setting(t("Notifications"),
                        push.on ? t("New messages and invitations are announced while Smaltino is not on screen.") : t("Off: nothing is announced."),
                        on: push.on, id: "notify") { $0 ? push.turnOn() : push.turnOff() }
            }
            // (Where notifications are off the homeserver is not asked to wake this device.)
            if !Push.built || push.on { PushStatus(session: session) }
            // How much they show, chosen also before they are switched on.
            if Push.built { notificationShows }
        }
    }

    private var sounds: some View {
        Section {
            if Push.built {
                soundChoice(t("Message sound"), id: "message-sound", silent: $quietMessages)
            }
            soundChoice(t("Call ringtone"), id: "call-ringtone", silent: $quietCalls)
                .onChange(of: quietCalls) { Ringing.shared.updateTone() }
        } header: {
            SettingsHeader(t("Sounds"), id: "sounds-head")
        } footer: {
            if Push.built {
                Text(t("For all accounts on this device. If Smaltino cannot process a notification, iOS may still play a sound."))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func soundChoice(_ title: String, id: String, silent: Binding<Bool>) -> some View {
        VStack(alignment: .leading, spacing: Space.s) {
            SectionHeader(title, tone: .primary, atTop: true, inCards: true)
            Picker(title, selection: silent) {
                Text(t("Default")).tag(false)
                Text(t("Silent")).tag(true)
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier(id)
            .chipsAtLargeText(title, id: id, options: [(false, t("Default")), (true, t("Silent"))],
                              chosen: silent.wrappedValue) { silent.wrappedValue = $0 }
        }
        .padding(.vertical, Space.xxs)
    }

    /// How much a notification shows on this device, as Signal and WhatsApp let one choose:
    /// who wrote, where and what; who and where only; or nothing but that something came. One
    /// of three, as segments under a header of their own, with what the one chosen means, as
    /// the pictures' choice below and as on Android and the web.
    private var notificationShows: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            VStack(alignment: .leading, spacing: 0) {
                SectionHeader(t("Show in notifications"), tone: .primary, atTop: true, inCards: true)
                    .accessibilityIdentifier("notification-shows-head")
                Text(means(shows))
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("notification-shows-means")
            }
            Picker(t("Show in notifications"), selection: Binding(get: { shows }, set: { chosen in
                NotificationShows.choose(chosen)
                shows = chosen
            })) {
                ForEach(NotificationShows.allCases) { Text(name($0)).tag($0) }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("notification-shows")
            .chipsAtLargeText(t("Show in notifications"), id: "notification-shows",
                              options: NotificationShows.allCases.map { ($0, name($0)) }, chosen: shows) { chosen in
                NotificationShows.choose(chosen)
                shows = chosen
            }
        }
        .padding(.vertical, Space.xxs)
    }

    private func means(_ shows: NotificationShows) -> String {
        switch shows {
        case .all: t("Notifications on this device say who wrote, where, and what.")
        case .names: t("Notifications on this device say who wrote and where, but not what.")
        case .nothing: t("Notifications on this device say only “New message” or “Incoming call”.")
        }
    }

    private func name(_ shows: NotificationShows) -> String {
        switch shows {
        case .all: t("Everything")
        case .names: t("Name only")
        case .nothing: t("Nothing")
        }
    }

    /// What the user hears of across the account, kept on the server so that it holds on
    /// every device: every message or only mentions and keywords, apart for conversations of
    /// two and for groups; messages to everyone in a room; invitations; and keywords of
    /// their own. A room's own choice goes before it.
    @ViewBuilder private var heardOf: some View {
        if let now = hearing.hearing {
            Section {
                // Each as a row of choice chips, as on Android and the web: the one chosen on
                // the secondary container.
                ForEach([true, false], id: \.self) { oneToOne in
                    let chosen = oneToOne ? now.oneToOne : now.groups
                    VStack(alignment: .leading, spacing: Space.s) {
                        // (A header of the card's own, over its chips, in line with the rows' words.)
                        SectionHeader(oneToOne ? t("Conversations of two") : t("Groups"), tone: .primary, atTop: true, inCards: true)
                            .accessibilityIdentifier(oneToOne ? "one-to-one-head" : "groups-head")
                        Flow(spacing: Space.s) {
                            ForEach([Notifying.all, .mentions], id: \.self) { how in
                                Chip(how == .all ? t("All messages") : t("Mentions and keywords"), chosen: chosen == how) {
                                    if chosen != how { hearing.change { try await client.setDefaultHearing(oneToOne: oneToOne, how: how) } }
                                }
                                .accessibilityIdentifier("hearing-\(oneToOne ? "one-to-one" : "groups")-\(how == .all ? "all" : "mentions")")
                            }
                        }
                    }
                    .padding(.vertical, Space.xxs)
                }
                Setting(t("Messages to everyone (@room)"),
                        now.roomMentions ? t("A message to everyone in a room is heard of, as a mention is.")
                            : t("Off: a message to everyone in a room is heard of as any other."),
                        on: now.roomMentions, id: "room-mentions") { on in
                    hearing.change { try await client.setRoomMentionsHeard(on: on) }
                }
                Setting(t("Invitations"),
                        now.invitations ? t("An invitation to a room is heard of.") : t("Off: invitations come without a notification."),
                        on: now.invitations, id: "invitations") { on in
                    hearing.change { try await client.setInvitationsHeard(on: on) }
                }
            }
            .disabled(hearing.busy)
            Section {
                VStack(alignment: .leading, spacing: Space.m) {
                    Quiet(t("Words that are heard of wherever they are said, as a mention is."))
                    if !now.keywords.isEmpty {
                        // Input chips, as on Android and the web: a touch takes a word out.
                        Flow(spacing: Space.s) {
                            ForEach(now.keywords, id: \.self) { keyword in
                                Chip(keyword, kind: .input) { hearing.change { try await client.removeKeyword(keyword: keyword) } }
                                    .accessibilityIdentifier("keyword")
                            }
                        }
                    }
                }
                .padding(.vertical, Space.xxs)
                HStack {
                    TextField(t("A word of your own"), text: $word, prompt: .quiet(t("A word of your own")))
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityLabel(t("New keyword"))
                        .accessibilityIdentifier("keyword-entry")
                    Button(t("Add")) {
                        let adding = word
                        hearing.change {
                            let now = try await client.addKeyword(keyword: adding)
                            word = ""
                            return now
                        }
                    }
                    .buttonStyle(.borderless)
                    .disabled(word.trimmed.isEmpty)
                    .accessibilityIdentifier("keyword-add")
                }
                if let problem = hearing.problem {
                    ErrorText(problem, id: "hearing-problem")
                }
            } header: {
                SettingsHeader(t("Keywords"), id: "keywords-head")
            }
            .disabled(hearing.busy)
        } else if let problem = hearing.problem {
            Section { ErrorText(problem, id: "hearing-problem") }
        }
    }

    /// What the user tells others, on every smaltino device of the account: how far they
    /// have read (else only to their own devices), whether they are online, and whether they
    /// are typing.
    @ViewBuilder private var told: some View {
        if let now = privacy {
            Section {
                Setting(t("Read receipts"),
                        now.readReceipts ? t("On: others in a room see how far you have read.")
                            : t("Off: others do not see how far you have read. You still see how far they have, and your other devices still know."),
                        on: now.readReceipts, id: "read-receipts") { on in
                    tell(Privacy(readReceipts: on, presence: now.presence, typingNotices: now.typingNotices), was: now)
                }
                Setting(t("Online status"),
                        now.presence ? t("On: people you share a room with see when you are online, and when you were last active.")
                            : t("Off: you appear offline to others."),
                        on: now.presence, id: "online-status") { on in
                    tell(Privacy(readReceipts: now.readReceipts, presence: on, typingNotices: now.typingNotices), was: now)
                }
                Setting(t("Send typing notifications"),
                        now.typingNotices ? t("On: others in a room see when you are typing.")
                            : t("Off: others do not see when you are typing. You still see when they are."),
                        on: now.typingNotices, id: "typing-notices") { on in
                    tell(Privacy(readReceipts: now.readReceipts, presence: now.presence, typingNotices: on), was: now)
                }
                if let privacyProblem { ErrorText(privacyProblem, id: "privacy-problem") }
            }
        }
    }

    /// The way to the people the user ignores (IgnoredPeople.swift).
    private var ignored: some View {
        Section {
            ListRow(t("Ignored people"), leading: .icon("person.crop.circle.badge.xmark"), trailing: .chevron(),
                    density: .oneLine, highlight: .card) { ignoring = true }
                .accessibilityIdentifier("ignored-people")
        }
    }

    private func tell(_ to: Privacy, was: Privacy) {
        privacy = to
        privacyProblem = nil
        Task {
            do {
                try await client.setPrivacy(privacy: to)
            } catch {
                privacy = was
                privacyProblem = said(error)
            }
        }
    }

    /// Hiding pictures from strangers, kept with the account (as Element X lets one): when
    /// pictures and videos in conversations show by themselves, and whether invitations show
    /// pictures. And whether photos are made smaller before they are sent, on this device.
    @ViewBuilder private var pictures: some View {
        let rules = Shown.shared.rules
        Section {
            // One of three, as segments, as on Android: under a header of their own, with what
            // the one chosen means.
            VStack(alignment: .leading, spacing: Space.s) {
                VStack(alignment: .leading, spacing: 0) {
                    SectionHeader(t("Show pictures and videos"), tone: .primary, atTop: true, inCards: true)
                        .accessibilityIdentifier("show-media-head")
                    Text(means(rules.media))
                        .font(.bodyMedium)
                        .foregroundStyle(Theme.onSurfaceVariant)
                        .fixedSize(horizontal: false, vertical: true)
                }
                let offered = [ShowMedia.always, .privateRooms, .never]
                Picker(t("Show pictures and videos"), selection: Binding(get: { rules.media }, set: { media in
                    act { try await client.setMediaShown(media: media) }
                })) {
                    ForEach(offered, id: \.self) { Text(name($0)).tag($0) }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("show-media")
                // While nothing is kept, the one shown chosen is the default: touched again, it
                // is kept, and the offer of the choice goes (MediaOffer.swift).
                .touchOnChosen(segments: offered.count, chosen: offered.firstIndex(of: rules.media), when: !rules.mediaChosen) {
                    act { try await client.setMediaShown(media: rules.media) }
                }
                .chipsAtLargeText(t("Show pictures and videos"), id: "show-media",
                                  options: offered.map { ($0, name($0)) }, chosen: rules.media, again: !rules.mediaChosen) { media in
                    act { try await client.setMediaShown(media: media) }
                }
            }
            .padding(.vertical, Space.xxs)
            .id(Self.showMedia)
            .onAppear { choiceThere = true }
            Setting(t("Pictures in invitations"),
                    rules.invitePictures ? t("On: an invitation shows the picture of the room and of who invited you.")
                        : t("Off: an invitation shows initials, not pictures, which someone you do not know could choose."),
                    on: rules.invitePictures, id: "invite-pictures") { on in
                act { try await client.setInvitePictures(shown: on) }
            }
            if let picturesProblem { ErrorText(picturesProblem, id: "pictures-problem") }
            // (Videos too: one larger than 720p goes as 720p while this is on, Attachments.swift,
            // as on Android and the web.)
            Setting(t("Send pictures smaller"),
                    Look.shared.smaller ? t("Photos are sent at most 2048 pixels wide or high: sooner there, and with less data. What the camera wrote into them, such as where they were taken, is left out.")
                        + " " + t("Videos larger than 720p go as 720p.")
                        : t("Off: pictures are sent at their full size. What the camera wrote into them, such as where they were taken, is still left out."),
                    on: Look.shared.smaller, id: "send-smaller") { Look.shared.sendSmaller($0) }
        } header: {
            SettingsHeader(t("Pictures and videos"), id: "pictures-head")
        }
    }

    /// What the lists and a conversation show: the unread counts, effects (ConversationChoices.swift),
    /// and rooms for adults in the directory.
    private var shown: some View {
        Section {
            Setting(t("Show unread counts"), t("Turn off to show dots in the conversation list."),
                    on: Look.shared.unreadCounts, id: "show-unread-counts") { Look.shared.showUnreadCounts($0) }
            EffectsSetting()
            // Rooms marked as for adults (NSFW, 18+ and the like in their name, topic or address:
            // the core's directory.rs) left out of the server's room directory unless chosen, as
            // on Android and the web.
            if let shown = adultRooms {
                Setting(t("Show rooms marked as adult in the directory"),
                        shown ? t("On: the server's room directory also shows rooms marked as for adults.")
                            : t("Off: rooms with NSFW, 18+ or the like in their name, topic or address are left out of the server's room directory."),
                        on: shown, id: "adult-rooms") { on in
                    adultRooms = on
                    adultRoomsProblem = nil
                    Task {
                        do {
                            try await client.setAdultRoomsShown(shown: on)
                        } catch {
                            adultRooms = shown
                            adultRoomsProblem = said(error)
                        }
                    }
                }
            }
            if let adultRoomsProblem { ErrorText(adultRoomsProblem, id: "adult-rooms-problem") }
        }
    }

    private func means(_ media: ShowMedia) -> String {
        switch media {
        case .always: t("Others' pictures and videos show by themselves.")
        case .privateRooms: t("Others' pictures and videos show by themselves in rooms not anyone may join; elsewhere each shows when you ask.")
        case .never: t("Others' pictures and videos show when you ask, each by itself.")
        }
    }

    private func name(_ media: ShowMedia) -> String {
        switch media {
        case .always: t("Always")
        case .privateRooms: t("In private rooms")
        case .never: t("Never")
        }
    }

    /// Changes how the account wants pictures: the server answers with all of it.
    private func act(_ change: @escaping () async throws -> PictureRules) {
        picturesProblem = nil
        Task {
            do {
                Shown.shared.took(try await change())
            } catch {
                picturesProblem = said(error)
            }
        }
    }

    /// The language the app speaks: the device's, or one chosen here.
    @ViewBuilder private var language: some View {
        let chosen = Language.chosen
        Section {
            // Choice chips, as on Android and the web.
            Flow(spacing: Space.s) {
                Chip(t("As the device has it"), chosen: chosen == nil) { Language.choose(nil) }
                    .accessibilityIdentifier("language-device")
                ForEach(Language.all, id: \.0) { code, name in
                    Chip(name, chosen: chosen == code) { Language.choose(code) }
                        .accessibilityIdentifier("language-\(code)")
                }
            }
            .padding(.vertical, Space.xs)
        }
    }

    /// How the app looks: the theme (smaltino's own, or one of the known colour schemes), kept
    /// with the account; smaltino's accent, with it; light or dark, or as the device is set, or
    /// black (smaltino's only), kept on this device; and how large the text is, everywhere. A
    /// scheme that comes in dark only offers no light or dark, rather than a choice that would
    /// change nothing: its row says so, and so does the place of the choice. As on Android and
    /// the web.
    @ViewBuilder private var looks: some View {
        let look = Look.shared
        let named = ThemeRoles.offered.first { $0.id == look.theme && look.known }
        Section {
            ForEach(ThemeRoles.offered) { offered in
                let chosen = (named?.id ?? "smaltino") == offered.id
                ListRow(offered.name,
                        supporting: offered.id == "smaltino" ? t("Light, dark and black") : offered.light ? t("Light and dark") : t("Dark only"),
                        leading: .radio(chosen),
                        trailing: .meta(nil, badge: AnyView(ThemeSwatch(sample: themeSample(offered)))),
                        highlight: .card, wrap: true) {
                    guard !chosen else { return }
                    chooseTheme(offered.id, accent: look.accent)
                }
                .accessibilityIdentifier("theme-\(offered.id)")
            }
            if let themeProblem { ErrorText(themeProblem) }
        } header: {
            SettingsHeader(t("Theme"), id: "theme-head")
        } footer: {
            Text(t("Every device of your account shows the theme chosen here; light or dark is chosen on each device."))
                .formNote()
        }
        if named == nil {
            Section {
                Flow(spacing: Space.m) {
                    ForEach(ThemeRoles.accents) { accent in
                        let chosen = look.accent == accent.id
                        Button {
                            if !chosen { chooseTheme("smaltino", accent: accent.id) }
                        } label: {
                            ThemeSwatch(sample: dark ? accent.sampleDark : accent.sampleLight, round: true, hidden: false)
                                .padding(Space.xs)
                                .overlay(Circle().strokeBorder(chosen ? Theme.onSurface : Color.clear, lineWidth: 2))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(accentName(accent.id))
                        .accessibilityAddTraits(chosen ? [.isSelected] : [])
                        .accessibilityIdentifier("accent-\(accent.id)")
                    }
                }
                .padding(.vertical, Space.s)
            } header: {
                SettingsHeader(t("Accent colour"), id: "accent-head")
            }
        }
        Section {
            if let named, !named.light {
                Text(t("{name} comes in dark only.", ["name": named.name]))
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .accessibilityIdentifier("dark-only")
            } else {
                // (Black is dark in a known scheme, and not offered there.)
                Picker(t("Appearance"), selection: Binding(get: { named != nil && look.brightness == .black ? .dark : look.brightness },
                                                         set: { look.choose($0) })) {
                    ForEach(Brightness.allCases.filter { named == nil || $0 != .black }) { Text($0.name).tag($0) }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("appearance")
                .chipsAtLargeText(t("Appearance"), id: "appearance",
                                  options: Brightness.allCases.filter { named == nil || $0 != .black }.map { ($0, $0.name) },
                                  chosen: named != nil && look.brightness == .black ? .dark : look.brightness) { look.choose($0) }
            }
        } header: {
            SettingsHeader(t("Appearance"), id: "appearance-head")
        }
        Section {
            Picker(t("Text size"), selection: Binding(get: { Look.shared.textSize }, set: { Look.shared.choose($0) })) {
                ForEach(TextSize.allCases) { Text($0.name).tag($0) }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("text-size")
            .chipsAtLargeText(t("Text size"), id: "text-size", options: TextSize.allCases.map { ($0, $0.name) },
                              chosen: Look.shared.textSize) { Look.shared.choose($0) }
            .id(Self.sizes)
        } header: {
            SettingsHeader(t("Text size"), id: "text-size-heading")
        }
    }
}

/// A theme's ground with its accent on it, small, as the settings show each theme; round, and
/// larger, as one of smaltino's accents to choose. Edged, so that a ground like the page's own
/// still shows. As on Android and the web.
struct ThemeSwatch: View {
    let sample: ThemeRoles.Sample
    var round = false
    /// Hidden from VoiceOver, where what it stands beside says what it is (a theme's row);
    /// not where it is all a button is (an accent, which the button names).
    var hidden = true

    var body: some View {
        let shape = round ? AnyShape(Radius.full) : AnyShape(RoundedRectangle(cornerRadius: Radius.s))
        ZStack {
            shape.fill(Color(light: sample.ground, dark: sample.ground))
            shape.stroke(Theme.outlineVariant, lineWidth: 1)
            Circle().fill(Color(light: sample.accent, dark: sample.accent)).frame(width: round ? 20 : 12, height: round ? 20 : 12)
        }
        .frame(width: 40, height: round ? 40 : 24)
        .accessibilityHidden(hidden)
    }
}

/// The header over a group of settings: in the primary colour, its words in line with those of
/// the rows of its card, as Android's and the web's settings have it. Known to the tests as `id`.
struct SettingsHeader: View {
    let title: String
    let id: String

    init(_ title: String, id: String) {
        self.title = title
        self.id = id
    }

    var body: some View {
        SectionHeader(title, tone: .primary, inCards: true).accessibilityIdentifier(id)
    }
}

extension View {
    /// What a form says of a group of its rows, under it (a section's footer): in the role of
    /// help, bodySmall in the quiet on-surface-variant, as Android's and the web's notes under
    /// a field are, where iOS draws it in its own grey (3.3:1 on its grouped grey). Not for
    /// what went wrong: that is `ErrorText`'s.
    func formNote() -> some View {
        font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant)
    }
}

/// Something that is on or off: what it is, what that means as it stands, and the switch at
/// its end, which the whole row turns (`ListRow`'s `.toggle`); to VoiceOver the row is that
/// switch. Its words wrap, all of what it means under what it is.
struct Setting: View {
    let title: String
    let means: String
    let on: Bool
    /// How the tests find the switch.
    let id: String
    let change: (Bool) -> Void

    init(_ title: String, _ means: String, on: Bool, id: String, change: @escaping (Bool) -> Void) {
        self.title = title
        self.means = means
        self.on = on
        self.id = id
        self.change = change
    }

    var body: some View {
        ListRow(title, supporting: means, trailing: .toggle(on, change: change), highlight: .card, wrap: true)
            .accessibilityIdentifier(id)
    }
}
