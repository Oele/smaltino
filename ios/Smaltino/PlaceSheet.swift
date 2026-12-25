import CoreLocation
import MapKit
import Observation
import SwiftUI

/// Where a map starts before the device's place is known: most of the world.
private let world = MKCoordinateRegion(center: CLLocationCoordinate2D(latitude: 30, longitude: 10),
                                       span: MKCoordinateSpan(latitudeDelta: 110, longitudeDelta: 140))

private func around(_ here: Here) -> MKCoordinateRegion {
    MKCoordinateRegion(center: CLLocationCoordinate2D(latitude: here.latitude, longitude: here.longitude),
                       latitudinalMeters: placeSpan, longitudinalMeters: placeSpan)
}

/// Sending a place, over the conversation: a map with a pin at its middle, opened where the
/// device is once that is found (iOS asks the user first). "Send my location" sends where
/// the device is; moving the map puts the pin elsewhere, and "Send this place" sends that.
/// Words to go with it may be added. Or the place is shared as it changes, for a while. As
/// on Android (ui/Places.kt, `LocationSheet`) and the web.
struct PlaceSheet: View {
    let session: Session
    let roomId: String
    let conversation: Conversation
    let replyTo: String?
    /// Called when a place was sent, or a share begun: the reader is brought to the latest.
    let sent: () -> Void

    @Environment(\.dismiss) private var dismiss
    /// Whether the system is asked for less motion: back to where the device is, the map is
    /// there at once.
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var position = MapCameraPosition.region(world)
    /// Where the pin is: the middle of the map.
    @State private var middle = world.center
    @State private var here: Here?
    @State private var finding = false
    @State private var unknown: String?
    @State private var words = ""
    @State private var lasting = LiveSharing.shareFor[0]
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Space.s) {
                    map
                    Quiet(t("The map comes from Apple, which sees the part of it you look at."))
                    if finding {
                        LoadingInline(words: t("Finding where you are…"), inset: false)
                    } else if let unknown {
                        // (Advice, not a failure: quiet.)
                        Text(unknown)
                            .font(.bodyMedium)
                            .foregroundStyle(Theme.onSurfaceVariant)
                            .accessibilityIdentifier("location-said")
                    }
                    Field(t("What it is (optional)"), text: $words, id: "location-words", limit: 200)
                    HStack(spacing: Space.s) {
                        Spacer(minLength: 0)
                        Button(t("Send this place")) { send(middle.latitude, middle.longitude, nil, whereIAm: false) }
                            .buttonStyle(.borderedPrimary)
                            .disabled(busy)
                            .accessibilityIdentifier("send-place")
                        Button(t("Send my location")) {
                            if let here { send(here.latitude, here.longitude, here.accuracy, whereIAm: true) }
                        }
                        .buttonStyle(.filledPrimary)
                        .disabled(busy || here == nil)
                        .accessibilityIdentifier("send-my-location")
                    }
                    if replyTo == nil {
                        Divider().padding(.vertical, Space.xs)
                        Text(t("Share my location as it changes")).font(.titleSmall)
                        Quiet(t("Everyone in the room sees where you are until the time is up or you stop it."))
                        Picker(t("For how long"), selection: $lasting) {
                            ForEach(LiveSharing.shareFor, id: \.self) { Text(lasts($0)).tag($0) }
                        }
                        .pickerStyle(.segmented)
                        .accessibilityIdentifier("share-for")
                        .chipsAtLargeText(t("For how long"), id: "share-for", options: LiveSharing.shareFor.map { ($0, lasts($0)) },
                                          chosen: lasting) { lasting = $0 }
                        HStack {
                            Spacer(minLength: 0)
                            Button(t("Share live location"), action: share)
                                .buttonStyle(.borderedPrimary)
                                .disabled(busy || here == nil)
                                .accessibilityIdentifier("share-live")
                        }
                    }
                    if let problem {
                        ErrorText(problem, id: "location-problem")
                    }
                }
                .padding(Space.l)
            }
            .surfaces()
            .navigationTitle(t("Location"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass()
                }
            }
        }
        // (A finger that moves the map is not putting the sheet away.)
        .interactiveDismissDisabled()
        // Asked at once: the user chose to send a place.
        .task { await locate() }
    }

    /// The map, with the pin at its middle; and the way back to where the device is.
    private var map: some View {
        ZStack {
            Map(position: $position, interactionModes: [.pan, .zoom]) {
                if here != nil { UserAnnotation() }
            }
            .onMapCameraChange(frequency: .continuous) { middle = $0.region.center }
            // The place that is sent is under the pin's point. In the theme's error colour, as
            // Android's pin and the one on a place in the conversation (PlaceCard).
            // (A drawing, not words: kept outside the type roles, a pin on the map.)
            Image(systemName: "mappin")
                .font(.system(size: 34, weight: .semibold))
                .foregroundStyle(Theme.error)
                .shadow(color: .black.opacity(0.3), radius: 1, y: 1)
                .offset(y: -17)
                .allowsHitTesting(false)
        }
        .frame(height: 300)
        .clipShape(RoundedRectangle(cornerRadius: Radius.m))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(t("Map: the pin in its middle is the place that is sent"))
        .accessibilityValue(placeDegrees(middle.latitude, middle.longitude))
        .accessibilityIdentifier("map")
        .overlay(alignment: .bottomTrailing) {
            if let here {
                Button { withAnimation(reduced ? nil : .default) { position = .region(around(here)) } } label: {
                    // (A circle of 40 points, 8 in from the map's corner, as Android's map
                    // buttons.)
                    Image(systemName: "location.fill")
                        .frame(width: 40, height: 40)
                        .background(.regularMaterial, in: Circle())
                }
                .padding(Space.s)
                .accessibilityLabel(t("Back to where you are"))
                .accessibilityIdentifier("map-here")
            }
        }
    }

    private func lasts(_ minutes: Int) -> String {
        if minutes < 60 { return t("{n} minutes", ["n": minutes]) }
        return minutes == 60 ? t("1 hour") : t("{n} hours", ["n": minutes / 60])
    }

    private func locate() async {
        finding = true
        unknown = nil
        guard await Whereabouts.shared.allowed() else {
            finding = false
            unknown = t("Where you are is not known: Smaltino was not allowed to ask. Move the map to the place, or allow it in iOS's settings.")
            return
        }
        let found = await Whereabouts.shared.find()
        finding = false
        guard let found else {
            unknown = t("Where you are could not be found: move the map to the place.")
            return
        }
        here = found
        position = .region(around(found))
        middle = CLLocationCoordinate2D(latitude: found.latitude, longitude: found.longitude)
    }

    private func send(_ latitude: Double, _ longitude: Double, _ accuracy: Double?, whereIAm: Bool) {
        busy = true
        problem = nil
        let about = words.trimmed
        SendOrder.run(in: roomId) {
            // (Chosen before the conversation was open: it goes once it is.)
            guard let timeline = await conversation.atHand() else {
                problem = t("Could not open the conversation")
                busy = false
                return
            }
            do {
                try await timeline.sendLocation(latitude: latitude, longitude: longitude, uncertainty: accuracy,
                                                description: about.isEmpty ? nil : about, whereIAm: whereIAm, replyTo: replyTo)
                sent()
                dismiss()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }

    private func share() {
        busy = true
        problem = nil
        Task {
            do {
                try await LiveSharing.shared.start(session, in: roomId, minutes: lasting, here: here)
                sent()
                dismiss()
            } catch {
                problem = said(error)
                busy = false
            }
        }
    }
}

/// Sharing one's place as it changes (live location): the rooms it is shared in come from
/// the core (what the account's state says, so after a new start too); while there are any,
/// the place is followed, and each new one goes to each of those rooms, at most every ten
/// seconds. While the app is on screen, as in the browser while its page is open
/// (liveLocation.ts): an app that has left the screen is paused, and hears of no place.
@Observable @MainActor
final class LiveSharing {
    static let shared = LiveSharing()

    /// The least time between two places sent to one room, so that a walk is not a flood.
    static let atMostEvery: TimeInterval = 10

    /// Durations a share may be started for, in minutes: as Element offers them.
    static let shareFor = [15, 60, 480]

    /// The shares going on, of the account that is signed in.
    private(set) var shares: [LocationShare] = []

    @ObservationIgnored private weak var session: Session?
    @ObservationIgnored private var sentAt: [String: Date] = [:]
    @ObservationIgnored private var held: [String: Task<Void, Never>] = [:]
    @ObservationIgnored private var ending: Task<Void, Never>?
    @ObservationIgnored private var latest: Here?

    /// The account whose shares these are: asked where its place is shared, the first time
    /// it is named here (a share that was going on when the app was last closed goes on).
    func follow(_ session: Session) async {
        guard self.session !== session else { return }
        self.session = session
        shares = []
        sentAt = [:]
        await refresh()
    }

    /// The app is back on screen: the place is followed again, where it is shared.
    func cameBack() async {
        if !shares.isEmpty { await refresh() }
    }

    /// Starts sharing in a room for `minutes`, and sends the place at once where it is known.
    func start(_ session: Session, in roomId: String, minutes: Int, here: Here?) async throws {
        self.session = session
        try await session.client.startSharingLocation(roomId: roomId, minutes: UInt32(minutes))
        sentAt[roomId] = nil
        if let here {
            latest = here
            await send(roomId, here)
        }
        await refresh()
    }

    func stop(_ session: Session, in roomId: String) async {
        do {
            try await session.client.stopSharingLocation(roomId: roomId)
        } catch {
            NSLog("smaltino: a share of the place was not stopped: \(said(error))")
        }
        await refresh()
    }

    /// Asks the core where the place is shared, and follows it while it is anywhere.
    func refresh() async {
        ending?.cancel()
        guard let session else {
            shares = []
            Whereabouts.shared.follow(nil)
            return
        }
        let found: [LocationShare]
        do {
            found = try await session.client.sharingLocation().filter { date($0.until) > Date() }
        } catch {
            // (The app may be coming back to the screen, its stores not open yet: asked again.)
            ending = Task { [weak self] in
                try? await Task.sleep(for: .seconds(3))
                if !Task.isCancelled { await self?.refresh() }
            }
            return
        }
        if found != shares { shares = found }
        Whereabouts.shared.follow(found.isEmpty ? nil : { [weak self] here in self?.moved(here) })
        // When the first one ends by itself, it is let go.
        guard let next = found.map(\.until).min() else { return }
        ending = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(Int(max(0, date(next).timeIntervalSinceNow) * 1000) + 1000))
            if !Task.isCancelled { await self?.refresh() }
        }
    }

    /// The device is somewhere new: told to every room the place is shared in.
    private func moved(_ here: Here) {
        latest = here
        for share in shares { offer(share.roomId) }
    }

    /// Sends the latest place to a room now, or once enough time has gone by since the last.
    private func offer(_ roomId: String) {
        guard let here = latest else { return }
        let wait = Self.atMostEvery - Date().timeIntervalSince(sentAt[roomId] ?? .distantPast)
        if wait <= 0 {
            Task { await send(roomId, here) }
            return
        }
        // Held back, not dropped: the device may not move again for a while.
        guard held[roomId] == nil else { return }
        held[roomId] = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(Int(wait * 1000)))
            guard let self else { return }
            self.held[roomId] = nil
            if let now = self.latest, self.shares.contains(where: { $0.roomId == roomId }) { await self.send(roomId, now) }
        }
    }

    private func send(_ roomId: String, _ here: Here) async {
        guard let session else { return }
        sentAt[roomId] = Date()
        do {
            try await session.client.shareLocationNow(roomId: roomId, latitude: here.latitude, longitude: here.longitude,
                                                      uncertainty: here.accuracy)
        } catch {
            // Ended elsewhere (another device, or its time): the core knows.
            NSLog("smaltino: a place was not sent: \(said(error))")
            await refresh()
        }
    }
}

/// Over a room the user shares their place in: that it is, until when, and the way to stop.
struct SharingHereBar: View {
    let session: Session
    let roomId: String
    @State private var busy = false

    var body: some View {
        // (A banner that comes and goes as a bar does, `BarOf`: of no height while nothing is
        // shared, which takes no room in an inset without spacing.)
        let share = LiveSharing.shared.shares.first(where: { $0.roomId == roomId })
        BarOf(.top, share) { share in
            Banner(tone: .info, text: t("You share your location here until {time}.", ["time": clockTime(share.until)]),
                   symbol: "location.fill", busy: busy, id: "sharing-here",
                   actions: [BannerAction(title: t("Stop sharing"), id: "sharing-here-stop", main: true) {
                       busy = true
                       Task {
                           await LiveSharing.shared.stop(session, in: roomId)
                           busy = false
                       }
                   }])
        }
    }
}
