package net.oele.smaltino

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.net.URLEncoder
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The emoji are called by their names in the app's language, as Unicode's CLDR has them
 * (Emoji.kt, `Emojis.names`): in the picker, what TalkBack reads of each, where a search finds
 * them by those names, by the words they are known by, and by their English names and words
 * as well; and in who reacted, where an emoji in a skin tone is called by its tone too. In the
 * language the app was started in: English, and Dutch and Spanish with
 * `-e smaltinoLanguage nl` or `es` (scripts/test-android.sh with SMALTINO_ANDROID_LANGUAGE).
 * English stays as it was, its search with English words: Dutch ones find nothing there. As
 * the web's chat.spec.ts and iOS's EmojiWordsTests have it.
 */
@RunWith(AndroidJUnit4::class)
class EmojiWordsTest : AppTest() {
    /** What is expected in one language. */
    private class Words(
        val grinning: String,
        val thumbsUp: String,
        /** Words that find the thumbs up: its name, a word it is known by, its English name and word. */
        val finding: List<String>,
        val toned: String,
        /** Words of another language, which find nothing here. */
        val foreign: String?,
    )

    private val expected = mapOf(
        "en" to Words("grinning face", "thumbs up", listOf("thumbs", "good"), "thumbs up: medium skin tone", "duim"),
        // ("senal", without its tilde, finds "señal".)
        "nl" to Words("grijnzend gezicht", "duim omhoog", listOf("duim", "leuk", "thumbs", "good"), "duim omhoog: getinte huidskleur", null),
        "es" to Words("cara sonriendo", "pulgar hacia arriba", listOf("pulgar", "senal", "thumbs", "good"), "pulgar hacia arriba: tono de piel medio", null),
    )

    @Test
    fun emojiAreNamedAndFoundInTheAppsLanguageAndByTheirEnglishNamesToo() {
        val language = InstrumentationRegistry.getArguments().getString("smaltinoLanguage") ?: "en"
        val words = expected.getValue(language)
        val ria = register("ria$run", "ria-secret-1")
        register("sol$run", "sol-secret-1")
        val riaToken = token("ria$run", "ria-secret-1")
        val sol = token("sol$run", "sol-secret-1")
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Glazuur").put("preset", "private_chat").put("invite", JSONArray().put(ria)),
                sol,
            ),
        ).getString("room_id")
        send("POST", "/_matrix/client/v3/rooms/${path(room)}/join", JSONObject(), riaToken)
        val said = JSONObject(
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/seladon-$run",
                JSONObject().put("msgtype", "m.text").put("body", "het seladon is mooi geworden"),
                sol,
            ),
        ).getString("event_id")
        // Sol's reaction in a skin tone, from another app.
        send(
            "PUT",
            "/_matrix/client/v3/rooms/${path(room)}/send/m.reaction/toned-$run",
            JSONObject().put("m.relates_to", JSONObject().put("rel_type", "m.annotation").put("event_id", said).put("key", "👍🏽")),
            sol,
        )
        signIn("ria$run", "ria-secret-1")
        waitFor("the room in the list", hasText("Glazuur"))
        app.onNodeWithText("Glazuur").performClick()
        waitFor("the message", hasText("het seladon is mooi geworden"))

        // Each emoji by its name in the app's language: what TalkBack reads.
        app.onNode(hasText("het seladon is mooi geworden")).performTouchInput { longClick() }
        waitFor("what can be done with it", hasContentDescription(t("More reactions")))
        app.onNode(hasContentDescription(t("More reactions"))).performClick()
        waitFor("the picker with its emoji, by name", hasContentDescription(words.grinning))
        if (language != "en") {
            assertTrue("no English names", app.onAllNodes(hasContentDescription("grinning face")).fetchSemanticsNodes().isEmpty())
        }
        shot("emoji-words-picker-$language")
        // Found by its name, by a word it is known by, and by its English name and word.
        for (sought in words.finding) {
            app.onNodeWithTag("emoji-search").performTextReplacement(sought)
            waitFor("the thumbs up, found by \"$sought\"", hasContentDescription(words.thumbsUp))
        }
        shot("emoji-words-found-$language")
        // Words of another language find nothing.
        words.foreign?.let { foreign ->
            app.onNodeWithTag("emoji-search").performTextReplacement(foreign)
            waitFor("nothing found by \"$foreign\"", hasText(t("No emoji by that name.")))
        }
        app.onNodeWithTag("emoji-search").performTextReplacement(words.finding.first())
        waitFor("the thumbs up", hasContentDescription(words.thumbsUp))
        app.onNode(hasContentDescription(words.thumbsUp)).performClick()
        keyboardSettled() // it was up for the search in the picker
        waitFor("the thumbs up under the message", hasText("👍 1"))

        // Who reacted: by the reactions' names in the app's language, the one in a skin tone
        // with its tone.
        app.onNode(hasText("👍 1")).performTouchInput { longClick() }
        waitFor("who reacted", hasTestTag("reacted"))
        waitFor("Ria's, by its name", hasTestTag("reacted") and hasText(words.thumbsUp))
        waitFor("Sol's, in its skin tone", hasTestTag("reacted") and hasText(words.toned))
        if (language != "en") {
            assertTrue("no English names", app.onAllNodes(hasText("thumbs up", substring = true)).fetchSemanticsNodes().isEmpty())
        }
        shot("emoji-words-reactions-$language")
        back()
    }

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** An access token for `name`, from a sign-in over the API: another device of theirs. */
    private fun token(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")
}
