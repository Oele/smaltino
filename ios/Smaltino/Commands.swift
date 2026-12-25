import SwiftUI

// What "/help" shows, and the way from a message's quick reactions to every emoji there is:
// two small things the conversation shows over itself.

/// Every command there is, as "/help" lists them: how each is written, and what it does.
struct CommandList: View {
    let commands: [CommandHelp]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List(commands, id: \.usage) { command in
                VStack(alignment: .leading, spacing: Space.xxs) {
                    Text(command.usage).font(.bodyMedium.monospaced())
                    Text(t(command.does)).font(.bodySmall).foregroundStyle(Theme.onSurfaceVariant)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("command")
                .raised()
            }
            .surfaces()
            .navigationTitle(t("Commands"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                // (The way out of what only shows something, where every sheet has its own.)
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close")) { dismiss() }.onGlass().accessibilityIdentifier("commands-close")
                }
            }
        }
    }
}

/// After the reactions that are one touch away: the way to all the others. What is picked
/// there is the reaction key, plus a shortcode for a picture chosen from a pack.
struct MoreReactions: View {
    let react: (String, String?) -> Void
    @Environment(\.emojiHome) private var home
    @State private var picking = false

    var body: some View {
        // (The way to more reactions: a drawing, not words, kept outside the type roles.)
        Button { picking = true } label: {
            Image(systemName: "ellipsis").font(.title3)
                // (Larger text makes the drawing larger only so far, as the emoji beside it.)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.borderless)
        // (In the sheet of what can be done with a message: the theme's words, as its rows.)
        .foregroundStyle(Theme.onSurface)
        .accessibilityLabel(t("More reactions"))
        .accessibilityIdentifier("react-more")
        .sheet(isPresented: $picking) {
            EmojiPickerSheet(home: home) { key, shortcode in
                picking = false
                react(key, shortcode)
            }
        }
    }
}
