import SwiftUI
import UIKit

// How tall the picker under the box stands (ComposerPicker.swift), and the handle on its top
// edge that changes that. As on Android (PickerSize.kt) and the web (pickerSize.ts).
//
// It opens as tall as the keyboard was the last time it was up, and at least `openShare` of
// the window; where the window is short (a device on its side), no taller than leaves the box
// and a quarter of the conversation in sight. Its handle drags it between `lowShare` of the
// window and all of the messages but a strip (`highStrip`) over the place they keep under
// the latest, the box and what stands over the messages (the room's bar, a pin, the way up to
// what is new) staying; let go, it comes to rest at the nearest of three heights: low, as it
// opens, and nearly all. Which of the three was chosen is kept on the device, and the picker
// opens at it from then on.

/// The three heights the picker comes to rest at, lowest first.
enum PickerStop: String, CaseIterable {
    case low, open, high

    fileprivate static let key = "picker-size"

    /// The one chosen last on this device; as it opens, where none was.
    static var kept: PickerStop {
        PickerStop(rawValue: UserDefaults.standard.string(forKey: key) ?? "") ?? .open
    }

    func keep() { UserDefaults.standard.set(rawValue, forKey: Self.key) }
}

/// The three heights, in points; low ≤ open ≤ high.
struct PickerStops: Equatable {
    var low: CGFloat
    var open: CGFloat
    var high: CGFloat

    /// At least this share of the window, as the picker opens: the keyboard's own panels have about as much.
    private static let openShare: CGFloat = 0.45
    /// The lowest it is dragged to: this share of the window.
    private static let lowShare: CGFloat = 0.3
    /// Of the conversation, at least this share stays in sight as the picker opens.
    private static let keepShare: CGFloat = 0.25
    /// At its highest, this much of the messages stays in sight above the receipt and typing line.
    private static let highStrip: CGFloat = 48

    subscript(stop: PickerStop) -> CGFloat {
        switch stop {
        case .low: low
        case .open: open
        case .high: high
        }
    }

    /// The stops for a window `window` high, a conversation `whole` high (from the top of the messages
    /// down to the keyboard or the window's foot) with a box `box` high at its foot, and a
    /// keyboard that was `keyboard` high.
    static func of(window: CGFloat, whole: CGFloat, box: CGFloat, keyboard: CGFloat, messagePadding: CGFloat) -> PickerStops {
        guard whole > 0 else {
            // Not laid out yet: by the window alone.
            let open = max(keyboard, window * openShare)
            return PickerStops(low: window * lowShare, open: open, high: max(open, window * (1 - lowShare)))
        }
        // The room for the messages and the picker together, under the bar and over the box.
        let room = max(whole - box, 0)
        // Keep room for the receipt even while absent, so its arrival cannot resize the picker.
        // On a short screen give up that extra space before shrinking the lowest stop.
        let belowMessage = MessageMeasure.receipt + Space.xxs + messagePadding
        let ceiling = max(room - highStrip, 0)
        let lowTarget = window * lowShare
        let high = max(ceiling - belowMessage, min(lowTarget, ceiling))
        // As it opens: the box and a quarter of the conversation stay in sight.
        let most = min(max(room - whole * keepShare, 0), high)
        let low = min(lowTarget, most)
        return PickerStops(low: low, open: min(max(max(keyboard, window * openShare), low), most), high: high)
    }

    /// Where a drag let go at `height` comes to rest: at the nearest stop, or, after a flick
    /// (`speed` in points a second, growing above 0), at the next one in its direction.
    func settle(_ height: CGFloat, speed: CGFloat) -> PickerStop {
        // Material's sheets go on at 125 a second.
        let flick: CGFloat = 125
        let all = PickerStop.allCases
        if speed > flick { return all.first { self[$0] > height + 1 } ?? .high }
        if speed < -flick { return all.last { self[$0] < height - 1 } ?? .low }
        return all.min { abs(self[$0] - height) < abs(self[$1] - height) } ?? .open
    }
}

/// Where the conversation stands, which the picker measures itself against (RoomView.swift),
/// in the window's points.
@MainActor @Observable
final class PickerRoom {
    /// The safe top of the messages, below any bars and the way to what is new.
    var top: CGFloat = 0
    /// What stands under the messages: the box, and the picker under it, down to the
    /// keyboard or the foot of the window's safe area.
    var below: CGRect = .zero
    /// Whether the messages stand at their end (as iOS tells from iOS 18 on:
    /// `TellsThePickerTheEnd`), and how to take them there: as the picker's height is changed,
    /// messages that stood at their end are kept there (`ComposerPicker`).
    @ObservationIgnored var atEnd = false
    @ObservationIgnored var toEnd: () -> Void = {}

    /// The stops for the picker, with its own frame where it is laid out.
    func stops(picker: CGRect, messagePadding: CGFloat) -> PickerStops {
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.bounds.height
            ?? UIScreen.main.bounds.height
        guard below.height > 0 else {
            return .of(window: window, whole: 0, box: 0, keyboard: KeptKeyboard.height, messagePadding: messagePadding)
        }
        // The box, and whatever else stands over the picker: down to the picker, or, before
        // it is there, down to the conversation's foot.
        let box = (picker.height > 0 ? picker.minY : below.maxY) - below.minY
        return .of(window: window, whole: below.maxY - top, box: max(box, 0), keyboard: KeptKeyboard.height,
                   messagePadding: messagePadding)
    }
}

/// On the messages' scroll view: tells the picker under the box (`PickerRoom`) whether the
/// messages stand at their end, and how to take them there. The box and the picker stand in
/// the scroll view's inset at its foot, and `defaultScrollAnchor(.bottom)` did not always follow
/// that inset as the picker was dragged up by its handle, step by step under the finger: in
/// some runs the latest message was left under the box, in others not (ConversationTests,
/// 18 December 2026), and as often with the box in a stack under the scroll view, made lower
/// as the picker grew. So the picker keeps the messages at their end itself while its height
/// changes, where they stood there as it began to (from iOS 18 on, which tells the scroll
/// view's measures; before it, as before).
struct TellsThePickerTheEnd: ViewModifier {
    let room: PickerRoom
    /// Takes the messages to their end, as sending a message does.
    let toEnd: () -> Void

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .onScrollGeometryChange(for: Bool.self) { geometry in
                    // (As `PlaceHeld` measures it: 0 at the end; a point for the pixels.)
                    geometry.contentSize.height + geometry.contentInsets.bottom - geometry.visibleRect.maxY <= 1
                } action: { _, atEnd in
                    room.atEnd = atEnd
                }
                .onAppear { room.toEnd = toEnd }
        } else {
            content
        }
    }
}

/// How high the keyboard was the last time it was up, over the foot of the window's safe area
/// (where the picker stands too); 0 where it never was.
@MainActor enum KeptKeyboard {
    private static let key = "picker-keyboard"

    static var height: CGFloat { CGFloat(UserDefaults.standard.double(forKey: key)) }

    /// Keeps the keyboard's height each time it has come up: lower than this, it is a bar of
    /// suggestions over a keyboard of keys, not one to be as tall as.
    static func shown(_ note: Notification) {
        guard let frame = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect,
              let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first
        else { return }
        let covered = window.bounds.maxY - frame.minY - window.safeAreaInsets.bottom
        if covered >= 160 { UserDefaults.standard.set(Double(covered), forKey: key) }
    }
}

extension View {
    /// Keeps how high the keyboard stands when it comes up, for the picker to open as tall.
    func keepsKeyboardHeight() -> some View {
        onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidShowNotification)) { KeptKeyboard.shown($0) }
    }
}

/// The handle on the picker's top edge, Material's for a sheet: a short thick line in a strip
/// across the whole picker, which a drag up or down makes taller or lower. Read out as
/// "Resize"; swiped up or down by VoiceOver, or with its actions "Larger" and "Smaller", it
/// goes to the next height.
struct PickerHandle: View {
    let stops: PickerStops
    let height: CGFloat
    @Binding var stop: PickerStop
    @Binding var dragged: CGFloat?
    /// Called as its height begins to change: as a drag begins (true), or before a step to the
    /// next height (false).
    var resizing: (_ dragging: Bool) -> Void = { _ in }
    /// Whether the system is asked for less motion: let go, the picker is then at the height
    /// it comes to rest at at once.
    @Environment(\.accessibilityReduceMotion) private var reduced

    var body: some View {
        Capsule()
            .fill(InChat.onSurfaceVariant)
            .frame(width: 32, height: 4)
            .frame(maxWidth: .infinity)
            .frame(height: Space.xl)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .onChanged { drag in
                        let from: CGFloat
                        if dragged == nil {
                            startHeight = height
                            from = height
                            resizing(true)
                        } else {
                            from = startHeight
                        }
                        dragged = min(max(from - drag.translation.height, min(stops.low, stops.high)), stops.high)
                    }
                    .onEnded { drag in
                        let at = dragged ?? height
                        // (Upwards, a negative speed, is taller.)
                        rest(stops.settle(at, speed: -drag.velocity.height))
                    })
            .accessibilityElement()
            .accessibilityLabel(t("Resize"))
            .accessibilityAdjustableAction { direction in
                switch direction {
                case .increment: step(1)
                case .decrement: step(-1)
                @unknown default: break
                }
            }
            .accessibilityAction(named: t("Larger")) { step(1) }
            .accessibilityAction(named: t("Smaller")) { step(-1) }
            .accessibilityIdentifier("picker-handle")
    }

    /// The height it stood at as a drag began.
    @State private var startHeight: CGFloat = 0

    private func step(_ by: Int) {
        let all = PickerStop.allCases
        guard let now = all.firstIndex(of: stop), all.indices.contains(now + by) else { return }
        resizing(false)
        rest(all[now + by])
    }

    private func rest(_ at: PickerStop) {
        at.keep()
        withAnimation(reduced ? nil : Motion.standard()) {
            stop = at
            dragged = nil
        }
    }
}
