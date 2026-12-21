package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.ext.SdkExtensions
import android.provider.MediaStore
import androidx.annotation.RequiresApi
import androidx.annotation.RequiresExtension
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.photopicker.embedded.testing.TestEmbeddedPhotoPickerProvider
import androidx.test.espresso.intent.Intents.intended
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.UiDevice
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.PickedPhotos
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

/**
 * Google Play's build: the attach panel's photos are Android's own picker (PickedPhotos.kt),
 * and the app asks Android for none of the device's photos. Where Android has the picker to
 * embed (Android 14 with the SDK extension 15), it stands in the panel, and a stand-in for it
 * (the photopicker library's own, for tests) says what is chosen; where it has not, as on
 * the emulators the tests run on (Android 15, the extension at 13), a tile opens the picker
 * as a screen of its own, stood in for as in AttachPanelTest.
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class PlayPhotosTest : PanelTest() {
    @After
    fun pickerGone() {
        PickedPhotos.providerForTests = null
    }

    /** A peer in the room, and what it sees there. */
    private inner class Seen(room: String) : AutoCloseable {
        private val seen = AtomicReference<List<TimelineItem>>(emptyList())
        private val timeline = runBlocking {
            val peer = peer("ben$run", "ben-secret-1")
            peer.joinRoom(room)
            peer.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = seen.set(items)
                },
            )
        }

        fun files(): List<String> = seen.get().filterIsInstance<TimelineItem.Event>().mapNotNull { (it.body as? EventBody.Media)?.filename }

        override fun close() = timeline.close()
    }

    /** The photos are Android's to show: the build asks for none of them. */
    @Test
    fun aTheBuildAsksForNoPhotos() {
        val asked = requested()
        for (permission in listOf(
            Manifest.permission.READ_MEDIA_IMAGES,
            Manifest.permission.READ_MEDIA_VIDEO,
            Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
            Manifest.permission.READ_EXTERNAL_STORAGE,
        )) {
            assertFalse("$permission asked for", permission in asked)
        }
    }

    /**
     * Without the picker to embed: the camera and a tile in the photos' place, and no question
     * of Android's. The tile opens Android's picker; the two chosen there are laid ready, and
     * sent.
     */
    @Test
    fun bWithoutThePickerInThePanelATileOpensItAndWhatIsChosenIsSent() {
        assumeTrue("Android has no picker to embed here", !PickedPhotos.embeddable)
        val ben = register("ben$run", "ben-secret-1")
        val room = inARoom("Kiln", listOf(ben))
        Seen(room).use { seen ->
            openPanel()
            waitFor("the camera's tile", hasTestTag("recent-camera") and hasContentDescription(t("Take a photo")))
            waitFor("the tile that opens Android's picker", hasTestTag("recent-pick") and hasText(t("Choose photos and videos")))
            for (tag in listOf("recent-allow", "recent-strip", "recent-grid", "photo-picker")) {
                assertTrue("no $tag", app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty())
            }
            // Android asked nothing: the app is still in front.
            assertEquals(context.packageName, UiDevice.getInstance(instrumentation).currentPackageName)
            shotInEach("attach-play")

            val first = atHand("picked-a-$run.png", picture(200, 120, 30))
            val second = atHand("picked-b-$run.png", picture(30, 80, 190))
            val chose = Intent().apply { clipData = ClipData.newRawUri(null, first).apply { addItem(ClipData.Item(second)) } }
            intending(hasAction(MediaStore.ACTION_PICK_IMAGES)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_OK, chose))
            app.onNodeWithTag("recent-pick").performClick()
            panelGone("after choosing")
            intended(hasAction(MediaStore.ACTION_PICK_IMAGES))
            waitFor("the first, ready to go", hasText("picked-a-$run.png", substring = true))
            waitFor("the second, ready to go", hasText("picked-b-$run.png", substring = true))
            send()
            waitUntil("both at the other end") { seen.files().containsAll(listOf("picked-a-$run.png", "picked-b-$run.png")) }
        }
    }

    /**
     * No photo just taken is offered above the box (JustTakenChip.kt): this build may not read
     * the device's photos, and has nothing that would. Not even one the app can see, as it put
     * it in the camera's folder itself; and nothing of Android's is asked.
     */
    @Test
    fun bbNoPhotoJustTakenIsOfferedAboveTheBox() {
        assertNull("nothing that offers a photo just taken", Built.justTaken)
        intoTheStore("taken-$run.png", "image/png", picture(220, 70, 50), video = false, folder = CAMERA)
        inARoom("Kiln")
        noPhotoJustTaken("in Google Play's build")
        assertEquals("Android asked nothing", context.packageName, UiDevice.getInstance(instrumentation).currentPackageName)
    }

    /**
     * Android's picker in the panel (stood in for): each one chosen there counts, in the order
     * chosen, and one let go of no longer; the picker's "done" lays them ready, and they are
     * sent.
     */
    @Test
    fun cInThePanelsPickerWhatIsChosenIsLaidReadyInItsOrder() {
        assumeTrue("Android has the picker to embed (Android 14 with the SDK extension 15)", PickedPhotos.embeddable)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
            SdkExtensions.getExtensionVersion(Build.VERSION_CODES.UPSIDE_DOWN_CAKE) >= 15
        ) {
            chooseInThePanel()
        }
    }

    @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    @RequiresExtension(extension = Build.VERSION_CODES.UPSIDE_DOWN_CAKE, version = 15)
    private fun chooseInThePanel() {
        val provider = TestEmbeddedPhotoPickerProvider.get()
        PickedPhotos.providerForTests = provider
        val ben = register("ben$run", "ben-secret-1")
        val room = inARoom("Kiln", listOf(ben))
        Seen(room).use { seen ->
            openPanel()
            waitFor("Android's picker in the panel", hasTestTag("photo-picker"))
            waitFor("the camera beside it", hasTestTag("recent-camera"))
            waitUntil("its session open") { provider.sessions.isNotEmpty() }
            val session = provider.sessions.single()
            val first = atHand("picked-a-$run.png", picture(200, 120, 30))
            val second = atHand("picked-b-$run.png", picture(30, 80, 190))
            fun on(what: () -> Unit) = instrumentation.runOnMainSync(what)
            on { provider.notifySelectedUris(session, listOf<Uri>(second)) }
            on { provider.notifySelectedUris(session, listOf<Uri>(first)) }
            waitFor("the way to add them", hasTestTag("recent-add") and hasText(t("Add {count}", "count" to 2)))
            on { provider.notifyDeselectedUris(session, listOf<Uri>(first)) }
            waitFor("one", hasTestTag("recent-add") and hasText(t("Add {count}", "count" to 1)))
            on { provider.notifySelectedUris(session, listOf<Uri>(first)) }
            waitFor("two again", hasTestTag("recent-add") and hasText(t("Add {count}", "count" to 2)))
            on { provider.notifySelectionComplete(session) }
            panelGone("after the picker's done")
            waitFor("the first chosen, ready to go", hasText("picked-b-$run.png", substring = true))
            waitFor("the second, ready to go", hasText("picked-a-$run.png", substring = true))
            send()
            waitUntil("both at the other end") { seen.files().containsAll(listOf("picked-a-$run.png", "picked-b-$run.png")) }
        }
    }
}
