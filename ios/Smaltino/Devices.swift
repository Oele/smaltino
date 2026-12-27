import SwiftUI

final class DevicesHeard: DevicesListener, @unchecked Sendable {
    private let heard: @Sendable ([Device]) -> Void
    init(_ heard: @escaping @Sendable ([Device]) -> Void) { self.heard = heard }
    func onUpdate(devices: [Device]) { heard(devices) }
}

/// The account's devices, this one first, kept up to date for as long as someone listens.
/// The core reads the list again every half minute while someone does: only while the page
/// is on screen, then.
@Observable @MainActor
final class DeviceList {
    private(set) var devices: [Device]?
    @ObservationIgnored private var heard: Subscription?

    func open(_ session: Session) {
        guard heard == nil else { return }
        heard = session.client.subscribeDevices(listener: DevicesHeard { [weak self] devices in
            onMain { self?.devices = devices }
        })
    }

    func close() {
        heard?.cancel()
        heard = nil
    }
}

/// The account's sign-ins, in three groups: this one, those the account vouches for (green),
/// and the others (red); verifying a new one, and signing out the ones chosen, all at once.
/// As on Android (ui/Account.kt, `Devices`): each group under a header that counts it
/// ("Verified (1)"), "Select all" a row over the rows of those not verified, and each device a
/// row (`ListRow`) with its box, its trust as a mark under its name, and "Verify" at its end.
/// Where the account's identity was replaced on another device, what to do if that was not the
/// user stands over them (ReplacedView.swift), and that device before the others.
struct DevicesView: View {
    let session: Session
    /// Leads to starting over with a new identity, on the security page: the last of what to do there.
    let startOver: () -> Void

    @State private var list = DeviceList()
    /// The other devices chosen to be signed out together.
    @State private var chosen: Set<String> = []
    /// Whether the password is being asked for, to sign the chosen ones out.
    @State private var asking = false
    @State private var problem: String?
    @Environment(\.dynamicTypeSize) private var typeSize

    /// A device that is itself vouched for can vouch for a new one.
    private var mayVerify: Bool { session.security?.device == .verified }

    var body: some View {
        let devices = list.devices
        let others = (devices ?? []).filter { !$0.isCurrent }
        let replaced = session.security?.replaced
        let suspect = others.first { $0.id == replaced?.deviceId }
        let rest = others.filter { $0.id != suspect?.id }
        let unverified = rest.filter { $0.trust != .verified }
        // (One that went meanwhile, signed out elsewhere, is no longer among the chosen.)
        let picked = others.filter { chosen.contains($0.id) }.map(\.id)
        List {
            Group {
                if let problem {
                    ErrorText(problem, id: "devices-problem")
                }
                // Letting a new device in by a QR code (QrSignIn.swift). (Not while the account's identity is in question.)
                if replaced == nil { LinkDeviceRow(session: session) }
                if let devices {
                    if let replaced { NotMe(session: session, replaced: replaced, listed: suspect != nil, startOver: startOver) }
                    group("suspect", t("Where it was probably done"), suspect.map { [$0] } ?? [], counted: false)
                    group("current", t("This device"), devices.filter(\.isCurrent), counted: false)
                    group("verified", t("Verified"), rest.filter { $0.trust == .verified })
                    // All of them at once: the way to be rid of every sign-in nothing vouches for.
                    group("unverified", t("Not verified"), unverified, all: unverified.allSatisfy { chosen.contains($0.id) })
                    if others.isEmpty { EmptyState(text: t("No other devices are signed in.")).stateRow() }
                } else {
                    // While they come: rows in the shape of the devices'.
                    LoadingRows(shape: .twoLine, words: t("Loading devices…")).stateRow()
                }
            }
            .raised()
        }
        .surfaces()
        .navigationTitle(t("Devices"))
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .bottom) {
            if !picked.isEmpty {
                chosenBar(picked.count)
                    .padding(Space.m)
                    .background(.bar)
                    // (A thing of its own to VoiceOver: the page's identifier, AccountView, took
                    // the place of those of what stands in this bar.)
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("devices-chosen")
            }
        }
        .sheet(isPresented: $asking) {
            SignOutDevices(session: session, ids: picked, title: signOutWords(picked.count), cancel: { asking = false }) {
                asking = false
                chosen = []
            }
        }
        .onAppear { list.open(session) }
        .onDisappear { list.close() }
    }

    /// How many are chosen, and the way to sign them out at the bar's end. At an accessibility
    /// size of text (LargeText.swift), where the two do not fit beside each other, the way
    /// under how many, where it begins: beside it, both broke their words. The same two views
    /// at every size, in one layout or the other (`BesideOrUnder`, an HStack's below those
    /// sizes), at least twice `Space.s` apart beside each other, as with a spacer between them.
    private func chosenBar(_ count: Int) -> some View {
        let said = Text(count == 1 ? t("1 device selected") : t("{n} devices selected", ["n": count]))
            .accessibilityIdentifier("devices-selected")
        // (Red words, never a red ground: Buttons.swift. Asked once more, with the password,
        // on a sheet whose answer is a red row.)
        let signOut = Button(role: .destructive) { asking = true } label: { DangerWords(signOutWords(count)) }
            .buttonStyle(.borderless)
            .accessibilityIdentifier("sign out chosen")
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(BesideOrUnder(gap: Space.s * 2, under: Space.s))
            : AnyLayout(HStackLayout(spacing: Space.s * 2))
        return layout {
            said.frame(maxWidth: .infinity, alignment: .leading)
            signOut
        }
    }

    private func signOutWords(_ count: Int) -> String {
        count == 1 ? t("Sign out 1 device") : t("Sign out {n} devices", ["n": count])
    }

    /// A group of devices under its name; `all` is whether all of them are chosen, where
    /// they can be chosen all at once.
    @ViewBuilder
    private func group(_ id: String, _ title: String, _ devices: [Device], counted: Bool = true, all: Bool? = nil) -> some View {
        if !devices.isEmpty {
            Section {
                if let all {
                    ListRow(t("Select all"), leading: .check(all), density: .oneLine, highlight: .card) {
                        choose(devices.map(\.id), !all)
                    }
                    .accessibilityIdentifier("select all")
                }
                ForEach(devices, id: \.id) { device in
                    DeviceRow(session: session, device: device, mayVerify: mayVerify,
                              chosen: device.isCurrent ? nil : chosen.contains(device.id)) { on in
                        choose([device.id], on)
                    } failed: { problem = $0 }
                }
            } header: {
                SectionHeader(title, count: counted ? devices.count : nil, tone: .primary, inCards: true)
                    .accessibilityIdentifier("devices \(id)")
            }
        }
    }

    private func choose(_ ids: [String], _ on: Bool) {
        if on { chosen.formUnion(ids) } else { chosen.subtract(ids) }
    }
}

/// One of the account's sign-ins: whether the account vouches for it (green) or not (red), and
/// verifying it. `chosen` is whether it is chosen to be signed out; none for this device.
private struct DeviceRow: View {
    let session: Session
    let device: Device
    let mayVerify: Bool
    let chosen: Bool?
    let choose: (Bool) -> Void
    let failed: (String?) -> Void

    var body: some View {
        let vouched = device.trust == .verified
        let trust = switch device.trust {
        case .verified: t("Verified")
        case .unverified: t("Not verified")
        case .unknown: t("No encryption")
        }
        let seen = device.lastSeen.map {
            " · " + t("last seen") + " " + date($0).formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(Locale(identifier: Language.current)))
        }
        // The comparing of emoji that follows is on the security screen, which the
        // settings open when it begins.
        let verify = Button(t("Verify")) {
            failed(nil)
            Task {
                do {
                    try await session.client.requestVerificationOf(deviceId: device.id)
                } catch {
                    failed(said(error))
                }
            }
        }
        // (Outlined: what matters beside the row's own words, as on Android and the web.)
        .buttonStyle(.borderedPrimary)
        .accessibilityIdentifier("verify \(device.id)")
        let verifiable = !device.isCurrent && mayVerify && device.trust == .unverified
        // (This device has no box: it is not signed out from here.)
        let box: Leading = chosen.map { Leading.check($0) } ?? .none
        let touched: (() -> Void)? = chosen.map { on in { choose(!on) } }
        ListRow(device.name ?? t("Unnamed device"), supporting: device.id + (seen ?? ""), supportingLines: 2,
                leading: box, trailing: verifiable ? .control(AnyView(verify)) : .none, highlight: .card,
                mark: RowMark(symbol: vouched ? "checkmark.shield.fill" : "exclamationmark.shield.fill", words: trust,
                              colour: vouched ? Palette.good : Theme.error),
                action: touched)
            .accessibilityIdentifier("device \(device.id)")
    }
}

/// Signs the chosen devices out, all at once. The server wants the account's password for it.
private struct SignOutDevices: View {
    let session: Session
    let ids: [String]
    let title: String
    let cancel: () -> Void
    let done: () -> Void
    @State private var password = ""
    @State private var busy = false
    @State private var problem: String?
    @FocusState private var typing: Bool

    var body: some View {
        Asked(title: title, cancel: cancel) {
            // (A field of a form, with the eye that shows what was typed: Fields.swift.)
            Field(ids.count == 1 ? t("Your password, to sign this device out") : t("Your password, to sign these devices out"),
                  text: $password, prompt: t("Password"), id: "sign-out password", kind: .password, row: true, focus: $typing)
            if let problem { ErrorText(problem, id: "sign-out problem") }
            Button(role: .destructive) {
                busy = true
                problem = nil
                let password = PasswordOffer.taken($password)
                Task {
                    do {
                        try await session.client.signOutDevices(deviceIds: ids, password: password.typed)
                        done()
                    } catch {
                        problem = said(error)
                        busy = false
                        password.back()
                    }
                }
            } label: {
                DangerWords(busy ? t("Signing out…") : t("Sign out"))
            }
            .disabled(busy || password.isEmpty)
            .accessibilityIdentifier("sign out confirm")
        }
        .presentationDetents([.medium])
        .onAppear { typing = true }
    }
}
