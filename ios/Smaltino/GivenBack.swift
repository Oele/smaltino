import Foundation

/// What was sent from the box of a conversation and could not go: the conversation could not
/// be opened after all, or the core did not take it. Its box takes it back (`RoomView`,
/// `takeBack`), so that nothing written or chosen is lost: at once where the conversation is
/// on screen, else when it is next opened in this run of the app.
@Observable @MainActor
final class GivenBack {
    static let shared = GivenBack()

    struct Unsent {
        /// What it was: a new message, an answer, or the new words of one.
        var draft = Draft.new
        var text = ""
        var mentions: [Mention] = []
        var files: [Picked] = []
        var stickers: [PackImage] = []
    }

    /// By conversation, in the order in which it was sent.
    private var waiting: [String: [Unsent]] = [:]

    private func key(_ place: String, _ userId: String) -> String { "\(userId) \(place)" }

    /// How many ever came back to a conversation: for the box to hear of each. (Not how many
    /// wait: where a second came back right after the first was taken, that went from one to
    /// none to one before the view looked, which saw no change and left the second out.)
    private var given: [String: Int] = [:]

    func give(_ one: Unsent, to place: String, for userId: String) {
        waiting[key(place, userId), default: []].append(one)
        given[key(place, userId), default: 0] += 1
    }

    func given(to place: String, for userId: String) -> Int { given[key(place, userId)] ?? 0 }

    func take(from place: String, for userId: String) -> [Unsent] {
        guard waiting[key(place, userId)] != nil else { return [] }
        return waiting.removeValue(forKey: key(place, userId)) ?? []
    }

    /// Keeps the new words of a message, taken a moment ago, until the box is free for them:
    /// something else is answered or corrected in it. (Nothing new came: `given` stays.)
    func keep(_ one: Unsent, for place: String, of userId: String) {
        waiting[key(place, userId), default: []].append(one)
    }

    /// Forgets all of it: nobody is signed in any more.
    func forget() { waiting = [:] }
}
