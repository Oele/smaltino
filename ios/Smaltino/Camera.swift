import AVFoundation
import ImageIO
import SwiftUI
import UIKit
import UniformTypeIdentifiers

// A photo or a video taken from the app, from the menu behind the plus beside the box: iOS's
// own camera screen takes it, and it is laid ready as a picked file is. As on Android, where
// the camera app does (ui/Room.kt, `camera`).

/// What the camera is asked for.
enum CameraTake: String, Identifiable {
    case photo, video
    var id: String { rawValue }
}

enum Camera {
    /// Whether a test has the app make what a camera would (`--camera-stand-in`): a simulator
    /// has no camera.
    static var standsIn: Bool {
        #if DEBUG
        ProcessInfo.processInfo.arguments.contains("--camera-stand-in")
        #else
        false
        #endif
    }

    /// Whether this build may ask for the camera at all: iOS ends an app that asks without
    /// saying what for (NSCameraUsageDescription, among the project's settings).
    static var asked: Bool { Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") != nil }

    /// Whether taking a photo or a video is offered here.
    static var offered: Bool { standsIn || asked }

    /// Why the camera cannot be used now, in words for the user; nil when it can. Asks the
    /// user to allow it the first time.
    @MainActor static func refusal() async -> String? {
        if standsIn { return nil }
        guard asked, UIImagePickerController.isSourceTypeAvailable(.camera) else {
            return t("There is no camera app on this device.")
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: return nil
        case .notDetermined:
            return await AVCaptureDevice.requestAccess(for: .video) ? nil : t("The camera is not allowed for Smaltino.")
        default: return t("The camera is not allowed for Smaltino.")
        }
    }

    private static let stamp: DateFormatter = {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyyMMdd-HHmmss"
        return format
    }()

    /// A name for what was taken now.
    static func name(_ take: CameraTake, _ ext: String) -> String {
        "\(take.rawValue)-\(stamp.string(from: .now)).\(ext)"
    }

    /// A passing file for what the camera took.
    static func file(_ take: CameraTake, _ ext: String) -> URL {
        let folder = FileManager.default.temporaryDirectory.appending(path: "camera", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.appending(path: name(take, ext))
    }

    #if DEBUG
    /// What a camera would have taken, made here for a test: a photo lying on its side with
    /// a note that says to turn it a quarter (64 by 48, to be shown 48 by 64), or a second of
    /// video at 1920 by 1080; or, where the test names one (`--camera-video PATH`), a copy of
    /// that video (one with the place in it, as an iPhone records it).
    static func standIn(_ take: CameraTake) async -> URL? {
        let arguments = ProcessInfo.processInfo.arguments
        if take == .video, let named = arguments.firstIndex(of: "--camera-video"), named + 1 < arguments.count {
            let given = URL(fileURLWithPath: arguments[named + 1])
            let file = file(.video, given.pathExtension)
            return (try? FileManager.default.copyItem(at: given, to: file)) != nil ? file : nil
        }
        switch take {
        case .photo:
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let sideways = UIGraphicsImageRenderer(size: CGSize(width: 64, height: 48), format: format).image { context in
                UIColor(red: 200 / 255, green: 120 / 255, blue: 30 / 255, alpha: 1).setFill()
                context.fill(CGRect(x: 0, y: 0, width: 64, height: 48))
            }
            guard let pixels = sideways.cgImage else { return nil }
            let file = file(.photo, "jpg")
            guard let destination = CGImageDestinationCreateWithURL(file as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
            // 6: the picture is to be turned a quarter clockwise to stand upright.
            CGImageDestinationAddImage(destination, pixels, [kCGImagePropertyOrientation: 6] as CFDictionary)
            return CGImageDestinationFinalize(destination) ? file : nil
        case .video:
            let file = file(.video, "mov")
            return await film(to: file, width: 1920, height: 1080, frames: 30) ? file : nil
        }
    }

    /// Writes `frames` thirtieths of a second of one colour as an H.264 video: a second for the
    /// camera's stand-in, two for the test's video in the library (AttachPanel.swift).
    static func film(to file: URL, width: Int, height: Int, frames: Int) async -> Bool {
        try? FileManager.default.removeItem(at: file)
        guard let writer = try? AVAssetWriter(outputURL: file, fileType: .mov) else { return false }
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height,
        ])
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height,
        ])
        guard writer.canAdd(input) else { return false }
        writer.add(input)
        guard writer.startWriting() else { return false }
        writer.startSession(atSourceTime: .zero)
        for frame in 0..<frames {
            var made: CVPixelBuffer?
            guard let pool = adaptor.pixelBufferPool,
                  CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made) == kCVReturnSuccess, let buffer = made else { return false }
            CVPixelBufferLockBaseAddress(buffer, [])
            if let base = CVPixelBufferGetBaseAddress(buffer) {
                // Blue, green, red: a little more red with each picture.
                var colour: UInt32 = 0xFF00_5028 | (UInt32(40 + frame * 4) << 16)
                memset_pattern4(base, &colour, CVPixelBufferGetBytesPerRow(buffer) * height)
            }
            CVPixelBufferUnlockBaseAddress(buffer, [])
            while !input.isReadyForMoreMediaData { try? await Task.sleep(for: .milliseconds(10)) }
            guard adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: 30)) else { return false }
        }
        input.markAsFinished()
        writer.endSession(atSourceTime: CMTime(value: CMTimeValue(frames), timescale: 30))
        await writer.finishWriting()
        return writer.status == .completed
    }
    #endif
}

/// iOS's own camera screen, over the app: what it took comes back as a file, or nothing
/// when the user gave it up.
struct CameraView: UIViewControllerRepresentable {
    let take: CameraTake
    let taken: (URL?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.mediaTypes = [(take == .video ? UTType.movie : UTType.image).identifier]
        if take == .video {
            camera.cameraCaptureMode = .video
            camera.videoQuality = .typeHigh
        }
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {}

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        private let parent: CameraView
        init(_ parent: CameraView) { self.parent = parent }

        func imagePickerController(_ picker: UIImagePickerController,
                                   didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            if let film = info[.mediaURL] as? URL {
                // The camera's own file goes when its screen does: a copy of it stays.
                let kept = Camera.file(.video, film.pathExtension.isEmpty ? "mov" : film.pathExtension)
                parent.taken((try? FileManager.default.copyItem(at: film, to: kept)) != nil ? kept : nil)
            } else if let photo = info[.originalImage] as? UIImage, let jpeg = photo.jpegData(compressionQuality: 0.92) {
                let kept = Camera.file(.photo, "jpg")
                parent.taken((try? jpeg.write(to: kept)) != nil ? kept : nil)
            } else {
                parent.taken(nil)
            }
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { parent.taken(nil) }
    }
}
