import SwiftUI

// What is said in a call without a sound: an emoji for a moment, and a raised hand, which
// stays up until it is lowered. The core tells all of it as it is now (`CallState.hands` and
// `.emoji`). As Android's (ui/Calls.kt) and the web's (CallBar.tsx).

/// The button for them among the call's own, lit while our hand is `up`, and what it opens.
struct CallReactionsButton: View {
    let up: Bool
    @State private var choosing = false

    var body: some View {
        CallButton(symbol: up ? "hand.raised.fill" : "face.smiling", label: up ? t("Reactions, your hand is up") : t("Reactions"),
                   id: "call-reactions", large: true, lit: up) { choosing = true }
            .popover(isPresented: $choosing) {
                CallReactions(up: up) { choosing = false }
                    .presentationCompactAdaptation(.popover)
                    .presentationBackground(Theme.surfaceContainer)
            }
    }
}

private struct CallReactions: View {
    let up: Bool
    let done: () -> Void

    private var emoji: [(String, String)] {
        [("👍", t("Thumbs up")), ("🎉", t("Party")), ("👏", t("Clapping")),
         ("🥰", t("Love")), ("😄", t("Laugh")), ("👎", t("Thumbs down"))]
    }

    var body: some View {
        VStack(spacing: Space.s) {
            HStack(spacing: 0) {
                ForEach(emoji, id: \.0) { emoji, label in
                    Button {
                        done()
                        Calls.shared.react(emoji)
                    } label: {
                        Text(emoji)
                            .font(.headlineSmall)
                            // (Six beside each other in the width of a narrow device.)
                            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(label)
                    .accessibilityIdentifier("call-react \(emoji)")
                }
            }
            Divider()
            Button {
                done()
                Calls.shared.raiseHand(!up)
            } label: {
                Label(up ? t("Lower hand") : t("Raise hand"), systemImage: up ? "hand.raised.slash" : "hand.raised")
                    .font(.labelLarge)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityIdentifier("call-hand")
        }
        .buttonStyle(.pressed)
        .foregroundStyle(Theme.onSurface)
        .padding(Space.s)
    }
}

/// Who has a hand up, and the emoji shown just now, each with whose it is: over the top of the call.
struct CallGestures: View {
    let state: CallState
    let name: (String) -> String

    private struct Said: Hashable {
        let of: String
        let emoji: String
        let name: String
        let words: String
    }

    private var said: [Said] {
        guard !state.over else { return [] }
        func whose(_ of: String) -> String { state.members.contains { $0.own && $0.memberId == of } ? t("You") : name(of) }
        return state.hands.map { Said(of: $0, emoji: "✋", name: whose($0), words: t("{name} raised a hand", ["name": whose($0)])) }
            + state.emoji.map {
                Said(of: $0.memberId, emoji: $0.emoji, name: whose($0.memberId),
                     words: t("{name} reacted with {emoji}", ["name": whose($0.memberId), "emoji": $0.emoji]))
            }
    }

    var body: some View {
        Flow(spacing: Space.s) {
            ForEach(said, id: \.self) { one in
                HStack(spacing: Space.s) {
                    Text(one.emoji).font(.titleLarge)
                    Text(one.name).font(.titleSmall).lineLimit(1).frame(maxWidth: 200)
                }
                .foregroundStyle(Theme.onSecondaryContainer)
                .padding(.horizontal, Space.m)
                .padding(.vertical, Space.xs)
                .background(Theme.secondaryContainer, in: Capsule())
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(one.words)
                .accessibilityIdentifier("call-gesture")
            }
        }
        .allowsHitTesting(false)
        // Told to who cannot see it, as a live region is on Android and the web.
        .onChange(of: said) { before, now in
            for one in now where !before.contains(one) { UIAccessibility.post(notification: .announcement, argument: one.words) }
        }
    }
}
