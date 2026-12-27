package net.oele.smaltino

import android.database.MatrixCursor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.SemanticsMatcher
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.RandomAccessFile
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import net.oele.smaltino.ui.AddEmoji
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.pasteEmojiPictures
import net.oele.smaltino.ui.readEmojiFolder
import androidx.compose.ui.test.hasAnyAncestor
import net.oele.smaltino.core.PackUse
import net.oele.smaltino.core.PackImage
import java.util.zip.ZipFile
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.core.content.FileProvider
import org.json.JSONArray
import org.json.JSONObject
import java.net.URLEncoder
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.performScrollToNode
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import android.util.Log
import org.hamcrest.Matchers.allOf
import androidx.test.espresso.matcher.ViewMatchers.withContentDescription
import androidx.test.espresso.matcher.ViewMatchers.isDisplayed
import androidx.test.espresso.matcher.ViewMatchers.isAssignableFrom
import androidx.test.espresso.assertion.ViewAssertions.matches
import androidx.test.espresso.Espresso.onView
import android.widget.ImageView
import android.widget.VideoView
import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Intent
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.allViews
import androidx.core.view.ViewCompat
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.MediaStore
import android.text.format.DateFormat
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputContentInfo
import android.view.inspector.WindowInspector
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.onFirst
import kotlin.math.abs
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasStateDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaExtractor
import android.media.MediaFormat
import java.io.ByteArrayOutputStream
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.concurrent.atomic.AtomicReference
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import android.content.Context
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.test.platform.app.InstrumentationRegistry
import androidx.compose.ui.test.isEnabled
import androidx.lifecycle.Lifecycle
import net.oele.smaltino.ui.LaidReadyKept
import net.oele.smaltino.ui.Sounds
import net.oele.smaltino.ui.Viewed
import net.oele.smaltino.ui.ViewerActions
import net.oele.smaltino.ui.openTimeline
import net.oele.smaltino.ui.rememberRooms
import net.oele.smaltino.ui.withoutNotes
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.SettingsPage
import org.junit.After
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Pictures and files, and one's own name and picture. The system's own screens for
 * picking a file and for saying where to keep one are stood in for: asked for a file,
 * the test hands one over.
 */
@RunWith(AndroidJUnit4::class)
class FilesTest : AppTest() {
    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() = Intents.release()

    private val cache get() = instrumentation.targetContext.cacheDir
    private val packNotice get() = t("Pack pictures are not encrypted. The server can see them.")

    /** A file among the app's own, which it can read and write by its address. */
    private fun atHand(name: String, bytes: ByteArray? = null): Uri {
        val file = File(cache, name)
        if (bytes != null) file.writeBytes(bytes) else file.delete()
        return Uri.fromFile(file)
    }

    private fun picture(width: Int, height: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.rgb(30, 80, 190))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Look for both actual frames, in either order. The placeholder disappearing alone is not motion. */
    private fun assertTurning(what: String, tile: SemanticsNodeInteraction) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return
        val until = SystemClock.uptimeMillis() + 8_000
        var red = false
        var blue = false
        do {
            val drawn = tile.captureToImage().asAndroidBitmap()
            val pixel = drawn.getPixel(drawn.width / 2, drawn.height / 2)
            if (Color.red(pixel) > 160 && Color.blue(pixel) < 70 && Color.green(pixel) < 100) red = true
            if (Color.blue(pixel) > 160 && Color.red(pixel) < 70 && Color.green(pixel) < 100) blue = true
            if (red && blue) return
            Thread.sleep(50)
        } while (SystemClock.uptimeMillis() < until)
        throw AssertionError("$what did not show both GIF frames (red=$red, blue=$blue)")
    }

    /** Whether a message's time stands on a picture or video at [where]. */
    private fun timesOn(where: Rect) = app.onAllNodes(hasTestTag("time-on-picture"), useUnmergedTree = true)
        .fetchSemanticsNodes()
        .any { where.contains(it.boundsInWindow.center) }

    /** Whatever asks the system with `action` gets `uri` for an answer. */
    private fun answer(action: String, uri: Uri) {
        intending(hasAction(action))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(uri)))
    }

    /**
     * A video larger than 720p goes as 720p, made smaller by the phone's own encoders. One in HDR,
     * as many phones film, goes as H.264 like any other, and so does a small one in HEVC, at its own
     * size: not every browser plays HEVC.
     */
    @Test
    fun aVideoIsSentAsH264AndAtMost720p() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Films", listOf(kai), true, null) }
        waitFor("the invitation in the list", hasText("Films"))
        app.onNodeWithText("Films").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        // (Kept: a timeline nobody holds stops telling.)
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun films() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }
        // Two seconds at 1920 by 1080, with sound; one of 640 by 360 in HEVC, without; and one
        // second of 1920 by 1080 in HDR (ten bits, HLG), with sound, in AV1 and in HEVC. (The
        // emulator reads no HEVC of ten bits, so the last only where the device does.)
        val films = listOf(
            Film("wide.mp4", 1280, 720, true),
            Film("hevc.mp4", 640, 360, false),
            Film("hdr-av1.mp4", 1280, 720, true),
            Film("hdr.mp4", 1280, 720, true),
        )
        for ((name, width, height, sound) in films) {
            if (name == "hdr.mp4" && !tenBitHevc()) continue
            answer(Intent.ACTION_GET_CONTENT, atHand(name, instrumentation.context.assets.open(name).use { it.readBytes() }))
            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-files").performClick()
            waitFor("the video $name, ready", hasText(name, substring = true))
            send()
            waitUntil("$name at lea") { films().any { it.filename == name } }
            val film = films().first { it.filename == name }
            assertEquals("the kind of file of $name", MediaKind.VIDEO to "video/mp4", film.media to film.mime)
            assertEquals("the size of $name", width.toUInt() to height.toUInt(), film.width to film.height)
            val sent = atHand("sent-$name", runBlocking { lea.media(film.source) })
            val reader = MediaExtractor().apply { setDataSource(instrumentation.targetContext, sent, null) }
            val tracks = (0 until reader.trackCount).map(reader::getTrackFormat)
            reader.release()
            val coded = tracks.map { it.getString(MediaFormat.KEY_MIME) }.sortedBy { it }
            assertEquals("how $name is coded", listOfNotNull("audio/mp4a-latm".takeIf { sound }, "video/avc"), coded)
            val picture = tracks.first { it.getString(MediaFormat.KEY_MIME) == "video/avc" }
            if (picture.containsKey(MediaFormat.KEY_COLOR_TRANSFER)) {
                assertEquals("the colours of $name", MediaFormat.COLOR_TRANSFER_SDR_VIDEO, picture.getInteger(MediaFormat.KEY_COLOR_TRANSFER))
            }
        }
        leas.close()
    }

    /** Whether a decoder here says that it reads HEVC of ten bits. */
    private fun tenBitHevc() = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
        .filter { !it.isEncoder && MediaFormat.MIMETYPE_VIDEO_HEVC in it.supportedTypes }
        .flatMap { it.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_HEVC).profileLevels.asList() }
        .any { it.profile == MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10 }

    private data class Film(val name: String, val width: Int, val height: Int, val sound: Boolean)

    /** An emoji added from the emoji: a picture, a name to write it by, for oneself, as an emoji only. */
    @Test
    fun anEmojiOfOnesOwnIsAddedFromTheEmoji() {
        register("ina$run", "ina-secret-1")
        signIn("ina$run", "ina-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        runBlocking { (account.stage.value as Stage.SignedIn).client.createRoom("Emoji", emptyList(), true, null) }
        waitFor("the room in the list", hasText("Emoji"))
        app.onNodeWithText("Emoji").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag("tab-Emoji"))
        // One notice for both packs that a picture can be added to: one's own, and the room's.
        app.onNodeWithTag("tab-Stickers").performClick()
        waitUntil("both ways to add say what becomes of a picture") {
            app.onAllNodes(hasTestTag("sticker-add") and hasStateDescription(packNotice)).fetchSemanticsNodes().size == 2
        }
        app.onNodeWithText(packNotice).assertIsDisplayed()
        shot("stickers-notice")
        app.onNodeWithTag("tab-Emoji").performClick()
        // The picker's own search takes the keyboard, and the picker stays for what it finds;
        // a touch on the box then puts it away.
        fun pickerShown() = app.onAllNodes(hasTestTag("tab-Emoji")).fetchSemanticsNodes().isNotEmpty()
        fun keyboardUp() = ViewCompat.getRootWindowInsets(app.activity.window.decorView)?.isVisible(WindowInsetsCompat.Type.ime()) == true
        assertFalse("no keyboard with the picker", keyboardUp())
        app.onNodeWithTag("emoji-search").performClick()
        waitUntil("the keyboard up for the search") { keyboardUp() }
        keyboardSettled()
        assertTrue("the picker stays with the keyboard", pickerShown())
        app.onNodeWithTag("emoji-search").performTextReplacement("grinning")
        waitFor("what it finds", hasContentDescription("grinning face"))
        assertTrue("the picker still there", pickerShown())
        app.onNodeWithTag("composer").performClick()
        waitUntil("the picker gone, the keyboard the box's") { !pickerShown() }
        keyboardSettled()
        // And back to it, which puts the keyboard away.
        touchUntil("the picker's tabs again", hasContentDescription(t("Emoji")), hasTestTag("tab-Emoji"))
        app.onNodeWithTag("emoji-search").performTextReplacement("")
        waitFor("the way to add one", hasTestTag("add-emoji"))
        app.onNodeWithTag("add-emoji").performClick()
        waitFor("the question", hasText(t("Add emoji")))
        // Said before a picture is chosen, and at the button that sends it.
        app.onNodeWithText(packNotice).assertIsDisplayed()
        answer(Intent.ACTION_GET_CONTENT, atHand("picture.png", picture(32, 32)))
        app.onNodeWithTag("emoji-picture-pick").performClick()
        // Named after the file at first; what is typed is made into a name that can be written.
        waitFor("the name from the file", hasTestTag("emoji-name") and hasText("picture"))
        // (The keyboard comes up for the name: the picker, and the dialog with it, stay.)
        app.onNodeWithTag("emoji-name").performTextReplacement("Glaze Kiln")
        waitFor("how it is written", hasText(t("Written as {name}", "name" to ":glaze_kiln:")))
        app.onNodeWithTag("emoji-mine").performClick()
        app.onNodeWithTag("emoji-only").performClick()
        app.onNodeWithText(packNotice).performScrollTo().assertIsDisplayed()
        shot("add-emoji")
        app.onNode(hasTestTag("emoji-add") and hasStateDescription(packNotice)).performClick()
        waitUntil("the question gone") { app.onAllNodes(hasText(t("Add emoji"))).fetchSemanticsNodes().isEmpty() }
        waitFor("the emoji among the room's own", hasContentDescription(":glaze_kiln:"))
        app.onNode(hasContentDescription(":glaze_kiln:")).performClick()
        waitFor("its name in the box", hasTestTag("composer") and hasText(":glaze_kiln:"))
    }

    /** A member can keep a named room pack and their own, each with its original pictures. */
    @Test
    fun aMemberSavesRoomAndPersonalPacksAsZip() {
        val ida = register("ida$run", "ida-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        val room = runBlocking { jon.createRoom("Kiln", listOf(ida), false, null) }
        val wave = picture(64, 48)
        val pack = ByteArrayOutputStream()
        ZipOutputStream(pack).use { zip ->
            zip.putNextEntry(ZipEntry("wave.png"))
            zip.write(wave)
        }
        runBlocking { jon.importEmojiZip(room, "Glaze", pack.toByteArray(), listOf("wave")) }
        signIn("ida$run", "ida-secret-1")
        waitFor("the invitation", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val client = (account.stage.value as Stage.SignedIn).client
        val held = runBlocking { client.roomPacks(room) }.packs.single()
        assertTrue("a named pack", held.key.isNotEmpty())
        assertFalse("a member cannot edit the pack", held.mayChange)
        val mine = picture(32, 32)
        runBlocking { client.putInOwnPack(listOf(client.uploadForPack("mine", mine)), null, PackUse.BOTH) }

        fun requests() = Intents.getIntents().filter { it.action == Intent.ACTION_CREATE_DOCUMENT }
        fun save(tag: String, name: String, original: ByteArray) {
            val kept = File(cache, "$name-$run.zip")
            answer(Intent.ACTION_CREATE_DOCUMENT, atHand(kept.name))
            val count = requests().size
            app.onNodeWithTag(tag).performClick()
            waitUntil("the original $name in the chosen document") {
                kept.isFile && runCatching {
                    ZipFile(kept).use { zip ->
                        zip.getInputStream(zip.getEntry("$name.png")).use { it.readBytes().contentEquals(original) }
                    }
                }.getOrDefault(false)
            }
            assertEquals(count + 1, requests().size)
            assertEquals("application/zip", requests().last().type)
            assertEquals("emoji.zip", requests().last().getStringExtra(Intent.EXTRA_TITLE))
        }

        app.onNodeWithTag("room-title").performClick()
        waitFor("the way to the room's pack", hasTestTag("packs-row"))
        app.onNodeWithTag("packs-row").performScrollTo().performClick()
        val offer = hasTestTag("room-pack-save") and hasText(t("Save as ZIP"))
        waitFor("the member can save the room pack", offer)
        shot("room-pack-save")
        intending(hasAction(Intent.ACTION_CREATE_DOCUMENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
        app.onNodeWithTag("room-pack-save").performClick()
        waitUntil("asked for a destination") { requests().size == 1 }
        waitFor("back at the same pack after cancelling", offer)
        save("room-pack-save", "wave", wave)
        waitFor("ready after saving", offer)
        back()
        waitFor("at the room's info again", hasTestTag("packs-row"))
        back()
        waitFor("the conversation again", hasTestTag("composer"))
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag("tab-Emoji"))
        app.onNodeWithTag("tab-Emoji").performClick()
        val personal = hasTestTag("personal-pack-save") and hasContentDescription(t("Save as ZIP"))
        waitFor("saving one's own emoji", personal)
        shot("personal-pack-save")
        save("personal-pack-save", "mine", mine)
        waitFor("ready after saving one's own", personal)
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("saving from stickers too", personal)
        app.onNodeWithText(packNotice).assertIsDisplayed()
        app.onNode(hasTestTag("sticker-add") and hasStateDescription(packNotice)).assertIsEnabled()
        shot("personal-stickers-save")
        // A directory cannot be opened as a document. Keep path and provider details private.
        answer(Intent.ACTION_CREATE_DOCUMENT, Uri.fromFile(cache))
        app.onNodeWithTag("personal-pack-save").performClick()
        waitFor("a failed write", hasText(t("Could not save this pack. Try again.")))
        app.onNodeWithText(t("Close")).performClick()
        waitFor("the option still available", personal)
        // Choosing pictures for a sticker pack uploads them immediately.
        app.onNodeWithText(packNotice).assertIsDisplayed()
        answer(Intent.ACTION_GET_CONTENT, atHand("cup.png", picture(32, 24)))
        app.onNodeWithTag("sticker-add").performScrollTo().performClick()
        waitFor("the added personal sticker", hasTestTag("sticker") and hasContentDescription("cup"))
    }

    /** Whoever may change a room's packs makes one, puts a picture in, describes it anew and deletes it. */
    @Test
    fun aRoomsPackIsMadeFilledDescribedAndDeleted() {
        register("pam$run", "pam-secret-1")
        signIn("pam$run", "pam-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = (account.stage.value as Stage.SignedIn).client
        val room = runBlocking { client.createRoom("Kiln", emptyList(), true, null) }
        fun held() = runBlocking { client.roomPacks(room) }.packs
        waitFor("the room in the list", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithTag("room-title").performClick()
        // There for who may make a pack, though the room has none yet.
        waitFor("the way to the room's packs", hasTestTag("packs-row"))
        app.onNodeWithTag("packs-row").performScrollTo().performClick()
        waitFor("no packs yet", hasText(t("This room has no emoji or stickers of its own.")))
        app.onNodeWithTag("pack-new").performClick()
        waitFor("the form", hasTestTag("pack-name"))
        app.onNodeWithTag("pack-save").assertIsNotEnabled()
        app.onNodeWithTag("pack-name").performTextReplacement("Glazes")
        app.onNodeWithTag("pack-credit").performScrollTo().performTextReplacement("Drawn by the club")
        app.onNodeWithTag("pack-use-EMOJI").performScrollTo().performClick()
        shot("pack-new")
        app.onNodeWithTag("pack-save").performClick()
        waitUntil("the form gone") { app.onAllNodes(hasTestTag("pack-name")).fetchSemanticsNodes().isEmpty() }
        waitFor("the empty pack", hasText("Drawn by the club", substring = true))
        with(held().single()) {
            assertEquals("Glazes", name)
            assertEquals("Drawn by the club", attribution)
            assertEquals(PackUse.EMOJI, usage)
            assertTrue("nothing in it yet", images.isEmpty())
        }
        app.onNodeWithText(packNotice).assertIsDisplayed()

        answer(Intent.ACTION_GET_CONTENT, atHand("celadon.png", picture(32, 24)))
        app.onNodeWithTag("pack-add").performScrollTo().performClick()
        waitFor("the picture in the pack", hasText(":celadon:"))
        shot("room-packs-keeper")

        app.onNodeWithTag("pack-edit").performScrollTo().performClick()
        waitFor("the form, filled in", hasTestTag("pack-name") and hasText("Glazes"))
        app.onNodeWithTag("pack-name").performTextReplacement("Glazes and slips")
        answer(Intent.ACTION_GET_CONTENT, atHand("face.png", picture(32, 32)))
        app.onNodeWithTag("pack-picture-pick").performScrollTo().performClick()
        waitFor("the picture chosen", hasTestTag("pack-picture-pick") and hasText("face.png"))
        app.onNodeWithTag("pack-use-BOTH").performScrollTo().performClick()
        shot("pack-edit")
        app.onNodeWithTag("pack-save").performClick()
        waitUntil("the form gone again") { app.onAllNodes(hasTestTag("pack-name")).fetchSemanticsNodes().isEmpty() }
        waitFor("the new name", hasText("Glazes and slips"))
        with(held().single()) {
            assertEquals("Glazes and slips", name)
            assertEquals(PackUse.BOTH, usage)
            assertTrue("a picture of its own", picture?.startsWith("mxc://") == true)
            assertEquals(listOf("celadon"), images.map { it.name })
        }

        app.onNodeWithTag("pack-edit").performScrollTo().performClick()
        waitFor("the form again", hasTestTag("pack-delete"))
        app.onNodeWithTag("pack-delete").performScrollTo().performClick()
        waitFor("the question", hasText(t("Delete {name}?", "name" to "Glazes and slips")))
        shot("pack-delete")
        assertEquals("nothing goes before the answer", 1, held().size)
        app.onNodeWithTag("pack-delete-sure").performClick()
        waitFor("no packs any more", hasText(t("This room has no emoji or stickers of its own.")))
        assertTrue(held().isEmpty())
    }

    /** A link to a room shows its packs; adding them says first that the room is joined, and then joins it. */
    @Test
    fun packsFromALinkAreShownBeforeTheirRoomIsJoined() {
        register("kit$run", "kit-secret-1")
        val kit = peer("kit$run", "kit-secret-1")
        val url = runBlocking { kit.uploadForPack("picture", picture(32, 24)).url }
        val pack = JSONObject()
            .put("pack", JSONObject().put("display_name", "Slips"))
            .put("images", JSONObject().put("ochre", JSONObject().put("url", url)))
        val state = JSONArray()
            .put(JSONObject().put("type", "m.room.history_visibility").put("state_key", "").put("content", JSONObject().put("history_visibility", "world_readable")))
            .put(JSONObject().put("type", "m.room.image_pack").put("state_key", "slips").put("content", pack))
        val shelf = JSONObject(
            send(
                "POST",
                "/_matrix/client/v3/createRoom",
                JSONObject().put("name", "Open shelf").put("preset", "public_chat").put("room_alias_name", "shelf-$run").put("initial_state", state),
                tokenOf("kit$run", "kit-secret-1"),
            ),
        ).getString("room_id")
        val (client, _) = openEmojiZipPicker("lou$run")
        fun joined() = JSONObject(send("GET", "/_matrix/client/v3/joined_rooms", "", JSONObject(client.session()).getString("access_token")))
            .getJSONArray("joined_rooms").toString().contains(shelf)
        app.onNodeWithTag("packs-from-link").performScrollTo().performClick()
        waitFor("the way in for a link", hasTestTag("packs-link"))
        app.onNodeWithTag("packs-look").assertIsNotEnabled()
        app.onNodeWithTag("packs-link").performTextReplacement("https://matrix.to/#/$shelf?via=${client.userId().substringAfter(':')}")
        app.onNodeWithTag("packs-look").performClick()
        waitFor("the pack behind the link", hasTestTag("linked-pack") and hasText("Slips"))
        waitFor(
            "what adding means",
            hasTestTag("packs-joining") and
                hasText(t("You are not in this room. Adding its packs joins it first: the people there can see that you are in it.")),
        )
        assertFalse("looking joins nothing", joined())
        shot("packs-from-link")
        app.onNodeWithTag("packs-join").performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("linked-pack")).fetchSemanticsNodes().isEmpty() }
        assertTrue("joined, once that was answered", joined())
        waitFor("its emoji in the picker", hasContentDescription(":ochre:"))
    }

    private fun openEmojiZipPicker(user: String): Pair<Client, String> {
        register(user, "zip-secret-1")
        signIn(user, "zip-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = (account.stage.value as Stage.SignedIn).client
        val room = runBlocking { client.createRoom("Kiln", emptyList(), true, null) }
        waitFor("the room in the list", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag("tab-Emoji"))
        app.onNodeWithTag("tab-Emoji").performClick()
        waitFor("the way to add emoji", hasTestTag("add-emoji"))
        app.onNodeWithTag("add-emoji").performClick()
        waitFor("a ZIP for the room", hasTestTag("emoji-zip-pick")) {
            runCatching {
                val packs = runBlocking { client.imagePacks(room) }
                "editable pack in this room: ${packs.any { it.roomId == room && it.mayChange }}"
            }.getOrElse { "reading packs failed: ${it.javaClass.simpleName}" }
        }
        return client to room
    }

    private fun offerEmojiZip(name: String, vararg entries: Pair<String, ByteArray>): File {
        val file = File(cache, "shared/$name")
        file.parentFile!!.mkdirs()
        ZipOutputStream(file.outputStream()).use { zip ->
            for ((path, bytes) in entries) {
                zip.putNextEntry(ZipEntry(path))
                zip.write(bytes)
                zip.closeEntry()
            }
        }
        val context = instrumentation.targetContext
        answer(Intent.ACTION_OPEN_DOCUMENT, FileProvider.getUriForFile(context, "${context.packageName}.files", file))
        return file
    }

    /** The provider's names, picker order and original contents survive through confirmation. */
    @Test
    fun importEmojiPicturesFromThePicker() {
        val (client, room) = openEmojiZipPicker("loosepics$run")
        val pick = hasTestTag("emoji-files-pick") and hasText(t("Import pictures"))
        val context = instrumentation.targetContext
        val folder = File(cache, "shared").apply { mkdirs() }
        val png = File(folder, "79fe.png").apply { writeBytes(picture(64, 48)) }
        val gif = File(folder, "18bc.gif").apply { writeBytes(turningGif()) }
        val large = File(folder, "c1aa.png").apply { writeBytes(picture(16, 16)) }
        fun document(file: File, display: String) = FileProvider.getUriForFile(context, context.packageName + ".files", file, display)
        val result = Intent().apply {
            clipData = ClipData.newRawUri("pictures", document(png, "blue cup.png")).apply {
                addItem(ClipData.Item(document(gif, "blue_cup.gif")))
                addItem(ClipData.Item(document(large, "large.png")))
            }
        }
        intending(hasAction(Intent.ACTION_OPEN_DOCUMENT)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, result))
        // One byte over the combined limit, though no individual file exceeds 16 MiB.
        RandomAccessFile(large, "rw").use { it.setLength(16L * 1024 * 1024 - png.length() - gif.length() + 1) }
        app.onNode(pick).performScrollTo().performClick()
        waitFor("the total size limit", hasText(t("Could not read the pictures. Check the format and size (up to 16 MiB in total).")))
        val request = Intents.getIntents().last { it.action == Intent.ACTION_OPEN_DOCUMENT }
        assertTrue(request.getBooleanExtra(Intent.EXTRA_ALLOW_MULTIPLE, false))
        assertEquals(setOf("image/png", "image/gif", "image/jpeg", "image/webp"), request.getStringArrayExtra(Intent.EXTRA_MIME_TYPES)?.toSet())
        app.onNodeWithText(t("Close")).performClick()
        waitFor("choosing again", pick)

        RandomAccessFile(large, "rw").use { it.setLength(1024L * 1024 + 1) }
        png.writeBytes(byteArrayOf())
        gif.writeBytes(byteArrayOf())
        app.onNode(pick).performScrollTo().performClick()
        waitFor("no usable files", hasText(t("No usable pictures selected.")))
        waitFor("all three skipped", hasText(t("Ready to import {count} emoji. Skipped {skipped}.", "count" to 0, "skipped" to 3)))
        app.onNodeWithTag("emoji-zip-import").assertDoesNotExist()
        app.onNodeWithText(t("Close")).performClick()
        waitFor("choosing usable pictures", pick)

        png.writeBytes(picture(64, 48))
        gif.writeBytes(turningGif())
        fun preview() {
            app.onNode(pick).performScrollTo().performClick()
            waitFor("the default pack name", hasTestTag("emoji-zip-name") and hasText(t("Emoji")))
            waitFor("the upload warning", hasText(t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them."), substring = true))
            waitFor("only the large file is skipped", hasText(t("Ready to import {count} emoji. Skipped {skipped}.", "count" to 2, "skipped" to 1)))
            waitFor("the first display name", hasText(":blue_cup:"))
            waitFor("the name adjusted for the clash", hasText(":blue_cup_2:"))
            waitUntil("both thumbnails decoded") { app.onAllNodes(hasTestTag("emoji-zip-picture")).fetchSemanticsNodes().size == 2 }
            assertTrue(runBlocking { client.roomPacks(room) }.packs.isEmpty())
        }
        preview()
        shot("emoji-files-preview")
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("back without importing", pick)
        preview()
        for (file in listOf(png, gif, large)) assertTrue(file.delete())
        app.onNodeWithTag("emoji-zip-name").performTextReplacement("  Cups  ")
        app.onNode(hasTestTag("emoji-zip-import") and hasStateDescription(packNotice)).assertIsEnabled().performClick()
        waitFor("the named room pack", hasText("Cups"))
        waitFor("the PNG", hasContentDescription(":blue_cup:"))
        waitFor("the GIF", hasContentDescription(":blue_cup_2:"))
        val pack = runBlocking { client.roomPacks(room) }.packs.single()
        assertEquals("Cups", pack.name)
        assertEquals(2, pack.images.size)
        assertEquals(mapOf("blue_cup" to "image/png", "blue_cup_2" to "image/gif"), pack.images.associate { it.name to it.mime })
    }

    /** The chooser can be cancelled. A tree is read only through the provider that supplied it. */
    @Test
    fun importEmojiFolderFromThePicker() {
        val (client, room) = openEmojiZipPicker("emojifolder$run")
        val hint = t("Includes pictures in subfolders.")
        val pick = hasTestTag("emoji-folder-pick") and hasText(t("Import folder")) and hasStateDescription(hint)
        app.onNodeWithText(hint).performScrollTo().assertIsDisplayed()
        val action = Intent.ACTION_OPEN_DOCUMENT_TREE
        intending(hasAction(action)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
        app.onNode(pick).performScrollTo().performClick()
        waitUntil("asked for a folder") { Intents.getIntents().count { it.action == action } == 1 }
        waitFor("the option still there", pick)
        answer(action, Uri.fromFile(cache))
        app.onNode(pick).performScrollTo().performClick()
        waitFor("a local path is not a tree grant", hasText(t("Could not read the folder. Check access and select up to 16 MiB of pictures.")))
        app.onNodeWithTag("emoji-zip-import").assertDoesNotExist()
        app.onNodeWithText(t("Close")).performClick()
        waitFor("choosing a folder again", pick)

        // Model the provider's actual child cursors and streams without registering an exported provider.
        val tree = DocumentsContract.buildTreeDocumentUri("test.pictures", "root:private")
        val png = picture(32, 32)
        val gif = turningGif()
        fun MatrixCursor.entry(id: String, name: String, mime: String = "image/png", flags: Int = 0, size: Long? = null) {
            newRow().add(Document.COLUMN_DOCUMENT_ID, id).add(Document.COLUMN_DISPLAY_NAME, name)
                .add(Document.COLUMN_MIME_TYPE, mime).add(Document.COLUMN_FLAGS, flags).add(Document.COLUMN_SIZE, size)
        }
        fun children(uri: Uri, columns: Array<String>) = MatrixCursor(columns).apply {
            val parent = DocumentsContract.getDocumentId(uri)
            assertEquals(DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent), uri)
            when (parent) {
                "root:private" -> {
                    // U+E000 precedes U+1F600 in UTF-8 but follows it in UTF-16.
                    entry("two", "😀", Document.MIME_TYPE_DIR)
                    entry("one", "\uE000", Document.MIME_TYPE_DIR)
                    entry("metadata", "pack.json")
                    entry("sidecar", "__MACOSX", Document.MIME_TYPE_DIR)
                    entry("hidden", ".private", Document.MIME_TYPE_DIR)
                    entry("link", "alias.png", "inode/symlink")
                    entry("virtual", "virtual.png", flags = Document.FLAG_VIRTUAL_DOCUMENT)
                    for (name in listOf(".x.png", "../bad.png", "a\\b.jpg", "a:b.png", "a\u0000.png", "é".repeat(511) + ".gif")) {
                        entry("unsafe", name)
                    }
                }
                "one" -> entry("opaque:png", "blue cup.PnG")
                "two" -> entry("opaque:gif", "blue_cup.GIF", "image/gif")
                else -> error("unselected directory")
            }
        }
        val opened = mutableListOf<String>()
        val files = runBlocking {
            readEmojiFolder(tree, ::children) { uri ->
                val id = DocumentsContract.getDocumentId(uri)
                assertEquals(DocumentsContract.buildDocumentUriUsingTree(tree, id), uri)
                opened += id
                ByteArrayInputStream(if (id == "opaque:png") png else gif)
            }
        }
        assertEquals(listOf("opaque:png", "opaque:gif"), opened)
        assertEquals(listOf("\uE000/blue cup.PnG", "😀/blue_cup.GIF"), files.map { it.name })
        assertTrue(files[0].bytes.contentEquals(png) && files[1].bytes.contentEquals(gif))
        val preview = runBlocking { client.previewEmojiFiles(room, files) }
        assertEquals(listOf("blue_cup", "blue_cup_2"), preview.images.map { it.name })
        assertEquals(0, preview.skipped.toInt())

        fun rejected(fill: MatrixCursor.() -> Unit) {
            val failure = runCatching {
                runBlocking {
                    readEmojiFolder(tree, { _, columns -> MatrixCursor(columns).apply(fill) }) { error("must not open") }
                }
            }.exceptionOrNull()
            assertTrue("incomplete or over-budget tree", failure is IOException)
        }
        rejected { entry("root:private", "loop", Document.MIME_TYPE_DIR) }
        rejected { repeat(2049) { entry("ignore", "note.txt") } }
        rejected {
            entry("big", "a.jpg", size = 16L * 1024 * 1024)
            entry("more", "b.png", size = 1)
        }
        rejected { setExtras(android.os.Bundle().apply { putBoolean(DocumentsContract.EXTRA_LOADING, true) }) }
        val truncated = runCatching {
            runBlocking {
                readEmojiFolder(tree, { _, columns ->
                    MatrixCursor(columns).apply { entry("short", "short.png", size = png.size.toLong() + 1) }
                }) { ByteArrayInputStream(png) }
            }
        }.exceptionOrNull()
        assertTrue("the provider ended a stream before its declared length", truncated is IOException)
        val failure = runCatching {
            runBlocking {
                readEmojiFolder(tree, ::children) { uri ->
                    if (DocumentsContract.getDocumentId(uri) == "opaque:png") ByteArrayInputStream(png) else null
                }
            }
        }.exceptionOrNull()
        assertTrue("the first picture alone is not a preview", failure is IOException)
        assertTrue(runBlocking { client.roomPacks(room) }.packs.isEmpty())
    }

    /** Stand in for the clipboard and its provider. Never read or replace the device's clipboard. */
    @Test
    fun importEmojiPicturesFromTheClipboard() {
        val (client, room) = openEmojiZipPicker("pastepics$run")
        val pick = hasTestTag("emoji-paste") and hasText(t("Paste pictures")) and hasStateDescription(t("Paste pictures from the clipboard."))
        app.onNode(pick).performScrollTo().assertIsDisplayed().assertIsEnabled()
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("the picker after cancelling", hasTestTag("add-emoji"))
        val png = picture(64, 48)
        val gif = turningGif()
        val first = Uri.parse("content://gallery/79fe")
        val second = Uri.parse("content://gallery/18bc")
        val short = Uri.parse("content://gallery/short")
        val denied = Uri.parse("content://gallery/denied")
        val large = Uri.parse("content://gallery/large")
        val text = Uri.parse("content://gallery/unrelated")
        fun clip(uri: Uri) = ClipData("pictures", arrayOf("image/png", "image/gif"), ClipData.Item(uri))
        val pair = clip(first).apply { addItem(ClipData.Item(second)) }
        val offer = AtomicReference<ClipData?>()
        val reads = AtomicInteger()
        val lookups = AtomicInteger()
        val opened = AtomicInteger()
        val gone = AtomicBoolean()
        val shown = androidx.compose.runtime.mutableStateOf(true)
        app.runOnUiThread {
            app.activity.setContent {
                SmaltinoTheme {
                    if (shown.value) AddEmoji(
                        client, room, onAdded = { shown.value = false }, onDismiss = { error("unexpected dismissal") },
                        paste = { context ->
                            pasteEmojiPictures(
                                context,
                                current = {
                                    reads.incrementAndGet()
                                    offer.get()
                                },
                                type = { uri ->
                                    lookups.incrementAndGet()
                                    when (uri) {
                                        first, denied, short, large -> "image/png"
                                        second -> "image/gif"
                                        text -> "text/plain"
                                        else -> error("unexpected provider")
                                    }
                                },
                                query = { uri, columns ->
                                    MatrixCursor(columns).apply {
                                        when (uri) {
                                            first -> addRow(arrayOf<Any?>("Album/blue cup.png", png.size))
                                            second -> addRow(arrayOf<Any?>("茶.gif", null))
                                            short -> addRow(arrayOf<Any?>("short.png", png.size + 1))
                                            large -> addRow(arrayOf<Any?>("large.png", 16 * 1024 * 1024))
                                            denied -> throw SecurityException()
                                            else -> error("unsupported content")
                                        }
                                    }
                                },
                                open = { uri ->
                                    opened.incrementAndGet()
                                    check(!gone.get())
                                    when (uri) {
                                        first, short -> ByteArrayInputStream(png)
                                        second -> ByteArrayInputStream(gif)
                                        else -> error("unexpected stream")
                                    }
                                },
                            )
                        },
                    )
                }
            }
        }
        waitFor("the explicit paste action", pick)
        assertEquals(0, reads.get())
        fun paste(data: ClipData?) {
            offer.set(data)
            val before = reads.get()
            app.onNode(pick).performScrollTo().performClick()
            assertEquals(before + 1, reads.get())
        }
        val empty = t("No usable pictures on the clipboard.")
        val failed = t("Could not paste pictures. Check access and copy up to 16 MiB of pictures.")
        fun rejected(data: ClipData?, message: String) {
            paste(data)
            waitFor("no partial or stale preview", hasText(message))
            app.onNodeWithTag("emoji-zip-import").assertDoesNotExist()
            app.onNodeWithTag("emoji-zip-name").assertDoesNotExist()
            app.onNodeWithText(t("Close")).performClick()
            waitFor("the file picker fallback", hasTestTag("emoji-files-pick"))
        }
        rejected(ClipData.newPlainText("text", first.toString()), empty)
        rejected(ClipData.newRawUri("plain URI", first), empty)
        rejected(ClipData("unsupported", arrayOf("image/svg+xml"), ClipData.Item(first)), empty)
        rejected(clip(first).apply { repeat(2048) { addItem(ClipData.Item(first)) } }, failed)
        val own = instrumentation.targetContext.packageName + ".files"
        rejected(clip(Uri.parse("content://$own/picture")).apply {
            addItem(ClipData.Item(Uri.parse("content://0@$own/picture")))
            addItem(ClipData.Item(Uri.fromFile(File(cache, "picture.png"))))
            addItem(ClipData.Item(Uri.parse("https://example.org/picture.png")))
            addItem(ClipData.Item(null, Intent(Intent.ACTION_VIEW), first))
        }, empty)
        assertEquals(0, lookups.get())
        rejected(clip(text), empty)
        assertEquals(1, lookups.get())
        assertEquals(0, opened.get())
        fun preview() {
            paste(pair)
            waitFor("the suggested title", hasTestTag("emoji-zip-name") and hasText(t("Emoji")))
            waitFor("no encryption for uploads", hasText(t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them."), substring = true))
            waitFor("both copied images", hasText(t("Ready to import {count} emoji. Skipped {skipped}.", "count" to 2, "skipped" to 0)))
            waitFor("the basename only", hasText(":blue_cup:"))
            waitFor("the default for an unusable name", hasText(":emoji:"))
            waitUntil("both thumbnails decoded") { app.onAllNodes(hasTestTag("emoji-zip-picture")).fetchSemanticsNodes().size == 2 }
            assertTrue(runBlocking { client.roomPacks(room) }.packs.isEmpty())
        }
        preview()
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("another paste", pick)
        rejected(null, empty)
        for (last in listOf(denied, short, large)) {
            rejected(clip(first).apply { addItem(ClipData.Item(last)) }, failed)
        }
        preview()
        shot("emoji-clipboard-preview")
        val before = reads.get()
        val streams = opened.get()
        offer.set(null)
        gone.set(true)
        app.onNodeWithTag("emoji-zip-name").performTextReplacement("Cups")
        app.onNode(hasTestTag("emoji-zip-import") and hasStateDescription(packNotice)).assertIsEnabled().performClick()
        waitUntil("only confirmation writes the room pack") { !shown.value }
        assertEquals(before, reads.get())
        assertEquals(streams, opened.get())
        val pack = runBlocking { client.roomPacks(room) }.packs.single()
        assertEquals("Cups", pack.name)
        assertEquals(2, pack.images.size)
        assertEquals(mapOf("blue_cup" to "image/png", "emoji" to "image/gif"), pack.images.associate { it.name to it.mime })
    }

    /** As in emoji-names.zip, both manifests come after the pictures they name. */
    @Test
    fun importEmojiZipWithManifestNames() {
        val (client, room) = openEmojiZipPicker("zipnames$run")
        offerEmojiZip(
            "emoji-names.zip",
            "images/79fe.png" to picture(64, 48),
            "18bc.gif" to turningGif(),
            "pack.json" to """{"pack":{},"files":{"blue_cup":"images/79fe.png"}}""".toByteArray(),
            "meta.json" to """{"metaVersion":2,"emojis":[{"fileName":"18bc.gif","downloaded":true,"emoji":{"name":"clay-cat","type":"image/gif"}}]}""".toByteArray(),
        )
        app.onNodeWithTag("emoji-zip-pick").performClick()
        waitFor("the suggested pack name", hasTestTag("emoji-zip-name") and hasText("emoji-names"))
        waitFor("neither manifest counts as skipped", hasText(t("Ready to import {count} emoji. Skipped {skipped}.", "count" to 2, "skipped" to 0)))
        waitFor("the name from pack.json", hasText(":blue_cup:"))
        waitFor("the name from meta.json", hasText(":clay-cat:"))
        waitUntil("both thumbnails decoded") { app.onAllNodes(hasTestTag("emoji-zip-picture")).fetchSemanticsNodes().size == 2 }
        assertTrue(runBlocking { client.roomPacks(room) }.packs.isEmpty())
        shot("emoji-zip-manifest-names")
        app.onNodeWithTag("emoji-zip-import").assertIsEnabled().performClick()
        waitFor("the imported pack in the picker", hasText("emoji-names"))
        waitFor("the nested image by its shortcode", hasContentDescription(":blue_cup:"))
        waitFor("the GIF by its shortcode", hasContentDescription(":clay-cat:"))
        val pack = runBlocking { client.roomPacks(room) }.packs.single()
        assertEquals("emoji-names", pack.name)
        assertEquals(2, pack.images.size)
        assertEquals(mapOf("blue_cup" to "image/png", "clay-cat" to "image/gif"), pack.images.associate { it.name to it.mime })
    }

    /** A ZIP is previewed locally. Only confirmation creates the named room pack. */
    @Test
    fun importEmojiZipFromThePicker() {
        val (client, room) = openEmojiZipPicker("zip$run")
        val file = offerEmojiZip(
            "Slack.zip",
            "./wave.png" to picture(32, 32),
            "custom/party-cat.gif" to turningGif(),
            "README.txt" to "Slack".toByteArray(),
        )
        fun preview() {
            app.onNodeWithTag("emoji-zip-pick").performClick()
            waitFor("the pack named for the ZIP", hasTestTag("emoji-zip-name") and hasText("Slack"))
        }
        preview()
        waitFor("the upload warning", hasText(t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them."), substring = true))
        waitFor("what can be imported", hasText(t("Ready to import {count} emoji. Skipped {skipped}.", "count" to 2, "skipped" to 1)))
        waitFor("the first name", hasText(":party-cat:"))
        waitFor("the second name", hasText(":wave:"))
        waitUntil("both thumbnails decoded") { app.onAllNodes(hasTestTag("emoji-zip-picture")).fetchSemanticsNodes().size == 2 }
        // The preview keeps the order of the ZIP entries, with the GIF after the PNG.
        assertTurning("the local preview", app.onAllNodes(hasTestTag("emoji-zip-picture"))[1])
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("back at Add emoji", hasTestTag("emoji-zip-pick"))
        assertTrue(runBlocking { client.emoticonPacks(room) }.none { it.roomId == room })
        preview()
        // The document need not still be there when the user confirms.
        assertTrue(file.delete())
        app.onNodeWithTag("emoji-zip-name").performTextReplacement("   ")
        app.onNodeWithTag("emoji-zip-import").assertIsNotEnabled()
        val fullName = "🍵".repeat(80)
        app.onNodeWithTag("emoji-zip-name").performTextReplacement(" $fullName ")
        app.onNodeWithTag("emoji-zip-import").assertIsEnabled()
        app.onNodeWithTag("emoji-zip-name").performTextReplacement("${fullName}a")
        waitFor("the length limit", hasText(t("Use up to 80 characters.")))
        app.onNodeWithTag("emoji-zip-import").assertIsNotEnabled()
        app.onNodeWithTag("emoji-zip-name").performTextReplacement("  Firing  ")
        app.onNodeWithTag("emoji-zip-import").performClick()
        waitFor("the new room pack", hasText("Firing"))
        val pack = runBlocking { client.emoticonPacks(room) }.single { it.roomId == room }
        assertEquals("Firing", pack.name)
        assertEquals(setOf("wave", "party-cat"), pack.images.map { it.name }.toSet())
        waitFor("the emoji ready to use", hasContentDescription(":wave:"))
        waitFor("the animated emoji", hasContentDescription(":party-cat:"))
        val cat = app.onNodeWithContentDescription(":party-cat:")
        assertTurning("the emoji in the picker", cat)
        cat.performClick()
        waitFor("its name in the box", hasTestTag("composer") and hasText(":party-cat:"))
        app.onNodeWithTag("composer").performTextReplacement(":party-cat: fresh glaze")
        send()
        waitUntil("its picture in the message") {
            app.onAllNodes(hasTestTag("emoji-picture"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        assertTurning("the inline emoji", app.onNodeWithTag("emoji-picture", useUnmergedTree = true))

        app.onNode(hasText(":party-cat: fresh glaze", substring = true)).performTouchInput { longClick() }
        waitFor("the way to more reactions", hasContentDescription(t("More reactions")))
        app.onNodeWithContentDescription(t("More reactions")).performClick()
        waitFor("the imported emoji among the reactions", hasContentDescription(":party-cat:"))
        app.onNodeWithContentDescription(":party-cat:").performClick()
        waitFor("the reaction", hasContentDescription("${t("Custom emoji")} 1"))
        waitUntil("the picture in the reaction") {
            app.onAllNodes(hasTestTag("custom-emoji"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        assertTurning("the reaction", app.onNodeWithTag("custom-emoji", useUnmergedTree = true))
    }

    /** A JPEG of the given size, as a camera makes one. */
    private fun photo(width: Int, height: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.rgb(60, 160, 90))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
    }

    /** A photo larger than 2048 pixels goes smaller, unless that is switched off; then it goes as it is. */
    @Test
    fun photosAreSentSmallerUnlessSwitchedOff() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Photos", listOf(kai), true, null) }
        waitFor("the invitation in the list", hasText("Photos"))
        app.onNodeWithText("Photos").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        // (Kept: a timeline nobody holds stops telling.)
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun pictures() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }
        val sendPhoto = {
            answer(Intent.ACTION_GET_CONTENT, atHand("field.jpg", photo(3000, 2000)))
            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-files").performClick()
            waitFor("the picked photo, named", hasText("field.jpg", substring = true))
            send()
        }
        sendPhoto()
        waitUntil("the photo at lea, smaller") {
            pictures().any { it.filename == "field.jpg" && it.mime == "image/jpeg" && it.width == 2048u && it.height == 1365u }
        }

        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the list", hasTestTag("me"))
        openSettings(SettingsPage.CONVERSATIONS)
        waitFor("the choice", hasTestTag("send-smaller-off"))
        app.onNodeWithTag("send-smaller-off").performScrollTo().performClick()
        waitFor("switched off", hasTestTag("send-smaller-on"))
        leaveSettings()
        waitFor("the list", hasText("Photos"))
        app.onNodeWithText("Photos").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        sendPhoto()
        waitUntil("the photo at lea, as it is") {
            pictures().any { it.filename == "field.jpg" && it.width == 3000u && it.height == 2000u }
        }
        // But a HEIC photo, as an iPhone's camera makes them, goes as JPEG all the same, at
        // its full size: browsers other than Safari cannot show HEIC. (field.heic was made
        // from a picture of 1200 by 800 with macOS's sips.)
        val heic = instrumentation.context.assets.open("field.heic").use { it.readBytes() }
        answer(Intent.ACTION_GET_CONTENT, atHand("kiln.heic", heic))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the picked HEIC photo, named as a JPEG", hasText("kiln.jpg", substring = true))
        send()
        waitUntil("the HEIC photo at lea, a JPEG at its full size") {
            pictures().any { it.filename == "kiln.jpg" && it.mime == "image/jpeg" && it.width == 1200u && it.height == 800u }
        }
        // As it was before this test.
        net.oele.smaltino.ui.Sending.choose(instrumentation.targetContext, true)
        leas.close()
    }

    /**
     * An SVG drawing goes with a PNG of it as its small version, which servers do not make of
     * SVG, and with the size it says it has; in an encrypted room and in one without
     * encryption. One that came without a small version (another app's) is drawn here as it is
     * shown, also without a size of its own: as a picture, in which nothing it names elsewhere
     * is fetched (a picture from elsewhere over the whole of it would hide its colours). As on
     * the web (web/e2e/chat.spec.ts) and iOS (MediaTests).
     */
    @Test
    fun anSvgDrawingIsShownAsAPicture() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        for ((title, encrypted) in listOf("Drawings" to true, "Sketches" to false)) {
            val room = runBlocking { lea.createRoom(title, listOf(kai), encrypted, null) }
            waitFor("the invitation to $title in the list", hasText(title))
            app.onNodeWithText(title).performClick()
            waitFor("the offer to join $title", hasTestTag("accept"))
            app.onNodeWithTag("accept").performClick()
            waitFor("the conversation $title", hasTestTag("composer"))
            val seen = AtomicReference<List<TimelineItem>>(emptyList())
            // (Kept: a timeline nobody holds stops telling.)
            val leas = runBlocking {
                lea.openTimeline(
                    room,
                    object : TimelineListener {
                        override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                    },
                )
            }.kept()
            fun drawing(name: String) = seen.get().filterIsInstance<TimelineItem.Event>()
                .firstNotNullOfOrNull { event -> (event.body as? EventBody.Media)?.takeIf { it.filename == name && event.eventId != null } }

            // Sent from here: the drawing as it was, its size, and a PNG of 800 by 400.
            answer(Intent.ACTION_GET_CONTENT, atHand("drawing.svg", SVG_DRAWING.toByteArray()))
            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-files").performClick()
            waitFor("the picked drawing, named", hasText("drawing.svg", substring = true))
            send()
            waitUntil("the drawing at lea, in $title") { drawing("drawing.svg") != null }
            val sent = drawing("drawing.svg")!!
            assertEquals("the drawing's type, size and small version in $title", listOf("image/svg+xml", 120u, 60u, true), listOf(sent.mime, sent.width, sent.height, sent.thumbnail != null))
            assertEquals("the drawing as it was", SVG_DRAWING, runBlocking { lea.media(sent.source, false) }.decodeToString())
            val small = runBlocking { lea.media(sent.thumbnail!!, false) }
            val read = BitmapFactory.Options().apply { inJustDecodeBounds = true }.also { BitmapFactory.decodeByteArray(small, 0, small.size, it) }
            assertEquals("its small version, a PNG", listOf("image/png", 800, 400), listOf(read.outMimeType, read.outWidth, read.outHeight))

            // From another app, without a small version or a size of its own.
            runBlocking { leas.sendFile(Attachment("elsewhere.svg", "image/svg+xml", SVG_HOSTILE.toByteArray(), null, null, null, null, null, null)) }
            waitUntil("the other drawing at lea, in $title") { drawing("elsewhere.svg") != null }
            assertTrue("sent without a small version", drawing("elsewhere.svg")!!.thumbnail == null)

            for (name in listOf("drawing.svg", "elsewhere.svg")) {
                val tile = hasContentDescription(t("Picture: {name}", "name" to name))
                // (That it is with the one who sent it does not say that it has come here.)
                waitUntil("$name in $title, come") { runCatching { app.onNodeWithTag("messages").performScrollToNode(tile) }.isSuccess }
                waitFor("$name in $title, shown", tile)
                app.waitForIdle()
                val drawn = app.onNode(tile).captureToImage().asAndroidBitmap()
                val left = drawn.getPixel(drawn.width / 4, drawn.height / 2)
                val right = drawn.getPixel(drawn.width * 3 / 4, drawn.height / 2)
                assertTrue("red on the left of $name in $title: ${hex(left)}", Color.red(left) > 230 && Color.green(left) < 25 && Color.blue(left) < 25)
                assertTrue("blue on the right of $name in $title: ${hex(right)}", Color.blue(right) > 230 && Color.red(right) < 25 && Color.green(right) < 25)
            }
            // By itself, drawn as large as a picture is sent.
            val other = drawing("elsewhere.svg")!!
            app.onNode(hasContentDescription(t("Picture: {name}", "name" to "elsewhere.svg"))).performClick()
            waitFor("the drawing by itself", hasContentDescription(t("{name}, full size", "name" to "elsewhere.svg")))
            waitUntil("the drawing drawn whole") { net.oele.smaltino.ui.Pictures.mediaAtHand(other.source, other.mime, whole = true) != null }
            val whole = net.oele.smaltino.ui.Pictures.mediaAtHand(other.source, other.mime, whole = true)!!
            assertEquals("the drawing by itself", listOf(2048, 1024), listOf(whole.width, whole.height))
            app.onNodeWithContentDescription(t("Back to {room}", "room" to title)).performClick()
            waitUntil("the drawing by itself gone") {
                app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "elsewhere.svg"))).fetchSemanticsNodes().isEmpty()
            }
            leas.close()
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the list", hasTestTag("me"))
        }
    }

    /**
     * What is sent says nothing of where, when and by whom it was made ([withoutNotes]): samples
     * from tests/fixtures/metadata, picked as files, as the server keeps them. A photo made
     * smaller is made anew; with pictures going as they are, each goes as it was but for its
     * metadata, and a turned photo upright. A sound and a video go as they are, but for their
     * tags, place and dates, and a video's timed metadata (where it was, moment by moment, as
     * an iPhone records it, and in fragments). (MediaMetadataTest strips every sample, without
     * a server.)
     */
    @Test
    fun whatIsSentSaysNothingOfWhereWhenAndByWhomItWasMade() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Samples", listOf(kai), true, null) }
        waitFor("the invitation in the list", hasText("Samples"))
        app.onNodeWithText("Samples").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        val samples = instrumentation.context.assets
        val expected = JSONObject(samples.open("expected.json").use { it.readBytes() }.toString(Charsets.UTF_8))
        fun sample(name: String) = samples.open(name).use { it.readBytes() }
        fun holds(bytes: ByteArray, text: String): Boolean {
            val sought = text.toByteArray(Charsets.ISO_8859_1)
            return (0..bytes.size - sought.size).any { at -> sought.indices.all { bytes[at + it] == sought[it] } }
        }
        fun files() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }
        /** The sample `name` as it is to go. */
        fun clean(name: String) = withoutNotes(
            Attachment(name, expected.getJSONObject(name).getString("mime"), sample(name), null, null, null, null, null, null),
        ).bytes
        /** Sends the sample `name` as the file `named`, and gives it as it reached Lea, with its message. */
        fun sent(name: String, named: String): Pair<EventBody.Media, ByteArray> {
            answer(Intent.ACTION_GET_CONTENT, atHand(named, sample(name)))
            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-files").performClick()
            waitFor("the picked $named", hasText(named, substring = true))
            send()
            waitUntil("$named at lea") { files().any { it.filename == named } }
            val file = files().first { it.filename == named }
            val bytes = runBlocking { lea.media(file.source) }
            val forbidden = expected.getJSONObject(name).getJSONArray("forbidden")
            for (index in 0 until forbidden.length()) {
                assertFalse("$named as sent, without \"${forbidden.getString(index)}\"", holds(bytes, forbidden.getString(index)))
            }
            return file to bytes
        }
        try {
            // Made smaller: a new JPEG, which has nothing of the camera's notes.
            sent("exif.jpg", "smaller.jpg")
            net.oele.smaltino.ui.Sending.choose(instrumentation.targetContext, false)
            for (name in listOf("exif.jpg", "text.png", "comment.gif", "moving.webp", "tags.wav", "tags.ogg", "located.mp4", "timed.mov", "timed.mp4")) {
                val (_, bytes) = sent(name, name)
                assertTrue("$name as sent: as it was, but for its metadata", bytes.contentEquals(clean(name)))
            }
            // One whose file is damaged goes in a new one; one that moves is not sent, and why is said.
            for (name in listOf("stray.jpg", "cut.png")) sent(name, name)
            answer(Intent.ACTION_GET_CONTENT, atHand("cut.webp", sample("cut.webp")))
            app.onNode(hasContentDescription(t("Attach"))).performClick()
            app.onNodeWithTag("attach-files").performClick()
            waitFor(
                "why it is not sent",
                hasText(
                    t(
                        "{name} can't be sent: the file is damaged, and private details in it, such as the place, can't be taken out.",
                        "name" to "cut.webp",
                    ),
                    substring = true,
                ),
            )
            // A turned photo goes upright, as it is shown, without even its orientation note.
            val (turned, bytes) = sent("turned.jpg", "turned.jpg")
            assertFalse("no EXIF left", holds(bytes, "Exif\u0000\u0000"))
            assertEquals(48u to 64u, turned.width to turned.height)
        } finally {
            // As it was before this test.
            net.oele.smaltino.ui.Sending.choose(instrumentation.targetContext, true)
            leas.close()
        }
    }

    /**
     * A picture in the room's pack is an emoji of the room's own too: offered first among the
     * emoji, written as its name, drawn as its picture in the message, and reacted with.
     */
    @Test
    fun theRoomsOwnEmojiAreWrittenAndReactedWith() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Glazes", listOf(kai), true, null) }
        runBlocking { lea.addToPack(room, "", "blobcat", picture(32, 32), net.oele.smaltino.core.PackUse.EMOJI) }
        waitFor("the invitation in the list", hasText("Glazes"))
        app.onNodeWithText("Glazes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        // (Kept: a timeline nobody holds stops telling.)
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()

        // (Touched until it opens: right after joining, the box may not be ready for it yet.)
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag("tab-Emoji"))
        app.onNodeWithTag("tab-Emoji").performClick()
        waitFor("the room's own emoji, first", hasContentDescription(":blobcat:"))
        app.onNodeWithTag("pack-notice").assertDoesNotExist()
        shot("picker-own-emoji")
        // A member can use these emoji but cannot import a pack for everyone.
        app.onNodeWithTag("add-emoji").performClick()
        waitFor("a picture just for me", hasTestTag("emoji-picture-pick"))
        app.onNodeWithTag("emoji-zip-pick").assertDoesNotExist()
        app.onNodeWithText(t("Cancel")).performClick()
        waitFor("back to the room's emoji", hasContentDescription(":blobcat:"))
        app.onNode(hasContentDescription(":blobcat:")).performClick()
        waitFor("its name in the box", hasTestTag("composer") and hasText(":blobcat:"))
        app.onNodeWithTag("composer").performTextReplacement(":blobcat: fresh glaze")
        send()
        waitUntil("its picture in the message") {
            app.onAllNodes(hasTestTag("emoji-picture"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        fun sentId() = seen.get().filterIsInstance<TimelineItem.Event>().firstOrNull {
            val body = it.body as? EventBody.Text
            body?.text == ":blobcat: fresh glaze" && body.html?.contains("data-mxc=") == true
        }?.eventId
        waitUntil("the picture at lea") { sentId() != null }
        val target = checkNotNull(sentId())
        shot("own-emoji")

        // A reaction with it.
        app.onNode(hasText(":blobcat: fresh glaze", substring = true)).performTouchInput { longClick() }
        waitFor("the way to more reactions", hasContentDescription(t("More reactions")))
        app.onNode(hasContentDescription(t("More reactions"))).performClick()
        waitFor("the room's own emoji among the reactions", hasContentDescription(":blobcat:"))
        app.onNode(hasContentDescription(":blobcat:")).performClick()
        waitFor("the reaction", hasContentDescription("${t("Custom emoji")} 1"))
        waitUntil("with its picture") {
            app.onAllNodes(hasTestTag("custom-emoji"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        // Even in an encrypted room, the reaction reaches Lea as an annotation with the MXC key.
        val blob = runBlocking { lea.emoticonPacks(room) }.single { it.roomId == room }.images.single { it.name == "blobcat" }.url
        val token = JSONObject(lea.session()).getString("access_token")
        val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/messages?dir=b&limit=20"
        waitUntil("the picture's address and shortcode at Lea") {
            val events = JSONObject(send("GET", path, "", token)).getJSONArray("chunk")
            (0 until events.length()).any { i ->
                val event = events.getJSONObject(i)
                val content = event.optJSONObject("content") ?: return@any false
                val relation = content.optJSONObject("m.relates_to") ?: return@any false
                event.optString("type") == "m.reaction" && event.optString("sender") == kai &&
                    relation.optString("rel_type") == "m.annotation" && relation.optString("event_id") == target &&
                    relation.optString("key") == blob && content.optString("com.beeper.reaction.shortcode") == ":blobcat:"
            }
        }
        leas.close()
    }

    /** 96 pixels square and clear, with an orange disc ([DISC]) 56 across in its middle. */
    private fun clearDisc(): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        android.graphics.Canvas(bitmap).drawCircle(48f, 48f, 28f, android.graphics.Paint().apply { color = DISC })
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Signs in over the API as another device of `name`'s: its access token. */
    private fun tokenOf(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password")
                .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
                .put("password", password),
        ),
    ).getString("access_token")

    /** Whether two colours differ by at most a step or two in each of red, green and blue. */
    private fun alike(one: Int, other: Int) = abs(Color.red(one) - Color.red(other)) <= 2 &&
        abs(Color.green(one) - Color.green(other)) <= 2 && abs(Color.blue(one) - Color.blue(other)) <= 2

    private fun hex(colour: Int) = String.format("#%06x", colour and 0xffffff)

    /**
     * A sticker stands on nothing: through its clear parts the conversation shows, kai's own
     * (sent from the picker) as lea's (sent as Element sends one), in light, dark and black;
     * so does a picture of kai's own with clear parts, its size said or not. (On the web one's
     * own sticker stood on a grey box there, its message's ground, 2026-12-01.) Read off the
     * screen: in a clear corner (the bottom left: the day may float over the top) the
     * conversation's ground, as beside the picture; in the middle the disc. With
     * `-e smaltinoShots 1`, `sticker-own-…` in each.
     */
    @Test
    fun aStickerHasNoGroundBehindItsClearParts() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        val disc = clearDisc()
        val url = runBlocking { lea.uploadForPack("picture", disc).url }
        val room = runBlocking { lea.createRoom("Clear", listOf(kai), false, null) }
        runBlocking { lea.addToPack(room, "", "disc", disc, net.oele.smaltino.core.PackUse.STICKER) }
        signIn("kai$run", "kai-secret-1")
        waitFor("the invitation in the list", hasText("Clear"))
        app.onNodeWithText("Clear").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        // Kai's picture with clear parts, from another of his devices, with its size said and
        // without; then lea's sticker, as Element sends one.
        val kais = tokenOf("kai$run", "kai-secret-1")
        val sends = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/send"
        val info = JSONObject().put("mimetype", "image/png").put("w", 96).put("h", 96).put("size", disc.size)
        val picture = { body: String, about: JSONObject -> JSONObject().put("msgtype", "m.image").put("body", body).put("url", url).put("info", about) }
        send("PUT", "$sends/m.room.message/clear-$run", picture("clear.png", info), kais)
        send("PUT", "$sends/m.room.message/unsized-$run", picture("unsized.png", JSONObject().put("mimetype", "image/png")), kais)
        send("PUT", "$sends/m.sticker/cone-$run", JSONObject().put("body", "a cone").put("url", url).put("info", info), tokenOf("lea$run", "lea-secret-1"))
        waitFor("lea's sticker", hasContentDescription(t("Picture: {name}", "name" to "a cone")))
        // Kai's own sticker, from the room's pack, as the picker sends one.
        touchUntil("the picker's tabs", hasContentDescription(t("Emoji")), hasTestTag("tab-Stickers"))
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("the sticker in the picker", hasTestTag("sticker"))
        app.onNodeWithTag("sticker").performClick()
        waitFor("the sticker, ready above the box", hasTestTag("picked-sticker"))
        app.onNodeWithContentDescription(t("Send")).performClick()
        waitUntil("nothing left above the box") { app.onAllNodes(hasTestTag("picked-sticker")).fetchSemanticsNodes().isEmpty() }
        waitFor("kai's own sticker", hasContentDescription(t("Picture: {name}", "name" to "disc")))
        // It went as a sticker.
        waitUntil("kai's sticker sent as one") {
            val events = JSONObject(send("GET", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/messages?dir=b&limit=20", "", kais))
                .getJSONArray("chunk")
            (0 until events.length()).map { events.getJSONObject(it) }
                .any { it.getString("type") == "m.sticker" && it.getJSONObject("content").optString("body") == "disc" }
        }

        val pictures = listOf(
            "kai's own picture" to "clear.png",
            "kai's own picture of a size not said" to "unsized.png",
            "lea's sticker" to "a cone",
            "kai's own sticker" to "disc",
        )
        val width = app.onRoot().fetchSemanticsNode().boundsInWindow.width
        /** The colour on the screen at a share of the picture's width and height; and beside it, where the conversation is. */
        fun colours(name: String, across: Float, down: Float): Pair<Int, Int> {
            val at = app.onNode(hasContentDescription(t("Picture: {name}", "name" to "$name"))).fetchSemanticsNode().boundsInWindow
            val screen = app.onRoot().captureToImage().asAndroidBitmap()
            val y = (at.top + at.height * down).toInt()
            // (One's own stands at the right, with the conversation to its left; another's the other way.)
            val beside = if (at.left > width - at.right) at.left / 2 else (at.right + width) / 2
            return screen.getPixel((at.left + at.width * across).toInt(), y) to screen.getPixel(beside.toInt(), y)
        }
        val wrong = mutableListOf<String>()
        try {
            app.waitForIdle()
            Thread.sleep(800)
            shotInEach("sticker-own")
            for (brightness in listOf(Brightness.LIGHT, Brightness.DARK, Brightness.BLACK)) {
                app.runOnUiThread { Appearance.choose(app.activity, brightness) }
                app.waitForIdle()
                Thread.sleep(600)
                for ((what, name) in pictures) {
                    app.onNodeWithTag("messages").performScrollToNode(hasContentDescription(t("Picture: {name}", "name" to "$name")))
                    app.waitForIdle()
                    waitUntil("$what (${brightness.id}), drawn") { alike(colours(name, 0.5f, 0.5f).first, DISC) }
                    val (seen, ground) = colours(name, 0.12f, 0.88f)
                    Log.i("smaltino-sticker", "$what (${brightness.id}): ${hex(seen)} in its clear corner, ${hex(ground)} beside it")
                    if (!alike(seen, ground)) wrong += "$what (${brightness.id}): ${hex(seen)} in its clear corner, not the conversation's ${hex(ground)}"
                }
            }
        } finally {
            app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
        }
        assertTrue(wrong.joinToString("\n"), wrong.isEmpty())
    }

    /** What the device keeps of what lies ready to be sent ([LaidReadyKept]): how many lists, and how many files. */
    private fun laidReadyKept(): Pair<Int, Int> {
        LaidReadyKept.settled()
        val context = instrumentation.targetContext
        val lists = context.getSharedPreferences("laid-ready", Context.MODE_PRIVATE).all.size
        val files = File(context.filesDir, "drafts").walkTopDown().count { it.isFile && !it.name.endsWith(".thumb") }
        return lists to files
    }

    /**
     * Signs [kai] in, in a conversation with lea, "Kilns", that has a sticker in its pack, and
     * lays ready in its box a picture and a file from the device, the sticker, and some
     * words. Gives what lea sees of the conversation.
     */
    private fun layReadyInKilns(kai: String): Pair<AtomicReference<List<TimelineItem>>, AutoCloseable> {
        val kaiId = register(kai, "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn(kai, "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Kilns", listOf(kaiId), true, null) }
        waitFor("the invitation in the list", hasText("Kilns"))
        app.onNodeWithText("Kilns").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        runBlocking { lea.addToPack(room, "", "wave", picture(64, 48), net.oele.smaltino.core.PackUse.BOTH) }
        answer(Intent.ACTION_GET_CONTENT, atHand("celadon.png", picture(64, 48)))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the picture, named above the box", hasText("celadon.png", substring = true))
        answer(Intent.ACTION_GET_CONTENT, atHand("glaze.txt", "cobalt 2, potash 30".toByteArray()))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the file, named above the box", hasText("glaze.txt", substring = true))
        app.onNode(hasContentDescription(t("Emoji"))).performClick()
        waitFor("the picker's tabs", hasTestTag("tab-Stickers"))
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("the sticker in the picker", hasTestTag("sticker"))
        app.onNodeWithTag("sticker").performClick()
        waitFor("the sticker, ready above the box", hasTestTag("picked-sticker"))
        app.onNodeWithTag("composer").performTextReplacement("for the kiln")
        return seen to leas
    }

    /**
     * What lies ready beside the words of a draft, files and stickers, is kept on the device:
     * there again, in the same order, after a new start of the app. One taken out
     * is gone after a new start as well; sent, they go as they would have, and are no longer
     * kept; nor is anything after signing out. (A new start as far as what lies ready knows:
     * the app's memory of it wiped, and a new window. The process stays, for the test. The
     * same with `am force-stop`: [layReadyForAForceStop].)
     */
    @Test
    fun whatLiesReadyIsThereAgainAfterANewStart() {
        val (seen, leas) = layReadyInKilns("kai$run")
        fun filesAtLea() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }
        fun top(name: String) = app.onNode(hasText(name, substring = true)).fetchSemanticsNode().boundsInWindow.top
        fun inTheBox() = app.onNodeWithTag("composer").fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        fun shownAbove(tag: String) = app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()
        fun remove(name: String) = app.onNodeWithContentDescription(t("Remove {name}", "name" to name)).assertIsDisplayed().assertIsEnabled()
        fun checkNames() {
            remove("celadon.png")
            remove("glaze.txt")
            remove("wave")
        }
        assertTrue("the picture above the file", top("celadon.png") < top("glaze.txt"))
        checkNames()
        waitUntil("kept: a list, and the picture and the file") { laidReadyKept() == 1 to 2 }

        // A new start: all of it is there again, in order, the picture shown small.
        LaidReadyKept.startedAnew()
        startAgain()
        waitFor("the conversation after a new start", hasTestTag("composer"))
        waitFor("the picture, named above the box", hasText("celadon.png", substring = true))
        waitFor("shown small", hasTestTag("picked-picture"))
        waitFor("the file", hasText("glaze.txt", substring = true))
        waitFor("the sticker", hasTestTag("picked-sticker"))
        assertTrue("the picture above the file still", top("celadon.png") < top("glaze.txt"))
        assertEquals("for the kiln", inTheBox())
        checkNames()

        // The file taken out by name, still by the button in its own row.
        val glaze = app.onNode(hasText("glaze.txt", substring = true)).fetchSemanticsNode().boundsInWindow
        val takeOut = remove("glaze.txt")
        assertTrue("a way to take the file out", takeOut.fetchSemanticsNode().boundsInWindow.center.y in glaze.top..glaze.bottom)
        takeOut.performClick()
        waitUntil("the file gone") { app.onAllNodes(hasText("glaze.txt", substring = true)).fetchSemanticsNodes().isEmpty() }
        waitUntil("kept: the picture alone") { laidReadyKept() == 1 to 1 }

        // A file named like the sticker, and another whose name already has a number.
        val files = ClipData.newRawUri("files", atHand("wave", byteArrayOf(1)))
        files.addItem(ClipData.Item(atHand("wave (1)", byteArrayOf(2, 3))))
        intending(hasAction(Intent.ACTION_GET_CONTENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().apply { clipData = files }))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the second file", hasText("wave (1) (2 B)"))
        fun numbered() {
            remove("celadon.png (1)")
            remove("wave (2)")
            remove("wave (1) (3)")
            remove("wave (4)")
        }
        numbered()
        waitUntil("the three files kept") { laidReadyKept() == 1 to 3 }
        LaidReadyKept.startedAnew()
        startAgain()
        waitFor("the conversation after another new start", hasTestTag("composer"))
        waitFor("the picture, named above the box", hasText("celadon.png", substring = true))
        waitFor("the sticker", hasTestTag("picked-sticker"))
        assertTrue("the file not back", app.onAllNodes(hasText("glaze.txt", substring = true)).fetchSemanticsNodes().isEmpty())
        numbered()
        remove("wave (2)").performClick()
        waitFor("the sticker still there by its own name", hasTestTag("picked-sticker") and hasAnyDescendant(hasContentDescription(t("Remove {name}", "name" to "wave"))))
        assertTrue("only the unnumbered file removed", app.onAllNodes(hasText("wave (1 B)")).fetchSemanticsNodes().isEmpty())
        remove("wave (1)").performClick()
        waitUntil("the two files gone") { laidReadyKept() == 1 to 1 }
        remove("celadon.png")
        remove("wave")

        // The same sticker picked once more has a cross of its own, which takes out just that one.
        app.onNode(hasContentDescription(t("Emoji"))).performClick()
        waitFor("the picker back", hasTestTag("tab-Stickers"))
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("the same sticker in the picker", hasTestTag("sticker"))
        app.onNodeWithTag("sticker").performClick()
        waitFor("the second copy in the box", hasContentDescription(t("Remove {name}", "name" to "wave (3)")))
        remove("wave (2)")
        remove("wave (3)").performClick()
        waitFor("the first copy still there", hasContentDescription(t("Remove {name}", "name" to "wave")))
        remove("celadon.png")

        // Sent as they would have been: the picture with the words under it, the sticker.
        // (Not `keyboardSettled`, which asks the first window: gone since the new start.)
        app.waitForIdle()
        send()
        waitUntil("the picture at lea, with the words") {
            filesAtLea().any { it.media == MediaKind.IMAGE && it.filename == "celadon.png" && it.text == "for the kiln" && it.width == 64u }
        }
        waitUntil("the sticker at lea") { filesAtLea().any { it.media == MediaKind.IMAGE && it.filename == "wave" } }
        waitUntil("nothing left above the box") { !shownAbove("picked-picture") && !shownAbove("picked-sticker") }
        waitUntil("nothing kept") { laidReadyKept() == 0 to 0 }
        LaidReadyKept.startedAnew()
        startAgain()
        waitFor("the conversation once more", hasTestTag("composer"))
        waitFor("the picture sent", hasContentDescription(t("Picture: {name}", "name" to "for the kiln")))
        assertTrue("nothing back above the box", !shownAbove("picked-picture") && !shownAbove("picked-sticker"))

        // Laid ready again, and signed out: nothing is kept.
        answer(Intent.ACTION_GET_CONTENT, atHand("celadon.png", picture(64, 48)))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the picture, named above the box", hasText("celadon.png", substring = true))
        waitUntil("kept again") { laidReadyKept() == 1 to 1 }
        app.onNodeWithContentDescription(t("Remove")).assertIsDisplayed().assertIsEnabled()
        runBlocking { account.signOut() }
        waitFor("the sign-in form", signedOutBy)
        waitUntil("nothing kept after signing out") { laidReadyKept() == 0 to 0 }
        leas.close()
    }

    /**
     * Not in the usual runs: the first half of the check of a real new start, with `am
     * force-stop` (`-e smaltinoLaidUser NAME`). Lays a picture, a file, a sticker and words
     * ready for NAME, and leaves the app so, signed in, for what is checked from outside.
     */
    @Test
    fun layReadyForAForceStop() {
        val kai = InstrumentationRegistry.getArguments().getString("smaltinoLaidUser")
        assumeTrue("only with -e smaltinoLaidUser", kai != null)
        layReadyInKilns(kai!!).second.close()
        waitUntil("kept: a list, and the picture and the file") { laidReadyKept() == 1 to 2 }
    }

    @Test
    fun sendAPictureLookAtItAndKeepAFile() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Glazes", listOf(kai), true, null) }
        waitFor("the invitation in the list", hasText("Glazes"))
        app.onNodeWithText("Glazes").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()
        fun filesAtLea() = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }

        // Stickers: lea, whose room it is, puts a picture in its pack; kai sends it with a touch.
        runBlocking { lea.addToPack(room, "", "wave", picture(64, 48), net.oele.smaltino.core.PackUse.BOTH) }
        // One picker for all that goes into a message besides words. Emoji first: one that
        // is picked goes into what is being written, and the picker stays for more.
        app.onNode(hasContentDescription(t("Emoji"))).performClick()
        // (It opens on the tab used last, which an earlier test may have left elsewhere.)
        waitFor("the picker's tabs", hasTestTag("tab-Emoji"))
        app.onNodeWithTag("tab-Emoji").performClick()
        waitFor("the emoji, on the first tab", hasContentDescription("grinning face"))
        shot("picker-emoji")
        // It stands under the box, in the keyboard's place, and the box stays in sight
        // above it: what is picked is seen going in.
        val writing = app.onNodeWithTag("composer").fetchSemanticsNode().boundsInWindow
        val picking = app.onNodeWithTag("tab-Emoji").fetchSemanticsNode().boundsInWindow
        assertTrue("the box at ${writing.bottom}, above the picker at ${picking.top}", writing.bottom <= picking.top)
        // (Picked before, it is also among those picked most often, first.)
        app.onAllNodes(hasContentDescription("grinning face")).onFirst().performClick()
        app.onAllNodes(hasContentDescription("grinning face")).onFirst().performClick()
        waitFor("both in the box", hasTestTag("composer") and hasText("😀😀"))
        // Writing in the box brings the keyboard, which puts the picker away: one or the
        // other, as in WhatsApp. The button brings it back.
        app.onNodeWithTag("composer").performTextReplacement("")
        waitUntil("the picker away for the keyboard") { app.onAllNodes(hasTestTag("tab-Stickers")).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasContentDescription(t("Emoji"))).performClick()
        waitFor("the picker back", hasTestTag("tab-Stickers"))
        app.onNodeWithTag("tab-Stickers").performClick()
        waitFor("the sticker in the picker", hasTestTag("sticker"))
        // Each pack under its name, a heading to TalkBack as the emoji's groups are: the
        // room's pack under the room's name.
        assertTrue(
            "the room's pack under its name, a heading",
            app.onAllNodes(hasText("Glazes") and isHeading() and hasAnyAncestor(hasTestTag("picker"))).fetchSemanticsNodes().isNotEmpty(),
        )
        shot("stickers")
        // Chosen, it lies ready above the box and the picker has gone; nothing is sent
        // until it is sent.
        app.onNodeWithTag("sticker").performClick()
        waitUntil("the picker gone") { app.onAllNodes(hasTestTag("sticker")).fetchSemanticsNodes().isEmpty() }
        waitFor("the sticker, ready above the box", hasTestTag("picked-sticker"))
        assertTrue("not sent yet", filesAtLea().none { it.filename == "wave" })
        // It waits with its conversation, as words do: left and come back to, it lies ready still.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitUntil("the conversation left") { app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithText("Glazes").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("the sticker, still ready above the box", hasTestTag("picked-sticker"))
        assertTrue("and still not sent", filesAtLea().none { it.filename == "wave" })
        // Another can be added to it: the way to the stickers is still there.
        assertTrue("the picker is still on offer", app.onAllNodes(hasContentDescription(t("Emoji"))).fetchSemanticsNodes().isNotEmpty())
        app.onNodeWithContentDescription(t("Send")).performClick()
        waitUntil("the sticker at lea") { filesAtLea().any { it.media == MediaKind.IMAGE && it.filename == "wave" } }
        waitUntil("nothing left above the box") { app.onAllNodes(hasTestTag("picked-sticker")).fetchSemanticsNodes().isEmpty() }
        // The stickers that come with the app go into kai's own pack, which is there in
        // any room, with whom they are owed to.
        // The picker opens on the tab it was last used on: the stickers, with no touch on their tab.
        app.onNode(hasContentDescription(t("Emoji"))).performClick()
        waitFor("the offer of the stickers that come with the app", hasTestTag("add-openmoji"))
        app.onNodeWithTag("add-openmoji").performClick()
        waitUntil("the stickers that come with the app, in kai's own pack") {
            app.onAllNodes(hasTestTag("sticker")).fetchSemanticsNodes().size >= 20
        }
        waitFor("whom they are owed to", hasText("All emojis designed by OpenMoji", substring = true))
        shot("openmoji")
        back()
        waitUntil("the picker gone again") { app.onAllNodes(hasTestTag("sticker")).fetchSemanticsNodes().isEmpty() }

        // A picture from this device: picked, named above the box, sent with words under it.
        answer(Intent.ACTION_GET_CONTENT, atHand("celadon.png", picture(64, 48)))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the picked file, named", hasText("celadon.png", substring = true))
        app.onNodeWithTag("composer").performTextReplacement("the new celadon")
        shot("picked")
        send()
        waitUntil("the picture at lea, with its size and its words") {
            filesAtLea().any {
                it.media == MediaKind.IMAGE && it.filename == "celadon.png" && it.text == "the new celadon" &&
                    it.width == 64u && it.height == 48u
            }
        }
        waitFor("the picture here", hasContentDescription(t("Picture: {name}", "name" to "the new celadon")))
        // With words under it, it is on the message's ground, drawn no larger than it is.
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val screen = app.onRoot().fetchSemanticsNode().boundsInWindow
        val celadon = app.onNode(hasContentDescription(t("Picture: {name}", "name" to "the new celadon"))).fetchSemanticsNode().boundsInWindow
        assertTrue("the picture ${celadon.width} wide, of 64", abs(celadon.width - 64 * dp) < 2 * dp)

        // A photo taken from the app: the camera app writes it where the app asks. Its
        // orientation note says to turn it a quarter: it goes upright, 48 by 64.
        instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, Manifest.permission.CAMERA)
        val turned = File(cache, "turned.jpg").also { file ->
            val sideways = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(200, 120, 30)) }
            file.outputStream().use { sideways.compress(Bitmap.CompressFormat.JPEG, 90, it) }
            android.media.ExifInterface(file.path).apply {
                setAttribute(android.media.ExifInterface.TAG_ORIENTATION, android.media.ExifInterface.ORIENTATION_ROTATE_90.toString())
                saveAttributes()
            }
        }.readBytes()
        intending(hasAction(MediaStore.ACTION_IMAGE_CAPTURE)).respondWithFunction { asked ->
            @Suppress("DEPRECATION")
            val out = asked.getParcelableExtra<Uri>(MediaStore.EXTRA_OUTPUT)!!
            instrumentation.targetContext.contentResolver.openOutputStream(out)!!.use { it.write(turned) }
            Instrumentation.ActivityResult(Activity.RESULT_OK, null)
        }
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-photo").performClick()
        waitFor("the photo, named", hasText("photo-", substring = true))
        send()
        waitUntil("the photo at lea, upright") {
            filesAtLea().any { it.media == MediaKind.IMAGE && it.filename.startsWith("photo-") && it.width == 48u && it.height == 64u }
        }

        // A video from this device goes with its shape, its length and its first picture,
        // which the other side shows before it plays it.
        val clip = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        answer(Intent.ACTION_GET_CONTENT, atHand("kiln.mp4", clip))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the picked video, named", hasText("kiln.mp4", substring = true))
        send()
        waitUntil("the video at lea, with its shape, length and still picture") {
            filesAtLea().any {
                it.media == MediaKind.VIDEO && it.filename == "kiln.mp4" && it.width == 64u && it.height == 48u &&
                    (it.duration ?: 0uL) in 500uL..1500uL && it.thumbnail != null
            }
        }
        waitFor("the video here, with its length", hasContentDescription(t("Play video: {name}", "name" to "kiln.mp4") + ", 0:01"))
        // By itself it stands without a ground, as wide as a ground may be (78% of the
        // screen), on the right as the user's own, with its time on it, as in Element X.
        val kiln = app.onNode(hasContentDescription(t("Play video: {name}", "name" to "kiln.mp4") + ", 0:01")).fetchSemanticsNode().boundsInWindow
        assertTrue("the video ${kiln.width} wide of ${screen.width}", abs(kiln.width - screen.width * 0.78f) < 3 * dp)
        assertTrue("the video ending at ${kiln.right} of ${screen.width}", kiln.right > screen.width * 0.9f)
        assertTrue("the time on the video", timesOn(kiln))

        // A touch shows it by itself. (It is above the photo and the video by now, and may
        // have gone up out of sight past the conversation's top: what a touch on it does is
        // asked of it directly, here and below, so that the conversation stays at its end,
        // where what comes next arrives in sight.)
        val touchCeladon = { app.onNode(hasContentDescription(t("Picture: {name}", "name" to "the new celadon"))).performSemanticsAction(SemanticsActions.OnClick) }
        touchCeladon()
        waitFor("the picture by itself", hasContentDescription(t("{name}, full size", "name" to "the new celadon")))
        shot("viewer")
        // A short pull lets it spring back; swiped away, it is gone, and so is its screen.
        app.onNode(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).performTouchInput {
            down(center)
            moveBy(Offset(40f, 20f))
            up()
        }
        app.waitForIdle()
        waitFor("the picture still by itself", hasContentDescription(t("{name}, full size", "name" to "the new celadon")))
        // A double tap makes it larger, and then a swipe moves it instead of closing it;
        // another double tap brings back the size that fits, and a vertical swipe closes it.
        app.onNode(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).performTouchInput { doubleClick() }
        app.waitForIdle()
        app.onNode(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).performTouchInput { swipeLeft() }
        app.waitForIdle()
        waitFor("the picture still by itself, larger", hasContentDescription(t("{name}, full size", "name" to "the new celadon")))
        app.onNode(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).performTouchInput { doubleClick() }
        app.waitForIdle()
        app.onNode(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).performTouchInput { swipeDown() }
        waitUntil("the picture by itself gone") {
            app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).fetchSemanticsNodes().isEmpty()
        }
        // Over it, a bar as in Element X: back, named after the
        // conversation it leads back to; sharing it, its details, keeping it.
        touchCeladon()
        waitFor("the picture by itself again", hasContentDescription(t("{name}, full size", "name" to "the new celadon")))
        waitFor("back, to the conversation", hasContentDescription(t("Back to {room}", "room" to "Glazes")))
        // Beside it who sent it, and when; at the foot what was said under it.
        waitFor("who sent it", hasTestTag("viewer-from") and hasText("kai$run"))
        waitFor("what was said under it", hasTestTag("viewer-caption") and hasText("the new celadon"))
        waitFor("sharing", hasContentDescription(t("Share")))
        waitFor("keeping", hasContentDescription(t("Download")))
        // Its details come up from below: who sent it, its name, kind and size.
        app.onNode(hasContentDescription(t("Details"))).performClick()
        waitFor("its details", hasText(t("Resolution")))
        for (detail in listOf("kai$run", "celadon.png", "image/png", "64 × 48")) {
            waitFor("$detail among its details", hasText(detail))
        }
        shot("viewer-details")
        back()
        waitUntil("its details gone") { app.onAllNodes(hasText(t("Resolution"))).fetchSemanticsNodes().isEmpty() }
        waitFor("the picture by itself still", hasContentDescription(t("{name}, full size", "name" to "the new celadon")))
        // Shared, it is offered to other apps as the picture itself, through Android's
        // share sheet, which the test stands in for.
        intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, null))
        app.onNode(hasContentDescription(t("Share"))).performClick()
        waitUntil("the picture offered to other apps") { Intents.getIntents().any { it.action == Intent.ACTION_CHOOSER } }
        @Suppress("DEPRECATION")
        val offered = Intents.getIntents().last { it.action == Intent.ACTION_CHOOSER }.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        assertTrue("sent on as ${offered.action}, ${offered.type}", offered.action == Intent.ACTION_SEND && offered.type == "image/png")
        @Suppress("DEPRECATION")
        val stream = offered.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)!!
        val handed = instrumentation.targetContext.contentResolver.openInputStream(stream)!!.use { it.readBytes() }
        val decoded = BitmapFactory.decodeByteArray(handed, 0, handed.size)
        assertTrue("the picture handed over, $stream", decoded != null && decoded.width == 64 && decoded.height == 48)
        // Android's own back leads back to the conversation, as the bar's does.
        back()
        waitUntil("the picture by itself gone again") {
            app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).fetchSemanticsNodes().isEmpty()
        }
        touchCeladon()
        waitFor("the picture by itself once more", hasContentDescription(t("Back to {room}", "room" to "Glazes")))
        app.onNode(hasContentDescription(t("Back to {room}", "room" to "Glazes"))).performClick()
        waitUntil("the picture by itself gone once more") {
            app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "the new celadon"))).fetchSemanticsNodes().isEmpty()
        }

        // A GIF from the other side plays in the conversation and by itself: both show it
        // as a picture that moves, not as its first frame.
        val gif = turningGif()
        runBlocking { leas.sendFile(Attachment("turning.gif", "image/gif", gif, 32u, 24u, null, null, null, null)) }
        waitFor("the GIF here", hasContentDescription(t("Picture: {name}", "name" to "turning.gif")))
        waitUntil("the GIF, moving") {
            runCatching { onView(allOf(withContentDescription(t("Picture: {name}", "name" to "turning.gif")), isAssignableFrom(ImageView::class.java))).check(matches(isDisplayed())) }.isSuccess
        }
        // Another's, by itself: on the left; so small a one (32 by 24) no larger than it is, in
        // a place of 48 that can be touched, with its time under it, which would cover it.
        val turning = app.onNode(hasContentDescription(t("Picture: {name}", "name" to "turning.gif"))).fetchSemanticsNode().boundsInWindow
        assertTrue("the GIF's place ${turning.width} wide", turning.width < 49 * dp)
        assertTrue("the GIF at ${turning.left}, on the left", turning.left < screen.width * 0.1f)
        assertTrue("the time under the GIF", !timesOn(turning))
        shot("gif")

        // Words under a picture are drawn as a message's are (they were plain words before,
        // 2026-12-02): a name in them is a pill, by the name of whom it names, without its "@".
        runBlocking { leas.sendFile(Attachment("glaze.png", "image/png", picture(64, 48), 64u, 48u, null, "@kai$run look at this glaze", null, null)) }
        waitFor("the words under lea's picture, the name in them a pill", hasText("kai$run look at this glaze"))
        shot("caption-mention")

        // A file from the other side is named here, and a touch keeps it where the user says.
        val notes = "cone 6, slow cool".toByteArray()
        runBlocking { leas.sendFile(Attachment("firing.txt", "text/plain", notes, null, null, null, null, null, null)) }
        waitFor("the file, named, with its kind and size", hasTestTag("file-row") and hasText("firing.txt", substring = true) and hasText("TXT · 17 B", substring = true))
        shot("file")
        val kept = File(cache, "kept-$run.txt")
        answer(Intent.ACTION_CREATE_DOCUMENT, atHand(kept.name))
        app.onNode(hasText("firing.txt", substring = true)).performClick()
        waitUntil("the file kept, as it was sent") { kept.isFile && kept.readBytes().contentEquals(notes) }

        // A voice message from the other side, drawn as its loudness: it plays, and is
        // over at its end; a touch near the end of the bars plays it from there.
        runBlocking {
            leas.sendFile(
                Attachment("voice.wav", "audio/wav", tone(seconds = 1), null, null, 1000uL, null, null, listOf(0.2f, 0.8f, 0.4f)),
            )
        }
        waitFor("the voice message", hasContentDescription("${t("Voice message")}, 0:01"))
        waitFor("its loudness", hasTestTag("waveform"))
        shot("voice")
        app.onNode(hasContentDescription(t("Play"))).performClick()
        waitFor("it playing", hasContentDescription(t("Pause")))
        waitFor("it over", hasContentDescription(t("Play")))
        app.onNodeWithTag("waveform").performTouchInput { click(Offset(width * 0.8f, centerY)) }
        waitFor("it playing from there", hasContentDescription(t("Pause")))
        waitFor("and over again", hasContentDescription(t("Play")))
        // Faster, as Element X has it: a touch goes to the next speed, kept for the next.
        app.onNodeWithTag("voice-speed").performClick()
        waitFor("the next speed", hasContentDescription(t("Playback speed: {speed}", "speed" to "1.5×")))
        assertTrue("1.5 times as fast", net.oele.smaltino.ui.Sounds.speed == 1.5f)
        app.onNodeWithTag("voice-speed").performClick()
        app.onNodeWithTag("voice-speed").performClick()
        app.onNodeWithTag("voice-speed").performClick()
        waitFor("round again", hasContentDescription(t("Playback speed: {speed}", "speed" to "1×")))

        // A video from the other side shows its still picture with a play button over it,
        // and plays with Android's own player when touched.
        val film = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        runBlocking { leas.sendFile(Attachment("second.mp4", "video/mp4", film, 64u, 48u, 1000uL, null, null, null)) }
        waitFor("the video, shown", hasContentDescription(t("Play video: {name}", "name" to "second.mp4") + ", 0:01"))
        shot("video")
        touchUntil("the video playing", hasContentDescription(t("Play video: {name}", "name" to "second.mp4") + ", 0:01"), hasContentDescription(t("{name}, playing", "name" to "second.mp4")))
        // As large as fits, though it is 64 by 48 pixels: the controls are as wide as the
        // player, and in one that small there was no room for the slider.
        val stage = app.onNodeWithTag("video-stage").fetchSemanticsNode().boundsInRoot
        val fit = minOf(stage.width / 64f, stage.height / 48f)
        waitUntil("the video as large as fits in $stage") {
            app.runOnUiThread {
                val player = WindowInspector.getGlobalWindowViews().asSequence()
                    .flatMap { it.allViews }.filterIsInstance<VideoView>().single()
                abs(player.width - 64 * fit) < 2f && abs(player.height - 48 * fit) < 2f
            }
        }
        // Its details say how it is coded, as Android reads it.
        app.onNode(hasContentDescription(t("Details"))).performClick()
        waitFor("how the video is coded", hasText(t("Video coding")))
        waitFor("its length among its details", hasText("0:01"))
        shot("video-details")
        back()
        waitUntil("the video's details gone") { app.onAllNodes(hasText(t("Video coding"))).fetchSemanticsNodes().isEmpty() }
        app.onNode(hasContentDescription(t("Back to {room}", "room" to "Glazes"))).performClick()
        waitUntil("the video gone") {
            app.onAllNodes(hasContentDescription(t("{name}, playing", "name" to "second.mp4"))).fetchSemanticsNodes().isEmpty()
        }
        leas.close()
    }

    /** From either list the same swipe goes to the same file, skipping ordinary attachments. */
    @Test
    fun swipingBetweenPicturesAndVideos() {
        val una = register("una$run", "una-secret-1")
        register("vos$run", "vos-secret-1")
        val vos = peer("vos$run", "vos-secret-1")
        val room = runBlocking { vos.createRoom("Tiles", listOf(una), true, null) }
        signIn("una$run", "una-secret-1")
        waitFor("the invitation", hasText("Tiles"))
        app.onNodeWithText("Tiles").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val timeline = runBlocking {
            vos.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} })
        }.kept()
        val film = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        runBlocking {
            timeline.sendFile(Attachment("first.png", "image/png", picture(64, 48), 64u, 48u, null, null, null, null))
            timeline.sendFile(Attachment("notes.txt", "text/plain", "notes".toByteArray(), null, null, null, null, null, null))
            timeline.sendFile(Attachment("middle.mp4", "video/mp4", film, 64u, 48u, 1000uL, null, null, null))
            timeline.sendFile(Attachment("last.png", "image/png", picture(80, 60), 80u, 60u, null, null, null, null))
        }
        val first = hasContentDescription(t("{name}, full size", "name" to "first.png"))
        val last = hasContentDescription(t("{name}, full size", "name" to "last.png"))
        val playing = hasContentDescription(t("{name}, playing", "name" to "middle.mp4"))
        val next = hasContentDescription(t("Next picture or video"))
        val previous = hasContentDescription(t("Previous picture or video"))
        waitFor("the latest picture in the conversation", hasContentDescription(t("Picture: {name}", "name" to "last.png")))
        touchUntil("the latest picture", hasContentDescription(t("Picture: {name}", "name" to "last.png")), last)
        // Both ways are there for TalkBack, the one past the latest disabled, not gone.
        waitFor("a way back", previous)
        app.onNode(previous).assertIsEnabled()
        app.onNode(next).assertIsNotEnabled()
        app.onNode(last).performTouchInput { swipeLeft() }
        app.waitForIdle()
        waitFor("no wrap past the latest picture", last)
        app.onNode(last).performTouchInput { swipeRight() }
        waitFor("the previous video", playing)
        waitFor("both ways through the room", next)
        waitFor("the way to the oldest picture", previous)
        app.onNodeWithTag("video-stage").performTouchInput { swipeRight() }
        waitFor("the earliest picture, skipping the text file", first)
        overTheWholeScreen("the picture", SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, t("Picture")))
        app.onNode(previous).assertIsNotEnabled()
        app.onNode(next).assertIsEnabled()
        app.onNode(first).performTouchInput { swipeRight() }
        app.waitForIdle()
        waitFor("no wrap past the earliest picture", first)
        shot("viewer-first")
        app.onNode(first).performTouchInput { swipeLeft() }
        waitFor("the video again", playing)
        app.onNodeWithContentDescription(t("Details")).performClick()
        waitFor("details of the video we swiped to", hasText("middle.mp4"))
        waitFor("the video's format", hasText("video/mp4"))
        back()
        waitUntil("the details gone") { app.onAllNodes(hasText("video/mp4")).fetchSemanticsNodes().isEmpty() }
        app.onNode(next).performClick()
        waitFor("back to the last picture", last)
        // What is shown now is said to who hears the screen.
        waitFor("the move said", hasContentDescription("last.png"))
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Tiles")).performClick()
        waitUntil("the viewer closed") { app.onAllNodes(last).fetchSemanticsNodes().isEmpty() }
        waitFor("back in the same conversation", hasContentDescription(t("Picture: {name}", "name" to "last.png")))

        // In the files list the latest comes first, but Next still goes to a newer file.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the files in the room's info", hasTestTag("files-row"))
        app.onNodeWithTag("files-row").performClick()
        waitFor("the oldest file in the list", hasText("first.png"))
        app.onNodeWithText("first.png").performSemanticsAction(SemanticsActions.OnClick)
        waitFor("the oldest picture from the files list", first)
        app.onNode(next).performClick()
        waitFor("the newer video", playing)
        app.onNodeWithTag("video-stage").performTouchInput { swipeLeft() }
        waitFor("the latest picture from the files list", last)
        app.onNode(previous).performClick()
        waitFor("the video before it", playing)
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Tiles")).performClick()
        waitUntil("back to the list") { app.onAllNodes(hasTestTag("video-stage")).fetchSemanticsNodes().isEmpty() }
        waitFor("the files are still there", hasText("notes.txt"))
        timeline.close()
    }

    /**
     * Forwarding from a room that is not among the first page of the rooms to send to: it can
     * be done, and no more once that room was left, even while it is asked where to.
     */
    @Test
    fun viewerActionsFollowAnOffPageRoom() {
        val ada = register("adav$run", "adav-secret-1")
        register("beav$run", "beav-secret-1")
        val bea = peer("beav$run", "beav-secret-1")
        val room = runBlocking { bea.createRoom("Studio", listOf(ada), false, null) }
        signIn("adav$run", "adav-secret-1")
        waitFor("the invitation", hasText("Studio"))
        val client = account.everyone().single()
        val notes = runBlocking { client.createRoom("Notes", emptyList(), false, null) }
        waitFor("the destination", hasText("Notes"))
        app.onNodeWithText("Studio").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val timeline = runBlocking {
            bea.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} })
        }.kept()
        try {
            runBlocking { timeline.sendFile(Attachment("still.png", "image/png", picture(96, 48), 96u, 48u, null, null, null, null)) }
            waitFor("the picture", hasContentDescription(t("Picture: {name}", "name" to "still.png")))
        } finally {
            timeline.close()
        }
        val file = runBlocking { client.roomFiles(room, null) }.files.single()
        val viewed = Viewed(file.eventId, file.eventId, file.body as EventBody.Media, "still.png", "Bea", file.timestamp.toLong())
        val forwarded = AtomicReference<String?>()
        // Keep the viewer mounted even after leaving. Only Notes is on the
        // destination page, with a real, independent subscription to Studio.
        app.runOnUiThread {
            app.activity.setContent {
                SmaltinoTheme {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        ViewerActions(
                            client, room, viewed, openTimeline(client, room, null, file.eventId),
                            inspect = {}, selected = { true }, onShow = {},
                            onForward = { item, sent, to, _ ->
                                assertEquals(notes, to.single().id)
                                assertEquals("the message's one file", item.id, sent)
                                forwarded.set(item.eventId)
                            },
                            onProblem = { error(it) }, onClose = {},
                            destinationPage = { rememberRooms(client, RoomListFilter.ALL, listOf(notes)) },
                        )
                    }
                }
            }
        }
        fun choose() {
            waitFor("the menu button", hasTestTag("viewer-more"))
            app.onNodeWithTag("viewer-more").performClick()
            waitFor("Forward with Studio off the page", hasTestTag("viewer-forward"))
            app.onNodeWithTag("viewer-open").assertIsEnabled()
            app.onNodeWithTag("viewer-show").assertIsEnabled()
            app.onNodeWithTag("viewer-forward").performClick()
            waitFor("Notes to choose", hasText("Notes"))
            app.onNodeWithText("Notes").performClick()
            waitFor("confirmation", hasTestTag("send-to") and isEnabled())
        }
        choose()
        app.onNodeWithTag("send-to").performClick()
        waitUntil("confirmation closes the picker") {
            app.onAllNodes(hasTestTag("choose-rooms")).fetchSemanticsNodes().isEmpty()
        }
        assertEquals(file.eventId, forwarded.getAndSet(null))
        choose()
        runBlocking { client.leaveRoom(room) }
        waitUntil("leaving Studio closes the picker") {
            app.onAllNodes(hasTestTag("choose-rooms")).fetchSemanticsNodes().isEmpty()
        }
        app.onNodeWithTag("viewer-more").performClick()
        waitFor("the unavailable message", hasText(t("That message cannot be shown.")))
        for (tag in listOf("viewer-forward", "viewer-open", "viewer-show")) app.onNodeWithTag(tag).assertDoesNotExist()
        assertNull(forwarded.get())
    }

    /**
     * What can be done from the viewer is done with what is in sight, also after moving on, and
     * from the room's files: forwarded, shown in the conversation, opened with another app. Of
     * a message deleted meanwhile, nothing.
     */
    @Test
    fun actionsFollowTheDisplayedMedia() {
        val ada = register("adam$run", "adam-secret-1")
        register("beam$run", "beam-secret-1")
        val bea = peer("beam$run", "beam-secret-1")
        val room = runBlocking { bea.createRoom("Studio", listOf(ada), true, null) }
        signIn("adam$run", "adam-secret-1")
        waitFor("the invitation", hasText("Studio"))
        val client = account.everyone().single()
        val notes = runBlocking { client.createRoom("Notes", emptyList(), true, null) }
        waitFor("the forwarding destination", hasText("Notes"))
        app.onNodeWithText("Studio").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val messages = AtomicReference<List<TimelineItem>>(emptyList())
        val timeline = runBlocking {
            bea.openTimeline(room, object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = messages.set(items)
            })
        }.kept()
        val still = picture(96, 48)
        val film = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        val first = hasContentDescription(t("{name}, full size", "name" to "still.png"))
        val last = hasContentDescription(t("{name}, full size", "name" to "end.png"))
        val playing = hasContentDescription(t("{name}, playing", "name" to "clip.mp4"))
        val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))
        fun menu() {
            waitFor("the viewer's own menu button", hasTestTag("viewer-more") and isEnabled())
            app.onNodeWithTag("viewer-more").performClick()
            waitFor("a forward action", hasTestTag("viewer-forward") and hasText(t("Forward")))
            waitFor("a way to the message", hasTestTag("viewer-show") and hasText(t("Show in conversation")))
            waitFor("a way to another app", hasTestTag("viewer-open") and hasText(t("Open with another app")))
        }
        fun offer(type: String, expected: ByteArray) {
            fun choosers() = Intents.getIntents().filter { it.action == Intent.ACTION_CHOOSER }
            val before = choosers().size
            app.onNodeWithTag("viewer-open").performClick()
            waitUntil("the selected media offered once") { choosers().size == before + 1 }
            val chooser = choosers().last()
            @Suppress("DEPRECATION")
            val view = chooser.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
            assertEquals(Intent.ACTION_VIEW, view.action)
            assertEquals(type, view.type)
            val file = view.data!!
            val context = instrumentation.targetContext
            assertEquals("content", file.scheme)
            assertEquals("${context.packageName}.files", file.authority)
            val grants = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
            for (intent in listOf(chooser, view)) {
                assertEquals(Intent.FLAG_GRANT_READ_URI_PERMISSION, intent.flags and grants)
                assertEquals(1, intent.clipData!!.itemCount)
                assertEquals(file, intent.clipData!!.getItemAt(0).uri)
            }
            val bytes = context.contentResolver.openInputStream(file)!!.use { it.readBytes() }
            assertTrue("the current page's bytes", bytes.contentEquals(expected))
        }
        fun choose() {
            app.onNodeWithTag("viewer-forward").performClick()
            waitFor("the existing destination picker", hasTestTag("choose-rooms"))
            app.onNodeWithTag("send-to").assertIsNotEnabled()
            waitFor("Notes to choose", hasText("Notes"))
            app.onNodeWithText("Notes").performClick()
            waitFor("explicit confirmation still needed", hasTestTag("send-to") and hasText(t("Forward to 1 conversation")))
        }
        try {
            runBlocking {
                timeline.sendFile(Attachment("still.png", "image/png", still, 96u, 48u, null, null, null, null))
                timeline.sendFile(Attachment("clip.mp4", "video/mp4", film, 64u, 48u, 10_000uL, null, null, null))
                timeline.sendFile(Attachment("end.png", "image/png", picture(80, 60), 80u, 60u, null, null, null, null))
            }
            intending(hasAction(Intent.ACTION_CHOOSER)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, null))
            waitFor("the newest picture", hasContentDescription(t("Picture: {name}", "name" to "end.png")))
            touchUntil("the newest picture alone", hasContentDescription(t("Picture: {name}", "name" to "end.png")), last)
            app.onNode(last).performTouchInput { swipeRight() }
            waitFor("the movie", playing)
            app.onNodeWithContentDescription(t("Previous picture or video")).performClick()
            waitFor("the oldest picture", first)
            menu()
            shot("viewer-actions")
            offer("image/png", still)
            menu()
            choose()
            app.onNodeWithText(t("Cancel")).performClick()
            waitUntil("the picker dismissed") { app.onAllNodes(hasTestTag("choose-rooms")).fetchSemanticsNodes().isEmpty() }
            waitFor("the same page after cancellation", first)
            assertTrue("nothing sent on choosing", runBlocking { client.roomFiles(notes, null) }.files.isEmpty())
            menu()
            app.onNodeWithTag("viewer-show").performClick()
            val original = hasContentDescription(t("Picture: {name}", "name" to "still.png"))
            waitFor("the paged-to message marked", linked and (original or hasAnyDescendant(original)))

            app.onNodeWithTag("room-title").performClick()
            waitFor("the files in the room's info", hasTestTag("files-row"))
            app.onNodeWithTag("files-row").performClick()
            waitFor("the earliest picture in Files", hasText("still.png"))
            app.onNodeWithText("still.png").performSemanticsAction(SemanticsActions.OnClick)
            waitFor("that picture again", first)
            app.onNode(first).performTouchInput { swipeLeft() }
            waitFor("the next file, a movie", playing)
            menu()
            offer("video/mp4", film)
            menu()
            choose()
            shot("viewer-forward")
            app.onNodeWithTag("send-to").performClick()
            waitFor("the forward confirmed", hasText(t("Forwarded to {room}.", "room" to "Notes")))
            val sent = runBlocking { client.roomFiles(notes, null) }.files.single().body as EventBody.Media
            assertEquals("clip.mp4", sent.filename)
            assertTrue("only the chosen movie reached Notes", runBlocking { client.media(sent.source) }.contentEquals(film))

            app.onNodeWithText("still.png").performSemanticsAction(SemanticsActions.OnClick)
            waitFor("the picture from Files", first)
            app.onNodeWithContentDescription(t("Next picture or video")).performClick()
            waitFor("the movie from Files", playing)
            menu()
            app.onNodeWithTag("viewer-show").performClick()
            val clip = hasContentDescription(t("Play video: {name}", "name" to "clip.mp4") + ", 0:10")
            waitFor("the movie marked in Studio", linked and (clip or hasAnyDescendant(clip)))

            // Removing the page while choosing a destination must invalidate the picker.
            app.onNode(clip).performSemanticsAction(SemanticsActions.OnClick)
            waitFor("the movie by itself once more", playing)
            menu()
            choose()
            val id = messages.get().filterIsInstance<TimelineItem.Event>()
                .single { (it.body as? EventBody.Media)?.filename == "clip.mp4" }.id
            runBlocking { timeline.deleteMessageWithReason(id, "") }
            waitUntil("both picker and viewer gone with the message") {
                app.onAllNodes(hasTestTag("choose-rooms") or hasTestTag("viewer-more")).fetchSemanticsNodes().isEmpty()
            }
            assertEquals("no second forward", 1, runBlocking { client.roomFiles(notes, null) }.files.size)
        } finally {
            timeline.close()
        }
    }

    /**
     * A room's files stand under the month they were sent in, all of them in a list, or the
     * pictures and videos alone as squares, the latest first; from a square the viewer goes on
     * to the others, as from the list. Pictures of both (`room-files-months`, `room-files-grid`).
     */
    @Test
    fun theFilesOfARoomByMonthAndAsSquares() {
        val wil = register("wil$run", "wil-secret-1")
        register("yve$run", "yve-secret-1")
        val yve = peer("yve$run", "yve-secret-1")
        val room = runBlocking { yve.createRoom("Shelves", listOf(wil), true, null) }
        signIn("wil$run", "wil-secret-1")
        waitFor("the invitation", hasText("Shelves"))
        app.onNodeWithText("Shelves").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val timeline = runBlocking {
            yve.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} })
        }.kept()
        val film = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        runBlocking {
            timeline.sendFile(Attachment("first.png", "image/png", picture(64, 48), 64u, 48u, null, null, null, null))
            timeline.sendFile(Attachment("notes.txt", "text/plain", "notes".toByteArray(), null, null, null, null, null, null))
            timeline.sendFile(Attachment("middle.mp4", "video/mp4", film, 64u, 48u, 1000uL, null, null, null))
            timeline.sendFile(Attachment("last.png", "image/png", picture(80, 60), 80u, 60u, null, null, null, null))
        }
        waitFor("the latest picture in the conversation", hasContentDescription(t("Picture: {name}", "name" to "last.png")))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the files in the room's info", hasTestTag("files-row"))
        app.onNodeWithTag("files-row").performClick()
        val all = hasTestTag("files-all") and hasText(t("All"))
        val media = hasTestTag("files-media") and hasText(t("Pictures and videos"))
        val month = SimpleDateFormat(DateFormat.getBestDateTimePattern(Language.locale, "yMMMM"), Language.locale).format(Date())
        val heading = hasTestTag("files-month") and isHeading() and hasText(month)
        waitFor("all files at first", all and isSelected())
        waitFor("the month over the list", heading)
        waitFor("the latest file", hasText("last.png"))
        waitFor("a file that is no picture", hasText("notes.txt"))
        shot("room-files-months")

        app.onNode(media).performClick()
        waitFor("the pictures and videos chosen", media and isSelected())
        waitFor("the same month over them", heading)
        val tile = hasTestTag("file-tile")
        val picture = tile and hasContentDescription(t("Picture: {name}", "name" to "last.png"), substring = true)
        val movie = tile and hasContentDescription(t("Video: {name}", "name" to "middle.mp4"), substring = true)
        waitFor("the latest picture", picture)
        waitFor("the video", movie)
        waitFor("the oldest picture", tile and hasContentDescription(t("Picture: {name}", "name" to "first.png"), substring = true))
        assertEquals("only the pictures and the video", 3, app.onAllNodes(tile).fetchSemanticsNodes().size)
        app.onNodeWithText("notes.txt").assertDoesNotExist()
        waitUntil("both pictures drawn") {
            app.onAllNodes(hasTestTag("file-thumbnail"), useUnmergedTree = true).fetchSemanticsNodes().size >= 2
        }
        val newest = app.onNode(picture).fetchSemanticsNode().boundsInWindow
        val middle = app.onNode(movie).fetchSemanticsNode().boundsInWindow
        assertTrue(
            "squares, the latest first across the row: $newest, $middle",
            abs(newest.width - newest.height) < 2f && newest.top == middle.top && newest.left < middle.left,
        )
        shot("room-files-grid")
        // Held, a square offers its details and the way to its message.
        app.onNode(movie).performTouchInput { longClick() }
        waitFor("what can be done with the video", hasTestTag("file-menu"))
        waitFor("the way to its message", hasText(t("Show in conversation")) and hasAnyAncestor(hasTestTag("file-menu")))
        app.onNode(hasText(t("Details")) and hasAnyAncestor(hasTestTag("file-menu"))).performClick()
        waitFor("the video's details", hasTestTag("detail") and hasText("middle.mp4"))
        back()
        waitUntil("the details gone") { app.onAllNodes(hasTestTag("detail")).fetchSemanticsNodes().isEmpty() }
        app.onNode(movie).performClick()
        waitFor("the video by itself", hasContentDescription(t("{name}, playing", "name" to "middle.mp4")))
        app.onNode(hasContentDescription(t("Previous picture or video"))).performClick()
        val first = hasContentDescription(t("{name}, full size", "name" to "first.png"))
        waitFor("the older picture, past the file", first)
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Shelves")).performClick()
        waitUntil("the viewer closed") { app.onAllNodes(first).fetchSemanticsNodes().isEmpty() }
        waitFor("the squares again", media and isSelected())
        app.onNode(all).performClick()
        waitFor("all files again", all and isSelected())
        waitFor("the file that is no picture", hasText("notes.txt"))
        timeline.close()
    }

    /**
     * Several files sent as one message (MSC4274) stand among the room's files each by itself, in
     * their order, each with the way to its message; what is looked at from there says what was
     * said of them all, and it alone is forwarded.
     */
    @Test
    fun filesSentAsOneMessageStandEachAmongTheFiles() {
        val gus = register("gus$run", "gus-secret-1")
        register("hal$run", "hal-secret-1")
        val hal = peer("hal$run", "hal-secret-1")
        val token = JSONObject(hal.session()).getString("access_token")
        val room = runBlocking { hal.createRoom("Harbour", listOf(gus), false, null) }
        signIn("gus$run", "gus-secret-1")
        waitFor("the rooms", hasTestTag("me"))
        val client = account.everyone().single()
        val notes = runBlocking { client.createRoom("Notes", emptyList(), true, null) }
        waitFor("the forwarding destination", hasText("Notes"))
        waitFor("the invitation", hasText("Harbour"))
        app.onNodeWithText("Harbour").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val bytes = picture(96, 48)
        val url = runBlocking { hal.uploadForPack("picture", bytes).url }
        fun file(kind: String, type: String, name: String) = JSONObject().put(kind, type).put("body", name).put("url", url)
            .put("info", JSONObject().put("size", bytes.size).put("w", 96).put("h", 48).put("mimetype", "image/png"))
        var sent = 0
        fun say(content: JSONObject) {
            val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/send/m.room.message/together-${sent++}-$run"
            send("PUT", path, content, token)
        }
        say(file("msgtype", "m.image", "before.png"))
        say(
            JSONObject().put("msgtype", "dm.filament.gallery").put("body", "the harbour, twice").put(
                "itemtypes",
                JSONArray().put(file("itemtype", "m.image", "morning.png")).put(file("itemtype", "m.image", "evening.png"))
                    .put(file("itemtype", "m.file", "tides.pdf")),
            ),
        )
        waitFor("what was said of them all", hasText("the harbour, twice", substring = true))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the files in the room's info", hasTestTag("files-row"))
        app.onNodeWithTag("files-row").performClick()
        val rows = hasTestTag("room-file")
        waitUntil("each file a row") { app.onAllNodes(rows).fetchSemanticsNodes().size == 4 }
        val tops = listOf("morning.png", "evening.png", "tides.pdf", "before.png").map { name ->
            waitFor("the row of $name", rows and hasText(name))
            app.onNode(rows and hasText(name)).fetchSemanticsNode().boundsInWindow.top
        }
        assertEquals("in the order they were sent in, the latest message first: $tops", tops.sorted(), tops)
        shot("files-together")
        app.onNode(hasTestTag("files-media")).performClick()
        waitUntil("the pictures alone, each a square") { app.onAllNodes(hasTestTag("file-tile")).fetchSemanticsNodes().size == 3 }
        app.onNode(hasTestTag("files-all")).performClick()
        waitFor("all files again", rows and hasText("tides.pdf"))

        // Looked at, they go by in their order, after what was sent before them.
        fun alone(name: String) = hasContentDescription(t("{name}, full size", "name" to name))
        app.onNodeWithText("evening.png").performSemanticsAction(SemanticsActions.OnClick)
        waitFor("the second of them", alone("evening.png"))
        waitFor("what was said of them all, under it", hasText("the harbour, twice"))
        val previous = hasContentDescription(t("Previous picture or video"))
        app.onNode(previous).performClick()
        waitFor("the first of them", alone("morning.png"))
        app.onNode(previous).performClick()
        waitFor("what was sent before", alone("before.png"))
        val next = hasContentDescription(t("Next picture or video"))
        app.onNode(next).performClick()
        waitFor("the first of them again", alone("morning.png"))
        app.onNode(next).performClick()
        waitFor("the second of them again", alone("evening.png"))

        app.onNodeWithTag("viewer-more").performClick()
        waitFor("a forward action", hasTestTag("viewer-forward"))
        app.onNodeWithTag("viewer-forward").performClick()
        waitFor("Notes to choose", hasTestTag("choose-rooms"))
        app.onNode(hasText("Notes") and hasAnyAncestor(hasTestTag("choose-rooms"))).performClick()
        app.onNodeWithTag("forward-words").performTextReplacement("the second of them")
        waitFor("the way to send it", hasTestTag("send-to") and isEnabled())
        app.onNodeWithTag("send-to").performClick()
        waitFor("the forward confirmed", hasText(t("Forwarded to {room}.", "room" to "Notes")))
        waitUntil("the file among those of Notes") { runBlocking { client.roomFiles(notes, null) }.files.isNotEmpty() }
        val forwarded = runBlocking { client.roomFiles(notes, null) }.files.single()
        assertEquals("evening.png", (forwarded.body as EventBody.Media).filename)
        assertNull("nothing of the others", forwarded.together)

        // From the file that is no picture to the message it came with.
        val way = hasContentDescription(t("Show in conversation")) and hasAnyAncestor(rows and hasAnyDescendant(hasText("tides.pdf")))
        app.onNode(way, useUnmergedTree = true).performClick()
        val linked = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, t("Linked message"))
        waitFor("their message marked", linked and (hasText("the harbour, twice", substring = true) or hasAnyDescendant(hasText("the harbour, twice", substring = true))))
    }

    /**
     * A picture by itself is turned a quarter left or right from the viewer's bar, as on the
     * web: on its side it is as large as fits that way. It turns only as it is shown, so that
     * it is upright again when it is looked at anew.
     */
    @Test
    fun aPictureByItselfIsTurnedAQuarterLeftOrRight() {
        val una = register("una$run", "una-secret-1")
        register("vos$run", "vos-secret-1")
        val vos = peer("vos$run", "vos-secret-1")
        val room = runBlocking { vos.createRoom("Tiles", listOf(una), false, null) }
        signIn("una$run", "una-secret-1")
        waitFor("the invitation in the list", hasText("Tiles"))
        app.onNodeWithText("Tiles").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val vossTimeline = runBlocking {
            vos.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} })
        }.kept()
        runBlocking { vossTimeline.sendFile(Attachment("tile.png", "image/png", picture(64, 48), 64u, 48u, null, null, null, null)) }
        waitFor("the picture", hasContentDescription(t("Picture: {name}", "name" to "tile.png")))
        val dp = instrumentation.targetContext.resources.displayMetrics.density
        val alone = hasContentDescription(t("{name}, full size", "name" to "tile.png"))
        fun shown() = app.onNode(alone).fetchSemanticsNode().boundsInWindow
        fun wide() = shown().let { it.width > it.height * 1.2f }
        fun high() = shown().let { it.height > it.width * 1.2f }
        val touch = { app.onNode(hasContentDescription(t("Picture: {name}", "name" to "tile.png"))).performSemanticsAction(SemanticsActions.OnClick) }
        touch()
        waitFor("the picture by itself", alone)
        app.waitForIdle()
        shotInEach("picture-turn-open")
        // (Once it has come in.)
        waitUntil("the picture wider than high, as it was sent") { wide() }
        app.waitForIdle()
        val upright = shown()
        // (In the bar, or behind the menu at its end where the bar has too little room.)
        val inMenu = app.onAllNodes(hasContentDescription(t("Turn right"))).fetchSemanticsNodes().isEmpty()
        fun way(words: String) = if (inMenu) hasText(t(words)) and hasAnyAncestor(hasTestTag("viewer-menu")) else hasContentDescription(t(words))
        fun turn(words: String) {
            if (inMenu) app.onNodeWithTag("viewer-more").performClick()
            waitFor("the way to turn it: $words", way(words))
            app.onNode(way(words)).performClick()
        }

        // A quarter right: on its side, as large as fits that way (on a device held upright, as
        // wide as it was, and a third higher than that).
        turn("Turn right")
        waitUntil("the picture on its side, higher than wide") { high() }
        app.waitForIdle()
        val sideways = shown()
        assertTrue("on its side ${sideways.width} wide, upright ${upright.width}", abs(sideways.width - upright.width) < 3 * dp)
        assertTrue("on its side ${sideways.height} high, ${sideways.width} wide", abs(sideways.height - sideways.width * 4 / 3) < 3 * dp)
        shotInEach("picture-turn")
        // A quarter left brings it back upright; another, on its other side.
        turn("Turn left")
        waitUntil("upright again") { wide() }
        turn("Turn left")
        waitUntil("on its other side") { high() }

        // Only as it is shown: looked at anew, it is as it was sent.
        app.onNode(hasContentDescription(t("Back to {room}", "room" to "Tiles"))).performClick()
        waitUntil("the picture by itself gone") { app.onAllNodes(alone).fetchSemanticsNodes().isEmpty() }
        touch()
        waitFor("the picture by itself again", alone)
        waitUntil("upright, as it was sent") { wide() }
        back()
        waitUntil("the picture by itself gone again") { app.onAllNodes(alone).fetchSemanticsNodes().isEmpty() }
        vossTimeline.close()
    }

    /**
     * What a keyboard hands over besides writing, a GIF or a sticker, is taken like a file
     * that was picked. The box says so to the keyboard, which is what makes Gboard offer
     * them. The test speaks to the box as a keyboard does.
     */
    @Test
    fun aPictureFromTheKeyboard() {
        val pia = register("pia$run", "pia-secret-1")
        register("quin$run", "quin-secret-1")
        val quin = peer("quin$run", "quin-secret-1")
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { quin.createRoom("Kiln", listOf(pia), true, null) }
        waitFor("the invitation in the list", hasText("Kiln"))
        app.onNodeWithText("Kiln").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val quins = runBlocking {
            quin.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()

        // A keyboard names its picture by an address of the device's shared kind; the
        // device's own store of pictures gives the test one.
        val resolver = instrumentation.targetContext.contentResolver
        val sticker = resolver.insert(
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
            ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, "sticker-$run.png")
                put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            },
        )!!
        try {
            resolver.openOutputStream(sticker)!!.use { it.write(picture(40, 30)) }
            app.onNodeWithTag("composer").performClick()
            app.waitForIdle()
            var offered: List<String> = emptyList()
            var taken = false
            instrumentation.runOnMainSync {
                val view = app.activity.window.decorView.findFocus() ?: error("nothing has the keyboard")
                val about = EditorInfo()
                val connection = view.onCreateInputConnection(about) ?: error("the box does not speak to a keyboard")
                offered = about.contentMimeTypes.orEmpty().toList()
                taken = connection.commitContent(
                    InputContentInfo(sticker, ClipDescription("sticker", arrayOf("image/png")), null),
                    0,
                    null,
                )
            }
            assertTrue("the box takes pictures from a keyboard, it says: $offered", offered.any { it == "image/*" || it == "*/*" })
            assertTrue("the box took the picture", taken)
            waitFor("the picture, named above the box", hasText("sticker-$run", substring = true))
            waitFor("and shown small beside its name", hasTestTag("picked-picture"))
            keyboardSettled()
            send()
            waitUntil("the picture at quin") {
                seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { it.body as? EventBody.Media }.any {
                    it.media == MediaKind.IMAGE && it.width == 40u && it.height == 30u
                }
            }
        } finally {
            resolver.delete(sticker, null, null)
        }
        quins.close()
    }

    /** A low tone as a WAV file: one channel, 8000 samples a second, 16 bits each. */
    private fun tone(seconds: Int): ByteArray {
        val rate = 8000
        val samples = rate * seconds
        val out = java.nio.ByteBuffer.allocate(44 + samples * 2).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        out.put("RIFF".toByteArray()).putInt(36 + samples * 2).put("WAVE".toByteArray())
        out.put("fmt ".toByteArray()).putInt(16).putShort(1).putShort(1).putInt(rate).putInt(rate * 2).putShort(2).putShort(16)
        out.put("data".toByteArray()).putInt(samples * 2)
        for (n in 0 until samples) out.putShort((kotlin.math.sin(n * 2 * Math.PI * 220 / rate) * 8000).toInt().toShort())
        return out.array()
    }

    /** An ordinary file, with neither a waveform nor a duration supplied by its sender. */
    @Test
    fun seekInASharedAudioFile() {
        val una = register("una$run", "una-secret-1")
        register("vos$run", "vos-secret-1")
        val vos = peer("vos$run", "vos-secret-1")
        val room = runBlocking { vos.createRoom("Sounds", listOf(una), false, null) }
        signIn("una$run", "una-secret-1")
        waitFor("the invitation in the list", hasText("Sounds"))
        app.onNodeWithText("Sounds").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val timeline = runBlocking {
            vos.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} })
        }.kept()
        val wav = tone(seconds = 12)
        runBlocking { timeline.sendFile(Attachment("tone.wav", "audio/wav", wav, null, null, null, null, null, null)) }
        waitFor("the file, named", hasText("tone.wav"))
        val slider = app.onNode(hasTestTag("sound-position") and hasContentDescription(t("Playback position")), useUnmergedTree = true)
        fun position() = slider.fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo].current
        slider.assertIsNotEnabled()
        waitFor("the length still unknown", hasText("0:00 / –:––"))
        app.onNode(hasContentDescription(t("Play"))).performClick()
        waitFor("the sound playing", hasContentDescription(t("Pause")))
        slider.assertIsEnabled()
        waitUntil("progress as it plays") { position() > 0.02f }
        app.onNode(hasContentDescription(t("Pause"))).performClick()
        waitFor("paused", hasContentDescription(t("Play")))

        slider.performTouchInput { click(Offset(width * 0.75f, centerY)) }
        waitUntil("a tap moves ahead") { position() in 0.69f..0.81f }
        slider.performTouchInput {
            down(Offset(width * 0.75f, centerY))
            advanceEventTime(android.view.ViewConfiguration.getLongPressTimeout().toLong() + 150)
            moveTo(Offset(width * 0.6f, centerY))
            moveTo(Offset(width * 0.2f, centerY))
            up()
        }
        app.onNodeWithText(t("Reply")).assertDoesNotExist()
        waitUntil("a drag after a hold moves back") { position() in 0.08f..0.32f }
        slider.performSemanticsAction(SemanticsActions.SetProgress) { it(0.5f) }
        waitFor("halfway through the measured length", hasText("0:06 / 0:12"))
        assertEquals("0:06 / 0:12", slider.fetchSemanticsNode().config[SemanticsProperties.StateDescription])
        waitFor("still paused", hasContentDescription(t("Play")))
        shot("audio-paused")

        app.onNode(hasContentDescription(t("Play"))).performClick()
        waitUntil("resumed from halfway") { position() in 0.52f..0.8f }
        slider.performTouchInput { click(Offset(width * 0.9f, centerY)) }
        waitUntil("a seek during playback") { position() > 0.87f }
        waitFor("at the start again with the length still known", hasText("0:00 / 0:12"))
        slider.assertIsNotEnabled()
        val kept = File(cache, "kept-$run.wav")
        answer(Intent.ACTION_CREATE_DOCUMENT, atHand(kept.name))
        app.onNodeWithText(t("Save")).performClick()
        waitUntil("the original file kept") { kept.isFile && kept.readBytes().contentEquals(wav) }
        app.onNodeWithText("tone.wav", useUnmergedTree = true).performTouchInput { longClick() }
        waitFor("holding the file name still opens message actions", hasText(t("Reply")))
        timeline.close()
    }

    /**
     * A voice message is recorded with the button that otherwise sends, and can be listened to
     * before it goes: stopped, it lies ready in the conversation. It is not lost by leaving
     * that, while it is recorded or after, by a new start of the app or by the app going out of
     * sight; nothing leaves the device until it is sent, once.
     */
    @Test
    fun recordAVoiceMessage() {
        instrumentation.uiAutomation.grantRuntimePermission(
            instrumentation.targetContext.packageName,
            android.Manifest.permission.RECORD_AUDIO,
        )
        val nel = register("nel$run", "nel-secret-1")
        register("oda$run", "oda-secret-1")
        val oda = peer("oda$run", "oda-secret-1")
        signIn("nel$run", "nel-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { oda.createRoom("Slip", listOf(nel), true, null) }
        waitFor("the invitation in the list", hasText("Slip"))
        app.onNodeWithText("Slip").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val seen = AtomicReference<List<TimelineItem>>(emptyList())
        val odas = runBlocking {
            oda.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }.kept()

        fun voices() = seen.get().filterIsInstance<TimelineItem.Event>()
            .mapNotNull { it.body as? EventBody.Media }.filter { it.media == MediaKind.AUDIO && it.voice }
        val preview = hasTestTag("recording-preview")
        val microphone = hasContentDescription(t("Record a voice message"))
        fun record() {
            app.onNode(microphone).performClick()
            waitFor("word that it is recording", hasText(t("Recording {time}").substringBefore("{time}").trim(), substring = true))
            app.onNodeWithContentDescription(t("Send recording")).assertDoesNotExist()
            // (Not asleep: the screen's clock stands still then, and no loudness is noted.)
            val until = SystemClock.elapsedRealtime() + 1500
            app.waitUntil(10_000) { SystemClock.elapsedRealtime() >= until }
        }
        fun delete() {
            app.onNodeWithContentDescription(t("Delete recording")).performClick()
            waitFor("the microphone again", microphone)
            app.onNode(preview).assertDoesNotExist()
        }
        fun leaveAndComeBack(meanwhile: () -> Unit = {}) {
            app.onNodeWithContentDescription(t("Back to rooms")).performClick()
            waitFor("the room list", hasContentDescription(t("Account")))
            meanwhile()
            app.onNodeWithText("Slip").performClick()
        }
        record()
        shot("recording")
        // The second of two quick touches does not send, where sending took the place of stopping.
        app.onNodeWithContentDescription(t("Stop recording")).performTouchInput { doubleClick() }
        waitFor("the recording, to be listened to", preview and hasAnyDescendant(hasText("0:", substring = true)))
        waitFor("the way to send it", hasContentDescription(t("Send recording")) and isEnabled())
        shotInEach("voice-preview")
        app.onNodeWithContentDescription(t("Play voice message")).performClick()
        waitFor("playing", hasContentDescription(t("Pause voice message")))
        waitUntil("the sound going on") { Sounds.position > 0 }
        app.onNodeWithContentDescription(t("Pause voice message")).performClick()
        waitFor("paused", hasContentDescription(t("Play voice message")))
        assertFalse("no copy of it among the passing files", File(cache, "playing").exists())
        delete()
        assertTrue("the player let go of it", Sounds.loaded == null)

        // Another conversation while it plays, and a new start of the app: it waits here.
        record()
        app.onNodeWithContentDescription(t("Stop recording")).performClick()
        waitFor("the next recording", hasContentDescription(t("Play voice message")))
        app.onNodeWithContentDescription(t("Play voice message")).performClick()
        waitFor("it playing", hasContentDescription(t("Pause voice message")))
        leaveAndComeBack {
            waitUntil("silence, once left") { Sounds.loaded == null }
            LaidReadyKept.startedAnew()
        }
        waitFor("the recording again", preview)
        delete()

        // Left while it is recorded: what was said until then waits here too.
        record()
        leaveAndComeBack()
        waitFor("what was said until then", preview)
        delete()

        // The app out of sight ends the recording, and keeps it.
        record()
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("what was said before the app went", preview)

        assertTrue("nothing sent so far", voices().isEmpty())
        waitFor("the way to send it, again", hasContentDescription(t("Send recording")) and isEnabled())
        app.onNodeWithContentDescription(t("Send recording")).performClick()
        waitUntil("one voice message at oda, with its length and its loudness") {
            voices().singleOrNull()?.let { (it.duration ?: 0uL) >= 1000uL && it.waveform.isNotEmpty() } == true
        }
        waitFor("the box again", microphone)
        app.onNode(preview).assertDoesNotExist()
        waitFor("the voice message here", hasContentDescription(t("Voice message"), substring = true))
        odas.close()
        // In the list of rooms it is named plainly, as a call is: "[Voice message]" before.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the voice message in the list", hasText("${t("You")}: ${t("Voice message")}"))
    }

    /**
     * The room's info lists the files sent into it, latest first: a picture is looked at by itself from there, and each leads to its message.
     * The info gives a link to the room as well; and the room is left from the list.
     */
    /**
     * Hiding pictures from strangers, from the settings, kept with the account: never shown by
     * themselves, a picture waits to be asked for, and shows when asked; in private rooms only,
     * one in this private room shows by itself. What was asked for is one list for the account
     * while the app runs, as on the web and iOS: asked for in the conversation, a picture shows
     * when the room is opened again and among the room's files; one opened from the files shows
     * in the conversation and in its viewer's sequence.
     */
    @Test
    fun picturesWaitToBeAskedForAsTheSettingsSay() {
        val ada = register("adah$run", "adah-secret-1")
        register("beah$run", "beah-secret-1")
        val bea = peer("beah$run", "beah-secret-1")
        signIn("adah$run", "adah-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { bea.createRoom("Kiln photos", listOf(ada), true, null) }
        waitFor("the invitation in the list", hasText("Kiln photos"))
        app.onNodeWithText("Kiln photos").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("Account")))
        openSettings(SettingsPage.CONVERSATIONS)
        waitFor("the choice", hasTestTag("show-media-never"))
        waitFor("in private rooms, as an account comes", hasTestTag("show-media-private_rooms") and isSelected())
        app.onNodeWithTag("show-media-never").performScrollTo().performClick()
        waitFor("never chosen", hasTestTag("show-media-never") and isSelected())
        shot("show-media")
        leaveSettings()
        app.onNodeWithText("Kiln photos").performClick()
        waitFor("the conversation again", hasTestTag("composer"))

        val beas = runBlocking {
            bea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) {}
                },
            )
        }.kept()
        runBlocking { beas.sendFile(Attachment("glaze.png", "image/png", picture(64, 48), 64u, 48u, null, null, null, null)) }
        waitFor("the picture, waiting", hasTestTag("media-hidden"))
        assertTrue("not shown", app.onAllNodes(hasContentDescription(t("Picture: {name}", "name" to "glaze.png"))).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("media-hidden").performClick()
        waitFor("the picture, asked for", hasContentDescription(t("Picture: {name}", "name" to "glaze.png")))
        // Opening the one we asked for must not bring a hidden neighbour into the viewer.
        runBlocking { beas.sendFile(Attachment("hidden.png", "image/png", picture(80, 60), 80u, 60u, null, null, null, null)) }
        waitFor("the next picture, still hidden", hasTestTag("media-hidden"))
        app.onNodeWithContentDescription(t("Picture: {name}", "name" to "glaze.png")).performSemanticsAction(SemanticsActions.OnClick)
        waitFor("only the chosen picture", hasContentDescription(t("{name}, full size", "name" to "glaze.png")))
        app.onNodeWithContentDescription(t("Next picture or video")).assertDoesNotExist()
        app.onNodeWithContentDescription(t("Previous picture or video")).assertDoesNotExist()
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Kiln photos")).performClick()
        waitUntil("back in the conversation") { app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "glaze.png"))).fetchSemanticsNodes().isEmpty() }

        // Left and come back to, the conversation still shows the picture asked for; the other
        // still waits.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("Account")))
        app.onNodeWithText("Kiln photos").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("the picture asked for, still shown", hasContentDescription(t("Picture: {name}", "name" to "glaze.png")))
        waitFor("the other, still waiting", hasTestTag("media-hidden"))
        // Among the room's files the picture asked for has its small picture, the other none.
        val thumbnailOf = { name: String ->
            hasTestTag("file-thumbnail") and hasAnyAncestor(hasTestTag("room-file") and hasAnyDescendant(hasText(name)))
        }
        fun thumbnailShown(name: String) = app.onAllNodes(thumbnailOf(name), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        app.onNodeWithTag("room-title").performClick()
        waitFor("the files in the room's info", hasTestTag("files-row"))
        app.onNodeWithTag("files-row").performClick()
        waitFor("the waiting picture among the files", hasTestTag("room-file") and hasText("hidden.png"))
        waitUntil("the small picture of the one asked for") { thumbnailShown("glaze.png") }
        assertFalse("none of the one waiting", thumbnailShown("hidden.png"))
        // Opened from the files, the other is asked for: the viewer goes back from it to the first.
        app.onNode(hasTestTag("room-file") and hasText("hidden.png")).performSemanticsAction(SemanticsActions.OnClick)
        waitFor("the other picture by itself", hasContentDescription(t("{name}, full size", "name" to "hidden.png")))
        app.onNodeWithContentDescription(t("Previous picture or video")).assertIsEnabled()
        app.onNodeWithContentDescription(t("Next picture or video")).assertIsNotEnabled()
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Kiln photos")).performClick()
        waitUntil("back to the files") { app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "hidden.png"))).fetchSemanticsNodes().isEmpty() }
        waitUntil("its small picture now") { thumbnailShown("hidden.png") }
        // In the conversation it shows by itself now, and the first one's viewer goes on to it.
        app.onAllNodes(hasContentDescription(t("Show in conversation")))[1].performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("the other picture, shown", hasContentDescription(t("Picture: {name}", "name" to "hidden.png")))
        assertTrue("nothing waits", app.onAllNodes(hasTestTag("media-hidden")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithContentDescription(t("Picture: {name}", "name" to "glaze.png")).performSemanticsAction(SemanticsActions.OnClick)
        waitFor("the first picture by itself", hasContentDescription(t("{name}, full size", "name" to "glaze.png")))
        app.onNodeWithContentDescription(t("Next picture or video")).performClick()
        waitFor("on to the other", hasContentDescription(t("{name}, full size", "name" to "hidden.png")))
        app.onNodeWithContentDescription(t("Back to {room}", "room" to "Kiln photos")).performClick()
        waitUntil("back in the conversation") { app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "hidden.png"))).fetchSemanticsNodes().isEmpty() }

        // In private rooms only: this one is private, so the next shows by itself.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("Account")))
        openSettings(SettingsPage.CONVERSATIONS)
        app.onNodeWithTag("show-media-private_rooms").performScrollTo().performClick()
        waitFor("private rooms chosen", hasTestTag("show-media-private_rooms") and isSelected())
        leaveSettings()
        app.onNodeWithText("Kiln photos").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        runBlocking { beas.sendFile(Attachment("slip.png", "image/png", picture(64, 48), 64u, 48u, null, null, null, null)) }
        waitFor("the second picture, shown", hasContentDescription(t("Picture: {name}", "name" to "slip.png")))
        assertTrue("nothing waits", app.onAllNodes(hasTestTag("media-hidden")).fetchSemanticsNodes().isEmpty())
    }

    @Test
    fun theFilesOfARoomAndLeavingItFromTheList() {
        val kai = register("kai$run", "kai-secret-1")
        register("lea$run", "lea-secret-1")
        val lea = peer("lea$run", "lea-secret-1")
        signIn("kai$run", "kai-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { lea.createRoom("Slips", listOf(kai), true, null) }
        waitFor("the invitation in the list", hasText("Slips"))
        app.onNodeWithText("Slips").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        val leas = runBlocking {
            lea.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) {}
                },
            )
        }.kept()
        // A picture, then a file, then enough words to send the picture out of sight.
        runBlocking {
            leas.sendFile(Attachment("slip.png", "image/png", picture(64, 48), 64u, 48u, null, null, null, null))
            leas.sendFile(Attachment("recipe.txt", "text/plain", "kaolin 40".toByteArray(), null, null, null, null, null, null))
            for (n in 1..25) leas.sendText("a note on the slip, $n")
        }
        waitFor("the last words", hasText("a note on the slip, 25"))

        // The room's info, behind its name: a link to the room, copied.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        app.onNodeWithTag("copy-link").performClick()
        // (Said in a toast at the foot of the room's info, over what is there.)
        waitFor("word that it was copied", hasText(t("Link copied.")) and hasAnyAncestor(hasTestTag("toast")))
        var copied: String? = null
        instrumentation.runOnMainSync {
            copied = instrumentation.targetContext.getSystemService(ClipboardManager::class.java)
                ?.primaryClip?.getItemAt(0)?.text?.toString()
        }
        assertTrue("a link to the room: $copied", copied.orEmpty().startsWith("https://matrix.to/#/!"))

        // Its files, latest first.
        app.onNodeWithTag("files-row").performClick()
        waitFor("the file", hasText("recipe.txt"))
        waitFor("the picture", hasText("slip.png"))
        val rows = app.onAllNodes(hasTestTag("room-file")).fetchSemanticsNodes()
        assertTrue("two files, the latest on top", rows.size == 2 && rows[0].boundsInWindow.top < rows[1].boundsInWindow.top)
        shot("room-files")
        // The picture by itself, and back to the files. (Its row is touched where it says what
        // it is: in the middle is the way to its message.)
        app.onNodeWithText("slip.png").performSemanticsAction(SemanticsActions.OnClick)
        waitFor("the picture by itself", hasContentDescription(t("{name}, full size", "name" to "slip.png")))
        app.onNode(hasContentDescription(t("Back to {room}", "room" to "Slips"))).performClick()
        waitUntil("the picture by itself gone") {
            app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "slip.png"))).fetchSemanticsNodes().isEmpty()
        }
        // From there to its message in the conversation.
        app.onAllNodes(hasContentDescription(t("Show in conversation")))[1].performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        waitFor("the picture's message", hasContentDescription(t("Picture: {name}", "name" to "slip.png")))
        // Something laid ready in it is kept on the device ([LaidReadyKept]), until the room is left.
        answer(Intent.ACTION_GET_CONTENT, atHand("slip-2.png", picture(64, 48)))
        app.onNode(hasContentDescription(t("Attach"))).performClick()
        app.onNodeWithTag("attach-files").performClick()
        waitFor("the picture, named above the box", hasText("slip-2.png", substring = true))
        waitUntil("the picture kept") { laidReadyKept() == 1 to 1 }

        // Leaving from the list: asked once more, and the room is gone.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        app.onNode(hasText("Slips")).performTouchInput { longClick() }
        waitFor("what can be done about the room", hasText(t("Leave room")))
        expandSheet()
        app.onNodeWithText(t("Leave room")).performScrollTo().performClick()
        waitFor("the question", hasText(t("Leave {name}?", "name" to "Slips")))
        app.onNodeWithText(t("Leave")).performClick()
        waitUntil("the room gone from the list") { app.onAllNodes(hasText("Slips")).fetchSemanticsNodes().isEmpty() }
        waitUntil("what lay ready in it no longer kept") { laidReadyKept() == 0 to 0 }

        // Among the rooms left, at the list's end; forgotten, gone from there too.
        waitFor("the rooms left", hasTestTag("rooms-left"))
        app.onNodeWithTag("rooms-left").performClick()
        waitFor("the room among them", hasTestTag("left-rooms") and hasAnyDescendant(hasText("Slips")))
        inASheet("the rooms left", hasTestTag("left-rooms"))
        app.onNodeWithTag("forget-room").performClick()
        waitFor("none left", hasText(t("No rooms left.")))
        // A sheet: it goes with the back key.
        back()
        waitUntil("no rooms left to show") { app.onAllNodes(hasTestTag("rooms-left")).fetchSemanticsNodes().isEmpty() }

        // Asked back at once: an invitation again, not the room as joined, though it was
        // joined on this device a while before; accepted, the conversation is there again.
        runBlocking { lea.invite(room, kai) }
        waitFor("the invitation back", hasTestTag("invitation $room"))
        app.onNodeWithText("Slips").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        leas.close()
    }

    @Test
    fun changeOnesOwnNameAndPicture() {
        register("mia$run", "mia-secret-1")
        signIn("mia$run", "mia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = (account.stage.value as Stage.SignedIn).client

        openSettings(SettingsPage.ACCOUNT)
        waitFor("the offer to change the name", hasText(t("Change name")))
        app.onNodeWithText(t("Change name")).performClick()
        waitFor("the field for the name", hasTestTag("own-name"))
        app.onNodeWithTag("own-name").performTextReplacement("Mia Slip")
        app.onNodeWithText(t("Save")).performClick()
        waitFor("the new name", hasText("Mia Slip"))
        waitUntil("the new name on the server") { runBlocking { client.profile().displayName } == "Mia Slip" }

        // A large picture goes out smaller.
        answer(Intent.ACTION_GET_CONTENT, atHand("mia.png", picture(1200, 900)))
        app.onNodeWithText(t("Change picture")).performClick()
        waitUntil("the picture on the server") { runBlocking { client.profile().avatarUrl } != null }
        shot("profile")
        // A touch on one's own picture shows it by itself.
        waitFor("the own picture, to touch", hasContentDescription(t("Picture of {name}", "name" to "Mia Slip")))
        app.onNode(hasContentDescription(t("Picture of {name}", "name" to "Mia Slip"))).performClick()
        waitFor("the own picture by itself", hasContentDescription(t("{name}, full size", "name" to "Mia Slip")))
        app.onNode(hasContentDescription(t("Back to {room}", "room" to "Mia Slip"))).performClick()
        waitUntil("the own picture by itself gone") {
            app.onAllNodes(hasContentDescription(t("{name}, full size", "name" to "Mia Slip"))).fetchSemanticsNodes().isEmpty()
        }
    }
}

/** The orange of the disc in FilesTest's clear sticker: 230, 120, 20. */
private const val DISC = 0xFFE67814.toInt()

/** An SVG drawing 120 by 60: red on its left half, blue on its right (as web/e2e/chat.spec.ts has it). */
private const val SVG_DRAWING =
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- a drawing -->\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"60\">" +
        "<rect width=\"60\" height=\"60\" fill=\"#f00\"/><rect x=\"60\" width=\"60\" height=\"60\" fill=\"#00f\"/></svg>"

/**
 * The same drawing without a size of its own (only its viewBox's shape, 2:1), with what must
 * never run or be fetched: scripts, and pictures from elsewhere over the whole of it.
 */
private const val SVG_HOSTILE =
    "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 40 20\" onload=\"window.harmed = 'onload'\">" +
        "<script>window.harmed = \"script\"; parent.harmed = \"script\";</script>" +
        "<rect width=\"20\" height=\"20\" fill=\"#f00\"/><rect x=\"20\" width=\"20\" height=\"20\" fill=\"#00f\"/>" +
        "<image href=\"https://svg-probe.example.net/leak.png\" width=\"40\" height=\"20\"/>" +
        "<image xlink:href=\"https://svg-probe.example.net/old.png\" width=\"40\" height=\"20\"/></svg>"
