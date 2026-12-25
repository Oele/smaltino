package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URLEncoder
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.ImagePack
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Packs of emoji and stickers that come from somewhere else than the room itself: from the
 * space it belongs to (ui/RoomPacks.kt), and from other services (ui/OutsidePacks.kt), for
 * which this test answers itself: no test asks a real one. As the web's packs.spec.ts and
 * iOS's PacksTests. (A room's own packs, and those behind a link, are FilesTest's.)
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

    /** The packs with pictures that the room itself holds. */
    private fun held(room: String): List<ImagePack> = runBlocking { mine.roomPacks(room).packs }.filter { it.images.isNotEmpty() }

    /** Answers for another service on this device, and keeps what it was asked. */
    private class StandIn(answers: (String) -> Map<String, ByteArray>) : AutoCloseable {
        private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
        val address = "http://127.0.0.1:${socket.localPort}"
        val asked = CopyOnWriteArrayList<String>()
        val headers = CopyOnWriteArrayList<String>()
        private val serving = answers(address).let { all ->
            thread(isDaemon = true) {
                while (!socket.isClosed) {
                    val one = runCatching { socket.accept() }.getOrNull() ?: break
                    thread(isDaemon = true) {
                        runCatching {
                            one.use {
                                val lines = it.getInputStream().bufferedReader()
                                val path = lines.readLine().split(' ')[1]
                                asked += path
                                while (true) headers += lines.readLine()?.takeIf(String::isNotEmpty)?.lowercase() ?: break
                                val body = all[path]
                                val out = it.getOutputStream()
                                out.write("HTTP/1.1 ${if (body == null) "404 Not Found" else "200 OK"}\r\n".toByteArray())
                                out.write("Content-Length: ${body?.size ?: 0}\r\nConnection: close\r\n\r\n".toByteArray())
                                body?.let(out::write)
                            }
                        }
                    }
                }
            }
        }

        /** None of what it was asked says who asks. */
        fun toldNobody() = assertTrue("$headers", headers.none { it.startsWith("cookie") || it.startsWith("authorization") || it.startsWith("referer") })

        override fun close() {
            socket.close()
            serving.join(5_000)
        }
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

    /** The emoji of a Mastodon server: whom it asks is said first, some are chosen, and they go into the room's new pack. */
    @Test
    fun emojiOfAMastodonServerGoIntoThePackOfTheRoom() {
        val server = StandIn { at ->
            fun emoji(name: String, group: String?) = JSONObject().put("shortcode", name).put("url", "$at/$name.png")
                .put("visible_in_picker", true).put("category", group)
            val list = JSONArray().put(emoji("wave", null)).put(emoji("flame", "Clay")).put(emoji("bowl", "Clay")).put(emoji("gone", "Clay"))
            mapOf(
                "/api/v1/custom_emojis" to list.toString().toByteArray(),
                "/wave.png" to picture(Color.BLUE),
                "/flame.png" to picture(Color.RED),
                "/bowl.png" to picture(Color.GREEN),
            )
        }
        server.use {
            var room = ""
            openPicker("toot$run", "Kiln", "tab-Emoji") { room = runBlocking { mine.createRoom("Kiln", emptyList(), false, null) } }
            waitFor("the way to add emoji", hasTestTag("add-emoji"))
            app.onNodeWithTag("add-emoji").performClick()
            waitFor("the ways to", hasTestTag("emoji-from-server"))
            app.onNodeWithTag("emoji-from-server").performScrollTo().performClick()
            waitFor("the field for its name", hasTestTag("emoji-server"))
            app.onNodeWithTag("emoji-server-ask").assertIsNotEnabled()
            app.onNodeWithTag("emoji-server").performTextReplacement(server.address)
            val name = server.address.removePrefix("http://")
            waitFor("whom it asks, and what they see", hasTestTag("emoji-server-note") and hasText("$name ", substring = true))
            shotInEach("emoji-server-asked")
            assertTrue("nothing asked yet: ${server.asked}", server.asked.isEmpty())
            app.onNodeWithTag("emoji-server-ask").performClick()
            fun one(called: String) = hasTestTag("server-emoji") and hasContentDescription(":$called:")
            waitFor("its emoji", one("bowl"))
            waitFor("their group", hasText("Clay"))
            waitFor("a picture", hasTestTag("outside-picture"))
            app.onNode(one("bowl")).performClick()
            app.onNode(one("gone")).performClick()
            waitFor("both chosen", hasTestTag("outside-chosen") and hasText(t("{n} chosen", "n" to 2)))
            waitFor("marked so", one("bowl") and isOn())
            shotInEach("server-emoji")
            app.onNodeWithTag("outside-list").performScrollToNode(hasTestTag("outside-room"))
            app.onNodeWithTag("outside-room").performClick()
            app.onNodeWithTag("outside-list").performScrollToNode(hasTestTag("outside-owner"))
            app.onNodeWithTag("outside-name").performScrollTo().performTextReplacement("Clay things")
            shot("server-emoji-for-whom")
            app.onNodeWithTag("outside-add").performClick()
            waitFor("what could not be had", hasTestTag("outside-partly") and hasText(t("Added {added}. {left} could not be had or used.", "added" to 1, "left" to 1)))
            app.onNodeWithTag("outside-close").performClick()
            waitFor("the emoji in the picker", hasTestTag("own-emoji") and hasContentDescription(":bowl:"))
            with(held(room).single()) {
                assertEquals("Clay things", this.name)
                assertEquals(name, attribution)
                assertEquals(listOf("bowl"), images.map { it.name })
            }
            server.toldNobody()
        }
    }
}
