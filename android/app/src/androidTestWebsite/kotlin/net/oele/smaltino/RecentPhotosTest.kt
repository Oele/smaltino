package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.content.Context
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.printToString
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.lifecycle.Lifecycle
import androidx.compose.ui.test.swipeUp
import androidx.test.espresso.intent.Intents.intended
import androidx.test.espresso.intent.Intents.intending
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.espresso.intent.matcher.IntentMatchers.hasData
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.io.File
import java.util.regex.Pattern
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.JustTakenPhotos
import net.oele.smaltino.ui.PhotoAccess
import net.oele.smaltino.ui.RecentMedia
import org.hamcrest.Matchers.allOf
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

/**
 * The website build's strip of recent photos in the attach panel (RecentPhotos.kt): the
 * device's recent photos and videos at its top, which Android must allow first.
 *
 * In this order (by name): Android's permission is asked and refused first, then some photos
 * are allowed, then all. Allowed, a permission cannot be taken back in the middle of a run
 * (Android stops the app, and the run with it), and every run starts with the app's data
 * cleared, which clears what was allowed too (scripts/test-android.sh); no other test allows
 * them. The photos and the video the tests choose from are put into the emulator's store of
 * media by the tests, and taken out again after each. Android's question is answered on the
 * screen; its settings are stood in for.
 *
 * So are the photos "just taken" (JustTakenPhotos.kt, JustTakenChip.kt): put in the camera's
 * folder as a camera app puts them, they are offered above the box only with all the photos
 * allowed, and each once.
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class RecentPhotosTest : PanelTest() {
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
        // (A touch on a question that is only just coming up can go unheard: once more then.)
        if (!device.wait(Until.gone(By.pkg(asking)), 5_000)) {
            runCatching { no.firstNotNullOfOrNull { device.findObject(it) }?.click() }
            device.wait(Until.gone(By.pkg(asking)), 10_000)
        }
        device.waitForIdle()
        app.waitForIdle()
    }

    /**
     * The panel opens the first time without a question from Android, with all its ways and, in the
     * photos' place, the tile that has it ask. Touched, Android asks. Refused, the tile asks
     * again; refused twice, Android asks no more, and the tile leads to the app's page in
     * Android's settings.
     */
    @Test
    fun aThePanelOpensWithoutAQuestionAndItsTileAsks() {
        context.getSharedPreferences("photos", Context.MODE_PRIVATE).edit().remove("asked").commit()
        assertEquals("photos allowed before the test", PhotoAccess.NONE, RecentMedia.access(context))
        val device = UiDevice.getInstance(instrumentation)
        inARoom("Kiln")
        openPanel()
        waitFor("the tile that asks", hasTestTag("recent-allow") and hasText(t("Show recent photos here")))
        // The camera before it, as before the photos, and the ways that need no photos.
        waitFor("the camera's tile", hasTestTag("recent-camera") and hasContentDescription(t("Take a photo")))
        for (way in listOf("attach-files", "attach-poll", "attach-location")) waitFor(way, hasTestTag(way))
        shotInEach("attach-unasked-tile") {
            if (app.onAllNodes(hasTestTag("attach-panel")).fetchSemanticsNodes().isEmpty()) openPanel()
        }
        assertEquals("Android asked nothing", context.packageName, device.currentPackageName)
        assertTrue("nor was it told to ask", !RecentMedia.asked(context))

        app.onNodeWithTag("recent-allow").performClick()
        waitUntil("the tile to have Android ask") { RecentMedia.asked(context) }
        refuse(device)
        waitFor("the tile that asks, again", hasTestTag("recent-allow") and hasText(t("Show recent photos here")))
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

    /** No photos allowed: no photo just taken is offered above the box, and nothing is asked for it. */
    @Test
    fun abWithoutThePhotosNoPhotoJustTakenIsOffered() {
        assertEquals(PhotoAccess.NONE, RecentMedia.access(context))
        intoTheStore("taken-none-$run.png", "image/png", picture(40, 160, 90), video = false, folder = CAMERA)
        inARoom("Kiln")
        noPhotoJustTaken("without the photos allowed")
        assertEquals("Android asked nothing", context.packageName, UiDevice.getInstance(instrumentation).currentPackageName)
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
        waitFor("the tile to choose more", hasTestTag("recent-more") and hasText(t("Choose more")))
        assertTrue("no tile that asks for all", app.onAllNodes(hasTestTag("recent-allow")).fetchSemanticsNodes().isEmpty())
    }

    /**
     * Some photos allowed: a photo just taken is not offered above the box, though the app can
     * see this one (it put it there itself): with some allowed it cannot see what the camera
     * takes, and so offers none.
     */
    @Test
    fun bbWithSomeAllowedNoPhotoJustTakenIsOffered() {
        assumeTrue("Android 14 allows some photos only", Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        assertEquals(PhotoAccess.SOME, RecentMedia.access(context))
        intoTheStore("taken-some-$run.png", "image/png", picture(40, 160, 90), video = false, folder = CAMERA)
        inARoom("Kiln")
        noPhotoJustTaken("with some photos allowed")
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
        tiles[0].assert(hasContentDescription(t("Photo")))
        tiles[1].assert(hasContentDescription(t("Photo")))
        tiles[2].assert(hasContentDescription(t("Video, {length}", "length" to "0:01")))
        assertTrue("no tile that asks", app.onAllNodes(hasTestTag("recent-allow")).fetchSemanticsNodes().isEmpty())

        tiles[0].performClick()
        tiles[1].performClick()
        tiles[0].assert(chosen(true))
        tiles[1].assert(chosen(true))
        tiles[2].assert(chosen(false))
        waitFor("the way to add them", hasTestTag("recent-add") and hasText(t("Add {count}", "count" to 2)))
        shotInEach("attach-after")
        // Let go of one, and chosen again: still two.
        tiles[1].performClick()
        waitFor("one", hasTestTag("recent-add") and hasText(t("Add {count}", "count" to 1)))
        tiles[1].performClick()
        waitFor("two again", hasTestTag("recent-add") and hasText(t("Add {count}", "count" to 2)))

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

    @After
    fun clockBack() {
        JustTakenPhotos.laterForTests = 0
    }

    /** Back from the conversation to the list of them. */
    private fun toTheList() {
        // (A keyboard that is up goes with the first "back".)
        repeat(3) { if (app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isNotEmpty()) back() }
        waitUntil("the list") { app.onAllNodes(hasTestTag("composer")).fetchSemanticsNodes().isEmpty() }
    }

    /** The photo just taken, offered above the box: its picture and what it is, and the way away. */
    private fun offered(what: String) {
        waitFor(what, hasTestTag("just-taken") and hasContentDescription(t("Photo just taken: add to message")))
        waitFor("the way to wave it away", hasTestTag("just-taken-close") and hasContentDescription(t("Not this one")))
    }

    /**
     * All allowed, a conversation open: a photo taken with the camera app while Smaltino was
     * out of sight is offered above the box as it comes back to the front, small, with what
     * it is. Touched, it lies ready with the message as one picked in the panel does, and is
     * not sent. Opened again, the conversation does not offer it a second time.
     */
    @Test
    fun dAPhotoJustTakenIsOfferedAsTheAppComesBackAndLaidReadyOnce() {
        allPhotos()
        inARoom("Kiln")
        noPhotoJustTaken("before one was taken")

        // Out of sight, as the camera app comes to the front; the photo it takes; back.
        val scenario = app.activityRule.scenario
        scenario.moveToState(Lifecycle.State.STARTED)
        intoTheStore("taken-$run.png", "image/png", picture(220, 70, 50), video = false, folder = CAMERA)
        scenario.moveToState(Lifecycle.State.RESUMED)
        offered("the photo just taken, offered as the app came back")
        waitUntil("its small picture") {
            app.onAllNodes(hasTestTag("just-taken-picture"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue("nothing laid ready by itself", app.onAllNodes(hasTestTag("picked-picture"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty())
        shotInEach("just-taken")

        app.onNodeWithTag("just-taken").performClick()
        waitFor("it, ready to go", hasText("taken-$run.png", substring = true))
        waitUntil("it, shown small") { app.onAllNodes(hasTestTag("picked-picture"), useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
        waitUntil("the offer gone") { app.onAllNodes(hasTestTag("just-taken")).fetchSemanticsNodes().isEmpty() }
        shotInEach("just-taken-laid")

        // The conversation opened again: not offered a second time.
        toTheList()
        app.onNodeWithText("Kiln").performClick()
        waitFor("one ready to go, still", hasText("taken-$run.png", substring = true))
        noPhotoJustTaken("a second time")
    }

    /**
     * All allowed: a photo just taken is offered as a conversation opens. Waved away, it goes,
     * nothing is laid ready, and another conversation does not offer it either.
     */
    @Test
    fun eAPhotoJustTakenWavedAwayIsNotOfferedElsewhere() {
        allPhotos()
        intoTheStore("taken-away-$run.png", "image/png", picture(30, 90, 200), video = false, folder = CAMERA)
        inARoom("Kiln")
        offered("the photo just taken, offered as the conversation opened")
        app.onNodeWithTag("just-taken-close").performClick()
        waitUntil("the offer gone") { app.onAllNodes(hasTestTag("just-taken")).fetchSemanticsNodes().isEmpty() }
        assertTrue("nothing laid ready", app.onAllNodes(hasTestTag("picked-picture"), useUnmergedTree = true).fetchSemanticsNodes().isEmpty())

        runBlocking { account.everyone().single().createRoom("Glaze", emptyList(), true, null) }
        toTheList()
        waitFor("the other room", hasText("Glaze"))
        app.onNodeWithText("Glaze").performClick()
        noPhotoJustTaken("in another conversation")
    }

    /** All allowed: a photo added more than two minutes ago is not offered. */
    @Test
    fun fAPhotoOlderThanTwoMinutesIsNotOffered() {
        allPhotos()
        val before = intoTheStore("taken-before-$run.png", "image/png", picture(90, 90, 20), video = false, folder = CAMERA)
        // (As if the clock went on three minutes since.)
        JustTakenPhotos.laterForTests = 3 * 60 * 1000L
        inARoom("Kiln")
        noPhotoJustTaken("taken three minutes ago")
        // A photo of now outside the camera's folder (one saved, a screenshot) neither; the
        // one before gone, which is of now in truth.
        context.contentResolver.delete(before, null, null)
        JustTakenPhotos.laterForTests = 0
        intoTheStore("saved-$run.png", "image/png", picture(90, 20, 90), video = false)
        intoTheStore("screen-$run.png", "image/png", picture(20, 90, 90), video = false, folder = "DCIM/Screenshots/")
        toTheList()
        app.onNodeWithText("Kiln").performClick()
        noPhotoJustTaken("for a photo not from the camera")
    }
}
