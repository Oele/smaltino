import UIKit

/// What the app does when it leaves the screen, and when it comes back.
///
/// iOS suspends an app moments after it has left the screen: it stays in memory and runs
/// nothing. An app that is suspended while it holds a database open in a folder it shares
/// with an extension is ended by iOS, and the process that is woken for a notification has
/// to take the stores while the app sleeps. So the core is told to pause (it stops syncing,
/// lets what is being sent go out, and closes its databases), in time that iOS is asked for,
/// and to resume when the app comes back: what arrived meanwhile comes in then, and what
/// was open goes on as it was.
///
/// It is the app as a whole that leaves and comes back, not one of its windows: on an iPad
/// with two, one of them going out of sight changes nothing here.
///
/// Not during a call (Calls.swift): the keys of the others' sound come to the core as
/// messages, and its membership in the call is kept alive by a request every five seconds,
/// which ends it after eight if it stops; so the core goes on syncing for as long as the
/// call lasts. iOS lets the app run while it is out of sight for that long, as it plays and
/// records sound (UIBackgroundModes `audio`). When the call ends out of sight, the core
/// pauses then.
@MainActor
final class Background {
    static let shared = Background()

    /// The account that pauses.
    private weak var session: Session?
    /// The accounts signed in here, for what is done as one that is not on screen.
    private weak var here: Account?
    private var listening = false
    /// The time iOS was asked for, for the pause under way.
    private var time = UIBackgroundTaskIdentifier.invalid
    /// Whether the app is out of sight; and whether the core was let be for a call meanwhile.
    private var away = false
    private var keptForCall = false
    /// How many things the app was woken for out of sight are being done (`awake`): while
    /// one is, leaving the screen does not pause; the last one done does.
    private var working = 0
    #if DEBUG
    /// For the tests: whether the core goes on when the app leaves the screen (`left`).
    private static let goesOn = ProcessInfo.processInfo.arguments.contains("--no-pause")
    #endif

    /// The account signed in: from now on it pauses when the app leaves the screen.
    func begin(_ session: Session) {
        self.session = session
        guard !listening else { return }
        listening = true
        let center = NotificationCenter.default
        center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { Background.shared.left() }
        }
        center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                Background.shared.cameBack()
                Push.shared.seenAgain()
            }
        }
    }

    /// The app has left the screen: the core pauses, in time asked of iOS for it, which
    /// would suspend the app in the middle of it otherwise.
    private func left() {
        away = true
        // (In the words of the language chosen now: NotificationActions.swift.)
        NotificationActions.offer()
        guard let client = session?.client else { return }
        // In a call the core goes on: see above. It pauses when the call is over.
        if Calls.shared.going {
            keptForCall = true
            NSLog("smaltino: not paused, for the call")
            return
        }
        keptForCall = false
        #if DEBUG
        // (For the tests: started with `--no-pause`, the core goes on out of sight, as it does
        // in a call, without one. A simulator does not suspend an app that a test started.)
        if Self.goesOn {
            NSLog("smaltino: not paused, for the test")
            return
        }
        #endif
        // Something the app was woken for is under way: it pauses when that is done.
        guard working == 0 else { return }
        timeDone()
        // (When iOS says the time is up, the app is suspended as it is: the pause goes on
        // when the app runs again, or is called off by the resume.)
        let asked = UIApplication.shared.beginBackgroundTask(withName: "pause") {
            MainActor.assumeIsolated { Background.shared.timeDone() }
        }
        time = asked
        Task {
            let began = Date()
            do {
                try await client.pause()
                NSLog("smaltino: paused in %.0f ms", Date().timeIntervalSince(began) * 1000)
            } catch {
                NSLog("smaltino: could not pause: \(said(error))")
            }
            // (Unless the app has left again meanwhile, and asked for time anew.)
            if time == asked { timeDone() }
        }
    }

    /// The call is over (or was left): if the app is out of sight and the core was let be
    /// for it, the core pauses now.
    ///
    /// Also of an app that never was on screen: one iOS started for a ring that was answered on
    /// its call screen (SystemCalls.swift).
    func callOver() {
        guard away && keptForCall || UIApplication.shared.applicationState == .background else { return }
        left()
    }

    /// The app is coming back: the core resumes. A pause still under way is called off.
    /// The rings that were on as the app left wait for what the sync brings then
    /// (Ringing.swift).
    private func cameBack() {
        away = false
        keptForCall = false
        guard let client = session?.client else { return }
        let resumed = Task {
            let began = Date()
            do {
                try await client.resume()
                NSLog("smaltino: resumed in %.0f ms", Date().timeIntervalSince(began) * 1000)
            } catch {
                NSLog("smaltino: could not resume: \(said(error))")
            }
        }
        Ringing.shared.cameBack(resumed)
    }

    /// Tells iOS that the time asked for is no longer needed.
    private func timeDone() {
        guard time != .invalid else { return }
        UIApplication.shared.endBackgroundTask(time)
        time = .invalid
    }

    /// The accounts are there (at the start of the app): what the app is woken for is done
    /// as the account it is for (`awake`).
    func met(_ accounts: Account) {
        here = accounts
    }

    /// Does `work` with the core awake, for something iOS woke the app for while it is out
    /// of sight (an answer from a notification of `roomId`: NotificationActions.swift), in
    /// time asked of iOS for it, as the account it is for: `userId`, which the notification
    /// was read as, or where it does not say, the one whose rooms hold the room
    /// (`Account.whose`). The account that pauses with the app (the one on screen) resumes
    /// first, where it was paused, and pauses again after, where the app is still out of
    /// sight and nothing else of the kind is under way. Another account is woken as the
    /// accounts wake one that is not on screen (`Account.actAside`): it resumes for the
    /// while, and pauses again after, and the one on screen is left as it is. iOS may have
    /// started the app for it: then the accounts are waited for, which come back a moment
    /// after the start (the one on screen then begins to sync, and pauses after this too).
    /// Nil where the account is not signed in here, or does not come back.
    ///
    /// For Siri (Siri.swift), which asks one thing after another (who is meant, then whether
    /// to go ahead, then to do it; or to read out, then to mark as read): `roomId` may be
    /// nil, for the account awake (the one on screen); and `lingering` keeps the core awake
    /// that long after, out of sight, in time asked of iOS, for what Siri asks next, before
    /// it pauses (it is not paused and resumed between every step). The answer goes back
    /// at once all the same.
    @discardableResult
    func awake<T: Sendable>(_ name: String, in roomId: String?, as userId: String?, lingering: Duration = .zero,
                            _ work: @escaping @MainActor (Session) async -> T) async -> T? {
        let asked = AskedTime(name)
        defer { asked.done() }
        working += 1
        var done: T?
        let until = Date().addingTimeInterval(15)
        while here == nil, Date() < until { try? await Task.sleep(for: .milliseconds(100)) }
        if let whose = await here?.whose(roomId, said: userId, until: until) {
            if let session, session.userId == whose {
                do {
                    try await session.client.resume()
                } catch {
                    NSLog("smaltino: could not resume for \(name): \(said(error))")
                }
                done = await work(session)
            } else {
                done = await here?.actAside(whose, work)
            }
        }
        working -= 1
        if lingering > .zero {
            let time = TimeAsked("\(name), after")
            Task {
                try? await Task.sleep(for: lingering)
                await self.pauseIfIdle(after: name)
                time.done()
            }
            return done
        }
        await pauseIfIdle(after: name)
        return done
    }

    /// Does `work`, which the user began on screen and which is to be finished should the
    /// app leave the screen meanwhile (a ring declined, whose word is tried again for a
    /// while: Ringing.swift): in time asked of iOS for it, and the core does not pause until
    /// it is done (as for what the app is woken for, `awake`).
    func finishing(_ name: String, _ work: @escaping @MainActor () async -> Void) async {
        let asked = AskedTime(name)
        defer { asked.done() }
        working += 1
        await work()
        working -= 1
        await pauseIfIdle(after: name)
    }

    /// Pauses the core again after something the app was woken for, where nothing else of
    /// the kind is under way and the app is out of sight: out of sight meanwhile without a
    /// pause of its own, if the app came on screen and left again (see `left`); or begun out
    /// of sight, where iOS started the app. Not during a call, which keeps the core going out
    /// of sight: see above.
    private func pauseIfIdle(after name: String) async {
        guard working == 0, UIApplication.shared.applicationState == .background, !Calls.shared.going,
              let client = session?.client else { return }
        let began = Date()
        do {
            try await client.pause()
            NSLog("smaltino: paused again after %@ in %.0f ms", name, Date().timeIntervalSince(began) * 1000)
        } catch {
            NSLog("smaltino: could not pause after \(name): \(said(error))")
        }
    }
}

/// Time asked of iOS to finish something out of sight, given back once: when it is
/// finished, or when iOS says the time is up.
@MainActor
final class AskedTime {
    private var id = UIBackgroundTaskIdentifier.invalid

    init(_ name: String) {
        id = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            MainActor.assumeIsolated { self?.done() }
        }
    }

    func done() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}
