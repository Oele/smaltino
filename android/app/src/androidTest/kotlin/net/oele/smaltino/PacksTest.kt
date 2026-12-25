package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Packs of emoji and stickers that come from somewhere else than the room itself: from the
 * space it belongs to (ui/RoomPacks.kt). As the web's packs.spec.ts and iOS's PacksTests. (A room's own packs, and those behind a link, are FilesTest's.)
 */
@RunWith(AndroidJUnit4::class)
class PacksTest : AppTest() {
    private val mine get() = (account.stage.value as Stage.SignedIn).client
    private fun tokenOf(client: Client) = JSONObject(client.session()).getString("access_token")
    private fun gone(matcher: SemanticsMatcher) = app.onAllNodes(matcher).fetchSemanticsNodes().isEmpty()

    private fun picture(colour: Int): ByteArray = ByteArrayOutputStream().also {
        Bitmap.createBitmap(32, 32, Bitmap.Config.ARGB_8888).apply { eraseColor(colour) }.compress(Bitmap.CompressFormat.PNG, 100, it)
    }.toByteArray()

    private fun packOf(name: String, picture: String, url: String) = JSONObject()
        .put("pack", JSONObject().put("display_name", name))
        .put("images", JSONObject().put(picture, JSONObject().put("url", url)))

    private fun put(room: String, type: String, key: String, content: JSONObject, by: Client) {
        send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/$type/$key", content, tokenOf(by))
    }

    /** Signs in and opens [room], which that account is made to have by [make]. */
    private fun openPicker(user: String, room: String, tab: String, make: () -> Unit) {
        register(user, "packs-secret-1")
        signIn(user, "packs-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        make()
        waitFor("the room in the list", hasText(room))
        app.onNode(hasText(room)).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag(tab))
        app.onNodeWithTag(tab).performClick()
    }

    /**
     * The packs of a space are offered in the room that belongs to it, saying where they come
     * from; and seen, by who may not change them, from the space's page.
     */
    @Test
    fun thePacksOfASpaceAreOfferedInItsRooms() {
        register("kit$run", "kit-secret-1")
        val kit = peer("kit$run", "kit-secret-1")
        val me = "@packspace$run:${kit.userId().substringAfter(':')}"
        val url = runBlocking { kit.uploadForPack("image/png", picture(Color.rgb(184, 92, 56))) }
        openPicker("packspace$run", "Shelf", "tab-Emoji") {
            val (kiln, shelf) = runBlocking {
                val kiln = kit.createSpace("Kiln", listOf(me))
                kiln to kit.createRoom("Shelf", listOf(me), false, kiln)
            }
            put(kiln, "m.room.image_pack", "glazes", packOf("Glazes", "celadon", url), kit)
            runBlocking {
                mine.joinRoom(kiln)
                mine.joinRoom(shelf)
            }
        }
        val from = hasTestTag("pack-origin") and hasText(t("From the space {name}", "name" to "Kiln"))
        waitFor("where the pack comes from", from)
        waitFor("its emoji", hasTestTag("own-emoji") and hasContentDescription(":celadon:"))
        shotInEach("packs-of-space")
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("the same among the stickers", from)
        app.onNodeWithTag("pack-everywhere").performScrollTo().performClick()
        // Taken along, it is no longer there because of the space.
        waitUntil("no longer the space's") { gone(from) }
        waitFor("the pack, in every room", hasTestTag("pack-everywhere") and hasText(t("In every room")))

        back()
        waitUntil("the picker gone") { gone(hasTestTag("tab-Stickers")) }
        back()
        val chip = hasText("Kiln") and hasAnyAncestor(hasContentDescription(t("Spaces")))
        waitFor("the space above the list", chip)
        app.onNode(chip).performClick()
        waitFor("the way to it", hasTestTag("space-info"))
        app.onNode(chip).performClick()
        waitFor("its page", hasTestTag("space-title") and hasText("Kiln"))
        app.onNodeWithTag("space-home").performScrollToNode(hasTestTag("space-packs"))
        app.onNodeWithTag("space-packs").performClick()
        waitFor("its pack", hasText(":celadon:"))
        assertTrue("not mine to change", gone(hasTestTag("pack-edit") or hasTestTag("pack-new")))
        shot("space-packs")
    }
}
