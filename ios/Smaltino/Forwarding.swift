import SwiftUI

// Sending messages on to other conversations: one, from what can be done with it, or
// several chosen together ("Select" with one, then a touch chooses others), to as many
// conversations as are ticked (SendTo.swift). As on Android (ui/Choosing.kt) and the web.

/// Whether a message can be forwarded: it has reached the server, says something still,
/// and is a message, not a line about who joined or what was changed.
func forwardable(_ message: Message) -> Bool {
    if case .redacted = message.body { return false }
    return message.actionable && narration(message.body, sender: "") == nil
}

extension View {
    /// A message's row while messages are being chosen (`message` is the one to choose,
    /// nil where nothing is): a round mark before it, filled when it is chosen, and a
    /// touch anywhere on it chooses it or lets it go, and does nothing else.
    func choosable(_ message: Message?, chosen: Bool, toggle: @escaping () -> Void) -> some View {
        padding(.leading, message == nil ? 0 : 32)
            // (What it says is read out from the mark over it, which is all a touch reaches.)
            .accessibilityHidden(message != nil)
            .overlay {
                if let message {
                    Button(action: toggle) {
                        ZStack(alignment: .leading) {
                            Color.clear
                            // (A drawing, not words: kept outside the type roles, as a list row's
                            // check.)
                            Image(systemName: chosen ? "checkmark.circle.fill" : "circle")
                                .font(.system(size: 22))
                                .foregroundStyle(chosen ? Theme.primary : InChat.onSurfaceVariant)
                                .padding(.leading, Space.xxs)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.pressed)
                    .accessibilityLabel(t("Choose: {words}", ["words": preview(message)]))
                    .accessibilityValue(chosen ? t("Chosen") : t("Not chosen"))
                    .accessibilityAddTraits(chosen ? .isSelected : [])
                    .accessibilityIdentifier("choose")
                }
            }
    }
}

/// In the box's place while messages are being chosen: how many are chosen, and the way
/// to forward them, to the rooms chosen among those the user is in (SendTo.swift), or to
/// stop choosing.
struct ChosenBar: View {
    let session: Session
    let work: MessageWork
    @State private var picking = false

    var body: some View {
        let count = work.chosen?.count ?? 0
        // (A banner in the box's place: Cancel, then Forward filled at the end. Banner.swift.)
        Banner(tone: .info, text: count == 1 ? t("1 message chosen") : t("{n} messages chosen", ["n": count]),
               placement: .foot, id: "choosing-bar", wordsId: "chosen-count",
               actions: [BannerAction(title: t("Cancel"), id: "choosing-cancel") { work.chosen = nil },
                         BannerAction(title: t("Forward"), id: "forward-chosen", main: true,
                                      enabled: count > 0 && !work.elsewhere.isEmpty) { picking = true }])
        .transition(.bar(.bottom), taking: Motion.medium)
        .sheet(isPresented: $picking) {
            NavigationStack {
                ChooseRooms(session: session, rooms: work.elsewhere, way: .forward) { rooms, words in
                    picking = false
                    work.forwardChosen(to: rooms, after: words)
                }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Cancel")) { picking = false }.onGlass().accessibilityIdentifier("forward-cancel")
                    }
                }
            }
            .presentationDetents([.medium, .large])
        }
    }
}
