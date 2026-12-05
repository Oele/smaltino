import CoreVideo
import Foundation
import LiveKit

/// The camera's stand-in, for a machine that has none (the tests' simulator, and the other
/// side of a call that a test plays): pictures made here, 640 by 480, fifteen a second,
/// going out as the camera's track: published, encrypted and sent as a camera's would be.
/// Each is one colour, which goes slowly round the colour wheel, so that a picture of the
/// screen shows something that moves. As CallTone.swift is for the microphone. A screen's
/// stand-in is made the same way, upright as a device's screen is (`CallSession.share`).
final class CallFrames: @unchecked Sendable {
    private let width: Int
    private let height: Int
    private let capturer: BufferCapturer
    private let queue = DispatchQueue(label: "net.oele.smaltino.call-frames")
    private var timer: DispatchSourceTimer?
    private var count = 0

    init(into capturer: BufferCapturer, width: Int = 640, height: Int = 480) {
        self.capturer = capturer
        self.width = width
        self.height = height
    }

    func begin() {
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(66))
        timer.setEventHandler { [weak self] in self?.next() }
        timer.resume()
        self.timer = timer
    }

    func end() {
        timer?.cancel()
        timer = nil
    }

    private func next() {
        var made: CVPixelBuffer?
        let attributes = [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary
        guard CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_32BGRA, attributes, &made) == kCVReturnSuccess,
              let buffer = made else { return }
        count += 1
        // Round the colour wheel in twenty seconds, never quite black.
        let hue = Double(count % 300) / 300
        let (red, green, blue) = Self.rgb(hue: hue)
        CVPixelBufferLockBaseAddress(buffer, [])
        if let base = CVPixelBufferGetBaseAddress(buffer) {
            let row = CVPixelBufferGetBytesPerRow(buffer)
            let pixels = base.assumingMemoryBound(to: UInt8.self)
            for y in 0..<height {
                // A band across it, lighter, that moves down: the picture is seen to move.
                let band = abs(y - (count * 4) % height) < 24
                for x in 0..<width {
                    let at = y * row + x * 4
                    pixels[at] = band ? 255 : blue
                    pixels[at + 1] = band ? 255 : green
                    pixels[at + 2] = band ? 255 : red
                    pixels[at + 3] = 255
                }
            }
        }
        CVPixelBufferUnlockBaseAddress(buffer, [])
        capturer.capture(buffer)
    }

    private static func rgb(hue: Double) -> (UInt8, UInt8, UInt8) {
        let sector = hue * 6
        let part = sector - floor(sector)
        let (r, g, b): (Double, Double, Double) = switch Int(sector) % 6 {
        case 0: (1, part, 0)
        case 1: (1 - part, 1, 0)
        case 2: (0, 1, part)
        case 3: (0, 1 - part, 1)
        case 4: (part, 0, 1)
        default: (1, 0, 1 - part)
        }
        func level(_ value: Double) -> UInt8 { UInt8(40 + value * 200) }
        return (level(r), level(g), level(b))
    }
}
