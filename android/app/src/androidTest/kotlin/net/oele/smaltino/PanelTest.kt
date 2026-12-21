package net.oele.smaltino

import android.Manifest
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.espresso.intent.Intents
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.Whereabouts
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before

/**
 * What the tests of the attach panel share (AttachPanel.kt): a room to open it in, pictures
 * and a video put into the device's store of media and taken out again after each test, and
 * the system's own screens stood in for (Intents), as in FilesTest. Both builds' tests use it:
 * AttachPanelTest here, RecentPhotosTest in the website build's (its strip of recent photos)
 * and PlayPhotosTest in Google Play's (Android's photo picker).
 */
abstract class PanelTest : AppTest() {
    @Before
    fun standIn() = Intents.init()

    @After
    fun standInGone() = Intents.release()

    protected val context: Context get() = instrumentation.targetContext
    private val inserted = mutableListOf<Uri>()

    @After
    fun mediaGone() {
        for (uri in inserted) runCatching { context.contentResolver.delete(uri, null, null) }
        Whereabouts.forTests = null
        Whereabouts.allowedForTests = null
    }

    /** A new account, signed in, in a new room of its own named [name]. */
    protected fun inARoom(name: String, invite: List<String> = emptyList()): String {
        register("ana$run", "ana-secret-1")
        signIn("ana$run", "ana-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val room = runBlocking { client.createRoom(name, invite, true, null) }
        waitFor("the room", hasText(name))
        app.onNodeWithText(name).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        return room
    }

    /** The plus touched, once it can be: while the conversation is still being read, it cannot. */
    protected fun touchThePlus() {
        waitFor("the plus", hasContentDescription(t("Attach")) and isEnabled())
        app.onNode(hasContentDescription(t("Attach"))).performSemanticsAction(SemanticsActions.OnClick)
    }

    protected fun openPanel() {
        touchThePlus()
        waitFor("the attach panel", hasTestTag("attach-panel"))
    }

    protected fun panelGone(how: String) = waitUntil("the panel gone, $how") {
        app.onAllNodes(hasTestTag("attach-panel")).fetchSemanticsNodes().isEmpty()
    }

    protected fun picture(red: Int, green: Int, blue: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.rgb(red, green, blue))
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /**
     * Puts a file into the device's store of photos and videos, as a camera app would: in
     * [folder] where one is given (from Android 10; [CAMERA], where camera apps put theirs),
     * else where Android puts such a file (Pictures, Movies).
     */
    protected fun intoTheStore(name: String, mime: String, bytes: ByteArray, video: Boolean, folder: String? = null): Uri {
        val resolver = context.contentResolver
        val base = if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val uri = resolver.insert(
            base,
            ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                put(MediaStore.MediaColumns.MIME_TYPE, mime)
                if (folder != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) put(MediaStore.MediaColumns.RELATIVE_PATH, folder)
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
    protected fun atHand(name: String, bytes: ByteArray): Uri = Uri.fromFile(File(context.cacheDir, name).apply { writeBytes(bytes) })

    protected fun grant(vararg permissions: String) {
        for (permission in permissions) instrumentation.uiAutomation.grantRuntimePermission(context.packageName, permission)
    }

    /** The permissions the build asks Android for, in its manifest. */
    protected fun requested(): Set<String> =
        context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS).requestedPermissions.orEmpty().toSet()

    /**
     * The panel opened without Android's question about the photos in front of it, for the
     * tests of what is not the photos: as if the website build had asked once already, and
     * been refused (its first opening asks, RecentPhotosTest). Not allowed for real, as that
     * cannot be taken back within a run, and RecentPhotosTest begins with nothing allowed.
     * Google Play's build asks no such thing.
     */
    protected fun noPhotoQuestion() {
        context.getSharedPreferences("photos", Context.MODE_PRIVATE).edit().putBoolean("asked", true).commit()
    }

    /** All photos and videos allowed, where the build asks for them at all (the website build). */
    protected fun allPhotos() = grant(
        *(
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
            } else {
                arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
            }
            ).filter { it in requested() }.toTypedArray(),
    )

    /**
     * That no photo just taken is offered above the box (JustTakenChip.kt) in the conversation
     * that is open, [why]: looked for a while, as it is looked for as the conversation opens.
     */
    protected fun noPhotoJustTaken(why: String) {
        waitFor("the conversation", hasTestTag("composer"))
        val until = System.currentTimeMillis() + 4_000
        while (System.currentTimeMillis() < until) {
            app.waitForIdle()
            assertTrue("a photo just taken offered $why", app.onAllNodes(hasTestTag("just-taken")).fetchSemanticsNodes().isEmpty())
            Thread.sleep(250)
        }
    }

    protected fun chosen(on: Boolean) = SemanticsMatcher.expectValue(SemanticsProperties.ToggleableState, if (on) ToggleableState.On else ToggleableState.Off)

    companion object {
        /** Where camera apps put the photos they take. */
        const val CAMERA = "DCIM/Camera/"
    }
}
