import SwiftUI

/// The safety of the account, as on Android (ui/Account.kt, its page Security): verifying this
/// device with the recovery key or with another device, comparing emoji, making a recovery
/// key, and starting over with a new identity when nothing else is left. What can be done
/// besides the one thing a step is for is a row with its drawing (`ListRow`), the drawing where
/// the page's words begin, starting over in the error colour, as on Android.
struct SecurityView: View {
    let session: Session
    /// Told once a new recovery key is saved, where this was opened to make one (on the way
    /// to signing out).
    var keySaved: (() -> Void)? = nil
    /// Whether starting over with a new identity is asked about at once: for who comes from an
    /// identity that is not theirs (ReplacedView.swift). Taken over as the sheet appears, and put
    /// back. (A binding: a sheet's content made as it opens had the value from before.)
    var startOver: Binding<Bool> = .constant(false)
    @State private var startingOver = false
    @Environment(\.dismiss) private var dismiss

    /// A recovery key that was just made: shown once.
    @State private var newKey: String?
    @State private var busy = false
    @State private var problem: String?
    /// Whether the user says that the account's new identity is not theirs: on to the devices (ReplacedView.swift).
    @State private var notMe = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Space.l) {
                    content
                    if let problem {
                        ErrorText(problem, id: "security-problem")
                    }
                }
                .padding(Space.l)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollEndsPress()
            .surfaces()
            .onAppear {
                guard startOver.wrappedValue else { return }
                startOver.wrappedValue = false
                startingOver = true
            }
            .navigationTitle(t("Security"))
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(isPresented: $notMe) {
                DevicesView(session: session) {
                    notMe = false
                    startingOver = true
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("security-close")
                }
            }
        }
    }

    @ViewBuilder private var content: some View {
        let state = session.security
        if let newKey {
            NewKeyView(key: newKey) {
                self.newKey = nil
                keySaved?()
            }
        } else if session.verification != .idle {
            if let party = session.party {
                // Who it is, past doubt: their Matrix ID.
                Text(party.userId).font(.bodyMedium).foregroundStyle(Theme.onSurfaceVariant)
            }
            ComparisonView(session: session, verified: state?.device == .verified, attempt: attempt)
        } else if let state, state.device != .unknown, state.recovery != .unknown {
            if state.device == .unverified || state.recovery == .incomplete {
                if let replaced = state.replaced { ReplacedNote(replaced: replaced) { notMe = true } }
                RecoverView(session: session, busy: busy, startOver: $startingOver, attempt: attempt)
            } else if state.recovery == .disabled {
                Text(t("Your messages are end-to-end encrypted, and the keys to them are only on this device. A recovery key lets you get your message history back on a new device, and proves there that it is you."))
                Button(busy ? t("Creating…") : t("Create recovery key")) {
                    attempt { newKey = try await session.client.newRecoveryKey() }
                }
                .buttonStyle(.filledPrimary)
                .disabled(busy)
                .accessibilityIdentifier("create-recovery-key")
            } else {
                Text(state.backingUp
                     ? t("This device is verified, and your message keys are backed up.")
                     : t("This device is verified."))
                    .accessibilityIdentifier("device-verified")
                Quiet(t("Lost your recovery key? You can make a new one here. The old key stops working."))
                ListRow(busy ? t("Creating…") : t("Create a new recovery key"), leading: .icon("key"), density: .oneLine) {
                    attempt { newKey = try await session.client.newRecoveryKey() }
                }
                .pageRow()
                .disabled(busy)
                .accessibilityIdentifier("new-recovery-key")
            }
        } else {
            LoadingInline(words: t("Checking this device…"), inset: false)
        }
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

extension View {
    /// A row on a page that is no list (`ListRow`), reaching over the page's sides, so that
    /// what stands at its start (its drawing) stands where the page's words begin.
    func pageRow() -> some View {
        padding(.horizontal, -Space.l)
    }
}

/// Words that say less than the rest: hints, and what comes after a question.
struct Quiet: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant) }
}

extension Security {
    /// Whether nothing can confirm this device: no recovery key, and no other device that could.
    var nothingConfirms: Bool { recovery == .disabled && otherDevice == false }
}

/// Verifying this device with the account's recovery key, or asking another device. In the step
/// after signing in (`onTry`, told as the key is tried: DeviceCheckView.swift), without the way
/// of starting over: that is not a way to sign in, and the account's own screen has it. With
/// `startOver` that is asked about at once, for who comes from an identity that is not theirs.
/// An account without a recovery key is not asked for one, and one without another device that
/// could confirm this one is not sent to it.
struct RecoverView: View {
    let session: Session
    let busy: Bool
    var startOver: Binding<Bool> = .constant(false)
    let attempt: (@escaping @MainActor () async throws -> Void) -> Void
    var onTry: (() -> Void)?
    @State private var key = ""
    /// Whether starting over is asked once more (an alert, as Android's and the web's dialog).
    @State private var asking = false
    /// Whether it is asked because the identity is not theirs: what it means is then something else.
    @State private var notTheirs = false
    /// What starting over waits for once begun: the password, or an approval at the server.
    @State private var resetting: IdentityReset?

    var body: some View {
        Text(onTry != nil
             ? t("Confirm it is you to read your message history on this device.")
             : t("This device is not verified yet. Until it is, it cannot read your earlier messages, and other people see a warning next to what you send from it."))
        if noKey {
            Text(nothing
                 ? t("This account has no recovery key, and no other device that can confirm this one.")
                 : t("This account has no recovery key. Confirm this device with another one you are signed in on."))
                .accessibilityIdentifier(nothing ? "nothing-confirms" : "no-recovery-key")
        } else {
            withKey
        }
        if !nothing {
            ListRow(t("Verify with another device"), leading: .icon("laptopcomputer.and.iphone"), density: .oneLine) {
                attempt { try await session.client.requestVerification() }
            }
            .pageRow()
            .accessibilityIdentifier("verify-with-device")
        }
        if onTry == nil { anotherIdentity }
    }

    private var noKey: Bool { session.security?.recovery == .disabled }
    private var nothing: Bool { session.security?.nothingConfirms == true }

    @ViewBuilder private var withKey: some View {
        // As a password is typed: no capitals, no corrections, hidden; readable over three lines
        // once its eye shows it.
        Field(t("Recovery key"), text: $key, prompt: "EsTc 5oNy …", id: "recovery-key-entry", kind: .key(lines: 3))
        Quiet(t("You got it when you set up recovery, here or in another Matrix app such as Element. It may be called a security key there."))
        // On success the state changes and the screen shows the verified view.
        Button(busy ? t("Checking…") : t("Verify this device")) {
            let key = key
            onTry?()
            attempt { try await session.client.recover(recoveryKey: key) }
        }
        .buttonStyle(.filledPrimary)
        .disabled(busy || key.trimmed.isEmpty)
        .accessibilityIdentifier("verify-with-key")
        Quiet(t("No recovery key at hand, but signed in somewhere else?"))
    }

    @ViewBuilder private var anotherIdentity: some View {
        if !nothing { Quiet(noKey ? t("No other device left?") : t("Neither of those?")) }
        ListRow(t("Start over with a new identity"), leading: .icon("arrow.counterclockwise"), density: .oneLine, danger: true) {
            notTheirs = false
            asking = true
        }
        .pageRow()
        .accessibilityIdentifier("reset-identity")
        // (An alert comes only once the sheet or the page before it has come to rest.)
        .task(id: startOver.wrappedValue) {
            guard startOver.wrappedValue else { return }
            try? await Task.sleep(for: .milliseconds(700))
            guard !Task.isCancelled else { return }
            notTheirs = true
            asking = true
            startOver.wrappedValue = false
        }
        .alert(t("Start over with a new identity?"), isPresented: $asking) {
            Button(t("Cancel"), role: .cancel) {}
            Button(t("Start over"), role: .destructive) {
                attempt {
                    let now = try await session.client.resetIdentity()
                    if now != .done { resetting = now }
                }
            }
            .accessibilityIdentifier("reset-start")
        } message: {
            Text(notTheirs
                 ? t("Do this once nobody else is signed in to your account. Your other devices then have to be verified again, and people who verified you are told that your identity changed and asked to verify you again.")
                 : t("Only when your recovery key is lost and no other device of yours is signed in. Encrypted messages from before stay unreadable here, and people who verified you are told that your identity changed and asked to verify you again."))
        }
        if let resetting {
            ResetIdentityView(session: session, step: resetting) { self.resetting = nil }
        }
    }
}

/// Starting over with a new identity, once begun (asked once more first, in an alert): what
/// the server wants to allow it, the password or an approval at its own page. Once done, this
/// device is verified, and the account has no recovery key until a new one is made.
private struct ResetIdentityView: View {
    let session: Session
    let step: IdentityReset
    let done: () -> Void
    @Environment(\.openURL) private var openURL
    @State private var password = ""
    @State private var busy = false
    @State private var problem: String?
    @FocusState private var typing: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Space.m) {
            Text(t("Start over with a new identity")).font(.titleMedium)
            if case let .approval(url) = step {
                Text(t("Your server asks you to allow this on its own page. Open it, allow the reset there, and come back."))
                Button(t("Open the server's page")) {
                    if let page = URL(string: url) { openURL(page) }
                }
                .buttonStyle(.borderedPrimary)
                confirm(withPassword: false)
            } else {
                Text(t("Your server asks for your password to allow this."))
                Field(t("Password"), text: $password, id: "reset-password", kind: .password, focus: $typing)
                    .focusedAtOnce($typing)
                confirm(withPassword: true)
            }
            if let problem { ErrorText(problem, id: "reset-problem") }
        }
        .padding(Space.l)
        .background(RoundedRectangle(cornerRadius: Radius.m).fill(Palette.others))
        .disabled(busy)
    }

    /// The way out first, the answer last at the line's end, as an alert has them.
    private func confirm(withPassword: Bool) -> some View {
        Answers {
            Button(t("Cancel"), action: cancel)
                .buttonStyle(.borderless)
            Button(busy ? (withPassword ? t("Checking…") : t("Waiting for your approval…"))
                   : (withPassword ? t("Continue") : t("I have allowed it"))) {
                let given = withPassword ? PasswordOffer.taken($password) : nil
                run {
                    do {
                        try await session.client.confirmIdentityReset(password: given?.typed)
                    } catch {
                        given?.back()
                        throw error
                    }
                    done()
                }
            }
            .buttonStyle(.filledPrimary)
            .disabled(withPassword && password.isEmpty)
            .accessibilityIdentifier("reset-confirm")
        }
    }

    /// Given up: what waits is let go of, and sync goes on.
    private func cancel() {
        let client = session.client
        Task { await client.cancelIdentityReset() }
        done()
    }

    private func run(_ action: @escaping @MainActor () async throws -> Void) {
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

/// A recovery key that was just made: shown once, to be kept somewhere safe.
private struct NewKeyView: View {
    let key: String
    let saved: () -> Void
    @State private var copied = false

    var body: some View {
        Text(t("This is your recovery key. Keep it somewhere safe, such as a password manager: it is shown only this once, and anyone who has it can read your messages."))
        Secret(text: key).accessibilityIdentifier("recovery-key")
        Button(copied ? t("Copied") : t("Copy")) {
            UIPasteboard.general.string = key
            copied = true
        }
        Button(t("I have saved it"), action: saved).buttonStyle(.filledPrimary)
    }
}

/// Something to read off exactly: in letters of one width, on a ground of its own.
private struct Secret: View {
    let text: String
    var body: some View {
        Text(text)
            .font(.bodyLarge.monospaced())
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Space.m)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Palette.others))
    }
}

/// The steps of verifying another device of the same account, or a person: by a code that one
/// shows and the other scans, or by comparing emoji.
struct ComparisonView: View {
    let session: Session
    let verified: Bool
    let attempt: (@escaping @MainActor () async throws -> Void) -> Void

    private var client: Client { session.client }
    private var party: Party? { session.party }

    var body: some View {
        switch session.verification {
        case let .requested(_, _, _, deviceId, deviceName):
            Text(requested(deviceId: deviceId, deviceName: deviceName))
            // The way out first, the answer last at the line's end, as in an alert.
            Answers {
                Button(party != nil ? t("Not now") : t("That is not me")) {
                    attempt { await client.endVerification() }
                }
                .buttonStyle(.borderless)
                Button(t("Accept")) { attempt { try await client.acceptVerification() } }
                    .buttonStyle(.filledPrimary)
                    .accessibilityIdentifier("verification-accept")
            }
        case .waiting:
            if let party {
                Text(t("Waiting for {name} to accept. The request shows in their Matrix app, in the conversation with you.", ["name": party.name]))
            } else if verified {
                Text(t("Accept the request on the device you are verifying. It shows there within moments."))
            } else {
                Text(t("Open Smaltino, Element or another Matrix app on a device where you are signed in and verified, and accept the request that appears there."))
                    .accessibilityIdentifier("verification-waiting")
                Quiet(t("Nothing appearing there?"))
                Button(t("Ask again")) { attempt { try await client.requestVerification() } }
            }
            cancel
        case let .choosing(code, canScan):
            ChoiceView(client: client, code: code, canScan: canScan, party: party, attempt: attempt)
            cancel
        case .weScanned:
            Text(t("It worked.")).font(.titleLarge).accessibilityIdentifier("verification-scanned")
            Text(party.map { t("{name} can now confirm that on their device.", ["name": $0.name]) }
                 ?? t("Now confirm that on your other device."))
            cancel
        case .theyScanned:
            Text(party.map { t("The code was scanned. Does {name}'s device say that it worked?", ["name": $0.name]) }
                 ?? t("The code was scanned. Does your other device say that it worked?"))
                .accessibilityIdentifier("verification-question")
            Answers {
                Button(t("No")) { attempt { try await client.denyCodeScanned() } }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("verification-no")
                Button(t("Yes")) { attempt { try await client.confirmCodeScanned() } }
                    .buttonStyle(.filledPrimary)
                    .accessibilityIdentifier("verification-yes")
            }
        case .finishing:
            LoadingInline(words: party.map { t("Waiting for {name}'s device…", ["name": $0.name]) } ?? t("Waiting for your other device…"), inset: false)
            cancel
        case .starting:
            // (The other side may have to begin: Element X asks for that once more after accepting.)
            LoadingInline(words: party.map { t("Waiting for {name}. Their app may ask them to start comparing first.", ["name": $0.name]) }
                          ?? t("Waiting for your other device. It may ask you to start comparing first."), inset: false)
            cancel
        case let .comparing(emoji, numbers):
            Text(party.map { t("Do you and {name} see these, in the same order? Compare over a call, or in person.", ["name": $0.name]) }
                 ?? t("Do both devices show these, in the same order?"))
                .accessibilityIdentifier("verification-compare")
            if emoji.isEmpty {
                Secret(text: numbers.map(String.init).joined(separator: " · "))
            } else {
                EmojiLines {
                    ForEach(Array(emoji.enumerated()), id: \.offset) { _, one in
                        VStack(spacing: Space.xs) {
                            Text(one.symbol).font(.emoji(drawnAt: 44))
                            Text(one.description).font(.bodySmall).multilineTextAlignment(.center)
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("emoji")
                    }
                }
            }
            // (That they do not match is an answer, not danger: plain, before the main one.)
            Answers {
                Button(t("They do not match")) { attempt { try await client.rejectVerification() } }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("verification-no-match")
                Button(t("They match")) { attempt { try await client.confirmVerification() } }
                    .buttonStyle(.filledPrimary)
                    .accessibilityIdentifier("verification-match")
            }
        case .confirmed:
            Text(party.map { t("Waiting for {name} to confirm on their side…", ["name": $0.name]) }
                 ?? t("Waiting for you to confirm on the other device…"))
            cancel
        case .done:
            Text(party.map { t("Done: you and {name} have verified each other.", ["name": $0.name]) }
                 ?? t("Done: the two devices have verified each other."))
                .accessibilityIdentifier("verification-done")
            Button(t("Continue")) { attempt { await client.endVerification() } }
                .buttonStyle(.filledPrimary)
                .accessibilityIdentifier("verification-continue")
        case let .cancelled(reason, byUs):
            let calledOff = byUs ? t("The verification was called off here.")
                : party.map { t("The verification was called off by {name}.", ["name": $0.name]) }
                ?? t("The verification was called off on the other device.")
            Text(reason.isEmpty ? calledOff : "\(calledOff) \(reason).")
            Button(t("Close")) { attempt { await client.endVerification() } }
                .buttonStyle(.filledPrimary)
        case .idle:
            EmptyView()
        }
    }

    private var cancel: some View {
        Button(t("Cancel")) { attempt { await client.endVerification() } }
    }

    private func requested(deviceId: String, deviceName: String?) -> String {
        if let party {
            return t("{name} asks to verify with you, from their device {device}. Accept if you expect this from them.",
                     ["name": party.name, "device": deviceName ?? deviceId])
        }
        if verified {
            return t("A device signed in to your account asks to be verified: {device} ({id}). Accept only if that is you, signing in somewhere just now.",
                     ["device": deviceName ?? "unnamed", "id": deviceId])
        }
        return t("A verified device of your account offers to verify this one: {device} ({id}). Accept if you asked for that there just now.",
                 ["device": deviceName ?? "unnamed", "id": deviceId])
    }
}

/// The seven emoji to compare: four and three under them, in the middle, each a quarter of the
/// line; fewer to a line where the name of one is wider than that, on a narrow screen or in
/// large text.
private struct EmojiLines: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions(by: CGSize(width: 4 * widest(subviews), height: 0)).width
        let lines = lines(subviews, within: width)
        return CGSize(width: width, height: lines.map { height($0) }.reduce(0, +) + Space.m * CGFloat(max(lines.count - 1, 0)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let lines = lines(subviews, within: bounds.width)
        let share = bounds.width / CGFloat(lines.first?.count ?? 1)
        var y = bounds.minY
        for line in lines {
            var x = bounds.midX - share * CGFloat(line.count - 1) / 2
            for one in line {
                one.place(at: CGPoint(x: x, y: y), anchor: .top, proposal: .unspecified)
                x += share
            }
            y += height(line) + Space.m
        }
    }

    private func widest(_ subviews: Subviews) -> CGFloat { subviews.map { $0.sizeThatFits(.unspecified).width }.max() ?? 0 }
    private func height(_ line: Subviews) -> CGFloat { line.map { $0.sizeThatFits(.unspecified).height }.max() ?? 0 }

    private func lines(_ subviews: Subviews, within width: CGFloat) -> [Subviews] {
        let each = max(1, Int(min(4, width / max(1, widest(subviews)))))
        return stride(from: 0, to: subviews.count, by: each).map { subviews[$0..<min($0 + each, subviews.count)] }
    }
}

/// The choice between a code and the emoji: the code to show, where the other device can scan
/// one; the camera, where it shows one; and the emoji a step away.
private struct ChoiceView: View {
    let client: Client
    let code: Data?
    let canScan: Bool
    let party: Party?
    let attempt: (@escaping @MainActor () async throws -> Void) -> Void

    @State private var scanning = false
    /// What the scanner says, once a code that has nothing to do with this was scanned.
    @State private var words: String?

    var body: some View {
        Text(asked).accessibilityIdentifier("verification-choice")
        if let code {
            QrCodeView(code: code, label: t("QR code to verify with")).frame(maxWidth: .infinity)
        }
        if canScan {
            Button(t("Scan a code")) { scan() }
                .buttonStyle(.filledPrimary)
                .accessibilityIdentifier("verification-scan")
                .sheet(isPresented: $scanning) { QrScanner(words: words) { scanned($0) } }
        }
        if party != nil { Quiet(t("Not in the same place? Compare emoji over a call.")) }
        Button(t("Compare emoji instead")) { attempt { try await client.compareEmojiInstead() } }
            .buttonStyle(.borderedPrimary)
            .accessibilityIdentifier("verification-emoji")
    }

    /// With the camera; or, for the tests, the picture handed in.
    private func scan() {
        guard let picture = QrStandIn.picture else {
            words = nil
            scanning = true
            return
        }
        attempt { _ = try await client.scanVerificationCode(code: QrStandIn.read(picture)) }
    }

    private func scanned(_ bytes: Data) {
        attempt {
            guard try await !client.scanVerificationCode(code: bytes) else { return }
            // (None of this after all: the camera goes on.)
            words = t("That is not a code to verify with. Scan the one the other device shows")
            scanning = true
        }
    }

    /// What to do with the code on screen, and with the other side's where there is one to scan.
    private var asked: String {
        if let party {
            let who = ["name": party.name]
            if code != nil, canScan { return t("Have {name} scan this code, or scan the one on their device.", who) }
            return code != nil ? t("Have {name} scan this code with their device.", who) : t("Scan the code on {name}'s device.", who)
        }
        if code != nil, canScan { return t("Scan this code with your other device, or scan the one it shows.") }
        return code != nil ? t("Scan this code with your other device.") : t("Scan the code your other device shows.")
    }
}
