package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.Settings
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.printToString
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeUp
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.Intents.intended
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.espresso.intent.matcher.IntentMatchers.hasData
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.regex.Pattern
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.Here
import net.oele.smaltino.ui.PhotoAccess
import net.oele.smaltino.ui.RecentMedia
import net.oele.smaltino.ui.Whereabouts
import org.hamcrest.Matchers.allOf
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

/**
 * The attach panel (AttachPanel.kt; .lab/attach/spec.md): what the plus in the composer opens.
 * The device's recent photos and videos at its top, which Android must allow first, and round
 * buttons under them that do what the + menu's items did.
 *
 * In this order (by name): Android's permission is asked and refused first, then some photos
 * are allowed, then all. Allowed, a permission cannot be taken back in the middle of a run
 * (Android stops the app, and the run with it), and every run starts with the app's data
 * cleared, which clears what was allowed too (scripts/test-android.sh). The photos and the
 * video the tests choose from are put into the emulator's store of media by the tests, and
 * taken out again after each. The system's own screens (its pickers, the camera, its
 * settings) are stood in for, as in FilesTest; Android's question is answered on the screen.
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class AttachPanelTest : AppTest() {
    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() = Intents.release()

    private val context: Context get() = instrumentation.targetContext
    private val inserted = mutableListOf<Uri>()

    @After
    fun mediaGone() {
        for (uri in inserted) runCatching { context.contentResolver.delete(uri, null, null) }
        Whereabouts.forTests = null
    }

    /** A new account, signed in, in a new room of its own named [name]. */
    private fun inARoom(name: String) {
        register("ana$run", "ana-secret-1")
        signIn("ana$run", "ana-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val client = account.everyone().single()
        runBlocking { client.createRoom(name, emptyList(), true, null) }
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the conversation", hasTestTag("composer"))
    }

    /** The plus touched, once it can be: while the conversation is still being read, it cannot. */
    private fun touchThePlus() {
        waitFor("the plus", hasContentDescription("Attach") and isEnabled())
        app.onNode(hasContentDescription("Attach")).performSemanticsAction(SemanticsActions.OnClick)
    }

    private fun openPanel() {
        touchThePlus()
        waitFor("the attach panel", hasTestTag("attach-panel"))
    }

    private fun panelGone(how: String) = waitUntil("the panel gone, $how") {
        app.onAllNodes(hasTestTag("attach-panel")).fetchSemanticsNodes().isEmpty()
    }

    private fun picture(red: Int, green: Int, blue: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.rgb(red, green, blue))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Puts a file into the device's store of photos and videos, as a camera app would. */
    private fun intoTheStore(name: String, mime: String, bytes: ByteArray, video: Boolean): Uri {
        val resolver = context.contentResolver
        val base = if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val uri = resolver.insert(
            base,
            ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                put(MediaStore.MediaColumns.MIME_TYPE, mime)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) put(MediaStore.MediaColumns.IS_PENDING, 1)
            },
        )!!
        inserted += uri
        resolver.openOutputStream(uri)!!.use { it.write(bytes) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        }
        return uri
    }

    /** A file among the app's own, which it can read by its address. */
    private fun atHand(name: String, bytes: ByteArray): Uri = Uri.fromFile(File(context.cacheDir, name).apply { writeBytes(bytes) })

    /**
     * Android's question about the photos, on the screen: answered "Don't allow" (the button by
     * its name in the permission controller, or by its words where it has none, as Android 15's
     * question for photos and videos).
     */
    private fun refuse(device: UiDevice) {
        val no = listOf(
            By.res(Pattern.compile(".*:id/permission_deny(_and_dont_ask_again)?_button")),
            By.text(Pattern.compile("Don.t allow", Pattern.CASE_INSENSITIVE)),
        )
        var button: UiObject2? = null
        val until = System.currentTimeMillis() + 20_000
        while (button == null && System.currentTimeMillis() < until) {
            button = no.firstNotNullOfOrNull { device.findObject(it) }
            if (button == null) Thread.sleep(200)
        }
        if (button == null) {
            device.takeScreenshot(File("/sdcard/Download/smaltino-shots/attach-unasked.png"))
            val tree = runCatching { app.onAllNodes(isRoot()).printToString(Int.MAX_VALUE) }.getOrElse { "($it)" }
            throw AssertionError(
                "Android did not ask for the photos (in front: ${device.currentPackageName}, " +
                    "asked: ${RecentMedia.asked(context)}, access: ${RecentMedia.access(context)})\n$tree",
            )
        }
        val asking = button.applicationPackage
        button.click()
        device.wait(Until.gone(By.pkg(asking)), 10_000)
        device.waitForIdle()
        app.waitForIdle()
    }

    private fun grant(vararg permissions: String) {
        for (permission in permissions) instrumentation.uiAutomation.grantRuntimePermission(context.packageName, permission)
    }

    private fun allPhotos() = grant(
        *if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
        } else {
            arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
        },
    )

    private fun chosen(on: Boolean) = SemanticsMatcher.expectValue(SemanticsProperties.ToggleableState, if (on) ToggleableState.On else ToggleableState.Off)

    /**
     * The first time the panel opens, Android is asked for the photos (and never before: the app
     * started, and the conversation opened, without the question). Refused, a tile in the
     * strip's place asks again; refused twice, Android asks no more, and the tile leads to the
     * app's page in Android's settings.
     */
    @Test
    fun aTheFirstOpeningAsksAndARefusalLeavesATileThatAsksAgain() {
        context.getSharedPreferences("photos", Context.MODE_PRIVATE).edit().remove("asked").commit()
        assertEquals("photos allowed before the test", PhotoAccess.NONE, RecentMedia.access(context))
        val device = UiDevice.getInstance(instrumentation)
        inARoom("Kiln")
        assertTrue("asked before the panel was opened", !RecentMedia.asked(context))

        // Opening the sheet needs a Compose frame. Keep the test clock advancing while
        // waiting for its permission request, then answer Android's dialog through UiDevice.
        touchThePlus()
        waitUntil("the panel to ask for photos") { RecentMedia.asked(context) }
        refuse(device)
        waitFor("the tile that asks", hasTestTag("recent-allow") and hasText("Show recent photos here"))
        // The camera before it, as before the photos.
        waitFor("the camera's tile", hasTestTag("recent-camera") and hasContentDescription("Take a photo"))
        shotInEach("attach-denied") {
            if (app.onAllNodes(hasTestTag("attach-panel")).fetchSemanticsNodes().isEmpty()) openPanel()
        }

        app.onNodeWithTag("recent-allow").performClick()
        refuse(device)
        waitFor("the tile, still", hasTestTag("recent-allow"))
        assertTrue("Android asks no more", RecentMedia.refusedForGood(app.activity))

        intending(hasAction(Settings.ACTION_APPLICATION_DETAILS_SETTINGS))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, null))
        app.onNodeWithTag("recent-allow").performClick()
        intended(allOf(hasAction(Settings.ACTION_APPLICATION_DETAILS_SETTINGS), hasData(Uri.fromParts("package", context.packageName, null))))
    }

    /** Some photos allowed (Android 14): those, and a tile to choose more, in the strip. */
    @Test
    fun bWithSomeAllowedATileChoosesMore() {
        assumeTrue("Android 14 allows some photos only", Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        grant(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
        assertEquals(PhotoAccess.SOME, RecentMedia.access(context))
        inARoom("Kiln")
        openPanel()
        waitFor("the strip", hasTestTag("recent-strip"))
        waitFor("the tile to choose more", hasTestTag("recent-more") and hasText("Choose more"))
        assertTrue("no tile that asks for all", app.onAllNodes(hasTestTag("recent-allow")).fetchSemanticsNodes().isEmpty())
    }

    /**
     * All allowed: the strip holds the device's newest photos and videos, newest first, after
     * the camera; a video says how long it is. Two selected are numbered in the order they
     * were, "Add 2" lays them ready with the message as the system's picker does, and the
     * panel goes. Drawn up, the strip is a grid.
     */
    @Test
    fun cTwoRecentPicturesSelectedAreLaidReady() {
        allPhotos()
        val clip = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        intoTheStore("attach-v-$run.mp4", "video/mp4", clip, video = true)
        intoTheStore("attach-a-$run.png", "image/png", picture(200, 120, 30), video = false)
        intoTheStore("attach-b-$run.png", "image/png", picture(30, 80, 190), video = false)
        inARoom("Kiln")
        openPanel()
        waitFor("the strip", hasTestTag("recent-strip"))
        waitUntil("the three newest in it") { app.onAllNodes(hasTestTag("recent-tile")).fetchSemanticsNodes().size >= 3 }
        val tiles = app.onAllNodes(hasTestTag("recent-tile"))
        tiles[0].assert(hasContentDescription("Photo"))
        tiles[1].assert(hasContentDescription("Photo"))
        tiles[2].assert(hasContentDescription("Video, 0:01"))
        assertTrue("no tile that asks", app.onAllNodes(hasTestTag("recent-allow")).fetchSemanticsNodes().isEmpty())

        tiles[0].performClick()
        tiles[1].performClick()
        tiles[0].assert(chosen(true))
        tiles[1].assert(chosen(true))
        tiles[2].assert(chosen(false))
        waitFor("the way to add them", hasTestTag("recent-add") and hasText("Add 2"))
        shotInEach("attach-after")
        // Let go of one, and chosen again: still two.
        tiles[1].performClick()
        waitFor("one", hasTestTag("recent-add") and hasText("Add 1"))
        tiles[1].performClick()
        waitFor("two again", hasTestTag("recent-add") and hasText("Add 2"))

        // Drawn up, a grid, with the two still chosen.
        app.onNodeWithTag("recent-strip").performTouchInput { swipeUp(startY = bottom, endY = top - 800f) }
        waitFor("the grid", hasTestTag("recent-grid"))
        waitUntil("the two chosen in it") { app.onAllNodes(hasTestTag("recent-tile") and chosen(true)).fetchSemanticsNodes().size == 2 }
        shotInEach("attach-grid")

        app.onNodeWithTag("recent-add").performClick()
        panelGone("after adding")
        waitFor("the first, ready to go", hasText("attach-b-$run.png", substring = true))
        waitFor("the second, ready to go", hasText("attach-a-$run.png", substring = true))
        waitUntil("both shown small") { app.onAllNodes(hasTestTag("picked-picture"), useUnmergedTree = true).fetchSemanticsNodes().size == 2 }
    }

    /** Each round button does what its menu item did, and puts the panel away. */
    @Test
    fun dEachButtonDoesWhatItsMenuItemDid() {
        allPhotos()
        grant(Manifest.permission.CAMERA)
        inARoom("Kiln")

        // In the order of the spec, four to a row.
        openPanel()
        val order = listOf("gallery", "photo", "video", "files", "poll", "location", "formatting")
        val names = listOf("Gallery", "Camera", "Video", "File", "Poll", "Location", "Formatting")
        val places = order.mapIndexed { at, tag ->
            val node = app.onNodeWithTag("attach-$tag")
            node.assert(hasText(names[at]))
            node.fetchSemanticsNode().boundsInWindow
        }
        for (row in places.chunked(4)) {
            assertTrue("one row: $row", row.all { abs(it.top - row[0].top) < 1f })
            assertTrue("left to right: $row", row.zipWithNext().all { (a, b) -> a.left < b.left })
        }
        assertTrue("the second row under the first", places[4].top > places[0].bottom - 1f)
        inASheet("the panel", hasTestTag("attach-panel"))

        // Gallery: the system's picker of photos and videos.
        intending(hasAction(MediaStore.ACTION_PICK_IMAGES))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(atHand("gallery-$run.png", picture(90, 160, 60)))))
        app.onNodeWithTag("attach-gallery").performClick()
        panelGone("after Gallery")
        waitFor("what the gallery gave, ready to go", hasText("gallery-$run.png", substring = true))

        // Camera: a photo taken by the camera app, where the app asked.
        intending(hasAction(MediaStore.ACTION_IMAGE_CAPTURE)).respondWithFunction { asked ->
            @Suppress("DEPRECATION")
            val out = asked.getParcelableExtra<Uri>(MediaStore.EXTRA_OUTPUT)!!
            context.contentResolver.openOutputStream(out)!!.use { it.write(picture(220, 220, 220)) }
            Instrumentation.ActivityResult(Activity.RESULT_OK, null)
        }
        openPanel()
        app.onNodeWithTag("attach-photo").performClick()
        panelGone("after Camera")
        waitFor("the photo, ready to go", hasText("photo-", substring = true))

        // Video: one recorded by the camera app.
        val clip = instrumentation.context.assets.open("second.mp4").use { it.readBytes() }
        intending(hasAction(MediaStore.ACTION_VIDEO_CAPTURE)).respondWithFunction { asked ->
            @Suppress("DEPRECATION")
            val out = asked.getParcelableExtra<Uri>(MediaStore.EXTRA_OUTPUT)!!
            context.contentResolver.openOutputStream(out)!!.use { it.write(clip) }
            Instrumentation.ActivityResult(Activity.RESULT_OK, null)
        }
        openPanel()
        app.onNodeWithTag("attach-video").performClick()
        panelGone("after Video")
        waitFor("the video, ready to go", hasText("video-", substring = true))

        // File: the system's picker of files.
        intending(hasAction(Intent.ACTION_GET_CONTENT))
            .respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(atHand("notes-$run.txt", "cone 10".toByteArray()))))
        openPanel()
        app.onNodeWithTag("attach-files").performClick()
        panelGone("after File")
        waitFor("the file, ready to go", hasText("notes-$run.txt", substring = true))

        // Poll: its form.
        openPanel()
        app.onNodeWithTag("attach-poll").performClick()
        panelGone("after Poll")
        waitFor("the poll's form", hasTestTag("poll-question"))
        back()
        waitUntil("the poll's form gone") { app.onAllNodes(hasTestTag("poll-question")).fetchSemanticsNodes().isEmpty() }

        // Location: the map, where the device is.
        Whereabouts.forTests = Here(52.3702, 4.8952, 12.0)
        openPanel()
        app.onNodeWithTag("attach-location").performClick()
        panelGone("after Location")
        waitFor("the map", hasTestTag("map"))
        back()
        waitUntil("the map gone") { app.onAllNodes(hasTestTag("map")).fetchSemanticsNodes().isEmpty() }

        // Formatting: the bar over the box; the button then says it is on, and puts it away.
        openPanel()
        app.onNodeWithTag("attach-formatting").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, false))
        app.onNodeWithTag("attach-formatting").performClick()
        panelGone("after Formatting")
        waitFor("the bar", hasTestTag("format-bar"))
        openPanel()
        app.onNodeWithTag("attach-formatting").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, true))
        app.onNodeWithTag("attach-formatting").performClick()
        waitUntil("the bar gone") { app.onAllNodes(hasTestTag("format-bar")).fetchSemanticsNodes().isEmpty() }
    }

    /** An answer takes no files, as before: its panel holds the formatting alone, and no photos. */
    @Test
    fun dbAnAnswersPanelHoldsTheFormattingAlone() {
        allPhotos()
        inARoom("Kiln")
        app.onNodeWithTag("composer").performTextReplacement("the glaze held")
        send()
        waitFor("the message", hasText("the glaze held"))
        app.onNode(hasText("the glaze held")).performTouchInput { longClick() }
        waitFor("what can be done with the message", hasText("Reply"))
        app.onNodeWithText("Reply").performClick()
        waitFor("the answer's card", hasContentDescription("Replying to ana$run: the glaze held"))
        openPanel()
        app.onNodeWithTag("attach-formatting").assertExists()
        assertTrue("no other buttons", app.onAllNodes(hasTestTag("attach-gallery")).fetchSemanticsNodes().isEmpty())
        assertTrue("no photos", app.onAllNodes(hasTestTag("recent-camera")).fetchSemanticsNodes().isEmpty())
        app.onNodeWithTag("attach-formatting").performClick()
        panelGone("after Formatting")
        waitFor("the bar, for the answer too", hasTestTag("format-bar"))
    }

    /** The panel goes with the back key, a swipe down, and a touch beside it. */
    @Test
    fun eThePanelGoesWithBackASwipeOrATouchBesideIt() {
        allPhotos()
        inARoom("Kiln")
        openPanel()
        back()
        panelGone("by the back key")

        openPanel()
        app.onNodeWithTag("attach-panel").performTouchInput { swipeDown(startY = top + 10f, endY = bottom) }
        panelGone("by a swipe down")

        openPanel()
        val device = UiDevice.getInstance(instrumentation)
        device.click(device.displayWidth / 2, device.displayHeight / 8)
        panelGone("by a touch beside it")
        // What is written stays.
        app.onNodeWithTag("composer").assertExists()
    }
}
