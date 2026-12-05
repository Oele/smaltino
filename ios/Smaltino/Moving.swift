import ImageIO
import SwiftUI
import UIKit

// Pictures that move: a GIF, or a PNG or WebP that does. SwiftUI's own picture shows the
// first of a file's pictures and stops there; iOS's older picture view plays them all.

/// Whether a picture of this kind may be one that moves. As on Android (`Pictures.mayMove`).
func mayMove(_ mime: String?) -> Bool {
    mime == "image/gif" || mime == "image/webp" || mime == "image/apng"
}

/// How long one of a file's pictures stays, in hundredths of a second: what the file says,
/// and a tenth of a second where it says (next to) nothing, as browsers have it.
private func stays(_ source: CGImageSource, _ index: Int) -> Int {
    let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any] ?? [:]
    let said: [(CFString, CFString, CFString)] = [
        (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
        (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime),
        (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
    ]
    for (kind, unclamped, clamped) in said {
        guard let of = properties[kind] as? [CFString: Any] else { continue }
        let seconds = (of[unclamped] as? Double).flatMap { $0 > 0 ? $0 : nil } ?? of[clamped] as? Double ?? 0
        return seconds < 0.02 ? 10 : Int((seconds * 100).rounded())
    }
    return 10
}

private func shared(_ a: Int, _ b: Int) -> Int { b == 0 ? a : shared(b, a % b) }

/// How many of a file's pictures are played at most, and how much room all of them may
/// take while they are.
private let mostFrames = 240
private let mostBytes = 48 * 1024 * 1024

extension Session {
    /// A message's picture that moves, ready to be played: fetched whole, by the handle the
    /// timeline gave. Nothing for one that stands still, or that could not be fetched.
    func moving(_ source: String?) async -> UIImage? {
        guard let source, let data = try? await client.media(source: source) else { return nil }
        let made = await Task.detached(priority: .utility) { movingImage(data) }.value
        return made?.images == nil ? nil : made
    }
}

/// A picture from its bytes, playing where the bytes hold more than one picture; one that
/// stands still otherwise. No larger than `side` pixels, and no more pictures than a few
/// hundred: all of them are held unpacked while it plays.
func movingImage(_ data: Data, side: Int = 480) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let count = CGImageSourceGetCount(source)
    guard count > 1 else { return UIImage(data: data) }
    let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
    let (wide, high) = (properties[kCGImagePropertyPixelWidth] as? Int ?? side, properties[kCGImagePropertyPixelHeight] as? Int ?? side)
    let longest = max(wide, high, 1)
    let most = min(count, mostFrames)
    // Unpacked, a picture takes four bytes for each of its points: with many pictures,
    // each is made smaller, so that all of them together stay within `mostBytes`.
    let fits = (Double(mostBytes / 4 / most) / Double(max(wide * high, 1))).squareRoot()
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: max(min(side, longest, Int(Double(longest) * fits)), 16),
    ]
    var frames: [(image: CGImage, stays: Int)] = []
    for index in 0..<most {
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, index, options as CFDictionary) else { continue }
        frames.append((image, stays(source, index)))
    }
    guard frames.count > 1 else { return UIImage(data: data) }
    // UIKit shows each picture equally long: one that stays longer is shown several times.
    let step = max(frames.map(\.stays).reduce(0, shared), 1)
    var shown: [UIImage] = []
    for frame in frames {
        shown += Array(repeating: UIImage(cgImage: frame.image), count: min(max(frame.stays / step, 1), 50))
    }
    return UIImage.animatedImage(with: shown, duration: Double(frames.map(\.stays).reduce(0, +)) / 100)
}

/// A picture that plays for as long as it is on screen, filling the room it is given.
struct MovingPicture: UIViewRepresentable {
    let image: UIImage
    var fills = true

    func makeUIView(context: Context) -> UIImageView {
        let view = UIImageView()
        view.clipsToBounds = true
        for axis in [NSLayoutConstraint.Axis.horizontal, .vertical] {
            view.setContentHuggingPriority(.defaultLow, for: axis)
            view.setContentCompressionResistancePriority(.defaultLow, for: axis)
        }
        return view
    }

    func updateUIView(_ view: UIImageView, context: Context) {
        view.contentMode = fills ? .scaleAspectFill : .scaleAspectFit
        if view.image !== image { view.image = image }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UIImageView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions(by: image.size)
    }
}
