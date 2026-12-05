import SwiftUI

// Sending messages on to another conversation: one, from what can be done with it, or
// several chosen together ("Select" with one, then a touch chooses others). As on Android
// (ui/Choosing.kt) and the web.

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
                    .accessibilityLabel(t("Choose: {words}", ["words": preview(message.body)]))
                    .accessibilityValue(chosen ? t("Chosen") : t("Not chosen"))
                    .accessibilityAddTraits(chosen ? .isSelected : [])
                    .accessibilityIdentifier("choose")
                }
            }
    }
}

/// In the box's place while messages are being chosen: how many are chosen, and the way
/// to forward them, to a room picked from those the user is in, or to stop choosing.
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
                ForwardTo(session: session, rooms: work.elsewhere) { room in
                    picking = false
                    work.forwardChosen(to: room)
                }
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("Cancel")) { picking = false }.accessibilityIdentifier("forward-cancel")
                    }
                }
            }
            .presentationDetents([.medium, .large])
        }
    }
}

/// The conversations a message can be sent on to, each by its picture and name: a touch
/// picks one. A page of a navigation stack, which whoever shows it gives a way out.
struct ForwardTo: View {
    let session: Session
    let rooms: [RoomSummary]
    let pick: (RoomSummary) -> Void

    var body: some View {
        // (A name alone in a sheet: a compact row, as on Android and the web.)
        List {
            Group {
                ForEach(rooms) { room in
                    let name = room.name.isEmpty ? t("Unnamed room") : room.name
                    ListRow(name, leading: .picture(session, id: room.id, name: name, mxc: room.avatarUrl), density: .compact) {
                        pick(room)
                    }
                    .accessibilityIdentifier("forward-to \(name)")
                }
                // More rooms than the list has so far: asked for as its end comes in sight.
                if session.hasMore {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .onAppear { session.showMore() }
                        .listRowSeparator(.hidden)
                }
            }
            // (Its rows on the page's own ground where the app draws it: Looks.swift.)
            .flat()
        }
        .listStyle(.plain)
        .listOfRows()
        .surfaces()
        .accessibilityLabel(t("Rooms to forward to"))
        .navigationTitle(t("Forward to"))
        .navigationBarTitleDisplayMode(.inline)
    }
}
