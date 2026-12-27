import SwiftUI

// Animations over the conversation, as Element has them: confetti,
// fireworks, snow and hearts, and two of smaltino's own, balloons and soap bubbles. Which one
// a message asks for is the core's to say (TimelineItem's `effect`); the conversation plays
// it when the message arrives while it is open (ConversationFurniture.swift). Drawn over the
// messages, for the eye only. The web and Android draw the same ones the same way
// (web/src/effects.ts, ui/Effects.kt), in the same measures (here in points).
//
// They can be switched off in the settings, and are off by themselves where the device
// asks for less motion.

extension TimelineItem {
    /// The animation the message asks for, if any.
    var effect: Effect? {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, effect, _, _, _, _, _, _, _, _, _) = self else { return nil }
        return effect
    }

    /// Until when it may begin, in milliseconds by this device's clock: what comes in later,
    /// with a lot of others, is not new.
    var effectUntil: UInt64? {
        guard case let .event(_, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, _, until, _, _, _, _, _, _, _, _) = self else { return nil }
        return until
    }
}

enum Effects {
    /// Whether one is played now: switched on, and the device has not asked for less motion.
    @MainActor static var wanted: Bool {
        ConversationChoices.shared.effects && !UIAccessibility.isReduceMotionEnabled
    }

    #if DEBUG
    /// For the tests, started with `--tell-effects`: those that were played are told, in turn.
    static let told = ProcessInfo.processInfo.arguments.contains("--tell-effects")
    #else
    static let told = false
    #endif

    /// Those that were played, in turn, by name.
    @MainActor static var played: [String] = []

    static func name(_ effect: Effect) -> String {
        switch effect {
        case .confetti: "confetti"
        case .fireworks: "fireworks"
        case .snow: "snow"
        case .hearts: "hearts"
        case .balloons: "balloons"
        case .bubbles: "bubbles"
        }
    }
}

/// An effect to be played: a new one each time, so that the same effect twice plays twice.
struct Playing: Equatable {
    let effect: Effect
    let id = UUID()
}

/// How long each lasts at most, in seconds; the last part of that it fades out.
private func lasts(_ effect: Effect) -> Double {
    switch effect {
    case .confetti, .fireworks, .hearts: 4.5
    case .snow: 6
    case .balloons, .bubbles: 7
    }
}

private let fades = 0.8
private let tau = 2 * Double.pi

/// An effect over what lies under it (the messages); `done` once it is over.
struct EffectLayer: View {
    let playing: Playing?
    let done: () -> Void

    var body: some View {
        if let playing {
            GeometryReader { space in
                EffectPlayed(playing: playing, size: space.size, done: done)
                    .id(playing.id)
            }
            // (Kept within the messages: what rises from below starts out of sight.)
            .clipped()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

private struct EffectPlayed: View {
    let playing: Playing
    let done: () -> Void
    @State private var scene: EffectScene
    @State private var begun = Date()

    init(playing: Playing, size: CGSize, done: @escaping () -> Void) {
        self.playing = playing
        self.done = done
        _scene = State(initialValue: sceneOf(playing.effect, size.width, size.height))
    }

    var body: some View {
        let length = lasts(playing.effect)
        TimelineView(.animation) { timeline in
            Canvas { context, _ in
                // Timed by the clock on the wall.
                let t = timeline.date.timeIntervalSince(begun)
                scene.frame(&context, t, min(1, max(0, (length - t) / fades)))
            }
        }
        .task {
            Effects.played.append(Effects.name(playing.effect))
            if Effects.played.count > 20 { Effects.played.removeFirst() }
            while Date().timeIntervalSince(begun) < length && !scene.over && !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(100))
            }
            done()
        }
    }
}

private func sceneOf(_ effect: Effect, _ w: Double, _ h: Double) -> EffectScene {
    switch effect {
    case .confetti: Confetti(w, h)
    case .fireworks: Fireworks(w, h)
    case .snow: Snow(w, h)
    case .hearts: Hearts(w, h)
    case .balloons: Balloons(w, h)
    case .bubbles: Bubbles(w, h)
    }
}

/// What moves in an effect: moved on to `t` seconds, `dt` after the last, and drawn; over
/// once nothing of it is left to see.
private class EffectScene {
    private var last = 0.0
    private(set) var over = false

    func frame(_ context: inout GraphicsContext, _ t: Double, _ alpha: Double) {
        let dt = min(0.05, max(0, t - last))
        last = t
        if !draw(&context, t, dt, alpha) { over = true }
    }

    func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool { false }
}

private func rand(_ from: Double, _ to: Double) -> Double { Double.random(in: from...to) }

private func bright(_ hex: UInt32) -> Color {
    Color(red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255, blue: Double(hex & 0xFF) / 255)
}

private let brightColours = [0xFF4D6D, 0xFFB703, 0x06D6A0, 0x118AB2, 0x8338EC, 0xFF7F11, 0x3A86FF, 0xF15BB5].map { bright(UInt32($0)) }

/// A colour by hue (degrees), saturation and lightness, as the web names them.
private func hsl(_ hue: Double, _ saturation: Double, _ lightness: Double) -> Color {
    let brightness = lightness + saturation * min(lightness, 1 - lightness)
    let within = brightness == 0 ? 0 : 2 * (1 - lightness / brightness)
    let turned = hue.truncatingRemainder(dividingBy: 360)
    return Color(hue: (turned < 0 ? turned + 360 : turned) / 360, saturation: within, brightness: brightness)
}

private func clamp(_ value: Double) -> Double { min(1, max(0, value)) }

/// Paper of every colour, falling from above and turning as it falls.
private final class Confetti: EffectScene {
    private struct Bit {
        var x, y: Double
        let vx: Double
        var vy: Double
        let long: Double
        var turn: Double
        let turning: Double
        var tilt: Double
        let tilting: Double
        let colour: Color
    }

    private let h: Double
    private var bits: [Bit]

    init(_ w: Double, _ h: Double) {
        self.h = h
        bits = (0..<min(240, Int((w * h / 2200).rounded()))).map { _ in
            Bit(x: rand(0, w), y: rand(-h * 0.7, -10), vx: rand(-50, 50), vy: rand(70, 190), long: rand(7, 12),
                turn: rand(0, tau), turning: rand(-7, 7), tilt: rand(0, tau), tilting: rand(3, 9),
                colour: brightColours.randomElement()!)
        }
    }

    override func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool {
        var going = false
        for index in bits.indices {
            var bit = bits[index]
            bit.vy = min(bit.vy + 90 * dt, 260)
            bit.x += (bit.vx + sin(t * 2 + bit.tilt) * 30) * dt
            bit.y += bit.vy * dt
            bit.turn += bit.turning * dt
            bit.tilt += bit.tilting * dt
            bits[index] = bit
            if bit.y < h + 20 { going = true }
            var paper = context
            paper.translateBy(x: bit.x, y: bit.y)
            paper.rotate(by: .radians(bit.turn))
            paper.scaleBy(x: 1, y: cos(bit.tilt))
            paper.fill(Path(CGRect(x: -bit.long / 2, y: -bit.long / 4, width: bit.long, height: bit.long / 2)),
                       with: .color(bit.colour.opacity(alpha)))
        }
        return going
    }
}

/// Rockets that rise from below and burst into sparks that fall and fade, each a short streak.
private final class Fireworks: EffectScene {
    private struct Rocket {
        let at, x, top, hue: Double
        var burst = false
    }

    private struct Spark {
        var x, y, vx, vy, life: Double
        let colour: Color
    }

    private let h: Double
    private var rockets: [Rocket]
    private var sparks: [Spark] = []

    init(_ w: Double, _ h: Double) {
        self.h = h
        rockets = (0..<max(4, Int((w / 140).rounded()))).map { i in
            Rocket(at: Double(i) * 0.45 + rand(0, 0.3), x: rand(w * 0.12, w * 0.88), top: rand(h * 0.12, h * 0.45), hue: rand(0, 360))
        }
    }

    override func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool {
        for index in rockets.indices {
            let rocket = rockets[index]
            if rocket.burst || t < rocket.at { continue }
            let rise = (t - rocket.at) / 0.8
            let y = h - (h - rocket.top) * min(1, rise * (2 - rise))
            if rise >= 1 {
                rockets[index].burst = true
                for _ in 0..<70 {
                    let angle = rand(0, tau)
                    let speed = rand(40, 230)
                    sparks.append(Spark(x: rocket.x, y: y, vx: cos(angle) * speed, vy: sin(angle) * speed, life: rand(1.1, 1.7),
                                        colour: hsl(rocket.hue + rand(-25, 25), 0.95, 0.58)))
                }
            } else {
                var trail = Path()
                trail.move(to: CGPoint(x: rocket.x, y: y + 14))
                trail.addLine(to: CGPoint(x: rocket.x, y: y))
                context.stroke(trail, with: .color(hsl(rocket.hue, 0.9, 0.7).opacity(alpha)), style: StrokeStyle(lineWidth: 3, lineCap: .round))
            }
        }
        var alive = false
        for index in sparks.indices {
            var spark = sparks[index]
            if spark.life <= 0 { continue }
            spark.life -= dt
            spark.vx *= 0.985
            spark.vy = spark.vy * 0.985 + 110 * dt
            spark.x += spark.vx * dt
            spark.y += spark.vy * dt
            sparks[index] = spark
            if spark.life > 0 { alive = true }
            var streak = Path()
            streak.move(to: CGPoint(x: spark.x - spark.vx * 0.06, y: spark.y - spark.vy * 0.06))
            streak.addLine(to: CGPoint(x: spark.x, y: spark.y))
            context.stroke(streak, with: .color(spark.colour.opacity(alpha * clamp(spark.life))),
                           style: StrokeStyle(lineWidth: 2.4, lineCap: .round))
        }
        return rockets.contains { !$0.burst } || alive
    }
}

/// Flakes that drift down, swaying and turning, nearer ones larger and faster: six arms in
/// white over the same in a greyish blue, to be seen on white as on black.
private final class Snow: EffectScene {
    private struct Flake {
        let x: Double
        var y: Double
        let size, fall, sway, turning: Double
    }

    private let h: Double
    private var flakes: [Flake]
    /// A flake one point across, about its middle.
    private let arms: Path

    init(_ w: Double, _ h: Double) {
        self.h = h
        flakes = (0..<min(140, Int((w * h / 4000).rounded()))).map { _ in
            let near = rand(0.4, 1)
            return Flake(x: rand(0, w), y: rand(-h, 0), size: 8 + near * 16, fall: 30 + near * 70, sway: rand(0, tau), turning: rand(-1, 1))
        }
        var arms = Path()
        let r = 0.42
        for n in 0..<6 {
            let angle = Double(n) * .pi / 3
            arms.move(to: .zero)
            arms.addLine(to: CGPoint(x: cos(angle) * r, y: sin(angle) * r))
            let bx = cos(angle) * r * 0.55
            let by = sin(angle) * r * 0.55
            for side in [-1.0, 1.0] {
                let branch = angle + side * .pi / 4
                arms.move(to: CGPoint(x: bx, y: by))
                arms.addLine(to: CGPoint(x: bx + cos(branch) * r * 0.3, y: by + sin(branch) * r * 0.3))
            }
        }
        self.arms = arms
    }

    override func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool {
        var going = false
        for index in flakes.indices {
            flakes[index].y += flakes[index].fall * dt
            let one = flakes[index]
            if one.y < h + 20 { going = true }
            if one.y < -one.size { continue }
            let x = one.x + sin(t * 1.3 + one.sway) * 18
            let placed = CGAffineTransform(translationX: x, y: one.y)
                .rotated(by: one.sway + t * one.turning)
                .scaledBy(x: one.size, y: one.size)
            let flake = arms.applying(placed)
            context.stroke(flake, with: .color(Color(red: 90 / 255, green: 130 / 255, blue: 185 / 255).opacity(0.55 * alpha)),
                           style: StrokeStyle(lineWidth: one.size * 0.12, lineCap: .round))
            context.stroke(flake, with: .color(Color.white.opacity(0.98 * alpha)),
                           style: StrokeStyle(lineWidth: one.size * 0.05, lineCap: .round))
        }
        return going
    }
}

/// Hearts that rise from the bottom, swaying, and fade as they near the top.
private final class Hearts: EffectScene {
    private struct Heart {
        let x, at, size, rise, sway: Double
        let kind: String
    }

    private let h: Double
    private let hearts: [Heart]

    init(_ w: Double, _ h: Double) {
        self.h = h
        let kinds = ["💖", "💝", "❤️", "💕"]
        hearts = (0..<max(18, Int((w / 22).rounded()))).map { _ in
            Heart(x: rand(0, w), at: rand(0, 2.2), size: rand(22, 46), rise: rand(110, 210), sway: rand(0, tau), kind: kinds.randomElement()!)
        }
    }

    override func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool {
        var going = false
        for heart in hearts {
            if t < heart.at {
                going = true
                continue
            }
            let y = h + heart.size - (t - heart.at) * heart.rise
            if y < -heart.size { continue }
            going = true
            let x = heart.x + sin((t - heart.at) * 2 + heart.sway) * 22
            var drawn = context
            drawn.opacity = alpha * clamp(y / (h * 0.35))
            drawn.draw(Text(heart.kind).font(.emoji(drawnAt: heart.size * 0.8)), at: CGPoint(x: x, y: y), anchor: .center)
        }
        return going
    }
}

/// Balloons in bright colours that rise from below the conversation and out at the top, each on its string.
private final class Balloons: EffectScene {
    private struct Balloon {
        let x, at, size, rise, sway: Double
        let colour: Color
    }

    private let h: Double
    private let balloons: [Balloon]
    private let string = Color(red: 0x78 / 255, green: 0x78 / 255, blue: 0x78 / 255).opacity(0.8)

    init(_ w: Double, _ h: Double) {
        self.h = h
        balloons = (0..<max(8, Int((w / 55).rounded()))).map { _ in
            Balloon(x: rand(w * 0.05, w * 0.95), at: rand(0, 2.5), size: rand(56, 92), rise: rand(80, 140), sway: rand(0, tau),
                    colour: brightColours.randomElement()!)
        }
    }

    override func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool {
        var going = false
        var drawn = context
        drawn.opacity = alpha
        for balloon in balloons {
            let y = h + balloon.size - max(0, t - balloon.at) * balloon.rise
            if y < -balloon.size * 1.6 { continue }
            going = true
            if t < balloon.at { continue }
            let lean = sin((t - balloon.at) * 1.4 + balloon.sway)
            let x = balloon.x + lean * 14
            let r = balloon.size * 0.36
            let knot = y + balloon.size * 0.18
            var line = Path()
            line.move(to: CGPoint(x: x, y: knot))
            line.addQuadCurve(to: CGPoint(x: x + lean * 4, y: knot + balloon.size * 0.9),
                              control: CGPoint(x: x - lean * 12, y: knot + balloon.size * 0.45))
            drawn.stroke(line, with: .color(string), lineWidth: 1)
            let shine = Gradient(stops: [
                .init(color: .white.opacity(0.85), location: 0),
                .init(color: balloon.colour, location: 0.25),
                .init(color: balloon.colour, location: 1),
            ])
            drawn.fill(Path(ellipseIn: CGRect(x: x - r * 0.86, y: y - r, width: r * 1.72, height: r * 2)),
                       with: .radialGradient(shine, center: CGPoint(x: x - r * 0.35, y: y - r * 0.4), startRadius: 0, endRadius: r * 1.1))
            var tie = Path()
            tie.move(to: CGPoint(x: x, y: y + r * 0.95))
            tie.addLine(to: CGPoint(x: x - r * 0.14, y: y + r * 1.18))
            tie.addLine(to: CGPoint(x: x + r * 0.14, y: y + r * 1.18))
            tie.closeSubpath()
            drawn.fill(tie, with: .color(balloon.colour))
        }
        return going
    }
}

/// Soap bubbles that float up, wobbling, and each burst somewhere on the way.
private final class Bubbles: EffectScene {
    private struct Bubble {
        let x, at, size, rise, sway, bursts: Double
        var burst: Double?
    }

    private let h: Double
    private var bubbles: [Bubble]
    private let edge = Color(red: 130 / 255, green: 180 / 255, blue: 240 / 255).opacity(0.9)

    init(_ w: Double, _ h: Double) {
        self.h = h
        bubbles = (0..<max(12, Int((w / 40).rounded()))).map { _ in
            Bubble(x: rand(0, w), at: rand(0, 3), size: rand(26, 70), rise: rand(60, 120), sway: rand(0, tau), bursts: rand(h * 0.08, h * 0.7))
        }
    }

    override func draw(_ context: inout GraphicsContext, _ t: Double, _ dt: Double, _ alpha: Double) -> Bool {
        var going = false
        for index in bubbles.indices {
            let one = bubbles[index]
            if t < one.at {
                going = true
                continue
            }
            let y = h + one.size - (t - one.at) * one.rise
            let x = one.x + sin((t - one.at) * 1.6 + one.sway) * 16
            if one.burst == nil && y <= one.bursts { bubbles[index].burst = t }
            guard let burst = bubbles[index].burst else {
                going = true
                let r = one.size * 0.46
                let wobble = 1 + sin(t * 6 + one.sway) * 0.04
                var drawn = context
                drawn.opacity = alpha
                drawn.translateBy(x: x, y: y)
                drawn.scaleBy(x: wobble, y: 1)
                let soap = Gradient(stops: [
                    .init(color: Color(red: 180 / 255, green: 220 / 255, blue: 1).opacity(0.06), location: 0),
                    .init(color: Color(red: 180 / 255, green: 220 / 255, blue: 1).opacity(0.06), location: 0.6),
                    .init(color: Color(red: 150 / 255, green: 200 / 255, blue: 1).opacity(0.28), location: 0.9),
                    .init(color: Color(red: 1, green: 170 / 255, blue: 230 / 255).opacity(0.55), location: 0.968),
                    .init(color: Color(red: 120 / 255, green: 180 / 255, blue: 1).opacity(0.75), location: 1),
                ])
                drawn.fill(Path(ellipseIn: CGRect(x: -r, y: -r, width: r * 2, height: r * 2)),
                           with: .radialGradient(soap, center: .zero, startRadius: 0, endRadius: r))
                drawn.translateBy(x: -r * 0.38, y: -r * 0.42)
                drawn.rotate(by: .degrees(-45))
                drawn.fill(Path(ellipseIn: CGRect(x: -r * 0.18, y: -r * 0.1, width: r * 0.36, height: r * 0.2)),
                           with: .color(.white.opacity(0.85)))
                continue
            }
            // Bursting: a ring that widens and fades, and a few drops flung out.
            let since = t - burst
            if since > 0.35 { continue }
            going = true
            let fading = alpha * (1 - since / 0.35)
            let ring = one.size / 2 * (1 + since * 2)
            context.stroke(Path(ellipseIn: CGRect(x: x - ring, y: one.bursts - ring, width: ring * 2, height: ring * 2)),
                           with: .color(edge.opacity(fading)), lineWidth: 1.5)
            for n in 0..<6 {
                let angle = Double(n) / 6 * tau + one.sway
                let reach = one.size / 2 + since * 140
                let drop = CGPoint(x: x + cos(angle) * reach, y: one.bursts + sin(angle) * reach)
                context.fill(Path(ellipseIn: CGRect(x: drop.x - 1.8, y: drop.y - 1.8, width: 3.6, height: 3.6)),
                             with: .color(edge.opacity(fading)))
            }
        }
        return going
    }
}
