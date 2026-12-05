import SwiftUI

/// What a look at push in the settings finds. As on Android (Push.kt, `Check`), with Apple's
/// push service where Google's is there.
enum PushCheck {
    /// This build has no push: no gateway to send through.
    case notBuilt
    /// Apple gave this device no token (yet).
    case noToken
    /// The homeserver does not list this device's pusher, so it would not wake it.
    case notKnown
    /// The homeserver could not be asked.
    case unknown
    /// The homeserver would wake this device through the gateway and Apple.
    case works
}

/// How a test notification went. As on Android (Push.kt, `Test`).
enum PushTest: Equatable {
    /// It came back through Apple, after so many milliseconds.
    case arrived(millis: Int)
    /// The gateway refused this device's token: Apple no longer knows it.
    case refused
    /// The gateway could not be reached, or answered with an error.
    case unreachable(why: String)
    /// The gateway took it, and nothing came within half a minute.
    case neverCame
    /// There is no token to send it to.
    case noToken

    /// What marks a test notification: no homeserver sends an event ID like it.
    static let mark = "$smaltino-push-test-"
    /// How long a test notification is waited for.
    static let wait: TimeInterval = 30

    /// The test notifications that arrived, and when.
    @MainActor fileprivate static var arrived: [String: Date] = [:]

    /// A notification came while the app is on screen: remembered if it is a test (`event`
    /// is its event's ID), for whoever waits for it in the settings.
    @MainActor static func came(_ event: String?) {
        guard let event, event.hasPrefix(mark) else { return }
        arrived[event] = .now
    }
}

extension Push {
    /// Whether `client`'s homeserver would wake this device.
    func check(_ client: Client) async -> PushCheck {
        guard Self.built else { return .notBuilt }
        guard let token else { return .noToken }
        do {
            return try await client.hasPusher(appId: Self.appId, pushkey: token) ? .works : .notKnown
        } catch {
            return .unknown
        }
    }

    /// Sends this device a notification the way the homeserver does: to the gateway, which
    /// hands it to Apple, which brings it here. It tests all of the way but the homeserver's
    /// own step, which `check` covers by asking whether it lists the pusher. Nothing is
    /// shown of it: the app is on screen, and the settings say that it came.
    func test() async -> PushTest {
        guard Self.built, let token, let gateway = URL(string: Self.gateway) else { return .noToken }
        let event = PushTest.mark + UUID().uuidString
        let notification: [String: Any] = [
            "event_id": event, "prio": "high", "counts": ["unread": 0],
            "devices": [["app_id": Self.appId, "pushkey": token]],
        ]
        var request = URLRequest(url: gateway, timeoutInterval: 15)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(UserAgent.value, forHTTPHeaderField: "User-Agent")
        request.httpBody = try? JSONSerialization.data(withJSONObject: ["notification": notification])
        let started = Date.now
        do {
            let (answer, response) = try await URLSession.shared.data(for: request)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            guard status == 200 else { return .unreachable(why: "HTTP \(status)") }
            let rejected = (try? JSONSerialization.jsonObject(with: answer) as? [String: Any])?["rejected"] as? [String] ?? []
            if rejected.contains(token) { return .refused }
        } catch {
            return .unreachable(why: error.localizedDescription)
        }
        while Date.now.timeIntervalSince(started) < PushTest.wait {
            if let came = PushTest.arrived.removeValue(forKey: event) {
                return .arrived(millis: Int(came.timeIntervalSince(started) * 1000))
            }
            try? await Task.sleep(for: .milliseconds(200))
        }
        return .neverCame
    }
}

/// Whether this device is woken through push, said plainly (a row of what is known, its value
/// under it), and a test that sends a notification the way the homeserver does, to see it
/// arrive (a row with its drawing). Rows of the settings.
struct PushStatus: View {
    let session: Session
    @State private var check: PushCheck?
    @State private var test: PushTest?
    @State private var testing = false

    var body: some View {
        let push = Push.shared
        ListRow(t("Push"), supporting: found, highlight: .card, wrap: true, selectable: true)
            .accessibilityIdentifier("push")
        // Looked at again when Apple gives a token, and when the homeserver was told of it.
        .task(id: [push.token, push.told]) {
            check = await push.check(session.client)
        }
        if check == .works || check == .notKnown || check == .unknown {
            ListRow(testing ? t("Sending a test notification…") : t("Send a test notification"), leading: .icon("paperplane"),
                    density: .oneLine, highlight: .card, wrap: true) {
                testing = true
                test = nil
                Task {
                    test = await push.test()
                    testing = false
                }
            }
            .disabled(testing)
            .accessibilityIdentifier("push-test")
        }
        if let test {
            // (What failed in the error role, heard as it comes; what worked, quietly.)
            if case .arrived = test {
                Quiet(came(test)).accessibilityIdentifier("push-test-result")
            } else {
                ErrorText(came(test), id: "push-test-result")
            }
        }
    }

    private var found: String {
        switch check {
        case nil: t("Looking whether push works…")
        case .notBuilt: t("This version of smaltino has no push: nothing is announced while it is not on screen.")
        case .noToken: t("No push on this device yet: Apple's push service gave smaltino no token.")
        case .notKnown: t("The homeserver does not know this device, so it cannot wake it. smaltino tells it again at its next start.")
        case .unknown: t("The homeserver could not be asked whether it knows this device.")
        case .works: t("Push works: the homeserver wakes this device through Apple's push service when something arrives.")
        }
    }

    private func came(_ test: PushTest) -> String {
        switch test {
        case .arrived(let millis):
            t("It arrived after {seconds} s: push works on this device.", ["seconds": String(format: "%.1f", Double(millis) / 1000)])
        case .refused: t("The push gateway refused this device's token: Apple's push service no longer knows it.")
        case .unreachable(let why): t("The push gateway could not be reached: {why}", ["why": why])
        case .neverCame: t("The push gateway took it, and nothing arrived within half a minute: Apple's push service did not deliver it to this device.")
        case .noToken: t("There is no token to send it to.")
        }
    }
}
