import OSLog
import SwiftUI

/// For the tests (SoundTests), started with `--tell-performance` in a build for testing: what
/// iOS wrote in the app's log of work that can hold up the screen, and how long sounds and
/// recordings took to begin, as an element no one sees. Its words, separated by "; ":
/// `checked=N` (how many times the log was read, about once a second), `hang-risk=N` (iOS's
/// warnings of a call on the screen's thread that can keep it waiting, as for the audio
/// session), `priority=N` (warnings of a task that waited on one of lower priority),
/// `other=N` (iOS's other runtime issues), then for each measure the app noted
/// (`ToldForTests.note`) its name and its values in milliseconds, in order:
/// `sound-start=MS,MS` and so on. Started otherwise, and in every build that is not for
/// testing: nothing.
struct PerformanceToldForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--tell-performance") {
            content.overlay(alignment: .topLeading) { PerformanceToldLabel() }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
extension ToldForTests {
    /// Measures noted for the tests, by name, in milliseconds, in the order they came.
    @MainActor static var measured: [(name: String, values: [Int])] = []

    /// Notes how long it has been since `start`, under `name`, when started with `--tell-performance`.
    @MainActor static func note(_ name: String, since start: ContinuousClock.Instant) {
        guard telling else { return }
        let elapsed = ContinuousClock.now - start
        let millis = Int((Double(elapsed.components.seconds) * 1000 + Double(elapsed.components.attoseconds) / 1e15).rounded())
        if let at = measured.firstIndex(where: { $0.name == name }) {
            measured[at].values.append(millis)
        } else {
            measured.append((name, [millis]))
        }
    }

    private static let telling = ProcessInfo.processInfo.arguments.contains("--tell-performance")
}

private struct PerformanceToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("performance-told")
            .task {
                var counts = RuntimeIssues()
                var since = Date.now.addingTimeInterval(-600)
                while !Task.isCancelled {
                    // (Read away from the screen's thread, at low priority: the reading is not to
                    // be what it measures.)
                    let from = since
                    let read = await Task.detached(priority: .background) { RuntimeIssues.read(after: from) }.value
                    counts.add(read.counts)
                    since = read.until
                    told = counts.words + ToldForTests.measured.map { "; \($0.name)=\($0.values.map(String.init).joined(separator: ","))" }.joined()
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }
}

/// iOS's runtime issues in the app's own log: what Xcode shows in purple.
private struct RuntimeIssues: Sendable {
    var checked = 0
    var hangRisk = 0
    var priority = 0
    var other = 0

    var words: String { "checked=\(checked); hang-risk=\(hangRisk); priority=\(priority); other=\(other)" }

    mutating func add(_ more: RuntimeIssues) {
        checked += 1
        hangRisk += more.hangRisk
        priority += more.priority
        other += more.other
    }

    /// Those logged after `after`, and the time of the last one read.
    static func read(after: Date) -> (counts: RuntimeIssues, until: Date) {
        var found = RuntimeIssues()
        var until = after
        guard let store = try? OSLogStore(scope: .currentProcessIdentifier),
              let entries = try? store.getEntries(at: store.position(date: after),
                                                  matching: NSPredicate(format: "subsystem == %@", "com.apple.runtime-issues"))
        else { return (found, until) }
        for case let entry as OSLogEntryLog in entries where entry.date > after {
            until = max(until, entry.date)
            // (A priority inversion comes in the category "Hang Risk" too: told apart first.)
            if entry.composedMessage.contains("priority inversion") {
                found.priority += 1
            } else if entry.category.contains("Hang Risk") || entry.composedMessage.contains("UI unresponsiveness") {
                found.hangRisk += 1
            } else {
                found.other += 1
            }
        }
        return (found, until)
    }
}
#endif
