package net.oele.smaltino

import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.util.Base64
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URLEncoder
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.ImagePack
import net.oele.smaltino.core.PackImage
import net.oele.smaltino.core.PackUse
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

    /** Whether a picture from outside is drawn. (It stands inside what is chosen, which has one name for all of it.) */
    private fun pictured() = app.onAllNodes(hasTestTag("outside-picture"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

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

    /**
     * Answers for another service on this device, and keeps what it was asked. What is asked
     * for at one of the paths [late] waits for its answer until [open].
     */
    private class StandIn(private val late: Set<String> = emptySet(), answers: (String) -> Map<String, ByteArray>) : AutoCloseable {
        private val opened = CountDownLatch(1)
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
                                if (path in late) opened.await()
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

        /** Has what waits answered, and what is asked from now on at once. */
        fun open() = opened.countDown()

        override fun close() {
            open()
            socket.close()
            serving.join(5_000)
        }
    }

    /**
     * One's own pack, which older versions kept with the account, moves with the first change to
     * a room of one's own, for other apps to find; it stays one's own pack here, and the room is
     * in no list: not among the conversations, not found, not offered to forward to.
     */
    @Test
    fun onesOwnEmojiMoveToARoomThatIsShownNowhere() {
        fun asked(path: String) = JSONObject(send("GET", "/_matrix/client/v3/$path", JSONObject(), tokenOf(mine)))
        fun kept(kind: String) = "user/${URLEncoder.encode(mine.userId(), "UTF-8")}/account_data/$kind"
        val said = "the kiln is cooling"
        var url = ""
        openPicker("ownroom$run", "Kiln", "tab-Emoji") {
            url = runBlocking { mine.uploadForPack("picture", picture(Color.rgb(184, 92, 56))).url }
            val old = JSONObject().put("images", JSONObject().put("cup", JSONObject().put("url", url)))
            send("PUT", "/_matrix/client/v3/${kept("im.ponies.user_emotes")}", old, tokenOf(mine))
            val kiln = runBlocking {
                mine.createRoom("Shed", emptyList(), false, null)
                mine.createRoom("Kiln", emptyList(), false, null)
            }
            val words = JSONObject().put("msgtype", "m.text").put("body", said)
            send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(kiln, "UTF-8")}/send/m.room.message/one", words, tokenOf(mine))
        }
        waitFor("one's own, where it was", hasTestTag("own-emoji") and hasContentDescription(":cup:"))
        waitFor("under the name of one's own pack", hasText(t("My emoji")))
        assertEquals("nothing moved by looking", 2, asked("joined_rooms").getJSONArray("joined_rooms").length())

        runBlocking { mine.putInOwnPack(listOf(PackImage("wheel", url, "wheel", "image/png", 32u, 32u, null)), null, PackUse.BOTH) }
        val rooms = asked("joined_rooms").getJSONArray("joined_rooms")
        assertEquals("a room for them", 3, rooms.length())
        val own = asked(kept("m.image_pack.rooms")).getJSONObject("rooms").keys().asSequence().single()
        val pack = asked("rooms/${URLEncoder.encode(own, "UTF-8")}/state/m.room.image_pack/emoji-and-stickers")
        assertEquals("both in it", setOf("cup", "wheel"), pack.getJSONObject("images").keys().asSequence().toSet())
        back()
        waitUntil("the picker gone") { gone(hasTestTag("tab-Emoji")) }
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag("tab-Emoji"))
        app.onNodeWithTag("tab-Emoji").performClick()
        for (name in listOf(":cup:", ":wheel:")) waitFor("$name, once", hasTestTag("own-emoji") and hasContentDescription(name))
        shot("own-emoji-moved")
        back()
        waitUntil("the picker gone") { gone(hasTestTag("tab-Emoji")) }

        // To forward to there is the other room alone.
        app.onNode(hasText(said)).performTouchInput { longClick() }
        waitFor("the way to send it on", hasText(t("Forward")))
        expandSheet()
        app.onNodeWithText(t("Forward")).performClick()
        waitFor("the other room", hasTestTag("choose-room") and hasText("Shed"))
        assertTrue("not the room of one's own emoji", gone(hasText(t("My emoji"))))
        app.onNodeWithText(t("Cancel")).performClick()
        waitUntil("the choice gone") { gone(hasTestTag("choose-room")) }

        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list of rooms", hasText("Shed"))
        assertTrue("not among the conversations", gone(hasText(t("My emoji"))))
        app.onNodeWithTag("search-open").performClick()
        waitFor("the search", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("Shed")
        waitFor("a room by its name", hasText("Shed") and hasAnyAncestor(hasTestTag("chats")))
        app.onNodeWithTag("search").performTextReplacement(t("My emoji"))
        waitFor("not found by its name", hasText(t("No conversation by that name.")))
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
        val url = runBlocking { kit.uploadForPack("picture", picture(Color.rgb(184, 92, 56))).url }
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
            waitUntil("a picture") { pictured() }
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

    /**
     * An import that goes on says how far it is, and Cancel ends it with nothing written, for the
     * room as for oneself. (Two pictures come at once, and the others not before it was left.)
     */
    @Test
    fun anImportThatIsLeftWritesNothing() {
        val names = List(6) { "cup$it" }
        val server = StandIn(late = names.drop(2).map { "/$it.png" }.toSet()) { at ->
            val list = JSONArray()
            for (name in names) list.put(JSONObject().put("shortcode", name).put("url", "$at/$name.png").put("visible_in_picker", true))
            mapOf("/api/v1/custom_emojis" to list.toString().toByteArray()) + names.associate { "/$it.png" to picture(Color.BLUE) }
        }
        server.use {
            var room = ""
            fun own() = runBlocking { mine.emoticonPacks(room) }.filter { it.roomId == null }.flatMap { it.images }.map { it.name to it.url }
            openPicker("leave$run", "Kiln", "tab-Emoji") {
                room = runBlocking {
                    val url = mine.uploadForPack("picture", picture(Color.RED)).url
                    mine.putInOwnPack(listOf(PackImage("wheel", url, "wheel", "image/png", 32u, 32u, null)), null, PackUse.BOTH)
                    mine.createRoom("Kiln", emptyList(), false, null)
                }
            }
            val before = own()
            assertEquals(listOf("wheel"), before.map { it.first })
            for (whom in listOf("outside-room", "outside-mine")) {
                waitFor("the way to add emoji", hasTestTag("add-emoji"))
                app.onNodeWithTag("add-emoji").performClick()
                waitFor("the ways to", hasTestTag("emoji-from-server"))
                app.onNodeWithTag("emoji-from-server").performScrollTo().performClick()
                waitFor("the field for its name", hasTestTag("emoji-server"))
                app.onNodeWithTag("emoji-server").performTextReplacement(server.address)
                waitFor("a server to ask", hasTestTag("emoji-server-ask") and isEnabled())
                app.onNodeWithTag("emoji-server-ask").performClick()
                waitFor("its emoji", hasTestTag("server-emoji") and hasContentDescription(":cup5:"))
                app.onNodeWithTag("outside-all").performClick()
                waitFor("all chosen", hasTestTag("outside-chosen") and hasText(t("{n} chosen", "n" to 6)))
                app.onNodeWithTag("outside-list").performScrollToNode(hasTestTag("outside-owner"))
                waitFor("for whom", hasTestTag(whom))
                app.onNodeWithTag(whom).performScrollTo().performClick()
                waitFor("chosen so", hasTestTag(whom) and isSelected())
                app.onNodeWithTag("outside-add").performClick()
                // (Those that wait are given up after 20 seconds: no pictures of the screen here.)
                waitFor("how far it is", hasText(t("Importing emoji, {n} of {total}…", "n" to 2, "total" to 6)))
                app.onNodeWithTag("outside-cancel").performClick()
                waitUntil("the dialog gone") { gone(hasTestTag("outside-cancel")) }
            }
            // An import that went on would have them all now, and write its pack.
            server.open()
            goOnFor(3_000)
            assertEquals("no pack in the room", emptyList<ImagePack>(), held(room))
            assertEquals("one's own as it was", before, own())
        }
    }

    /**
     * An emoji that is no sticker is taken out of its pack by a long press among the emoji, asked
     * first; and one that is a sticker too is gone among the stickers of the open picker as well.
     */
    @Test
    fun anEmojiIsTakenOutOfItsPack() {
        var room = ""
        openPicker("take$run", "Kiln", "tab-Emoji") {
            val url = runBlocking { mine.uploadForPack("picture", picture(Color.RED)).url }
            room = runBlocking { mine.createRoom("Kiln", emptyList(), false, null) }
            val images = JSONObject()
                .put("cup", JSONObject().put("url", url).put("usage", JSONArray().put("emoticon")))
                .put("wheel", JSONObject().put("url", url))
            put(room, "m.room.image_pack", "", JSONObject().put("images", images), mine)
        }
        val cup = hasTestTag("own-emoji") and hasContentDescription(":cup:")
        fun named() = held(room).flatMap { it.images }.map { it.name }.sorted()
        waitFor("the room's own emoji", cup)
        for (answer in listOf(t("Cancel"), t("Take out"))) {
            app.onNode(cup).performTouchInput { longClick() }
            waitFor("asked first", hasText(t("Take this emoji out of the pack?")))
            shot("emoji-take-out")
            app.onNodeWithText(answer).performClick()
            waitUntil("the question gone") { gone(hasText(t("Take this emoji out of the pack?"))) }
            if (answer == t("Cancel")) assertEquals("nothing changed yet", listOf("cup", "wheel"), named())
        }
        waitUntil("the cup gone") { gone(cup) }
        val wheel = hasTestTag("own-emoji") and hasContentDescription(":wheel:")
        waitFor("the other still there", wheel)
        assertEquals(listOf("wheel"), named())

        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("it among the stickers", hasTestTag("sticker"))
        app.onNodeWithTag("tab-Emoji").performClick()
        waitFor("the emoji again", wheel)
        app.onNode(wheel).performTouchInput { longClick() }
        waitFor("asked again", hasText(t("Take this emoji out of the pack?")))
        app.onNodeWithText(t("Take out")).performClick()
        waitUntil("the wheel gone") { gone(wheel) }
        app.onNodeWithTag("tab-Stickers").performClick()
        waitUntil("gone among the stickers") { gone(hasTestTag("sticker")) }
    }

    /**
     * Of pictures chosen at once for one's own pack, a photo goes in smaller and a GIF that moves
     * as it is; an SVG, which not every app shows, is refused by name, and does not keep the
     * photo after it out.
     */
    @Test
    fun aPhotoGoesIntoAPackSmallerAndAnSvgDoesNotGoIn() {
        val turning = turningGif()
        var room = ""
        val drawing = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\"><rect width=\"64\" height=\"64\"/></svg>"
        fun photo(width: Int, height: Int): ByteArray = ByteArrayOutputStream().also {
            val field = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(60, 160, 90)) }
            field.compress(Bitmap.CompressFormat.JPEG, 90, it)
        }.toByteArray()
        openPicker("manypics$run", "Kiln", "tab-Stickers") {
            room = runBlocking { mine.createRoom("Kiln", emptyList(), false, null) }
        }
        waitUntil("both packs to add to") { app.onAllNodes(hasTestTag("sticker-add")).fetchSemanticsNodes().size == 2 }
        Intents.init()
        try {
            val picked = listOf(
                "turning.gif" to turning,
                "drawing.svg" to drawing.toByteArray(),
                "field.jpg" to photo(3000, 2000),
                "tile.jpg" to photo(900, 1200),
            ).map { (name, bytes) -> Uri.fromFile(File(instrumentation.targetContext.cacheDir, name).apply { writeBytes(bytes) }) }
            val chosen = ClipData.newRawUri("pictures", picked.first())
            for (one in picked.drop(1)) chosen.addItem(ClipData.Item(one))
            intending(hasAction(Intent.ACTION_GET_CONTENT))
                .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().apply { clipData = chosen }))
            app.onAllNodes(hasTestTag("sticker-add"))[0].performScrollTo().performClick()
            val refused = t("{name} cannot be shown by every app. Choose a PNG, JPEG, GIF or WebP picture.", "name" to "drawing.svg")
            waitFor("what did not go in", hasText("${t("Pictures added: {n} of {all}.", "n" to 3, "all" to 4)} $refused"))
        } finally {
            Intents.release()
        }
        for (name in listOf("turning", "field", "tile")) waitFor(name, hasTestTag("sticker") and hasContentDescription(name))
        shot("pack-pictures-refused")
        val held = runBlocking { mine.imagePacks(room) }.first { it.roomId == null }.images.associateBy { it.name }
        assertEquals(setOf("turning", "field", "tile"), held.keys)
        assertEquals("the photo", listOf("image/jpeg", 512u, 341u), held.getValue("field").let { listOf(it.mime, it.width, it.height) })
        assertEquals("the one standing up", listOf("image/jpeg", 384u, 512u), held.getValue("tile").let { listOf(it.mime, it.width, it.height) })
        assertEquals("the one that moves", listOf("image/gif", 32u, 24u), held.getValue("turning").let { listOf(it.mime, it.width, it.height) })
        for (image in held.values) {
            val there = runBlocking { mine.media(JSONObject().put("url", image.url).toString(), false) }
            assertEquals("the size said of ${image.name}", image.size, there.size.toULong())
            if (image.name == "turning") assertTrue("moving as it did", turning.contentEquals(there))
        }
    }

    /** A sticker pack of Signal's, by its link: seen first, and then with me in every room, its author named. */
    @Test
    fun aStickerPackOfSignalsIsSeenAndThenTakenAlong() {
        val store = "/stickers/0123456789abcdef0123456789abcdef"
        val server = StandIn { SIGNAL.map { (file, locked) -> "$store/$file" to Base64.decode(locked, Base64.DEFAULT) }.toMap() }
        server.use {
            var room = ""
            openPicker("signal$run", "Kiln", "tab-Stickers") { room = runBlocking { mine.createRoom("Kiln", emptyList(), false, null) } }
            waitFor("the way in", hasTestTag("stickers-from-signal"))
            app.onNodeWithTag("stickers-from-signal").performClick()
            waitFor("the field for the link", hasTestTag("signal-link"))
            app.onNodeWithTag("signal-link-ask").assertIsNotEnabled()
            app.onNodeWithTag("signal-link").performTextReplacement("https://example.org/")
            app.onNodeWithTag("signal-link-ask").performClick()
            waitFor("no link of Signal's", hasText(t("that is not a link to a sticker pack of Signal"), substring = true, ignoreCase = true))
            app.onNodeWithTag("signal-link").performTextReplacement(
                "${server.address}/addstickers/#pack_id=0123456789abcdef0123456789abcdef&pack_key=${"a1".repeat(32)}",
            )
            shotInEach("signal-link")
            assertTrue("nothing asked yet: ${server.asked}", server.asked.isEmpty())
            app.onNodeWithTag("signal-link-ask").performClick()
            waitFor("its title", hasTestTag("signal-title") and hasText("Clay cups"))
            waitFor("its author", hasTestTag("signal-author") and hasText("Ada Potter", substring = true))
            waitFor("a sticker", hasTestTag("signal-sticker") and hasContentDescription("\uD83D\uDC31"))
            waitUntil("its picture") { pictured() }
            shotInEach("signal-stickers")
            app.onNodeWithTag("outside-list").performScrollToNode(hasTestTag("outside-mine"))
            waitFor("for myself, as it opens", hasTestTag("outside-mine") and isSelected())
            app.onNodeWithTag("outside-add").performClick()
            // (The third opens, and is no picture.)
            waitFor("what could not be used", hasTestTag("outside-partly") and hasText(t("Added {added}. {left} could not be had or used.", "added" to 2, "left" to 1)))
            app.onNodeWithTag("outside-close").performClick()
            waitUntil("the dialog gone") { gone(hasTestTag("outside-partly")) }
            waitFor("the stickers in my own pack", hasTestTag("sticker"))
            val own = runBlocking { mine.imagePacks(room) }.first { it.roomId == null }
            assertEquals(listOf("cat", "coffee"), own.images.map { it.name })
            assertEquals("Ada Potter", own.attribution)
            assertFalse(server.asked.isEmpty())
            server.toldNobody()
        }
    }

    private companion object {
        /** `tests/fixtures/signal`: a pack locked as Signal's are, by the script beside it. */
        val SIGNAL = mapOf(
            "manifest.proto" to "C7I/Q/evtMHLBB5zdmtKFPI0yyjgp+s8aROm1jVViz/l14fJ7mHSrin9S0eGaaZYTVWigKu+7Rp0gAacpOcmA9VlIhapo73FiZN++QZNNPEuMB" +
                "HkePyIFqbmhjmMagArDaEe4OtN2v/aouwr7ZUc2Q==",
            "full/0" to "X+zrZv/IbzjZUnhsbWlseRNgEP/jGHstwAShfpo+BgLDTw1zMsjmkaI1lPWlydXxCZ5vomuK2Uu9+bUZ1I+Kq4Maj/bAhXQJyJt10eUZOhDL6u" +
                "wQODSqQ0c9cV0dikcrhD+IuRmYMbHk5bCGWO83a6yiYgPLlFasB4mLWRty3Ixgqd3kiYdT0S/mqcqVY3R+UIyAd3DpFLCbcI7dsm0DQLac8lzh" +
                "73F48Oh0DuzQJ/A=",
            "full/1" to "a4ayc/80/OGda4BO/1o/V7cswq73WQR8deYFaJH56ai9p2Gabz7l1MsTRDso4pPwP+2AT5nKvw/iJAW1ksTcAaW0e5l5lqca9VuHO1ND2ll1KP" +
                "rBZbQOTTfBlvHsqN3yAdMZ+Rp7sqv5oec2Vb10e1212TnuwjN/KocfEHu+MU7xXfpRapWvuHYCCuPgVOxGPlu/bB7GoMTwMLlAPjoWiRv8FdHI" +
                "TAjHtv/YToKhBw0=",
            "full/2" to "1HNeOiZeFu7gP1lxi5tdA/TuH85pXOili07zY6/QFe1O2uRUKuRxA+ndIeJE39PMOvTMJPTSX8JkzC4+Wk+h2g==",
        )
    }
}
