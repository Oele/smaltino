import CallKit
import Foundation
import UserNotifications

/// What iOS starts for a notification on its way to the screen: a small process of the
/// app's own, beside the app or without it, that may change what the notification says.
/// The push itself says only "New message", which event in which room, and for which account
/// by a tag that means nothing elsewhere (the push gateway knows no more, and is not to).
/// Here it comes to say who wrote and what: the core reads the message with the keys on
/// this device (`announcementFor`, the one call of crates/smaltino-notify; `woken.rs` in the
/// core says how), from the store and with the kept sign-in of the account it is for, which
/// the app shares with this process (`AppGroup`, `Keychain`, `AccountsHere`: with several
/// accounts, whose it is is read from the tag here, or guessed where there is none), and the
/// words are put as the app would put them (`wording`), in the language chosen in the app,
/// and as much of them as the user chose a notification to show there (`NotificationShows`).
/// The word that someone started a call is said as a ring: who is calling, with a ringtone,
/// followed by "Missed call" when the ring is over (`rung`). Then, with what time is left,
/// the pictures of who wrote or calls and of the room are put on it, as iOS shows them for
/// an app that people talk in (`NotificationFaces`); without them where they are not had
/// in time. A ring is shown at once, and the push's own notification held back while what
/// becomes of it is looked at, for as long as iOS lets this process run: given up meanwhile,
/// it is a missed call at once (`watched`). That is where the ring stays a notification: iOS's
/// own call screen has it where it can (`handedOver`).
///
/// Where the core has nothing better (the message could not be found or read in time, no
/// account is kept, or none can be read yet: before the device was unlocked once after it
/// started), the notification goes on as it came. Where the core says there is nothing to
/// tell (parental control does not allow it, the user's settings pass it over, it was
/// deleted meanwhile), nothing is shown at all, as Android shows nothing then: with Apple's
/// leave to hand iOS an empty notification for that (`NotificationFilter`), which a build
/// claims unless SMALTINO_IOS_NSE_FILTERING=0; without it the notification goes on as it
/// came there too. Nothing is written but what
/// reading a message needs: its key, where the device did not have it yet, and a sign-in
/// at the server's own page whose token had run out, renewed here and kept where the app
/// takes it from (`KeptSessions`, each account's in its own `Kept`; the core renews one
/// process at a time); and for which account a notification was told (`AccountsHere.told`).
///
/// A build for testing says under the title what became of a notification that goes on as
/// it came, so that a test can see that it passed through here, and how.
final class NotificationService: UNNotificationServiceExtension {
    /// What iOS wants back, and what there is to give it so far. iOS asks on threads of
    /// its own and the answer comes on one of Swift's: hence the lock.
    private let lock = NSLock()
    private var hand: ((UNNotificationContent) -> Void)?
    private var content: UNNotificationContent?
    /// The ring this process shows itself while it holds back the push's own notification
    /// (`watched`), which goes when that is handed over.
    private var shownRing: String?

    /// How long the core may take over one message. iOS gives the whole of this some thirty
    /// seconds; a second notification that came meanwhile waits for the first inside its own
    /// time (the core answers one at a time). A renewal of the tokens that is under way when
    /// time is up is waited for up to six seconds more, so that what it renewed is kept.
    private static let within: TimeInterval = 20

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        // Every request of the core from here on names the extension (UserAgent).
        _ = UserAgent.value
        let (came, whose) = Self.whose(request.content)
        lock.withLock {
            hand = contentHandler
            content = came
        }
        Task {
            let arrived = Date()
            let (told, faces, ring) = await Self.told(came, whose, as: request.identifier)
            // A ring for iOS's own call screen: nothing is shown for its push.
            if let ring, await Self.handedOver(ring, told) {
                return self.deliver(Self.nothingShown(ring.eventId, "a ring handed to the call screen"))
            }
            var said = told
            if NotificationFaces.allowed, let (faces, userId) = faces {
                // What iOS is given should its time run out while the pictures are fetched.
                self.lock.withLock { self.content = told }
                let began = Date()
                said = await faces.put(on: told, for: userId, within: Self.within - began.timeIntervalSince(arrived))
                Self.measure("faces put on", since: began)
            }
            guard let ring else { return self.deliver(said) }
            self.deliver(await self.watched(ring, said, plain: told, as: request.identifier, since: arrived))
        }
    }

    /// Whose a push says it is.
    private enum Whose {
        /// That of the account whose tag it came with.
        case account(String)
        /// It came with a tag of no account kept here (`tag`, where it could be read): one
        /// that signed out, whose homeserver could not be told to stop.
        case stranger(tag: String?)
        /// It came without a tag, through a pusher made by a build from before there were
        /// tags: to be guessed.
        case unsaid
    }

    /// Whose the push `came` is, by the tag of its account (`AccountsHere.tag`) that the
    /// gateway puts beside the room and the event as "account". From here on "account" says
    /// the Matrix ID, as the rest of the app reads it (a touch, `Push.touched`; what is chosen
    /// on a notification, NotificationActions.swift), also on a notification that goes on as
    /// it came; a tag of no account here is taken away.
    ///
    /// And the number for the app's icon, which the homeserver gives for that account, becomes
    /// that of every account here together (`AccountsHere.onIcon`).
    private static func whose(_ came: UNNotificationContent) -> (UNNotificationContent, Whose) {
        guard let tag = came.userInfo["account"] as? String else { return (came, .unsaid) }
        guard let said = came.mutableCopy() as? UNMutableNotificationContent else { return (came, .stranger(tag: nil)) }
        guard let userId = AccountsHere.account(tagged: tag) else {
            said.userInfo.removeValue(forKey: "account")
            return (said, .stranger(tag: tag))
        }
        said.userInfo["account"] = userId
        if let news = came.badge?.intValue { said.badge = AccountsHere.onIcon(news, of: userId) as NSNumber }
        return (said, .account(userId))
    }

    /// iOS gives about thirty seconds; when they are up it asks for whatever there is, and
    /// shows the notification as it came if nothing is handed over.
    override func serviceExtensionTimeWillExpire() {
        deliver(nil)
    }

    /// Hands over `told`, or else the notification as it came: once. A ring shown meanwhile
    /// goes, as the push's own notification takes its place.
    private func deliver(_ told: UNNotificationContent?) {
        let (hand, content, shown) = lock.withLock {
            defer {
                self.hand = nil
                self.shownRing = nil
            }
            return (self.hand, told ?? self.content, self.shownRing)
        }
        if let shown { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [shown]) }
        guard let hand, let content else { return }
        hand(Self.withSoundChoice(content))
    }

    /// Check once more on delivery, also when the extension expired or could not
    /// identify the event. Never restore a sound taken away by another rule.
    private static func withSoundChoice(_ content: UNNotificationContent) -> UNNotificationContent {
        guard content.sound != nil, NotificationSound.silent(for: content.userInfo),
              let quiet = content.mutableCopy() as? UNMutableNotificationContent else { return content }
        quiet.sound = nil
        quiet.userInfo.removeValue(forKey: CallNotification.turns)
        return quiet
    }

    /// Hands `ring`, worded as `said`, to the app for iOS's own call screen (CallHandOver.swift,
    /// SystemCalls.swift), and says whether iOS took it: then the app tells of the ring from here
    /// on, and of what becomes of it. The "Missed call" asked of iOS for the ring's end (`rung`)
    /// stays: should the app hear no more of the ring, or not be started at all, it comes. Not
    /// while the app is in front, where it rings itself, or in a call, during which a ring is a
    /// notification; nor where there is no call screen (China, a simulator, a build without
    /// Apple's leave to show nothing).
    private static func handedOver(_ ring: Ring, _ said: UNNotificationContent) async -> Bool {
        guard Filtering.claimed, CallHandOver.here, let account = said.userInfo["account"] as? String else { return false }
        let id = CallHandOver.id(of: ring.eventId)
        if await CallHandOver.appRingsNow() {
            CallScreenLog.note("not handed over: the app rings", id)
            return false
        }
        do {
            try await CXProvider.reportNewIncomingVoIPPushPayload(CallHandOver.payload(ring, as: account))
            CallScreenLog.note("handed over", id)
            NSLog("smaltino: a ring was handed to the call screen")
            return true
        } catch {
            CallScreenLog.note("not taken over \((error as NSError).domain) \((error as NSError).code)", id)
            NSLog("smaltino: iOS did not take a ring for the call screen: \(error)")
            return false
        }
    }

    /// How long after a push came its own notification is held back at most, of the thirty
    /// seconds or so that iOS gives: what is handed over later may not be taken.
    private static let holding: TimeInterval = 25

    /// What became of a ring, as far as this process saw.
    private enum Became {
        /// As the homeserver says it (`ringEndFor`): given up, answered or declined.
        case ended(RingEnd)
        /// The app took the ring over: it took back the "Missed call" that was to follow the
        /// ring (ios/Smaltino/CallNotifications.swift), as it does when it rings on screen, is
        /// answered or declined from the notification, or hears what became of the ring.
        case takenOver
        /// Still on, as far as could be seen, when the time to hold the push back was up.
        case stillOn
    }

    /// The ring `ring`, worded as `said` (`plain` without faces), which iOS knows as
    /// `identifier`, shown at once while what becomes of it is looked at: what the push's own
    /// notification is to say once that is known, or once it may be held back no longer.
    ///
    /// Nothing pushes the one who called giving up (their leave is no event a homeserver
    /// notifies of: the core's ring_end.rs), so the ring's notification stood until the ring
    /// was over by itself, half a minute and more after they had hung up (an iPhone out of
    /// sight and locked, 3 December 2026). So the ring is shown here as a notification of its
    /// own (`CallNotification.shown`), with its ringtone, and the push's own is held back
    /// meanwhile, while the core asks the homeserver every second what became of it:
    ///
    /// - Given up: "Missed call" in its place now, the one iOS was to show at the ring's end,
    ///   counting what that counted.
    /// - Answered or declined on another device: not missed. The room's missed calls that the
    ///   ring took along are shown again, quietly, as when the app takes a ring over; and the
    ///   push's own notification shows nothing, as Android leaves nothing of such a ring
    ///   (`over`). In a build without Apple's leave to show nothing, it says quietly that a
    ///   call was begun.
    /// - Taken over by the app: the same, nothing (without the leave: the same quiet word,
    ///   which the app takes away as it took the ring's; on screen it never shows).
    /// - Still on when the time to hold it back is up (some 25 seconds), or a moment before
    ///   the ring is over by itself: the ring again, in the push's own notification, without
    ///   its sound a second time and without coming over the screen; "Missed call" follows it
    ///   at the ring's end, as before.
    private func watched(_ ring: Ring, _ said: UNNotificationContent, plain: UNNotificationContent,
                         as identifier: String, since arrived: Date) async -> UNNotificationContent {
        guard said.categoryIdentifier == CallNotification.category,
              let userId = said.userInfo["account"] as? String,
              let stores = AppGroup.stores else { return said }
        let end = min(arrived.addingTimeInterval(Self.holding),
                      Date(timeIntervalSince1970: Double(ring.until) / 1000 - 1.5))
        guard end.timeIntervalSinceNow > 2 else { return said }
        let center = UNUserNotificationCenter.current()
        let shown = CallNotification.shown(identifier)
        do {
            try await center.add(UNNotificationRequest(identifier: shown, content: Self.withSoundChoice(said), trigger: nil))
        } catch {
            NSLog("smaltino: a ring was not shown by itself: \(error)")
            return said
        }
        let quiet = Self.quietly(said)
        // What iOS is given should its time run out meanwhile.
        lock.withLock {
            self.content = quiet
            self.shownRing = shown
        }
        let (roomId, eventId) = (ring.roomId, ring.eventId)
        let became: Became = await Self.first([
            {
                // (What brings the account back, read right before it is used.)
                guard let kept = Keychain.all().first(where: { $0.userId == userId })?.kept else {
                    try? await Task.sleep(for: .seconds(max(0, end.timeIntervalSinceNow)))
                    return .stillOn
                }
                let ended = await ringEndFor(session: kept.session, stores: stores.path, roomId: roomId,
                                             eventId: eventId, within: max(0, end.timeIntervalSinceNow))
                guard ended != .unknown else {
                    // (Not known so soon where the homeserver could not be asked: held back all
                    // the same, the ringtone sounding on.)
                    try? await Task.sleep(for: .seconds(max(0, end.timeIntervalSinceNow)))
                    return .stillOn
                }
                return .ended(ended)
            },
            {
                while end.timeIntervalSinceNow > 0, !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(250))
                    let waiting = await UNUserNotificationCenter.current().pendingNotificationRequests()
                    if !waiting.contains(where: { $0.identifier == identifier }) { return .takenOver }
                }
                return .stillOn
            },
        ])
        NSLog("smaltino: what became of a ring: \(became)")
        switch became {
        case .ended(.givenUp):
            // The "Missed call" that waits for the ring's end, said now. (Taken back by the app
            // in the meantime: the app says what became of the ring.)
            guard let missed = await center.pendingNotificationRequests().first(where: { $0.identifier == identifier }) else {
                return Self.over(plain, ring)
            }
            center.removePendingNotificationRequests(withIdentifiers: [identifier])
            return missed.content
        case .ended(.answered), .ended(.declined):
            if let waiting = await center.pendingNotificationRequests().first(where: { $0.identifier == identifier }) {
                center.removePendingNotificationRequests(withIdentifiers: [identifier])
                if let back = CallNotification.given(back: waiting.content) {
                    try? await center.add(UNNotificationRequest(
                        identifier: CallNotification.missedIdentifier(ring.roomId, of: userId), content: back, trigger: nil))
                }
            }
            return Self.over(plain, ring)
        case .takenOver:
            return Self.over(plain, ring)
        case .stillOn, .ended(.unknown):
            return quiet
        }
    }

    /// The ring `said` once more, as the push's own notification in the place of the one
    /// shown so far: without a sound, and without coming over the screen again.
    private static func quietly(_ said: UNNotificationContent) -> UNNotificationContent {
        guard let quiet = said.mutableCopy() as? UNMutableNotificationContent else { return said }
        quiet.sound = nil
        quiet.interruptionLevel = .passive
        return quiet
    }

    /// What the push's own notification says of a ring that is over and not missed (`plain`:
    /// its words without faces): nothing at all, as Android leaves nothing of it, where the
    /// build claims Apple's leave for that (`NotificationFilter`); else that it was `begun`.
    private static func over(_ plain: UNNotificationContent, _ ring: Ring) -> UNNotificationContent {
        guard NotificationFilter.showsNothing(.ringOverElsewhere, claimed: Filtering.claimed) else { return begun(plain, ring) }
        return nothingShown(ring.eventId, "a ring over and not missed")
    }

    /// That `ring` was begun, quietly, among its room's notifications: what the push's own
    /// notification says of a ring that is over and not missed, in a build without Apple's
    /// leave to show nothing (`plain`: its words without faces). It still names the ring, so
    /// that the app, where it took the ring over, takes it away as it takes the ring's own
    /// (CallNotifications.swift).
    private static func begun(_ plain: UNNotificationContent, _ ring: Ring) -> UNNotificationContent {
        guard let begun = plain.mutableCopy() as? UNMutableNotificationContent else { return plain }
        var told = ring
        told.rings = false
        begun.title = ringNotificationWording(told)
        begun.body = ""
        begun.categoryIdentifier = ""
        begun.threadIdentifier = ring.roomId
        begun.sound = nil
        begun.interruptionLevel = .passive
        begun.userInfo.removeValue(forKey: CallNotification.turns)
        return begun
    }

    /// The answer of whichever of `ways` has one first; the others are cancelled, and not
    /// waited for.
    private static func first<T>(_ ways: [@Sendable () async -> T]) async -> T {
        let race = Race<T>()
        return await withCheckedContinuation { continuation in
            race.begin(continuation, ways)
        }
    }

    /// One notification at a time in this process, from choosing whose it is to the answer:
    /// the second of two that are about one event is to know whom the first was told for.
    private static let turns = OneAtATime()

    /// The notification `came` (which iOS knows as `identifier`) as it is to be shown: with
    /// who wrote and what, or who is calling, where the core can tell, and else as it came.
    ///
    /// The push says whose it is by the account's tag (`whose`): that account is asked,
    /// and no other, which could tell of a room it is in too as its own (where the
    /// homeserver woke the device for one account only: one whose settings or parental
    /// control kept the other's still). A push without a tag came through a pusher made
    /// before there were tags: then each account is asked in turn, the likeliest first
    /// (`AccountsHere.owners`), until one has something to tell: an account that is not in
    /// the room has nothing (the core does not find the event for it), and neither has the
    /// one that wrote it, where two accounts here are in one room. The notification then
    /// notes whose it is, for a touch to open it there. (`identifier`: iOS's name for this
    /// notification, under which a ring's "Missed call" takes its place: `rung`.)
    /// With it, the faces to put on it, as whose (`NotificationFaces`), where it says who
    /// wrote, calls or invited; and the ring, where it rings and "Missed call" is to follow
    /// it (`watched`).
    private static func told(_ came: UNNotificationContent, _ whose: Whose,
                             as identifier: String) async -> (UNNotificationContent, (NotificationFaces, String)?, Ring?) {
        let arrived = Date()
        // What the gateway puts beside Apple's own part: which event, in which room.
        guard let roomId = came.userInfo["room_id"] as? String,
              let eventId = came.userInfo["event_id"] as? String else {
            return (asItCame(came, "it names no room and event"), nil, nil)
        }
        guard let stores = AppGroup.stores else { return (asItCame(came, "no shared folder"), nil, nil) }
        // (Nothing kept can be read before the device was unlocked once after it started: the
        // push's own words then, which say no more than that something came.)
        guard let here = AccountsHere.allIfOpen() else { return (asItCame(came, "the keychain is closed"), nil, nil) }
        // (Not those that are to sign in again: their server refuses what they kept.)
        let waiting = AccountsHere.toSignInAgain
        let accounts = here.filter { !waiting.contains($0.userId) }
        guard !accounts.isEmpty else { return (asItCame(came, "no account kept"), nil, nil) }
        let asked: [(userId: String, kept: Kept)]
        switch whose {
        case let .account(userId):
            asked = accounts.filter { $0.userId == userId }
        case let .stranger(tag):
            // (Nothing at all only where it is sure that no account kept here has the tag.)
            let sure = tag.map(AccountsHere.surelyNone(tagged:)) ?? false
            return (passedOver(came, "for an account not signed in here", .stranger(sure: sure)), nil, nil)
        case .unsaid:
            asked = AccountsHere.owners(of: roomId, event: eventId, among: accounts)
        }
        await turns.take()
        let began = Date()
        var outcome = "unknown"
        // What each account asked said, for whether nothing is to be shown at all: only where
        // every one said there is nothing to tell (`NotificationFilter`).
        var answers: [NotificationFilter.Answer] = []
        for (userId, _) in asked {
            // (Within the time there is for all of them, counted from when it came.)
            let left = within - Date().timeIntervalSince(arrived)
            guard left > 1 else { break }
            // What brings the account back, read right before it is used: the app, or this
            // process for a notification before, may have renewed its tokens meanwhile. Its
            // renewals are kept in its own `Kept` (`KeptSessions` is told whose).
            guard let kept = Keychain.all().first(where: { $0.userId == userId })?.kept else {
                answers.append(.notAsked)
                continue
            }
            let woken = await announcementFor(
                session: kept.session, storeKey: kept.storeKey, stores: stores.path,
                roomId: roomId, eventId: eventId, within: left, keeper: KeptSessions())
            // As much as the user chose for this device, in the app (read for each: it may have
            // been chosen anew since this process began). With nothing, no faces either: they
            // would show who.
            let shows = NotificationShows.chosen
            switch woken {
            case let .announce(announcement, noisy):
                AccountsHere.told(eventId, for: userId)
                await turns.give()
                measure("announced", since: began)
                let said = worded(came, announcement, noisy: noisy, for: userId, several: accounts.count > 1, shows: shows)
                return (said, shows == .nothing ? nil : (NotificationFaces(announcement, for: userId, worded: said), userId), nil)
            case let .call(ring, noisy):
                AccountsHere.told(eventId, for: userId)
                await turns.give()
                measure("a call", since: began)
                let said = await rung(came, ring, noisy: noisy, as: identifier, for: userId, several: accounts.count > 1, shows: shows)
                return (said, shows == .nothing ? nil : (NotificationFaces(ring, worded: said), userId), said.categoryIdentifier == CallNotification.category ? ring : nil)
            case .nothing:
                outcome = "nothing to announce"
                answers.append(.nothing)
            case .unknown:
                answers.append(.unknown)
            }
        }
        // (Those the time did not reach.)
        answers += Array(repeating: NotificationFilter.Answer.notAsked, count: asked.count - answers.count)
        await turns.give()
        measure(outcome, since: began)
        return (passedOver(came, outcome, .asked(answers)), nil, nil)
    }

    /// The notification `came` shown as nothing at all, where `outcome` says the user is not
    /// to be told of it and the build claims Apple's leave for that (`NotificationFilter`);
    /// else as it came (`why`, which a build for testing says under the title).
    private static func passedOver(_ came: UNNotificationContent, _ why: String,
                                   _ outcome: NotificationFilter.Outcome) -> UNNotificationContent {
        guard NotificationFilter.showsNothing(outcome, claimed: Filtering.claimed) else { return asItCame(came, why) }
        return nothingShown(came.userInfo["event_id"] as? String, why)
    }

    /// What iOS shows as no notification at all, from an extension with Apple's leave for it
    /// (com.apple.developer.usernotifications.filtering): an empty one. `eventId` and `why`
    /// for the log, and in a build for testing for the tests (`NotificationFilter.heldBack`).
    private static func nothingShown(_ eventId: String?, _ why: String) -> UNNotificationContent {
        NSLog("smaltino: a notification is shown as nothing: \(why)")
        #if DEBUG
        NotificationFilter.noteHeldBack(eventId, why)
        #endif
        return UNNotificationContent()
    }

    /// The notification `came`, saying what the core found to tell of it, as `userId`'s, as
    /// much as `shows` lets it say.
    private static func worded(_ came: UNNotificationContent, _ announcement: Announcement,
                               noisy: Bool, for userId: String, several: Bool, shows: NotificationShows) -> UNNotificationContent {
        guard let said = came.mutableCopy() as? UNMutableNotificationContent else { return came }
        // (The language may have been chosen anew in the app since this process began.)
        Language.follow()
        let (title, body) = wording(announcement, shows: shows)
        said.title = title
        said.body = body
        // With several accounts, whose this is, as on Android.
        if several { said.subtitle = userId }
        // With a sound only where the user's settings give this message one, whatever
        // the server made of them when it sent the push.
        said.sound = noisy && !NotificationSound.message.silent ? (came.sound ?? .default) : nil
        // A room's notifications are kept together, and taken away together when the
        // room is opened (`Push.seen`).
        said.threadIdentifier = announcement.roomId
        // Which account it was read as: a touch opens the room there (`Push.touched`).
        said.userInfo["account"] = userId
        // A message can be answered, or marked as read, from its notification (the app
        // does that: ios/Smaltino/NotificationActions.swift); an invitation cannot, nor one
        // that says nothing of who wrote, where an answer would go to someone unseen.
        said.userInfo[MessageNotification.alert] = true
        if !announcement.isInvitation {
            said.categoryIdentifier = shows == .nothing ? "" : MessageNotification.category
            said.userInfo[MessageNotification.written] = NSNumber(value: announcement.timestamp)
        }
        return said
    }

    /// The notification `came` (`identifier` to iOS), saying who is calling, as `userId`'s:
    /// someone started a call and rings for the user, or tells them of it (`ring.rings`).
    ///
    /// A ring comes with the sound of a ringtone, whatever the settings give a message, as
    /// the app rings while it is on screen, and with "Answer" and "Decline" (the app does
    /// those: NotificationActions.swift). A touch opens the room (`Push.touched`), where
    /// the app hears the ring itself once it is back, and rings there with its two answers
    /// (Ringing.swift). When the ring is over and the app has not taken it over meanwhile,
    /// as far as this device knows nobody answered: iOS shows "Missed call" in its place
    /// then, in a notification asked for here with the same identifier, which takes the
    /// place of this one. It is the room's one notification of missed calls: it counts those
    /// that stand there for the account, which go meanwhile (iOS could not take them away at
    /// the ring's end; CallNotification.swift). The app, which hears what this process cannot
    /// (that the one who called gave up before, or that the user answered on another device),
    /// takes that one back once it hears the ring, and shows again what it took along
    /// (CallNotifications.swift). Woken only after the ring was over (a device that was out
    /// of reach), it is a missed call at once, counting those before it, in their place.
    ///
    /// A call the user is only told of has the sound the settings give it, and nothing
    /// follows it.
    ///
    /// Who is calling is said also where a notification shows names only; where it shows
    /// nothing (`shows`), that someone is, and that a call was missed.
    private static func rung(_ came: UNNotificationContent, _ ring: Ring, noisy: Bool, as identifier: String,
                             for userId: String, several: Bool, shows: NotificationShows) async -> UNNotificationContent {
        guard let said = came.mutableCopy() as? UNMutableNotificationContent else { return came }
        // (The language may have been chosen anew in the app since this process began.)
        Language.follow()
        let left = (Double(ring.until) - Date().timeIntervalSince1970 * 1000) / 1000
        // The room's missed calls that stand for this account: the "Missed call" after this
        // ring counts them, and takes their place (CallNotification.swift).
        let standing = ring.rings ? await CallNotification.standing(in: ring.roomId, of: userId) : nil
        if let standing, left <= 0 {
            CallNotification.sayMissed(ring, after: standing.rings, in: said, for: userId, several: several, shows: shows)
            takeAlong(standing)
            return said
        }
        said.title = ringNotificationWording(ring, shows: shows)
        said.body = ring.rings && shows != .nothing ? ringKind(ring) : ""
        said.subtitle = several ? userId : ""
        said.categoryIdentifier = ""
        said.userInfo.removeValue(forKey: MessageNotification.written)
        said.threadIdentifier = ring.roomId
        said.userInfo["account"] = userId
        said.userInfo[CallNotification.ring] = ring.eventId
        guard let standing else {
            said.sound = noisy && !NotificationSound.call.silent ? (came.sound ?? .default) : nil
            return said
        }
        // The ringtone itself, up to 27 s and no longer than the ring has left (RingSound.swift);
        // iOS's own only where it cannot be.
        if NotificationSound.call.silent {
            said.sound = nil
        } else {
            said.sound = RingSound.ready(within: left) ?? .defaultRingtone
            said.userInfo[CallNotification.turns] = RingSound.turns(within: left)
        }
        said.threadIdentifier = CallNotification.thread(of: ring.roomId)
        // With "Answer" and "Decline" (the app does those: NotificationActions.swift).
        said.categoryIdentifier = CallNotification.category
        // At its end, the room's one notification of missed calls, counting those that stand
        // now, which go meanwhile: iOS can show it in the ring's place then, but cannot take
        // another away. What they said is kept on it, for the app to show again should it
        // take the ring over and the ring not be missed (CallNotifications.swift).
        let missed = UNMutableNotificationContent()
        CallNotification.sayMissed(ring, after: standing.rings, in: missed, for: userId, several: several, shows: shows)
        CallNotification.keep(standing, on: missed, before: ring)
        let then = UNTimeIntervalNotificationTrigger(timeInterval: max(1, left), repeats: false)
        do {
            try await UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: identifier, content: missed, trigger: then))
            takeAlong(standing)
        } catch {
            NSLog("smaltino: no missed call asked for after the ring: \(error)")
        }
        return said
    }

    /// Takes away the room's missed calls that `standing` found, which a ring's missed call
    /// says and counts now: those shown, and those still to come at the end of an earlier
    /// ring there, with that ring's notification (a later ring takes the place of an earlier
    /// one in a room, as the core has it).
    private static func takeAlong(_ standing: CallNotification.Standing) {
        standing.takeAway()
        let earlier = standing.waiting.map(\.identifier)
        if !earlier.isEmpty { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: earlier) }
    }

    /// The notification as it came. A build for testing writes under its title that it
    /// passed through here, and why nothing more is said.
    private static func asItCame(_ came: UNNotificationContent, _ why: String) -> UNNotificationContent {
        #if DEBUG
        NSLog("smaltino: a notification goes on as it came: \(why)")
        if let marked = came.mutableCopy() as? UNMutableNotificationContent {
            marked.subtitle = "\(mark): \(why)"
            return marked
        }
        #endif
        return came
    }

    #if DEBUG
    /// Under the title of a notification that passed through here and goes on as it came,
    /// in a build for testing only (PushTests looks for it), followed by why.
    static let mark = "seen on its way"
    #endif

    /// Waits for the turn of one notification after another (`turns`).
    private actor OneAtATime {
        private var busy = false
        private var waiting: [CheckedContinuation<Void, Never>] = []

        func take() async {
            guard busy else {
                busy = true
                return
            }
            await withCheckedContinuation { waiting.append($0) }
        }

        func give() {
            if waiting.isEmpty {
                busy = false
            } else {
                waiting.removeFirst().resume()
            }
        }
    }

    /// Ways to an answer run side by side, of which the first to have one gives it (`first`):
    /// the others are cancelled then.
    private final class Race<T>: @unchecked Sendable {
        private let lock = NSLock()
        private var waiting: CheckedContinuation<T, Never>?
        private var running: [Task<Void, Never>] = []

        func begin(_ continuation: CheckedContinuation<T, Never>, _ ways: [@Sendable () async -> T]) {
            lock.withLock { waiting = continuation }
            for way in ways {
                let task = Task { self.answer(await way()) }
                lock.withLock { running.append(task) }
            }
        }

        private func answer(_ answer: T) {
            let (continuation, others) = lock.withLock {
                defer { waiting = nil }
                return (waiting, running)
            }
            guard let continuation else { return }
            for other in others { other.cancel() }
            continuation.resume(returning: answer)
        }
    }

    /// In a build for testing, says in the log how long the core took and how much memory
    /// this process holds as iOS counts it (`phys_footprint`: what its limit, some 24 MB
    /// for an extension like this on a device, is held against), now and at most so far.
    private static func measure(_ outcome: String, since began: Date) {
        #if DEBUG
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return }
        let megabyte = 1024.0 * 1024.0
        // (A simulator sets no limit, and says 0 of what is left.)
        let left = info.limit_bytes_remaining == 0
            ? "no limit here" : String(format: "%.1f MB left to the limit", Double(info.limit_bytes_remaining) / megabyte)
        NSLog("smaltino: %@ after %.0f ms; footprint %.1f MB, at most %.1f MB, %@",
              outcome, Date().timeIntervalSince(began) * 1000,
              Double(info.phys_footprint) / megabyte,
              Double(info.ledger_phys_footprint_peak) / megabyte,
              left)
        #endif
    }
}
