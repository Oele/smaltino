package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.ShowMedia
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The choice of when pictures show, offered where nobody chose it (ui/MediaOffer.kt), as the
 * web's and iOS's tests have it: a card by the latest picture that waits (in a public room,
 * where others' pictures wait as an account comes), in the conversation and among the room's
 * files; "More choices" opens the setting; "Always show" shows what waits and "Keep as is"
 * keeps it waiting, each kept with the account under both names of the config, after which
 * no device of the account offers it again; and a choice another client made counts too.
 */
@RunWith(AndroidJUnit4::class)
class MediaOfferTest : AppTest() {
    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** `act` with a sign-in of `name`'s over the API, as another client of theirs: signed out again after. */
    private fun <T> asAnotherClient(name: String, password: String, act: (String) -> T): T {
        val token = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password").put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                    .put("password", password),
            ),
        ).getString("access_token")
        try {
            return act(token)
        } finally {
            send("POST", "/_matrix/client/v3/logout", JSONObject(), token)
        }
    }

    /** What the account keeps under `type`, as another device of its own reads it. */
    private fun accountData(userId: String, token: String, type: String): JSONObject =
        JSONObject(send("GET", "/_matrix/client/v3/user/${path(userId)}/account_data/$type", JSONObject(), token))

    /**
     * Waits until the account keeps `media_previews: choice` under both names of the config, as
     * another device of its own reads them. The core writes the stable name first and the
     * proposal's a moment later, so a read right after the first may not see the second yet.
     */
    private fun waitUntilKept(userId: String, token: String, choice: String) {
        waitUntil("kept as $choice under both names") {
            listOf("m.media_preview_config", "io.element.msc4278.media_preview_config").all { type ->
                runCatching { accountData(userId, token, type).optString("media_previews") }.getOrNull() == choice
            }
        }
    }

    /** Has the account keep `content` under `type`, as another client of its own would. */
    private fun setAccountData(userId: String, token: String, type: String, content: JSONObject) {
        send("PUT", "/_matrix/client/v3/user/${path(userId)}/account_data/$type", content, token)
    }

    /** A small picture: a square of cobalt blue. */
    private fun cobalt(): ByteArray {
        val bitmap = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(0, 71, 171)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /**
     * A public room `name` of a new account's, joined by each of `readers` (name and password),
     * with a picture of that account's in it for each of `pictures`.
     */
    private fun publicRoomWithPictures(name: String, readers: List<Pair<String, String>>, pictures: List<String>) {
        val sender = "bea$name$run".lowercase().filter { it.isLetterOrDigit() }
        register(sender, "$sender-secret-1")
        val bea = peer(sender, "$sender-secret-1")
        val token = JSONObject(bea.session()).getString("access_token")
        val room = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", name).put("preset", "public_chat").put("visibility", "public")
                    .put("room_alias_name", "${sender}room"),
                token,
            ),
        ).getString("room_id")
        for ((reader, password) in readers) {
            asAnotherClient(reader, password) { send("POST", "/_matrix/client/v3/join/${path(room)}", JSONObject(), it) }
        }
        val bytes = cobalt()
        for ((at, picture) in pictures.withIndex()) {
            val url = runBlocking { bea.uploadForPack("picture", bytes).url }
            send(
                "PUT",
                "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/picture-$at-$run",
                JSONObject().put("msgtype", "m.image").put("body", picture).put("url", url)
                    .put("info", JSONObject().put("mimetype", "image/png").put("size", bytes.size).put("w", 64).put("h", 48)),
                token,
            )
        }
    }

    private fun count(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().size

    /** Opens `room` from the list; after a new start, the app may have opened it again itself. */
    private fun open(room: String) {
        // (Open again after a new start, its name stands over the conversation a moment before the
        // box is there: a touch on that leads to the room's info.)
        val open = hasContentDescription(t("Back to rooms"))
        waitUntil("the room in the list, or open") { count(open) > 0 || count(hasText(room)) > 0 }
        if (count(open) == 0) app.onNodeWithText(room).performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    private val offer = hasTestTag("media-offer")
    private fun waiting(name: String) = hasTestTag("media-hidden") and hasText(name, substring = true)

    @Test
    fun theChoiceOfWhenPicturesShowIsOfferedOnceByTheLatestThatWaits() {
        val ada = register("adao$run", "adao-secret-1")
        val room = "Open kiln $run"
        publicRoomWithPictures(room, listOf("adao$run" to "adao-secret-1"), listOf("first.png", "second.png"))
        signIn("adao$run", "adao-secret-1")
        open(room)
        waitUntil("both pictures waiting") { count(hasTestTag("media-hidden")) == 2 }
        // One card, under the latest that waits; nothing in it is said by itself as it comes.
        waitFor("the offer", offer)
        assertEquals("one offer", 1, count(offer))
        val tile = app.onNode(waiting("second.png")).fetchSemanticsNode().boundsInRoot
        val card = app.onNode(offer).fetchSemanticsNode()
        assertTrue("under the latest that waits: $tile, ${card.boundsInRoot}", card.boundsInRoot.top >= tile.bottom && card.boundsInRoot.top - tile.bottom < 200f)
        assertTrue("its words", card.config.getOrNull(SemanticsProperties.Text).orEmpty().joinToString().contains(t("Pictures and videos from others in public rooms wait until you tap them, for your privacy.")))
        assertTrue("not said as it comes", card.config.getOrNull(SemanticsProperties.LiveRegion) == null)
        for (button in listOf("More choices", "Always show", "Keep as is")) {
            assertEquals(button, 1, count(hasText(t(button)) and hasAnyAncestor(offer)))
        }
        themedShots("media-offer")
        // Among the room's files too, by the latest.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the files in the room's info", hasTestTag("files-row"))
        app.onNodeWithTag("files-row").performClick()
        waitFor("the pictures among the files", hasTestTag("room-file") and hasText("second.png"))
        waitFor("the offer among the files", offer)
        val file = app.onNode(hasTestTag("room-file") and hasText("second.png")).fetchSemanticsNode().boundsInRoot
        assertTrue("under the latest", app.onNode(offer).fetchSemanticsNode().boundsInRoot.top >= file.bottom)
        shot("media-offer-files")
        back()
        waitFor("the room's info", hasTestTag("files-row"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))

        // "More choices": the setting, in sight. Nothing is chosen by looking.
        app.onNode(hasText(t("More choices")) and hasAnyAncestor(offer)).performClick()
        waitFor("the settings", hasTestTag("tab-settings") and isSelected())
        waitFor("the choice", hasTestTag("show-media"))
        waitUntil("the choice, in sight") { runCatching { app.onNodeWithTag("show-media").assertIsDisplayed() }.isSuccess }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("still offered", offer)

        // "Always show": what waited shows, and the card goes.
        app.onNodeWithTag("media-offer-always").performClick()
        waitFor("the latest picture, shown", hasContentDescription(t("Picture: {name}", "name" to "second.png")))
        waitUntil("nothing waits, and no offer") { count(hasTestTag("media-hidden")) == 0 && count(offer) == 0 }
        // Kept with the account under both names, the same (under the stable name first, then
        // the other: the second comes a moment later, so both are waited for).
        asAnotherClient("adao$run", "adao-secret-1") { token -> waitUntilKept(ada, token, "on") }
        // Not offered again: after a restart, nor on another device of the account.
        startAgain()
        open(room)
        waitFor("the latest picture, shown", hasContentDescription(t("Picture: {name}", "name" to "second.png")))
        assertEquals("no offer", 0, count(offer))
        val other = peer("adao$run", "adao-secret-1")
        waitUntil("chosen, on another device, once its sync has brought it") {
            runBlocking { other.pictureRules() }.let { it.mediaChosen && it.media == ShowMedia.ALWAYS }
        }
    }

    @Test
    fun keepingPicturesWaitingIsKeptAndNotOfferedAgain() {
        val cara = register("carao$run", "carao-secret-1")
        val room = "Glaze tests $run"
        publicRoomWithPictures(room, listOf("carao$run" to "carao-secret-1"), listOf("tile.png"))
        signIn("carao$run", "carao-secret-1")
        open(room)
        waitFor("the offer", offer)
        app.onNodeWithTag("media-offer-keep").performClick()
        waitUntil("no offer") { count(offer) == 0 }
        waitFor("the picture, still waiting", waiting("tile.png"))
        asAnotherClient("carao$run", "carao-secret-1") { token -> waitUntilKept(cara, token, "private") }
        startAgain()
        open(room)
        waitFor("the picture, still waiting", waiting("tile.png"))
        assertEquals("no offer", 0, count(offer))
    }

    /**
     * Through "More choices", the default ("In private rooms"), shown chosen, touched again is
     * kept as a choice, and the card goes; once a choice is kept, touching the chosen one again
     * writes nothing (what another client kept beside it stays).
     */
    @Test
    fun theDefaultChosenAgainInTheSettingsIsKept() {
        val fay = register("fayo$run", "fayo-secret-1")
        val room = "Kiln shelf $run"
        publicRoomWithPictures(room, listOf("fayo$run" to "fayo-secret-1"), listOf("shelf.png"))
        signIn("fayo$run", "fayo-secret-1")
        open(room)
        waitFor("the offer", offer)
        app.onNode(hasText(t("More choices")) and hasAnyAncestor(offer)).performClick()
        val privateRooms = hasTestTag("show-media-private_rooms")
        waitFor("the default, shown chosen", privateRooms and isSelected())
        waitUntil("the choice, in sight") { runCatching { app.onNode(privateRooms).assertIsDisplayed() }.isSuccess }
        app.onNode(privateRooms).performClick()
        asAnotherClient("fayo$run", "fayo-secret-1") { token -> waitUntilKept(fay, token, "private") }
        waitFor("still shown chosen", privateRooms and isSelected())
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitUntil("no offer") { count(offer) == 0 }
        waitFor("the picture, still waiting", waiting("shelf.png"))

        // A choice kept: the chosen one touched again writes nothing.
        asAnotherClient("fayo$run", "fayo-secret-1") { token ->
            setAccountData(fay, token, "m.media_preview_config", JSONObject().put("media_previews", "private").put("net.oele.test", "kept"))
        }
        back()
        waitFor("the rooms", hasTestTag("me"))
        app.onNodeWithTag("me").performClick()
        waitFor("the account's tabs", hasTestTag("tab-settings"))
        app.onNodeWithTag("tab-settings").performClick()
        app.onNode(privateRooms).performScrollTo()
        app.onNode(privateRooms).performClick()
        Thread.sleep(2000)
        asAnotherClient("fayo$run", "fayo-secret-1") { token ->
            assertEquals("nothing written", "kept", accountData(fay, token, "m.media_preview_config").optString("net.oele.test"))
        }
    }

    /** Chosen by a newer client, under Matrix 1.20's name, before this one signed in: never offered. */
    @Test
    fun aChoiceMadeElsewhereBeforeIsNeverOffered() {
        val dan = register("dano$run", "dano-secret-1")
        val room = "Slip pours $run"
        publicRoomWithPictures(room, listOf("dano$run" to "dano-secret-1"), listOf("slip.png"))
        asAnotherClient("dano$run", "dano-secret-1") {
            setAccountData(dan, it, "m.media_preview_config", JSONObject().put("media_previews", "private"))
        }
        signIn("dano$run", "dano-secret-1")
        open(room)
        waitFor("the picture, waiting", waiting("slip.png"))
        // (Long enough for the card to have come, had it been coming.)
        Thread.sleep(2000)
        assertEquals("no offer", 0, count(offer))
    }

    /** Chosen by an older client, under the proposal's name, while the card is there: it goes. */
    @Test
    fun aChoiceMadeElsewhereTakesTheOfferAway() {
        val eve = register("eveo$run", "eveo-secret-1")
        val room = "Raku $run"
        publicRoomWithPictures(room, listOf("eveo$run" to "eveo-secret-1"), listOf("raku.png"))
        signIn("eveo$run", "eveo-secret-1")
        open(room)
        waitFor("the offer", offer)
        asAnotherClient("eveo$run", "eveo-secret-1") {
            setAccountData(eve, it, "io.element.msc4278.media_preview_config", JSONObject().put("media_previews", "off"))
        }
        waitUntil("no offer") { count(offer) == 0 }
        waitFor("the picture, still waiting", waiting("raku.png"))
    }
}
