import SwiftUI

/// The step after signing in as a new device, before any conversation shows: confirming that it
/// is the user's, with the recovery key or from another device of theirs, so that it reads what
/// was said before and nobody is warned of it. As Android's DeviceCheck.kt and the web's
/// ConfirmDevice.tsx.
///
/// A device that needs none of it goes straight on: the account's first, one let in by QR code.
/// And nobody is held here: who cannot confirm now goes on without, and is told what that means;
/// the conversations then say that the device is not verified, as ever. Trust itself is the
/// core's: going on changes nothing of it.
struct DeviceCheckView: View {
    let session: Session
    @State private var busy = false
    @State private var problem: String?
    /// Verified with the key typed here: said before going on. (A comparison says so itself.)
    @State private var tried = false
    /// The device took long to look into: a server that is slow, or out of reach, holds nobody here.
    @State private var slow = false
    /// "Can't confirm?" was asked: what going on without it means.
    @State private var helping = false

    private var device: DeviceTrust { session.security?.device ?? .unknown }
    // (With another person, it waits for the conversations.)
    private var comparing: Bool { session.verification != .idle && session.party == nil }
    private var through: Bool { device == .verified && !comparing && !tried }
    // (Nor is the recovery key asked for before it is known whether there is one.)
    private var unsure: Bool { device == .unknown || (device == .unverified && session.security?.recovery == .unknown) }
    private var looking: Bool { through || (!comparing && (device == .unknown || (unsure && !slow))) }
    private var nothing: Bool { device == .unverified && !comparing && !looking && session.security?.nothingConfirms == true }
    private var help: Bool { helping && device != .verified && !comparing && !nothing }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                VStack(alignment: .leading, spacing: Space.xs) {
                    // (Nothing is asked yet while the device is looked into, and most often nothing will be.)
                    Text(help ? t("Can't confirm?") : looking ? "Smaltino" : t("Verify this device"))
                        .font(.headlineMedium)
                        .foregroundStyle(Theme.primary)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("device-check-title")
                    Text(session.userId).font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant)
                }
                if let problem {
                    ErrorText(problem, id: "security-problem")
                }
                step
                if !help && !comparing && !nothing && device != .verified && (!looking || slow) {
                    Button(t("Can't confirm?")) { helping = true }
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("cannot-confirm")
                }
                SignOutInstead(session: session, id: "device-check-sign-out", busy: $busy)
            }
            .padding(Space.xl)
            .frame(maxWidth: 400)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .surfaces()
        .accessibilityIdentifier("device-check")
        .onChange(of: through, initial: true) { _, through in if through { session.confirming = false } }
        .task(id: unsure) {
            guard unsure else { return }
            try? await Task.sleep(for: .seconds(8))
            if !Task.isCancelled { slow = true }
        }
    }

    @ViewBuilder private var step: some View {
        if help {
            Text(t("Some messages may be unreadable. You can verify this device later in your account."))
            Button { helping = false } label: { wide(t("Back")) }
                .buttonStyle(.filledPrimary)
                .accessibilityIdentifier("device-check-back")
            Button { session.confirming = false } label: { wide(t("Continue without confirming")) }
                .buttonStyle(.borderedPrimary)
                .accessibilityIdentifier("continue-unconfirmed")
        } else if comparing {
            ComparisonView(session: session, verified: device == .verified, attempt: attempt)
            // (On the account's own sheet, closing it is the way to leave a comparison.)
            if canCallOff {
                Button(t("Cancel")) { attempt { await session.client.endVerification() } }
                    .accessibilityIdentifier("verification-cancel")
            }
        } else if looking {
            LoadingInline(words: t("Checking this device…"), inset: false)
        } else if device == .verified {
            Text(session.security?.backingUp == true
                 ? t("This device is verified, and your message keys are backed up.")
                 : t("This device is verified."))
                .accessibilityIdentifier("device-verified")
            Button { session.confirming = false } label: { wide(t("Continue")) }
                .buttonStyle(.filledPrimary)
                .accessibilityIdentifier("device-check-continue")
        } else if nothing {
            Text(t("This account has no recovery key, and no other device that can confirm this one."))
                .accessibilityIdentifier("nothing-confirms")
            Text(t("Messages from before cannot be read here. You can start over with a new identity later, in your account."))
            Button { session.confirming = false } label: { wide(t("Continue")) }
                .buttonStyle(.filledPrimary)
                .accessibilityIdentifier("continue-unconfirmed")
        } else {
            RecoverView(session: session, busy: busy, attempt: attempt) { tried = true }
        }
    }

    /// While the emoji are compared, whose own answers are whether they match; and while the
    /// user is asked whether the other device says that the code worked.
    private var canCallOff: Bool {
        switch session.verification {
        case .theyScanned, .comparing, .confirmed: true
        default: false
        }
    }

    private func wide(_ text: String) -> some View {
        Text(text).frame(maxWidth: .infinity).padding(.vertical, Space.s)
    }

    /// Runs `action`, saying what went wrong if it did.
    private func attempt(_ action: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            do {
                try await action()
            } catch {
                problem = said(error)
            }
            busy = false
        }
    }
}
