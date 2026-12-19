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
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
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
import net.oele.smaltino.ui.PhotoAccess
import net.oele.smaltino.ui.RecentMedia
import org.hamcrest.Matchers.allOf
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
        device.wait(Until.gone(By.pkg(asking)), 10_000)
        device.waitForIdle()
        app.waitForIdle()
    }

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
        waitFor("the tile that asks", hasTestTag("recent-allow") and hasText(t("Show recent photos here")))
        // The camera before it, as before the photos.
        waitFor("the camera's tile", hasTestTag("recent-camera") and hasContentDescription(t("Take a photo")))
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
        waitFor("the tile to choose more", hasTestTag("recent-more") and hasText(t("Choose more")))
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
}
