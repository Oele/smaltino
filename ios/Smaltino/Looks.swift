import Observation
import SwiftUI

/// Light or dark: as the device is set, or always the one; black is dark with the surfaces
/// the app draws itself in pure black. Chosen in the settings and kept on this device, as on
/// Android (ui/Theme.kt) and the web (appearance.ts).
enum Brightness: String, CaseIterable, Identifiable {
    case system, light, dark, black

    var id: String { rawValue }

    var name: String {
        switch self {
        case .system: t("System")
        case .light: t("Light")
        case .dark: t("Dark")
        case .black: t("Black")
        }
    }

    /// What the app's windows are told to be.
    fileprivate var style: UIUserInterfaceStyle {
        switch self {
        case .system: .unspecified
        case .light: .light
        case .dark, .black: .dark
        }
    }
}

/// How large the text is, everywhere: as the device has it, or larger, for whoever reads
/// better that way. On top of the device's own setting, as on Android.
enum TextSize: String, CaseIterable, Identifiable {
    case normal, larger, largest

    var id: String { rawValue }

    var name: String {
        switch self {
        case .normal: t("Normal")
        case .larger: t("Larger")
        case .largest: t("Largest")
        }
    }

    /// The device's sizes of text, smallest first.
    private static let steps: [UIContentSizeCategory] = [
        .extraSmall, .small, .medium, .large, .extraLarge, .extraExtraLarge, .extraExtraExtraLarge,
        .accessibilityMedium, .accessibilityLarge, .accessibilityExtraLarge, .accessibilityExtraExtraLarge,
        .accessibilityExtraExtraExtraLarge,
    ]

    /// The size text is drawn at where the device's is `size`: one of the device's own
    /// steps further for each, which from the usual size is about an eighth and a quarter
    /// more (17 points become 19 and 21), as on Android and the web.
    fileprivate func applied(to size: UIContentSizeCategory) -> UIContentSizeCategory {
        let further = Self.allCases.firstIndex(of: self) ?? 0
        guard let at = Self.steps.firstIndex(of: size) else { return size }
        return Self.steps[min(at + further, Self.steps.count - 1)]
    }
}

/// What was chosen about how the app looks and what it sends: read by whatever draws, which
/// is drawn again when a choice changes. Light, dark or black, the size of text and photos made
/// smaller are this device's; the theme (smaltino's own with one of its accents, or a known
/// colour scheme; the design lead, 2026-11-28) is the account's, so that every device of it
/// shows the same (`Themed`), and is kept on this device too, to start in it.
@Observable
final class Look: @unchecked Sendable {
    static let shared = Look()

    private(set) var brightness: Brightness
    private(set) var textSize: TextSize
    /// What the conversation list draws on this device. VoiceOver always gets the count.
    private(set) var unreadCounts: Bool
    /// Whether photos are made smaller before they are sent: they are unless switched off.
    private(set) var smaller: Bool
    /// The theme, by the name the account keeps it by: "smaltino", "nord", ...
    private(set) var theme: String
    /// smaltino's accent, by the name the account keeps it by: "gold", "teal", ...
    private(set) var accent: String
    /// The colours of the theme shown (Theme.swift), which `Theme` and `InChat` hand out.
    private(set) var roles: ThemeRoles

    private static let brightnessKey = "brightness"
    private static let textSizeKey = "text-size"
    private static let unreadCountsKey = "show-unread-counts"
    private static let smallerKey = "send-smaller"
    private static let themeKey = "theme"
    private static let accentKey = "accent"

    private init() {
        let kept = UserDefaults.standard
        brightness = kept.string(forKey: Self.brightnessKey).flatMap(Brightness.init) ?? .system
        textSize = kept.string(forKey: Self.textSizeKey).flatMap(TextSize.init) ?? .normal
        unreadCounts = kept.object(forKey: Self.unreadCountsKey) as? Bool ?? true
        smaller = kept.object(forKey: Self.smallerKey) as? Bool ?? true
        let theme = kept.string(forKey: Self.themeKey) ?? "smaltino"
        let accent = kept.string(forKey: Self.accentKey) ?? "gold"
        self.theme = theme
        self.accent = accent
        roles = ThemeRoles.of(theme: theme, accent: accent)
    }

    /// Whether a known colour scheme is shown, with its own grounds, rather than smaltino's
    /// own, which has iOS's (one not known is that).
    var known: Bool { theme != "smaltino" && ThemeRoles.offered.contains { $0.id == theme } }

    /// Whether the theme shown comes in dark only: dark whatever was chosen.
    var darkOnly: Bool { ThemeRoles.offered.first { $0.id == theme }?.light == false }

    /// Whether the surfaces the app draws itself are pure black: smaltino's own only.
    var black: Bool { brightness == .black && !known }

    /// The ground of a page or sheet that the app draws itself, where it is not iOS's own:
    /// pure black where black was chosen, a known scheme's surface; nil for iOS's.
    var page: Color? { black ? Color.black : known ? Theme.surface : nil }

    /// The ground of the rows of a list or form of the app's own, where it is not iOS's own:
    /// only just lighter than black where black was chosen, a known scheme's surface
    /// container; nil for iOS's.
    var cards: Color? { black ? Palette.raised : known ? Theme.surfaceContainer : nil }

    /// Shows the account's theme at once (chosen here, or heard of from another device), and
    /// keeps it here for the next start.
    func show(theme: String, accent: String) {
        guard theme != self.theme || accent != self.accent else { return }
        self.theme = theme
        self.accent = accent
        roles = ThemeRoles.of(theme: theme, accent: accent)
        UserDefaults.standard.set(theme, forKey: Self.themeKey)
        UserDefaults.standard.set(accent, forKey: Self.accentKey)
        show()
    }

    func choose(_ brightness: Brightness) {
        self.brightness = brightness
        UserDefaults.standard.set(brightness.rawValue, forKey: Self.brightnessKey)
        show()
    }

    func choose(_ textSize: TextSize) {
        self.textSize = textSize
        UserDefaults.standard.set(textSize.rawValue, forKey: Self.textSizeKey)
        show()
    }

    func showUnreadCounts(_ on: Bool) {
        unreadCounts = on
        UserDefaults.standard.set(on, forKey: Self.unreadCountsKey)
    }

    func sendSmaller(_ smaller: Bool) {
        self.smaller = smaller
        UserDefaults.standard.set(smaller, forKey: Self.smallerKey)
    }

    /// Tells the app's windows to be light or dark, or as the device is, and how large
    /// their text is. The windows, not SwiftUI's `preferredColorScheme` and
    /// `dynamicTypeSize` on the app's first view: neither of those reaches a sheet (a sheet
    /// has what its window says), and what the system shows over the app (a picture looked
    /// at, the photo library) is to follow too.
    func show() {
        // A scheme that comes in dark only is dark, whatever was chosen.
        let style = darkOnly ? .dark : brightness.style
        let size = textSize
        DispatchQueue.main.async {
            // (The device's own size, which no window's says otherwise.)
            let larger = size.applied(to: UIApplication.shared.preferredContentSizeCategory)
            for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
                for window in scene.windows {
                    window.overrideUserInterfaceStyle = style
                    if size == .normal {
                        window.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
                    } else {
                        window.traitOverrides.preferredContentSizeCategory = larger
                    }
                }
            }
        }
    }
}

/// What was chosen in the settings, applied to all of the app: light, dark or black, the
/// size of its text and its typeface; and the account's wishes about pictures, known from the moment it
/// is signed in (PictureRules.swift).
struct Chosen: ViewModifier {
    @Environment(Account.self) private var account
    @Environment(\.scenePhase) private var phase

    private var session: Session? {
        if case let .signedIn(session) = account.stage { return session }
        return nil
    }

    func body(content: Content) -> some View {
        content
            // What asks for no style of text of its own: the large body, in the typeface
            // chosen for the interface (Typefaces.swift).
            .font(.bodyLarge)
            // The theme's accent, here where a change of theme is seen (Look is observed in a
            // view's body), as well as on the app's scene.
            .tint(Theme.primary)
            .onAppear { Look.shared.show() }
            // (Again when the app comes to the front, and when the device's own size of
            // text changes: a larger one here is so many steps on top of that.)
            .onChange(of: phase) { _, phase in if phase == .active { Look.shared.show() } }
            .onReceive(NotificationCenter.default.publisher(for: UIContentSizeCategory.didChangeNotification)) { _ in
                Look.shared.show()
            }
            .onChange(of: session.map(ObjectIdentifier.init), initial: true) {
                Shown.shared.follow(session)
                Themed.shared.follow(session)
            }
    }
}

extension ThemeRoles {
    /// The colours of the theme chosen, read where they are drawn (Look is observed there).
    static var chosen: ThemeRoles { Look.shared.roles }
}

/// The theme the signed-in account keeps, followed from the moment it is signed in (`Chosen`)
/// and shown as it changes on any device, as Android's FollowTheme and the web's (Chat.tsx).
@MainActor
final class Themed {
    static let shared = Themed()

    private weak var session: Session?
    private var heard: Subscription?
    /// Counts the accounts followed: what an earlier one still says is not listened to.
    private var turn = 0

    /// Follows what `session`'s account keeps; with nil (signed out), nothing.
    func follow(_ session: Session?) {
        guard session !== self.session || (session == nil && heard != nil) else { return }
        heard?.cancel()
        heard = nil
        self.session = session
        turn += 1
        guard let session else { return }
        let mine = turn
        Task {
            let subscription = try? await session.client.subscribeThemeChoice(listener: ThemeChoiceHeard { [weak self] choice in
                onMain {
                    guard let self, self.turn == mine else { return }
                    Look.shared.show(theme: choice.theme, accent: choice.accent)
                }
            })
            if turn == mine { heard = subscription } else { subscription?.cancel() }
        }
    }

    /// Chooses the theme for every device of the account: shown here at once, and back as it
    /// was where the server would not keep it.
    func choose(theme: String, accent: String) async throws {
        let before = (Look.shared.theme, Look.shared.accent)
        Look.shared.show(theme: theme, accent: accent)
        guard let session else { return }
        do {
            try await session.client.setThemeChoice(choice: ThemeChoice(theme: theme, accent: accent))
        } catch {
            Look.shared.show(theme: before.0, accent: before.1)
            throw error
        }
    }
}

final class ThemeChoiceHeard: ThemeChoiceListener, @unchecked Sendable {
    private let heard: @Sendable (ThemeChoice) -> Void
    init(_ heard: @escaping @Sendable (ThemeChoice) -> Void) { self.heard = heard }
    func onChange(choice: ThemeChoice) { heard(choice) }
}

extension View {
    /// For a form or a list of the app's own: on pure black where black was chosen, on a
    /// known colour scheme's surface where one is (the design lead, 2026-11-28), and as the
    /// system draws it otherwise, smaltino's own having iOS's grounds (step 9a). (The same view
    /// either way: what is in it stays as it is when the choice is made on it.) The ground goes
    /// on under the keyboard and over the foot of the screen: drawn only within the safe area,
    /// a sheet showed its own ground under there (#1C1C1E on black, or its glass half up),
    /// in an edge across the screen where the keyboard begins and above the home indicator;
    /// and under the bar at its head, which stood grey on the black page.
    func surfaces() -> some View {
        scrollContentBackground(Look.shared.page == nil ? .automatic : .hidden)
            .background(PageGround().ignoresSafeArea(edges: .vertical))
    }

    /// For the rows of such a form or list (a section, or several): only just lighter than
    /// black where black was chosen, a known scheme's surface container where one is.
    func raised() -> some View {
        listRowBackground(Look.shared.cards == nil ? nil : RowGround())
    }

    /// For the rows of a form in a sheet (`Asked`): as `raised`, and solid in smaltino's own
    /// theme too, iOS's own row's colour (`Palette.formRow`). At half height iOS draws the sheet
    /// as glass, and the rows it gives the form there let through what lies under the sheet:
    /// the quiet words of an empty field (`Text.quiet`) were 4.5:1 in dark on such a row,
    /// #C6C6C6 on #535354 over the account's screen (ThemesTests), where black's rows and a
    /// known scheme's, the app's own, kept 11:1.
    func solidRows() -> some View {
        listRowBackground(FormRowGround())
    }

    /// For the rows of a flat list of the app's own (no cards: the rooms, people, files): on
    /// the page's own ground where the app draws it (black, a known scheme), iOS's otherwise.
    func flat() -> some View {
        listRowBackground(Look.shared.page == nil ? nil : PageGround())
    }
}

/// The page's ground where the app draws it (`Look.page`), drawn by itself: it follows the theme
/// as it changes, where a list keeps the ground its rows were given at first (seen: Solarized's
/// cards stayed under Dracula's words when Dracula was chosen on the page).
struct PageGround: View {
    var body: some View { Look.shared.page ?? Color.clear }
}

/// The ground of a card's rows where the app draws it (`Look.cards`), drawn by itself, as
/// `PageGround`.
struct RowGround: View {
    var body: some View { Look.shared.cards ?? Color.clear }
}

/// The ground of a form's rows in a sheet (`Palette.formRow`), drawn by itself, as `PageGround`.
struct FormRowGround: View {
    var body: some View { Palette.formRow }
}
