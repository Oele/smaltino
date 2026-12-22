import SwiftUI

/// For the tests (WideTests), in a build for testing:
///
/// - `--reduce-motion`: the app as where the device is asked for less motion (Settings,
///   Accessibility, Motion, Reduce Motion), which a test cannot switch on in a simulator:
///   SwiftUI's `accessibilityReduceMotion` holds throughout, as `View.motion` and the app's
///   other motion read it (Tokens.swift). (Not iOS's own `UIAccessibility.isReduceMotionEnabled`,
///   which the effects read: Effects.swift.)
/// - `--tell-motion`: how many times the list's column beside the conversation was drawn at a
///   width between those of its three ways (ListFold.swift, `FoldMotionProbe`), as an element
///   no one sees, "fold-motion": more than none once the list moved from one to another, none
///   while each change was at once; its value says how often it was seen drawn, and at which
///   widths.
///
/// Started otherwise, and in every build that is not for testing: nothing.
struct MotionForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        content
            .transformEnvironment(\._accessibilityReduceMotion) { if MotionTold.reduced { $0 = true } }
            .overlay(alignment: .topLeading) { if MotionTold.telling { FoldMotionLabel() } }
        #else
        content
        #endif
    }
}

/// What `MotionForTests` tells (see there): counted as the list's column is drawn, and read by
/// the element that tells it a few times a second (as PerformanceTold.swift's), not observed:
/// nothing the drawing does may make anything else draw again.
@MainActor enum MotionTold {
    #if DEBUG
    static let telling = ProcessInfo.processInfo.arguments.contains("--tell-motion")
    static let reduced = ProcessInfo.processInfo.arguments.contains("--reduce-motion")
    #else
    static let telling = false
    static let reduced = false
    #endif

    /// How many times the list's column was drawn between two of its widths.
    private(set) static var between = 0
    /// How many times it was drawn at all, and at which widths (rounded): for a test's
    /// message, where `between` is not what it expected.
    private(set) static var drawings = 0
    private(set) static var widths: Set<Int> = []

    /// The list's column drawn `width` wide: counted where that is none of its three widths.
    static func drawn(_ width: CGFloat) {
        guard telling else { return }
        drawings += 1
        widths.insert(Int(width.rounded()))
        if !ListFold.allCases.contains(where: { abs($0.width - width) < 0.5 }) { between += 1 }
    }

    /// What was seen, for a test's message: "drawn N times, at W,W,…".
    static var said: String { "drawn \(drawings) times, at \(widths.sorted().map(String.init).joined(separator: ","))" }
}

#if DEBUG
private struct FoldMotionLabel: View {
    @State private var between = 0
    @State private var said = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel("\(between)")
            .accessibilityValue(said)
            .accessibilityIdentifier("fold-motion")
            .task {
                while !Task.isCancelled {
                    between = MotionTold.between
                    said = MotionTold.said
                    try? await Task.sleep(for: .milliseconds(200))
                }
            }
    }
}
#endif
