import Foundation
import Intents
import UserNotifications

/// Who a notification is from, as iOS shows it for an app that people talk in: with the
/// picture of who wrote, calls or invited, and, outside a conversation of two, with the
/// room's name and picture (Apple's "communication notifications"). iOS draws that from an
/// `INSendMessageIntent` handed over with the notification: who as an `INPerson` with their
/// picture, the room as the group's name and picture, the interaction donated (which also
/// tells iOS who the user talks with, for its suggestions and for Focus).
///
/// The pictures are the core's (`picturesFor`, crates/smaltino-notify): small, from the
/// app's cache where it holds them at that size, and else from the homeserver, within six
/// seconds at most of the time that is left. A picture that fails or is late is left out;
/// where anything else fails, the notification goes on as it was worded: it is never lost
/// for a picture. Without a picture iOS shows the app's icon in its place.
///
/// It takes Apple's leave (the entitlement `com.apple.developer.usernotifications.communication`,
/// which a build signed by Apple has only once the App ID has the capability). Without it
/// iOS shows a notification with faces as a plain one, title and all, and the words moved
/// below (`saying`) would be said twice: so faces are put on only in a build that says it
/// has the leave (`allowed`), and every other notification goes as it was worded.
struct NotificationFaces {
    /// Whether this build has Apple's leave for faces: `SmaltinoNotificationFaces` in the
    /// extension's Info.plist, which goes together with the entitlement.
    static let allowed = Bundle.main.object(forInfoDictionaryKey: "SmaltinoNotificationFaces") as? Bool == true

    /// The room the notification is about.
    let roomId: String
    /// Who wrote, calls or invited.
    let who: Person
    /// The room's name, and its picture, where it is not a conversation of two (which is
    /// named after the other, whose picture is `who`'s).
    let group: (name: String, picture: String?)?
    /// Whether the user's settings single it out, as for a mention.
    let mention: Bool
    /// What the notification is to say below who and where, in place of what it says, where
    /// its title said more than who and where: iOS shows who (and the room) in the title's
    /// place on a notification with faces, and not the title. So what the title said goes
    /// here, in the words it has where who and where were said already (as in a
    /// conversation of two). Nil: what it says stays.
    let saying: String?

    /// How large a picture is asked for, in pixels: the room list's (40 points) on a device
    /// of three pixels to a point, which the app may hold already (`Session.avatar`).
    static let size: UInt32 = 120

    /// How long the pictures may take at most, of the time that is left.
    static let longest: TimeInterval = 6

    /// The faces of a message, or of an invitation: that of who wrote or invited and, in a
    /// room that is not a conversation of two, the room's. An invitation shows pictures only
    /// where the account allows them on invitations (`AccountsHere.invitationPictures`): they
    /// are chosen by someone the user may not know. `worded` is what the notification says
    /// (`wording`).
    init(_ announcement: Announcement, for userId: String, worded: UNNotificationContent) {
        let pictured = !announcement.isInvitation || AccountsHere.invitationPictures(of: userId)
        let who = announcement.sender
        roomId = announcement.roomId
        self.who = pictured ? who : Person(userId: who.userId, displayName: who.displayName, avatarUrl: nil)
        let name = who.displayName ?? localpart(who.userId)
        let room = announcement.roomName
        group = announcement.isDirect || room.isEmpty || room == name
            ? nil : (room, pictured ? announcement.roomAvatar : nil)
        mention = announcement.isMention
        if saysOnlyWhoAndWhere(announcement) {
            saying = nil
        } else if announcement.isInvitation {
            // "… invited you", and where to when iOS does not say it (between two: "to talk").
            saying = group == nil ? [worded.title, worded.body].joined(separator: " ") : worded.title
        } else {
            // A call: "… started a call", the room being said by iOS.
            var bare = announcement
            bare.roomName = ""
            saying = wording(bare).title
        }
    }

    /// The faces of a call: that of who calls and, where the room is not named after them,
    /// the room's (as `ringWording` says where). `worded` is what the notification says: who
    /// is calling (the room being said by iOS), and by voice or by video, or that the call was missed.
    init(_ ring: Ring, worded: UNNotificationContent) {
        roomId = ring.roomId
        who = ring.caller
        let name = ring.caller.displayName ?? localpart(ring.caller.userId)
        let room = ring.roomName
        group = room.isEmpty || room == name ? nil : (room, ring.roomAvatar)
        mention = false
        if worded.userInfo[CallNotification.missed] != nil {
            saying = worded.title
        } else {
            var bare = ring
            bare.roomName = ""
            saying = worded.body.isEmpty ? ringWording(bare) : "\(ringWording(bare))\n\(worded.body)"
        }
    }

    /// `said`, with these faces on it where iOS takes them; else `said` as it is. The
    /// pictures are asked for as `userId`'s, with what brings that account back as it is
    /// kept now (renewed, it may be, by `announcementFor` just before), within `within`.
    func put(on said: UNNotificationContent, for userId: String, within: TimeInterval) async -> UNNotificationContent {
        let asked = [who.avatarUrl, group?.picture].compactMap { $0 }
        var pictures: [String: Data] = [:]
        if !asked.isEmpty, within >= 1, let stores = AppGroup.stores,
           let kept = Keychain.all().first(where: { $0.userId == userId })?.kept {
            let got = await picturesFor(
                session: kept.session, storeKey: kept.storeKey, stores: stores.path, roomId: roomId,
                mxcUris: asked, size: Self.size, within: min(within, Self.longest))
            for (uri, bytes) in zip(asked, got) {
                if let bytes { pictures[uri] = bytes }
            }
        }
        let face = who.avatarUrl.flatMap { pictures[$0] }
        let groupFace = group?.picture.flatMap { pictures[$0] }
        let what = saying ?? said.body
        let sender = INPerson(
            personHandle: INPersonHandle(value: who.userId, type: .unknown),
            nameComponents: nil,
            displayName: who.displayName ?? localpart(who.userId),
            image: face.map { INImage(imageData: $0) },
            contactIdentifier: nil,
            customIdentifier: who.userId)
        let intent = INSendMessageIntent(
            recipients: nil,
            outgoingMessageType: .outgoingMessageText,
            content: what,
            speakableGroupName: group.map { INSpeakableString(spokenPhrase: $0.name) },
            conversationIdentifier: roomId,
            serviceName: nil,
            sender: sender,
            attachments: nil)
        let metadata = INSendMessageIntentDonationMetadata()
        metadata.mentionsCurrentUser = mention
        if group != nil {
            // (More than one besides the user: a group, not a conversation of two.)
            metadata.recipientCount = 2
            // iOS shows the group's picture, and not who wrote: for a room without one of
            // its own (or whose picture did not come) that is who wrote's, else nothing but
            // the app's icon would show (seen in the simulator).
            if let shown = groupFace ?? face {
                intent.setImage(INImage(imageData: shown), forParameterNamed: \.speakableGroupName)
            }
        }
        intent.donationMetadata = metadata
        guard let faced = said.mutableCopy() as? UNMutableNotificationContent else { return said }
        // With several accounts, whose it is (under the title as it was): iOS shows no
        // subtitle on a notification with faces, so it goes first in what it says.
        faced.body = said.subtitle.isEmpty ? what : "\(said.subtitle)\n\(what)"
        #if DEBUG
        // For the tests (NotificationFacesTests): which pictures were put on it.
        faced.userInfo[Self.facesKey] = [face == nil ? nil : "who", groupFace == nil ? nil : "room"]
            .compactMap { $0 }.joined(separator: " ")
        #endif
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        do {
            try await interaction.donate()
            return try faced.updating(from: intent)
        } catch {
            NSLog("smaltino: a notification goes without faces: \(error)")
            return said
        }
    }

    #if DEBUG
    /// Beside a notification in a build for testing: which pictures were put on it ("who",
    /// "room"), where the extension put any faces on it at all.
    static let facesKey = "faces"
    #endif
}
