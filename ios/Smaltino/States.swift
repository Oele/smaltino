import SwiftUI

// What stands where a list or a view has nothing, has not come yet, or could not be had
// (design step 7): `EmptyState`, `LoadingRows`, `LoadingView` and `LoadingInline`,
// `ErrorText` and `ErrorView`. The same set as Android's ui/States.kt and the web's
// EmptyState.tsx, Loading.tsx and ErrorText.tsx, drawn as iOS draws its own: an empty page
// and a view that failed are `ContentUnavailableView`, placeholder rows are real rows with
// stand-in words, redacted, and spinners are the system's. None of them fetches anything:
// the screen says what is, and these draw it. (`ErrorText` is used by `Banner` already; the
// rest are put in place by step 7b.)

/// Where a list or a view has nothing: the words that say so, at the list's top (`inline`),
/// or, where the view is that list, as iOS says a page has nothing (`page`: a drawing, the
/// words as a title, a sentence of what to do, and one action).
struct EmptyState: View {
    enum Size { case inline, page }

    let text: String
    var size: Size = .inline
    /// One sentence of what to do, for a page.
    var words: String?
    /// An SF Symbol, for a page.
    var symbol: String?
    /// One action, for a page: its words and what it does.
    var action: (title: String, act: () -> Void)?
    /// What the tests know the words by.
    var id: String?
    /// 16 in from the sides, inline: not where what holds it is already (a picker's grid).
    var inset = true

    var body: some View {
        switch size {
        case .inline:
            Text(text)
                .font(.bodyMedium)
                .foregroundStyle(Theme.onSurfaceVariant)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, inset ? Space.l : 0)
                .padding(.vertical, Space.xl)
                .identified(id)
                .transition(.opacity, taking: Motion.medium)
        case .page:
            ContentUnavailableView {
                Group {
                    if let symbol { Label(text, systemImage: symbol) } else { Text(text) }
                }
                .identified(id)
            } description: {
                if let words { Text(words) }
            } actions: {
                if let action {
                    Button(action.title, action: action.act).accessibilityIdentifier("empty-action")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("empty-state")
            .transition(.opacity, taking: Motion.medium)
        }
    }
}

extension View {
    /// One of these states as a row of a plain list: without the list's own insets and
    /// lines, so that its words begin where the rows' do (16 in), and placeholder rows where
    /// the rows that replace them will.
    func stateRow() -> some View {
        listRowInsets(EdgeInsets()).listRowSeparator(.hidden)
    }

    /// One of these states as a row of a list or a form's card, 16 in from its edge where its rows'
    /// words begin, 8 above and under.
    func stateInset() -> some View {
        listRowInsets(EdgeInsets(top: Space.s, leading: Space.l, bottom: Space.s, trailing: Space.l))
    }

    /// An empty page (`EmptyState`'s page) over a list that holds nothing, `empty`: the
    /// list stays under it, as the system's own pages have it.
    func emptyPage(_ empty: Bool, _ text: String, words: String? = nil, symbol: String? = nil,
                   action: (title: String, act: () -> Void)? = nil, id: String? = nil) -> some View {
        overlay {
            if empty {
                EmptyState(text: text, size: .page, words: words, symbol: symbol, action: action, id: id)
            }
        }
    }
}

/// The shapes of the rows that placeholder rows stand for, as `ListRow`'s densities.
enum LoadingShape {
    /// Rooms, people, devices, pinned messages, the allowed list.
    case twoLine
    case oneLine
    /// A list in a sheet.
    case compact
    /// Files: a square picture.
    case thumbnail
    /// Threads, public rooms.
    case threeLine
}

/// Rows of a list that has not come yet: real rows (`ListRow`) with stand-in words, redacted
/// (iOS's own placeholder look), as high as the rows they stand for, so that nothing moves
/// when those come. They pulse (opacity 1 to 0.6 and back, `long` twice each way, all
/// together), still where less motion is asked for. To VoiceOver one thing, `words`
/// ("Loading people…"). Shown only after `medium` of waiting (`AfterAWhile`).
struct LoadingRows: View {
    let shape: LoadingShape
    var count = 3
    let words: String

    @State private var dim = false
    @Environment(\.accessibilityReduceMotion) private var reduced

    /// Stand-in words of fixed lengths (not random, so that pictures compare).
    private static let headlines = ["Placeholder row", "A longer placeholder", "Placeholder", "Row of a list"]
    private static let supporting = ["The words under a row that is coming", "Words under it", "More words under the row"]

    var body: some View {
        AfterAWhile {
            VStack(spacing: 0) {
                ForEach(0..<count, id: \.self) { index in row(index) }
            }
            .redacted(reason: .placeholder)
            .opacity(dim ? 0.6 : 1)
            .accessibilityHidden(true)
            .onAppear {
                guard !reduced else { return }
                withAnimation(Motion.standard(2 * Motion.long).repeatForever(autoreverses: true)) { dim = true }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(words)
        .accessibilityIdentifier("loading-rows")
    }

    @ViewBuilder private func row(_ index: Int) -> some View {
        let headline = Self.headlines[index % Self.headlines.count]
        let supporting = Self.supporting[index % Self.supporting.count]
        switch shape {
        case .twoLine:
            ListRow(headline, supporting: supporting, leading: .icon("circle.fill"), density: .twoLine)
        case .oneLine:
            ListRow(headline, leading: .icon("circle.fill"), density: .oneLine)
        case .compact:
            ListRow(headline, leading: .icon("circle.fill"), density: .compact)
        case .thumbnail:
            ListRow(headline, supporting: supporting, leading: .thumbnail(AnyView(Rectangle().fill(Theme.surfaceContainerHighest))),
                    density: .twoLine)
        case .threeLine:
            ListRow(headline, supporting: supporting, thirdLine: supporting, leading: .icon("circle.fill"), density: .twoLine)
        }
    }
}

/// A view whose content has not come: the system's spinner, large, in the theme's primary,
/// across the middle and 48 below the top, with `words` under it where they say more than
/// "Loading" ("Opening…"). Shown only after `medium` of waiting.
struct LoadingView: View {
    var words: String?
    /// At once, without the wait: where the user just asked for it again ("Try again").
    var atOnce = false
    /// Filling the view, 48 below its top; or, where what holds it places it (a step among
    /// others in the middle of a screen), only as large as it is.
    var fill = true

    var body: some View {
        AfterAWhile(atOnce: atOnce) {
            VStack(spacing: Space.l) {
                ProgressView()
                    .controlSize(.large)
                    .tint(Theme.primary)
                if let words {
                    Text(words).font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant).multilineTextAlignment(.center)
                }
            }
            .padding(.top, fill ? Space.xxxl : 0)
            .frame(maxWidth: .infinity, maxHeight: fill ? .infinity : nil, alignment: .top)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(words ?? t("Loading…"))
            .accessibilityIdentifier("loading")
        }
    }
}

/// Part of a view that has not come: a small spinner and `words` on one line, 16 in from
/// the sides (`inset`; not where what holds it is already); the spinner alone where there are
/// no words. Shown only after `medium`.
struct LoadingInline: View {
    var words: String?
    var inset = true

    var body: some View {
        AfterAWhile {
            HStack(spacing: Space.s) {
                ProgressView()
                if let words {
                    Text(words).font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant)
                }
            }
            .frame(maxWidth: .infinity, alignment: words == nil ? .center : .leading)
            .padding(.horizontal, inset ? Space.l : 0)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("loading-inline")
        }
    }
}

/// A part of a view asked for anew while what it showed stays (the room list while the rooms
/// of a space just chosen are asked for): Material's linear indicator, indeterminate, as
/// Android's and the web's (iOS has no such bar of its own), 4 high along the top of what it
/// is about, laid over it so that nothing moves: a stretch of the theme's primary going across
/// its track, secondary-container; standing in the middle where less motion is asked for.
/// Shown only after `medium`; at once (`atOnce`) where the user just asked again ("Try
/// again"). To VoiceOver, `words`.
struct LoadingBar: View {
    let words: String
    var atOnce = false

    @State private var across = false
    @Environment(\.accessibilityReduceMotion) private var reduced

    var body: some View {
        AfterAWhile(atOnce: atOnce) {
            GeometryReader { box in
                let wide = box.size.width
                Capsule()
                    .fill(Theme.primary)
                    .frame(width: wide * 0.4)
                    // (From out of sight at the start to out of sight at the end, and again.)
                    .offset(x: reduced ? wide * 0.3 : (across ? wide : -wide * 0.4))
            }
            .frame(height: 4)
            .frame(maxWidth: .infinity)
            .background(Theme.secondaryContainer)
            .clipped()
            .onAppear {
                guard !reduced else { return }
                withAnimation(Motion.standard(4 * Motion.long).repeatForever(autoreverses: false)) { across = true }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(words)
        .accessibilityAddTraits(.updatesFrequently)
        .accessibilityIdentifier("loading-bar")
    }
}

/// What went wrong, in the theme's error colour (never iOS's red), said to VoiceOver as it
/// appears: under the field it is about (`field`, footnote), or under what failed, in a
/// sheet, a form, a page or a banner (`block`, subheadline), with "Try again" after the
/// words where a part could not be had (`retry`).
struct ErrorText: View {
    enum Kind { case field, block }

    let text: String
    var kind: Kind = .block
    var retry: (() -> Void)?
    /// What the tests know the words by.
    var id: String?
    /// In the middle, where all around it is (a screen of its own, as the lock's).
    var centred = false

    init(_ text: String, kind: Kind = .block, id: String? = nil, centred: Bool = false, retry: (() -> Void)? = nil) {
        self.text = text
        self.kind = kind
        self.id = id
        self.centred = centred
        self.retry = retry
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.s) {
            Text(text)
                .font(kind == .field ? .bodySmall : .bodyMedium)
                .foregroundStyle(Theme.error)
                .multilineTextAlignment(centred ? .center : .leading)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: centred ? .center : .leading)
                .identified(id)
            if let retry {
                Button(action: retry) { Text(t("Try again")).font(.labelLarge).touchArea() }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("try-again")
            }
        }
        .onAppear { announce(text) }
        .onChange(of: text) { announce(text) }
    }
}

/// A conversation that could not be opened, in its place: as an empty page, with the error's
/// drawing, a title, the reason (the app's own words, `openingFailure`) and "Try again",
/// bordered (a failure is not what the view is for). Its words in the conversation's own
/// roles, on its ground, 4.5:1 or more in every theme: iOS's grey for a page's description
/// was 3.4:1 on white. The reason whole, on as many lines as it takes; where all of it does
/// not fit (the largest text on a small screen), it scrolls, and stands in the middle where it
/// fits. To VoiceOver: the title and the reason, each whole, then "Try again".
struct ErrorView: View {
    let title: String
    let reason: String
    var retry: (() -> Void)?

    var body: some View {
        GeometryReader { space in
            ScrollView {
                ContentUnavailableView {
                    Label {
                        Text(title)
                            .foregroundStyle(InChat.onSurface)
                            .fixedSize(horizontal: false, vertical: true)
                    } icon: {
                        Image(systemName: "exclamationmark.triangle").foregroundStyle(Theme.error)
                    }
                } description: {
                    Text(reason)
                        .foregroundStyle(InChat.onSurfaceVariant)
                        .fixedSize(horizontal: false, vertical: true)
                } actions: {
                    if let retry {
                        // Bordered as Buttons.swift has it, in the conversation's quiet grey
                        // under the accent's words, as iOS's own quieter buttons are: iOS's
                        // `.bordered` tints its ground with the accent, which left the words
                        // 4.0 to 4.5:1 in five dark themes. Each theme holds the accent at 4.5:1
                        // or more on this grey (scripts/theme/pairs.json).
                        Button(action: retry) { Text(t("Try again")).foregroundStyle(Theme.primary) }
                            .buttonStyle(.borderedProminent)
                            .tint(InChat.surfaceContainerHigh)
                            .accessibilityIdentifier("try-again")
                    }
                }
                .frame(minHeight: space.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("error-view")
        .onAppear { announce("\(title) \(reason)") }
    }
}

/// What comes only after `medium` of waiting, fading in (`short`, enter): what comes sooner
/// never flashes a spinner or grey rows. It takes its room from the start, unseen (a row of a
/// list that held nothing yet was never drawn, and never waited), so nothing moves as it
/// comes.
struct AfterAWhile<Content: View>: View {
    /// At once, without the wait.
    var atOnce = false
    @ViewBuilder let content: Content
    @State private var shown = false

    var body: some View {
        content
            .opacity(shown || atOnce ? 1 : 0)
            .motion(Motion.enter(Motion.short), value: shown)
            .task {
                try? await Task.sleep(for: .seconds(Motion.medium))
                shown = true
            }
    }
}

/// Says `words` to VoiceOver as they appear, after what is being said.
private func announce(_ words: String) {
    guard UIAccessibility.isVoiceOverRunning else { return }
    var said = AttributedString(words)
    said.accessibilitySpeechAnnouncementPriority = .low
    AccessibilityNotification.Announcement(said).post()
}
