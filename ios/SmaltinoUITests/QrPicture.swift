import CoreImage
import CoreImage.CIFilterBuiltins
import UIKit
import XCTest

/// Pictures of QR codes, in place of a camera: written for the app to scan (`--qr-scans`), and
/// read off its screen as another device would.
enum QrPicture {
    /// Drawn by Apple's maker, which writes a code in pieces of several kinds: all of them are
    /// to be read back.
    static func write(_ code: Data, to file: URL) throws {
        let maker = CIFilter.qrCodeGenerator()
        maker.message = code
        maker.correctionLevel = "M"
        let cells = try XCTUnwrap(maker.outputImage)
        let large = cells.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
        let ground = CIImage(color: .white).cropped(to: large.extent.insetBy(dx: -32, dy: -32))
        let whole = large.composited(over: ground)
        let image = try XCTUnwrap(CIContext().createCGImage(whole, from: whole.extent))
        try XCTUnwrap(UIImage(cgImage: image).pngData()).write(to: file)
    }

    /// The bytes of the QR code that `code` shows on the screen. It is to be bytes in one
    /// piece, which is what Android's reader takes.
    @MainActor static func read(_ code: XCUIElement) throws -> Data {
        let image = try XCTUnwrap(code.screenshot().image.cgImage)
        // (CoreImage's own detector: Vision's finds nothing in a simulator.)
        let detector = try XCTUnwrap(CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]))
        let found = detector.features(in: CIImage(cgImage: image)).compactMap { ($0 as? CIQRCodeFeature)?.symbolDescriptor }
        let descriptor = try XCTUnwrap(found.first, "a QR code on the screen")
        let data = [UInt8](descriptor.errorCorrectedPayload)
        // Half a byte says what kind of data follows (4: bytes), then how many (a byte, or
        // two from version 10 on), then the bytes, then half a byte of nothing.
        XCTAssertEqual(data[0] >> 4, 4, "the code begins with bytes")
        let wide = descriptor.symbolVersion >= 10
        var halves = data.flatMap { [$0 >> 4, $0 & 15] }.dropFirst()
        func take(_ count: Int) -> Int {
            let value = halves.prefix(count).reduce(0) { $0 << 4 | Int($1) }
            halves = halves.dropFirst(count)
            return value
        }
        let count = take(wide ? 4 : 2)
        let bytes = Data((0..<count).map { _ in UInt8(take(2)) })
        XCTAssertEqual(take(1), 0, "and ends after them: one piece")
        return bytes
    }
}
