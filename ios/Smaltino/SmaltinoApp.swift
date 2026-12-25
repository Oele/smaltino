import SwiftUI

/// The iOS client: SwiftUI over the same core as the web and Android clients
/// (`crates/smaltino-ffi`, through the Swift bindings UniFFI makes of it).
@main
struct SmaltinoApp: App {
    /// What iOS tells the app as a whole (Push.swift).
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var account = Account()

    var body: some Scene {
        WindowGroup {
            RootView()
                // As chosen in the settings: light, dark or black, and how large the text is.
                .modifier(Chosen())
                // The app's lock, and parental control (Lock.swift, Parental.swift).
                .modifier(Guarded())
                // (For the tests: what the notifications shown say. NotificationsTold.swift.)
                .modifier(NotificationsToldForTests())
                // (For the tests: what is kept where. ToldForTests.swift.)
                .modifier(StorageToldForTests())
                // (For the tests: iOS's warnings of work that holds the screen up, and how
                // long sounds took to begin. PerformanceTold.swift.)
                .modifier(PerformanceToldForTests())
                // (For the tests: the car's list and Siri, at hand. CarLab.swift.)
                .modifier(CarLabForTests())
                // (For the tests: the banners in each tone and place, at hand. StatesLab.swift.)
                .modifier(StatesLabForTests())
                // (For the tests: the fields and searches of each kind, at hand. FieldsLab.swift.)
                .modifier(FieldsLabForTests())
                // (For the tests: less motion asked for, and whether the list's fold moved.
                // MotionTold.swift.)
                .modifier(MotionForTests())
                #if DEBUG && targetEnvironment(simulator)
                // (For the tests: the photos "just taken" they put in the library, taken out
                // again. JustTaken.swift.)
                .task { await TestJustTaken.removeIfAsked() }
                #endif
                .environment(account)
                .tint(Theme.primary)
                // The app opened at an address: a link into Matrix, kept until it can be
                // followed (OutsideLinks.swift), whether signed in yet or not; or the share
                // extension's (ShareInbox.swift). One place for both: what is opened is
                // handed to one of them by what it is.
                .onOpenURL { url in
                    if !OutsideLinks.shared.opened(url) { ShareInbox.shared.opened(url) }
                }
        }
    }
}

/// What is on screen: the sign-in form, or the account's rooms.
struct RootView: View {
    @Environment(Account.self) private var account

    var body: some View {
        switch account.stage {
        case .starting:
            LoadingView(words: t("Starting…"))
        case let .signedOut(notice, again, unread):
            // (A form of its own for each account to sign in again, or that could not be
            // brought back: nothing typed carries over.)
            SignInView(notice: notice, again: again, unread: unread)
                .id(again?.userId)
                .id(unread?.userId)
        case .signedIn(let session):
            // Locked by the server's admin: nothing else works, and nothing else is shown.
            if case let .locked(reason) = session.account {
                AccountLockedView(session: session, reason: reason)
            } else {
                // The community rules first, where the account has not agreed to them
                // (CommunityRules.swift).
                AgreedToRules(session: session) {
                    // And this device, where it has just signed in.
                    if session.confirming {
                        DeviceCheckView(session: session)
                            // Being called meanwhile: heard, so it is to be answered or declined too.
                            .overlay(alignment: .top) { RingingBar(session: session) }
                    } else {
                        RoomsView(session: session)
                            // Suspended: what others would see is not offered (Restricted.swift).
                            .environment(\.suspended, session.account == .suspended)
                    }
                }
                // A new session is a new screen: nothing of the one before carries over.
                .id(ObjectIdentifier(session))
            }
        }
    }
}

/// Runs `work` on the main thread, in the order the calls came. The core calls its
/// listeners on threads of its own, one change after another; the screens live on the
/// main thread.
func onMain(_ work: @escaping @MainActor () -> Void) {
    DispatchQueue.main.async { MainActor.assumeIsolated(work) }
}
