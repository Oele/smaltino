import CoreLocation
import MapKit
import SwiftUI

// Places in a conversation (`m.location`), and a place as it changes (live location). As on
// Android (ui/Places.kt) and the web, but for the map: here it is Apple's (MapKit), which
// every device this app runs on has, drawn sharp at any size and in the dark, and read out
// by VoiceOver; Android and the web draw OpenStreetMap's tiles themselves. Apple learns
// which part of the map is looked at, as OpenStreetMap does there. For a place sent in an
// encrypted room only its people should know that, so there a map is drawn only where the
// user has said so (`ConversationChoices.mapsSealed`).

/// What a place sent in a message is called: in the sender's words, else what it is.
func placeTitle(_ description: String?, senderWasThere: Bool) -> String {
    description ?? (senderWasThere ? t("Location") : t("Place"))
}

/// A place in degrees, as people read them: "52.37020° N, 4.89520° E".
func placeDegrees(_ latitude: Double, _ longitude: Double) -> String {
    let lat = String(format: "%.5f° %@", locale: Locale(identifier: "en_US_POSIX"), abs(latitude), latitude < 0 ? "S" : "N")
    let lon = String(format: "%.5f° %@", locale: Locale(identifier: "en_US_POSIX"), abs(longitude), longitude < 0 ? "W" : "E")
    return "\(lat), \(lon)"
}

/// A place in degrees, with how far off it may be where its sender said so: in whole metres,
/// and only as far as the earth is round (as the core keeps it; more, from elsewhere, is said
/// not at all, rather than counted into a number that traps).
func placeDegrees(_ place: Place) -> String {
    let metres = place.uncertainty.flatMap { $0.isFinite && $0 >= 0 && $0 <= 40_075_000 ? Int($0.rounded()) : nil }
    return placeDegrees(place.latitude, place.longitude) + (metres.map { " (± \($0) m)" } ?? "")
}

/// How much of the earth a place's map shows, in metres across: a few streets.
let placeSpan: CLLocationDistance = 700

/// Where a place opens in the device's maps.
private func placeLink(_ place: Place, title: String) -> URL? {
    var link = URLComponents(string: "https://maps.apple.com/")
    let at = String(format: "%.6f,%.6f", locale: Locale(identifier: "en_US_POSIX"), place.latitude, place.longitude)
    link?.queryItems = [URLQueryItem(name: "ll", value: at), URLQueryItem(name: "q", value: title)]
    return link?.url
}

/// A place sent in a message: on a map, unless the room is encrypted and the user has not
/// said that such places may be shown to who draws the map; under it what it is called,
/// where it is in degrees, and the way to open it in the device's maps.
struct PlaceCard: View {
    let place: Place
    let title: String
    @Environment(\.conversationRoom) private var room
    @Environment(\.openURL) private var openURL

    var body: some View {
        let drawn = !room.sealed || ConversationChoices.shared.mapsSealed
        VStack(alignment: .leading, spacing: Space.s) {
            if drawn {
                MapPicture(place: place, label: t("Map of {place}", ["place": title]))
            } else {
                NoMap().accessibilityIdentifier("place-plain")
            }
            Text(title).font(.titleSmall)
            Text(placeDegrees(place))
                .font(.bodySmall)
                .foregroundStyle(InChat.onSurfaceVariant)
                .accessibilityIdentifier("place-degrees")
            Button {
                if let link = placeLink(place, title: title) { openURL(link) }
            } label: {
                Text(t("Open in map")).touchArea()
            }
            .buttonStyle(.borderless)
            .accessibilityIdentifier("place-open")
        }
        // As wide as a map needs to be read, whatever the words under it.
        .frame(width: 272, alignment: .leading)
        .padding(.vertical, Space.xs)
    }
}

/// In place of a map that is not drawn: that it is a place.
private struct NoMap: View {
    var body: some View {
        RoundedRectangle(cornerRadius: Radius.s)
            .fill(InChat.surfaceContainerHighest)
            .frame(height: 64)
            // (A drawing, not words: kept outside the type roles.)
            .overlay { Image(systemName: "mappin.and.ellipse").font(.system(size: 28)).foregroundStyle(InChat.onSurfaceVariant) }
            .accessibilityElement()
            .accessibilityLabel(t("Place"))
    }
}

/// A picture of the map around a place, with a pin on it: drawn once and kept, not a map
/// that moves under a finger, which a conversation full of them would be slow with.
struct MapPicture: View {
    let place: Place
    let label: String
    @Environment(\.colorScheme) private var scheme
    @State private var picture: UIImage?

    private static let kept = NSCache<NSString, UIImage>()
    private static let size = CGSize(width: 272, height: 170)

    var body: some View {
        let name = "\(place.latitude),\(place.longitude),\(scheme == .dark)" as NSString
        ZStack {
            if let picture = picture ?? Self.kept.object(forKey: name) {
                Image(uiImage: picture).resizable().scaledToFill()
            } else {
                InChat.surfaceContainerHighest
            }
            // The place is under the pin's point.
            // (A drawing, not words: kept outside the type roles, a pin on the map.)
            Image(systemName: "mappin")
                .font(.system(size: 30, weight: .semibold))
                .foregroundStyle(Theme.error)
                .shadow(color: .black.opacity(0.3), radius: 1, y: 1)
                .offset(y: -15)
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .clipShape(RoundedRectangle(cornerRadius: Radius.s))
        .accessibilityElement()
        .accessibilityLabel(label)
        .accessibilityAddTraits(.isImage)
        .accessibilityIdentifier("place-map")
        .task(id: name) {
            if let kept = Self.kept.object(forKey: name) {
                picture = kept
                return
            }
            let options = MKMapSnapshotter.Options()
            options.region = MKCoordinateRegion(
                center: CLLocationCoordinate2D(latitude: place.latitude, longitude: place.longitude),
                latitudinalMeters: placeSpan * Self.size.height / Self.size.width, longitudinalMeters: placeSpan)
            options.size = Self.size
            options.traitCollection = UITraitCollection(userInterfaceStyle: scheme == .dark ? .dark : .light)
            guard let made = try? await MKMapSnapshotter(options: options).start() else { return }
            Self.kept.setObject(made.image, forKey: name)
            picture = made.image
        }
    }
}

/// Someone's place as it changes (live location): the latest on a map (as a place is, and
/// as a place is not where the room is encrypted unless the user said so), whether it is
/// still shared and until when, and when it came; for the user's own share going on, the
/// way to stop it. As on Android and the web.
struct LiveLocationCard: View {
    let session: Session
    let own: Bool
    let place: Place?
    let updated: UInt64?
    let live: Bool
    let until: UInt64
    let description: String?
    @Environment(\.conversationRoom) private var room
    @Environment(\.openURL) private var openURL
    /// The moment it is, as far as this knows: a share ends by itself as time passes.
    @State private var now = Date()
    @State private var busy = false

    var body: some View {
        let drawn = !room.sealed || ConversationChoices.shared.mapsSealed
        let going = live && date(until) > now
        let title = description ?? t("Live location")
        VStack(alignment: .leading, spacing: Space.s) {
            if let place, drawn {
                MapPicture(place: place, label: t("Map of {place}", ["place": title]))
                    .opacity(going ? 1 : 0.6)
            } else {
                NoMap()
            }
            Text(title).font(.titleSmall)
            Text((going ? t("Shared until {time}", ["time": clockTime(until)]) : t("No longer shared")) + " · "
                + (updated.map { t("Updated {time}", ["time": clockTime($0)]) } ?? t("Waiting for a place…")))
                .font(.bodySmall)
                .foregroundStyle(InChat.onSurfaceVariant)
                .accessibilityIdentifier("live-location-state")
            if let place {
                Text(placeDegrees(place))
                    .font(.bodySmall)
                    .foregroundStyle(InChat.onSurfaceVariant)
                    .accessibilityIdentifier("live-location-place")
                Button {
                    if let link = placeLink(place, title: title) { openURL(link) }
                } label: {
                    Text(t("Open in map")).touchArea()
                }
                .buttonStyle(.borderless)
            }
            if own && going {
                Button {
                    busy = true
                    Task {
                        await LiveSharing.shared.stop(session, in: room.id)
                        busy = false
                    }
                } label: {
                    // (Touched over 44 points, rising over the way to the map above it no
                    // further than the gap between them.)
                    Text(t("Stop sharing")).touchArea(rising: Space.xs)
                }
                .buttonStyle(.borderless)
                .disabled(busy)
                .accessibilityIdentifier("live-location-stop")
            }
        }
        .frame(width: 272, alignment: .leading)
        .padding(.vertical, Space.xs)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("live-location")
        .task(id: until) {
            // When its time is up, it is over.
            let left = date(until).timeIntervalSinceNow
            guard live, left > 0 else { return }
            try? await Task.sleep(for: .milliseconds(Int(left * 1000) + 500))
            if !Task.isCancelled { now = Date() }
        }
    }
}

/// Where the device is, and how far off that may be.
struct Here: Equatable {
    let latitude: Double
    let longitude: Double
    let accuracy: Double?
}

/// Finding where the device is: through iOS's own location, asked for while the app is
/// used, the first time something wants the place.
@MainActor
final class Whereabouts: NSObject, CLLocationManagerDelegate {
    static let shared = Whereabouts()

    private let manager = CLLocationManager()
    /// Those waiting to hear whether the user allows it.
    private var asking: [CheckedContinuation<Bool, Never>] = []
    /// Those waiting for the place, once.
    private var finding: [CheckedContinuation<Here?, Never>] = []
    /// Told of each new place, while the place is followed.
    private var moved: ((Here) -> Void)?

    override private init() {
        super.init()
        manager.delegate = self
        manager.desiredAccuracy = kCLLocationAccuracyBest
    }

    private var allowedNow: Bool? {
        switch manager.authorizationStatus {
        case .authorizedWhenInUse, .authorizedAlways: true
        case .notDetermined: nil
        default: false
        }
    }

    /// Whether the app may know where the device is; the user is asked if they have not said.
    func allowed() async -> Bool {
        if let allowedNow { return allowedNow }
        return await withCheckedContinuation { waiting in
            asking.append(waiting)
            if asking.count == 1 { manager.requestWhenInUseAuthorization() }
        }
    }

    /// Where the device is now, or nil when that is not allowed or cannot be found within
    /// half a minute.
    func find() async -> Here? {
        guard await allowed() else { return nil }
        let giveUp = Task { [weak self] in
            try? await Task.sleep(for: .seconds(30))
            if !Task.isCancelled { self?.found(nil) }
        }
        defer { giveUp.cancel() }
        return await withCheckedContinuation { waiting in
            finding.append(waiting)
            if finding.count == 1 { manager.requestLocation() }
        }
    }

    /// Follows the place as it changes, telling `moved` of each new one; with nil, no longer.
    func follow(_ moved: ((Here) -> Void)?) {
        self.moved = moved
        if moved != nil, allowedNow == true {
            manager.distanceFilter = 5
            manager.startUpdatingLocation()
        } else {
            manager.stopUpdatingLocation()
        }
    }

    private func found(_ here: Here?) {
        let waiting = finding
        finding = []
        waiting.forEach { $0.resume(returning: here) }
    }

    nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        onMain {
            guard let allowed = self.allowedNow else { return }
            let waiting = self.asking
            self.asking = []
            waiting.forEach { $0.resume(returning: allowed) }
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let latest = locations.last else { return }
        let here = Here(latitude: latest.coordinate.latitude, longitude: latest.coordinate.longitude,
                        accuracy: latest.horizontalAccuracy >= 0 ? latest.horizontalAccuracy : nil)
        onMain {
            self.found(here)
            self.moved?(here)
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        NSLog("smaltino: the place was not found: \(error.localizedDescription)")
        // (While the place is followed, a failure is not the end: the next one may come.)
        onMain { self.found(nil) }
    }
}
