import AuthenticationServices
import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import Observation
import SwiftUI

// Signing in with a QR code (MSC4388, or MSC4108 where the server has only that; a code
// scanned may be either): a new device and one signed in already find each other through the
// server, one showing a code and the other scanning it; two digits confirm each to the other;
// the user approves the new device at the server's page; the device that was signed in hands
// over its keys. This device does either side, showing or scanning. As on Android
// (ui/QrSignIn.kt), with its words and its steps.

// MARK: - The code itself

/// The bits of a QR code's data, read one field after another.
private struct QrBits {
    private let bytes: [UInt8]
    private var at = 0

    init(_ data: Data) { bytes = Array(data) }

    var left: Int { bytes.count * 8 - at }

    mutating func take(_ count: Int) -> Int? {
        guard count <= left else { return nil }
        var value = 0
        for _ in 0..<count {
            value = value << 1 | Int(bytes[at / 8] >> (7 - at % 8) & 1)
            at += 1
        }
        return value
    }
}

/// What a QR code holds, as bytes: read from its data after error correction, which is how
/// iOS hands a code over (`CIQRCodeDescriptor`). A sign-in code is bytes that are no text, so
/// what iOS makes of a code as text is no use; and whoever drew the code may have written it
/// in several pieces of several kinds (digits, capitals, bytes, pairs of bytes: Apple's own
/// maker does), each of which gives back the bytes it was made of. Nil for data that does
/// not read as a code's.
func qrBytes(_ payload: Data, version: Int) -> Data? {
    // How many bits say how long a piece is depends on the code's size.
    let size = version < 10 ? 0 : version < 27 ? 1 : 2
    let alphabet = Array("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:".utf8)
    var bits = QrBits(payload)
    var out = Data()
    while bits.left >= 4, let kind = bits.take(4), kind != 0 {
        switch kind {
        case 1:
            // Digits, three to ten bits.
            guard var count = bits.take([10, 12, 14][size]) else { return nil }
            while count > 0 {
                let digits = min(count, 3)
                guard let value = bits.take([4, 7, 10][digits - 1]) else { return nil }
                let written = String(value)
                out.append(contentsOf: Array((String(repeating: "0", count: max(0, digits - written.count)) + written).utf8))
                count -= digits
            }
        case 2:
            // Digits, capitals and a few signs, two to eleven bits.
            guard var count = bits.take([9, 11, 13][size]) else { return nil }
            while count > 0 {
                if count >= 2 {
                    guard let value = bits.take(11), value < 45 * 45 else { return nil }
                    out.append(alphabet[value / 45])
                    out.append(alphabet[value % 45])
                    count -= 2
                } else {
                    guard let value = bits.take(6), value < 45 else { return nil }
                    out.append(alphabet[value])
                    count -= 1
                }
            }
        case 4:
            // Bytes as they are.
            guard let count = bits.take([8, 16, 16][size]) else { return nil }
            for _ in 0..<count {
                guard let value = bits.take(8) else { return nil }
                out.append(UInt8(value))
            }
        case 8:
            // Pairs of bytes that are a Japanese character (Shift JIS), in thirteen bits.
            guard let count = bits.take([8, 10, 12][size]) else { return nil }
            for _ in 0..<count {
                guard let value = bits.take(13) else { return nil }
                let packed = (value / 0xC0) << 8 | value % 0xC0
                let pair = packed + (packed + 0x8140 <= 0x9FFC ? 0x8140 : 0xC140)
                out.append(UInt8(pair >> 8))
                out.append(UInt8(pair & 0xFF))
            }
        case 7:
            // Which characters the bytes after it are: of no account for bytes.
            guard let first = bits.take(8) else { return nil }
            if first & 0x80 != 0, bits.take(first & 0x40 != 0 ? 16 : 8) == nil { return nil }
        default:
            return nil
        }
    }
    return out
}

/// How many bytes of data a QR code of each size holds (versions 1 to 20), at the error
/// correction a sign-in code is drawn with (M).
private let qrRoom = [16, 28, 44, 64, 86, 108, 124, 154, 182, 216, 254, 290, 334, 365, 415, 453, 507, 563, 627, 669]

/// The data of a QR code that holds `bytes` as they are, in one piece, and the size of code
/// they need; nil for more than a code of these sizes holds. In one piece because that is
/// what Android's reader here takes (the first piece of bytes, where there is one): a code
/// in several pieces, as Apple's own maker writes one, it reads only a part of.
func qrPayload(_ bytes: Data) -> (payload: Data, version: Int)? {
    for (index, room) in qrRoom.enumerated() {
        let version = index + 1
        // Half a byte says what kind of data it is, one or two say how many; after the
        // bytes half a byte ends it, and what is left of the code is filled.
        guard bytes.count + (version < 10 ? 2 : 3) <= room else { continue }
        var halves: [UInt8] = [4]
        let count = bytes.count
        if version >= 10 { halves += [UInt8(count >> 12 & 15), UInt8(count >> 8 & 15)] }
        halves += [UInt8(count >> 4 & 15), UInt8(count & 15)]
        for byte in bytes { halves += [byte >> 4, byte & 15] }
        halves.append(0)
        var payload = Data(stride(from: 0, to: halves.count, by: 2).map { halves[$0] << 4 | halves[$0 + 1] })
        var fill: UInt8 = 0xEC
        while payload.count < room {
            payload.append(fill)
            fill = fill == 0xEC ? 0x11 : 0xEC
        }
        return (payload, version)
    }
    return nil
}

/// Whether the bytes of a QR code begin as one of Matrix's: a sign-in code's (MSC4388's, or
/// MSC4108's), or a code to verify with. (Which of the two it is, the core says.)
func isMatrixCode(_ bytes: Data) -> Bool {
    ["IO_ELEMENT_MSC4388", "MATRIX"].contains { bytes.starts(with: Array($0.utf8)) }
}

/// The bytes of the QR code in a picture, if there is one in it: for a picture handed in
/// where there is no camera (the tests). Found by CoreImage's own detector, which the
/// simulator has too (Vision's, which learnt its trade, finds nothing there).
func qrCode(in image: CGImage) -> Data? {
    let detector = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
    for case let found as CIQRCodeFeature in detector?.features(in: CIImage(cgImage: image)) ?? [] {
        if let descriptor = found.symbolDescriptor,
           let bytes = qrBytes(descriptor.errorCorrectedPayload, version: descriptor.symbolVersion), !bytes.isEmpty {
            return bytes
        }
    }
    return nil
}

/// A QR code of `code`'s bytes, drawn black on white, light or dark; `label` says what it is for.
struct QrCodeView: View {
    let code: Data
    let label: String

    var body: some View {
        Group {
            if let image = Self.drawn(code) {
                Image(uiImage: image)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
            } else {
                ErrorText(t("Something went wrong"), centred: true)
            }
        }
        // (White around it, as a reader wants, on a dark screen too.)
        .padding(Space.l)
        .frame(width: 268, height: 268)
        .background(Color.white)
        .accessibilityElement()
        .accessibilityLabel(label)
        .accessibilityAddTraits(.isImage)
        .accessibilityIdentifier("qr-code")
    }

    /// The code as a picture, a point for each of its cells: to be shown larger without
    /// smoothing.
    private static func drawn(_ code: Data) -> UIImage? {
        var cells: CIImage?
        if let (payload, version) = qrPayload(code),
           let descriptor = CIQRCodeDescriptor(payload: payload, symbolVersion: version, maskPattern: 0, errorCorrectionLevel: .levelM) {
            let maker = CIFilter.barcodeGenerator()
            maker.barcodeDescriptor = descriptor
            cells = maker.outputImage
        }
        if cells == nil {
            // More than a code in one piece holds: as Apple's maker writes it.
            let maker = CIFilter.qrCodeGenerator()
            maker.message = code
            maker.correctionLevel = "M"
            cells = maker.outputImage
        }
        guard let cells, let image = CIContext().createCGImage(cells, from: cells.extent) else { return nil }
        return UIImage(cgImage: image)
    }
}

// MARK: - Scanning

/// What stands in for the camera and the browser in the tests, where a debug build is told so.
enum QrStandIn {
    /// `--qr-scans FILE`: a picture that is "scanned" in place of what the camera sees (the
    /// simulator has no camera). Read when a scan is asked for, so a test can write it late.
    static var picture: String? {
        #if DEBUG
        let arguments = ProcessInfo.processInfo.arguments
        if let at = arguments.firstIndex(of: "--qr-scans"), at + 1 < arguments.count { return arguments[at + 1] }
        #endif
        return nil
    }

    /// The bytes of the code in that picture; or what a test did wrong, in so many words (no
    /// one else comes here).
    static func read(_ picture: String) throws -> Data {
        guard let image = UIImage(contentsOfFile: picture)?.cgImage else {
            throw Wrong(what: "--qr-scans: no picture at \(picture)")
        }
        guard let bytes = qrCode(in: image) else { throw Wrong(what: "--qr-scans: no QR code in the picture") }
        return bytes
    }

    struct Wrong: LocalizedError {
        let what: String
        var errorDescription: String? { what }
    }

    /// `--qr-approval-shown`: the page to approve at is shown as its address, for the test
    /// to go to, in place of being opened in a browser.
    static var approvalShown: Bool {
        #if DEBUG
        return ProcessInfo.processInfo.arguments.contains("--qr-approval-shown")
        #else
        return false
        #endif
    }
}

/// Whether there is something to scan a code with on this device.
func canScanCodes() -> Bool {
    QrStandIn.picture != nil || AVCaptureDevice.default(for: .video) != nil
}

/// Why the camera cannot be used.
private enum QrCameraProblem: Error {
    case none
    case refused
}

/// The camera, looking for a QR code: tells the bytes of the first one it reads.
private final class QrCamera: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
    let session = AVCaptureSession()
    private let queue = DispatchQueue(label: "net.oele.smaltino.qr-camera")
    private var found: (@MainActor (Data) -> Void)?

    /// Begins to look; throws where there is no camera to look with.
    func start(_ found: @escaping @MainActor (Data) -> Void) throws {
        guard let device = AVCaptureDevice.default(for: .video) else { throw QrCameraProblem.none }
        let input = try AVCaptureDeviceInput(device: device)
        let output = AVCaptureMetadataOutput()
        guard session.canAddInput(input), session.canAddOutput(output) else { throw QrCameraProblem.none }
        self.found = found
        session.beginConfiguration()
        session.addInput(input)
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]
        session.commitConfiguration()
        // (Starting it waits for the camera: not on the main thread.)
        queue.async { self.session.startRunning() }
    }

    func stop() {
        queue.async { if self.session.isRunning { self.session.stopRunning() } }
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
        for case let code as AVMetadataMachineReadableCodeObject in objects {
            guard let descriptor = code.descriptor as? CIQRCodeDescriptor,
                  let bytes = qrBytes(descriptor.errorCorrectedPayload, version: descriptor.symbolVersion),
                  // (Some other code that is in sight is not what is looked for.)
                  isMatrixCode(bytes) else { continue }
            MainActor.assumeIsolated {
                found?(bytes)
                found = nil
            }
            stop()
            return
        }
    }
}

/// What the camera sees.
private struct QrCameraView: UIViewRepresentable {
    let session: AVCaptureSession

    final class Preview: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }

    func makeUIView(context: Context) -> Preview {
        let view = Preview()
        view.preview.session = session
        view.preview.videoGravity = .resizeAspectFill
        return view
    }

    func updateUIView(_ view: Preview, context: Context) {}
}

/// Scanning a code with the camera, on a sheet: `scanned` is given its bytes. `words` in
/// place of what is asked for, where a code before it was not the one.
struct QrScanner: View {
    var words: String?
    let scanned: (Data) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var camera = QrCamera()
    @State private var looking = false
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            ZStack {
                Color.black.ignoresSafeArea()
                if looking {
                    QrCameraView(session: camera.session).ignoresSafeArea(edges: .bottom)
                }
                VStack {
                    Spacer()
                    Text(problem ?? words ?? t("Scan the code the other device shows"))
                        .multilineTextAlignment(.center)
                        .padding(Space.m)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: Radius.m))
                        .padding(Space.xl)
                        .accessibilityIdentifier("qr-scanner-words")
                }
            }
            .navigationTitle(t("Scan a code"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("qr-scanner-cancel")
                }
            }
        }
        .task {
            guard await AVCaptureDevice.requestAccess(for: .video) else {
                problem = t("The camera is not allowed for Smaltino.")
                return
            }
            do {
                try camera.start { bytes in
                    scanned(bytes)
                    dismiss()
                }
                looking = true
            } catch QrCameraProblem.none {
                problem = t("This device has no camera.")
            } catch {
                problem = t("The camera could not be used: {problem}", ["problem": error.localizedDescription])
            }
        }
        .onDisappear { camera.stop() }
    }
}

// MARK: - The steps

final class QrStepsHeard: QrStepListener, @unchecked Sendable {
    private let heard: @Sendable (QrStep) -> Void
    init(_ heard: @escaping @Sendable (QrStep) -> Void) { self.heard = heard }
    func onStep(step: QrStep) { heard(step) }
}

/// One QR sign-in as a screen follows it: the step it is at, and what went wrong.
@Observable @MainActor
private final class QrFlow {
    private(set) var login: QrLogin?
    private(set) var step: QrStep?
    private(set) var problem: String?
    /// Whether the camera's sheet is open.
    var scanning = false

    /// Begins anew: `work` is given the sign-in and what hears its steps.
    func begin(_ work: @escaping (QrLogin, QrStepListener) async throws -> Void) {
        let now = QrLogin()
        login = now
        step = nil
        problem = nil
        let heard = QrStepsHeard { [weak self] step in
            onMain {
                guard let self, self.login === now else { return }
                self.step = step
            }
        }
        Task {
            do {
                try await work(now, heard)
            } catch {
                if login === now { problem = said(error) }
            }
        }
    }

    /// Scans a code and hands its bytes to `then`: with the camera, or, for the tests, from
    /// the picture handed in.
    func scan(_ then: @escaping (Data) -> Void) {
        guard let picture = QrStandIn.picture else {
            scanning = true
            return
        }
        do {
            then(try QrStandIn.read(picture))
        } catch {
            login = nil
            step = nil
            problem = error.localizedDescription
        }
    }

    /// Gives up, where the other device can still be told so.
    func cancel() {
        guard let login else { return }
        self.login = nil
        Task { await login.cancel() }
    }

    /// Back to the beginning, after something went wrong.
    func again() {
        cancel()
        step = nil
        problem = nil
    }
}

/// How far a QR sign-in has come, of `qrStages`: the code, the check, the approval, the keys.
private func qrStage(_ step: QrStep?) -> Int {
    switch step {
    case nil, .showCode: 1
    case .typeCheckCode, .tellCheckCode: 2
    case .approve, .awaitingApproval: 3
    case .handingOver, .done: 4
    }
}

private let qrStages = 4

/// What one step of a QR sign-in asks of the user, on this device.
private struct QrStepView: View {
    let step: QrStep
    let login: QrLogin
    let newDevice: Bool

    @Environment(\.webAuthenticationSession) private var webAuthenticationSession
    @State private var digits = ""
    @State private var busy = false
    @State private var problem: String?
    /// The page to approve at, shown as its address (for the tests: `QrStandIn`).
    @State private var approveAt: String?
    /// The browser over the app with that page, while it is open.
    @State private var approving: Task<Void, Never>?
    @FocusState private var typing: Bool
    /// How large the digits to be read off are drawn: the two to type on the other device,
    /// and the code to find on the server's page. Words to be read, so they grow with the
    /// size of text (the device's, and the app's "Larger" and "Largest") as the type roles
    /// do, from these sizes at the usual one (design step 9; Android sets them by hand too).
    @ScaledMetric(relativeTo: .largeTitle) private var toldSize: CGFloat = 44
    @ScaledMetric(relativeTo: .largeTitle) private var approvalSize: CGFloat = 28

    var body: some View {
        VStack(spacing: Space.l) {
            switch step {
            case let .showCode(code):
                QrCodeView(code: code, label: t("QR code to sign in with"))
                Text(newDevice
                    ? t("On a device where you are signed in, open Smaltino (or Element): Account, Devices, “Link a new device”, and scan this code.")
                    : t("On the new device, choose “Sign in with a QR code” in Smaltino (or Element), and scan this code."))
                    .multilineTextAlignment(.center)
            case .typeCheckCode:
                Field(t("The two digits the other device shows"), text: $digits, id: "check-code",
                      kind: .code(digits: 2, hidden: false), focus: $typing)
                    .frame(maxWidth: 280)
                    .onAppear { typing = true }
                Button(t("Continue")) {
                    let typed = digits
                    act { try await login.enterCheckCode(typed: typed) }
                }
                .buttonStyle(.borderedProminent)
                .disabled(busy || digits.count != 2)
                .accessibilityIdentifier("check-code-continue")
            case let .tellCheckCode(told):
                Text(t("Type these two digits on the other device:")).multilineTextAlignment(.center)
                // (Digits to read across a room, at a size of their own that grows with the text,
                // `toldSize`: kept outside the type roles.)
                Text(told)
                    .font(.system(size: toldSize, weight: .bold).monospacedDigit())
                    .kerning(8)
                    .accessibilityLabel(t("Check code {digits}", ["digits": told]))
                    .accessibilityValue(told)
                    .accessibilityIdentifier("told-check-code")
            case let .approve(url):
                Text(t("Approve the new device at your server: its page opens in the browser. Check that it shows the code the new device shows, and allow it there."))
                    .multilineTextAlignment(.center)
                Button(t("Open the page to approve")) { approve(at: url) }
                    .buttonStyle(.borderedProminent)
                    .disabled(busy)
                    .accessibilityIdentifier("approve")
                if let approveAt {
                    Text(approveAt).font(.bodySmall).accessibilityIdentifier("approve-url")
                }
            // The server's page there shows the same code: that is how the user knows it is
            // this device they let in.
            case let .awaitingApproval(code):
                Text(t("Approve the sign-in on your other device. Check that the page there shows this code:"))
                    .multilineTextAlignment(.center)
                // (The same, `approvalSize`: kept outside the type roles.)
                Text(code)
                    .font(.system(size: approvalSize, weight: .bold, design: .monospaced))
                    .kerning(4)
                    .multilineTextAlignment(.center)
                    .accessibilityLabel(t("Code {code}", ["code": code.map(String.init).joined(separator: " ")]))
                    .accessibilityValue(code)
                    .accessibilityIdentifier("approval-code")
            case .handingOver:
                LoadingView(words: t("Handing over your keys…"), fill: false)
            case .done:
                // (A drawing, not words: kept outside the type roles, as large as a picture: signed
                // in, clearly so.)
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 56))
                    .foregroundStyle(Palette.good)
                    .accessibilityHidden(true)
                Text(newDevice ? t("Signed in.") : t("The new device is signed in, and verified."))
                    .multilineTextAlignment(.center)
                    .accessibilityIdentifier("qr-done")
            }
            if let problem {
                ErrorText(problem, id: "qr-step-problem", centred: true)
            }
        }
        // Approved: the sign-in has gone on, and the browser with the page is put away.
        .onChange(of: step) { _, now in
            if case .approve = now { return }
            approving?.cancel()
            approving = nil
        }
    }

    private func act(_ what: @escaping () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await what()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }

    /// Opens the server's page to approve the new device at, and tells the other side so.
    /// In a browser over the app, not in another app: the app is to stay in front, for it
    /// pauses when it leaves the screen, and the keys are still to be handed over. That
    /// browser knows who is signed in at the server where the sign-in here went through it.
    private func approve(at address: String) {
        if QrStandIn.approvalShown {
            approveAt = address
        } else if let url = URL(string: address) {
            approving = Task {
                // (The page leads back to nothing: it is closed by the user, or put away once
                // the sign-in goes on, neither of which is a failure.)
                _ = try? await webAuthenticationSession.authenticate(using: url, callbackURLScheme: BrowserSignIn.customScheme)
            }
        }
        act { try await login.approvalOpened() }
    }
}

/// A QR sign-in as a screen of its own that fills the window, step by step: what it is at
/// the top with the way out, how far it has come, and what this step asks in the middle.
/// Only Cancel (Close once it is done) closes it.
private struct QrScreen<Content: View>: View {
    let title: String
    /// How the tests find what it shows.
    let id: String
    let step: QrStep?
    @ViewBuilder let content: () -> Content

    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let done = step == .done
        let stage = qrStage(step)
        NavigationStack {
            VStack(spacing: 0) {
                ProgressView(value: Double(stage), total: Double(qrStages))
                    .padding(.horizontal, Space.l)
                    .padding(.top, Space.s)
                    .accessibilityHidden(true)
                Text(t("Step {n} of {all}", ["n": stage, "all": qrStages]))
                    .font(.labelMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Space.l)
                    .padding(.top, Space.s)
                    .accessibilityIdentifier("qr-stage")
                GeometryReader { room in
                    ScrollView {
                        VStack(spacing: Space.l) { content() }
                            .padding(Space.xl)
                            .frame(maxWidth: 480)
                            .frame(maxWidth: .infinity, minHeight: room.size.height)
                            .accessibilityElement(children: .contain)
                            .accessibilityIdentifier(id)
                    }
                    .scrollDismissesKeyboard(.interactively)
                    .scrollEndsPress()
                }
                if done {
                    Button(t("Close")) { dismiss() }
                        .buttonStyle(.borderedProminent)
                        .padding(Space.l)
                        .accessibilityIdentifier("qr-close")
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if !done {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Cancel")) { dismiss() }.onGlass().accessibilityIdentifier("qr-cancel")
                    }
                }
            }
        }
        .interactiveDismissDisabled()
    }
}

/// As a new device: signs in by a QR code, scanned from a device signed in already, or shown
/// here for one to scan (at `server`, where one is typed that signs in through OAuth 2.0).
struct QrSignInScreen: View {
    @Environment(Account.self) private var account
    let server: String?

    @State private var flow = QrFlow()
    /// Whether the code was shown here (else scanned), the last time.
    @State private var showing = false

    var body: some View {
        QrScreen(title: t("Sign in with a QR code"), id: "qr-sign-in", step: flow.step) {
            if let problem = flow.problem {
                // (What failed, and the way to do it again: the code asked for anew, or scanned
                // anew. Bordered: a failure is not what the screen is for.)
                ErrorText(problem, id: "qr-problem", centred: true)
                Button(t("Try again"), action: again).buttonStyle(.borderedPrimary).accessibilityIdentifier("qr-again")
            } else if let login = flow.login, let step = flow.step {
                QrStepView(step: step, login: login, newDevice: true)
            } else if flow.login != nil {
                LoadingView(words: t("Getting a code…"), fill: false)
            } else {
                Text(t("Scan the code shown by a device where you are signed in (Smaltino or Element: Account, Devices, “Link a new device”)."))
                    .multilineTextAlignment(.center)
                Button(t("Scan a code")) { flow.scan { begin($0) } }
                    .buttonStyle(.filledPrimary)
                    .accessibilityIdentifier("qr-scan")
                if let server, !server.isEmpty {
                    Button(t("Show a code instead")) { begin(nil) }
                        .buttonStyle(.borderedPrimary)
                        .accessibilityIdentifier("qr-show")
                }
            }
        }
        .sheet(isPresented: $flow.scanning) { QrScanner { begin($0) } }
        .onDisappear { flow.cancel() }
    }

    /// Begins again what failed: a code shown here asked for anew, or one scanned anew.
    private func again() {
        flow.again()
        if showing { begin(nil) } else { flow.scan { begin($0) } }
    }

    private func begin(_ code: Data?) {
        showing = code == nil
        let account = account
        let server = server
        flow.begin { login, heard in
            try await account.signInByQr(login, code: code, server: server, listener: heard)
        }
    }
}

/// As the device signed in: lets a new device in by a code shown here, or scanned from it.
struct LinkDeviceScreen: View {
    let session: Session

    @State private var flow = QrFlow()
    /// Whether the code was shown here (else scanned), the last time.
    @State private var showing = false

    var body: some View {
        QrScreen(title: t("Link a new device"), id: "link-device", step: flow.step) {
            if let problem = flow.problem {
                // (What failed, and the way to do it again: the code asked for anew, or scanned
                // anew. Bordered: a failure is not what the screen is for.)
                ErrorText(problem, id: "qr-problem", centred: true)
                Button(t("Try again"), action: again).buttonStyle(.borderedPrimary).accessibilityIdentifier("qr-again")
            } else if let login = flow.login, let step = flow.step {
                QrStepView(step: step, login: login, newDevice: false)
            } else if flow.login != nil {
                LoadingView(words: t("Getting a code…"), fill: false)
            } else {
                Text(t("Sign in on another device by a QR code, verified at once. Your server must allow signing in with a QR code."))
                    .multilineTextAlignment(.center)
                Button(t("Scan its code")) { flow.scan { begin($0) } }
                    .buttonStyle(.filledPrimary)
                    .accessibilityIdentifier("link-scan")
                Button(t("Show a code")) { begin(nil) }
                    .buttonStyle(.borderedPrimary)
                    .accessibilityIdentifier("link-show")
            }
        }
        .sheet(isPresented: $flow.scanning) { QrScanner { begin($0) } }
        .onDisappear { flow.cancel() }
    }

    /// Begins again what failed: a code shown here asked for anew, or one scanned anew.
    private func again() {
        flow.again()
        if showing { begin(nil) } else { flow.scan { begin($0) } }
    }

    private func begin(_ code: Data?) {
        showing = code == nil
        let client = session.client
        flow.begin { login, heard in
            if let code {
                try await client.grantScanned(login: login, code: code, listener: heard)
            } else {
                try await client.grantShowing(login: login, listener: heard)
            }
        }
    }
}

/// Letting a new device in by a QR code, among the account's devices: shown here, or scanned
/// from it. As on Android (`LinkDevice`).
struct LinkDeviceRow: View {
    let session: Session
    @State private var linking = false

    var body: some View {
        Section {
            // A row (`ListRow`) with what it does under it, and its button at its end.
            let link = Button(t("Link")) { linking = true }
                .buttonStyle(.filledPrimary)
                .accessibilityIdentifier("link-device-open")
            ListRow(t("Link a new device"),
                    supporting: t("Sign in on another device by a QR code, verified at once. Your server must allow signing in with a QR code."),
                    trailing: .control(AnyView(link)), highlight: .card, wrap: true)
                .accessibilityIdentifier("link-device")
                // (On the row, not on the section, which would hand it to each of its rows.)
                .fullScreenCover(isPresented: $linking) { LinkDeviceScreen(session: session) }
        }
    }
}

/// The way to a QR sign-in on the sign-in form: with a code shown by a device signed in
/// already, or, where the server signs in through OAuth 2.0, one shown here.
struct QrSignInButton: View {
    /// The server that is typed, where it is one a code can be shown for.
    let server: String?
    let disabled: Bool
    @State private var byQr = false

    var body: some View {
        Button(t("Sign in with a QR code")) { byQr = true }
            .frame(maxWidth: .infinity)
            .disabled(disabled)
            .accessibilityIdentifier("sign-in-qr")
            .fullScreenCover(isPresented: $byQr) { QrSignInScreen(server: server) }
    }
}
