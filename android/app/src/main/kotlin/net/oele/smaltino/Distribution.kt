package net.oele.smaltino

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.flow.StateFlow

/**
 * What the two builds of the app differ in. They are one app, with one name and one key, and
 * each installs over the other (the flavors in build.gradle.kts):
 *
 * - `website`, the APK on the project's own site and among its releases on GitHub
 *   (scripts/publish-android.sh, publish-android-github.py), fetches and offers its newer
 *   versions itself, can stay connected on a device without push, and shows
 *   the device's recent photos in the attach panel with Android's permission to read them;
 * - `play`, the app in Google Play (scripts/publish-play.sh), does as Play's rules have it:
 *   Play brings its newer versions, its devices have Google's push, photos are picked in
 *   Android's own picker (which needs no permission), one's place is sent once through
 *   Android's location button, and the community rules are agreed to once per account.
 *   Nor does it offer the photo just taken above the box: that needs the device's photos.
 *
 * Each flavor's folder (src/website, src/play) has the one object `Built` that says which,
 * and the rest of the app asks it rather than knowing which build it is in.
 */
interface Distribution {
    /** As Gradle names the flavor: "website" or "play". */
    val name: String

    /** Newer versions fetched and offered by the app itself: null where a store brings them. */
    val updates: Updates?

    /** "Stay connected", a service that keeps the app running: null where there is none. */
    val staying: Staying?

    /** The attach panel's photos and videos, over its round buttons. */
    val photos: PanelPhotos

    /** The photo just taken with the device's camera, offered above the box: null where the photos may not be read. */
    val justTaken: JustTaken?

    /** The button that sends one's place once, where the place is not known yet: null for the app's own. */
    val placeButton: PlaceButton?

    /**
     * Whether the community rules are asked once per account, before the rooms
     * (ui/CommunityRules.kt): in a store's build alone. The rules are the server's and its
     * community's; the stores ask an app where people write to each other to have them
     * agreed to in the app, and so the store builds ask (Google Play's here, and iOS), and
     * neither the website build nor the web app does. Every build links them under About.
     */
    val asksRules: Boolean
}

/** Newer versions, looked for while the app runs and offered over every screen (website). */
interface Updates {
    /** Looks now and from time to time, for as long as the app runs. */
    fun start(context: Context)

    /** The app came into sight ([now]) or went out of it. */
    fun seen(now: Boolean)

    /** The app came to the front ([now]) or left it. */
    fun front(now: Boolean)

    /** The card that offers a newer version, over whatever screen is open. */
    @Composable
    fun Offer(modifier: Modifier)
}

/** Keeping the app running after the user has left it, where nothing else would wake it (website). */
interface Staying {
    /** Whether the service is up, for screens and tests. */
    val running: StateFlow<Boolean>

    /** Whether the user asked for it. */
    fun wanted(context: Context): Boolean

    /** The user's word on it, acted on at once. */
    fun want(context: Context, stay: Boolean)

    /** Starts or stops the service, to match what the user asked for and whether someone is signed in. */
    fun follow(context: Context, signedIn: Boolean)
}

/**
 * The attach panel's photos and videos: the website build's strip of the device's recent ones
 * (RecentPhotos.kt), or in Google Play's Android's own photo picker (PickedPhotos.kt).
 */
interface PanelPhotos {
    /** What one opening of the panel holds. */
    @Composable
    fun rememberPart(canAttach: Boolean): PhotoPart
}

/** The photos of one opening of the attach panel. */
interface PhotoPart {
    /**
     * Whether photos fill the top of the panel: it then reaches to the top of the screen,
     * opening half way, and drawn up they are a grid.
     */
    val fills: Boolean

    /** What is chosen, in the order it was: "Add N" lays these ready. */
    val chosen: List<Uri>

    /**
     * The photos under the panel's heading: a strip, or with [grid] (the panel drawn up) what
     * fills the rest of it. [camera] is the tile that takes a photo; [add] lays photos ready
     * (and the panel goes); [gallery] opens Android's own picker of photos and videos.
     */
    @Composable
    fun ColumnScope.Show(
        grid: Boolean,
        camera: @Composable (Modifier) -> Unit,
        add: (List<Uri>) -> Unit,
        gallery: () -> Unit,
    )
}

/**
 * The photo just taken with the device's own camera app, offered above the box as a
 * conversation opens or comes back to the front, as WhatsApp does (the website build:
 * JustTakenPhotos.kt). Only where the app may see all the device's photos: with some of them
 * allowed it cannot see a new one. Nothing is read beyond the device, and nothing leaves it
 * unless the user lays the photo ready and sends it.
 */
interface JustTaken {
    /**
     * The newest photo of the device's camera if it was added in the last two minutes and has
     * not been offered before (on this device, in any conversation); null where there is none,
     * or where not all the photos may be seen.
     */
    suspend fun find(context: Context): FreshPhoto?

    /** Its small picture, or null where there is none to be had. */
    suspend fun picture(context: Context, photo: FreshPhoto): ImageBitmap?

    /** Laid ready or waved away: it is not offered again, here or in another conversation. */
    fun offered(context: Context, photo: FreshPhoto)
}

/** A photo just taken: its ID in the device's store of media, and its address there. */
data class FreshPhoto(val id: Long, val uri: Uri)

/** Android's location button (Google Play's build), in the place of "Send my location". */
interface PlaceButton {
    /**
     * The button. [ask] asks Android for the place as the app always did (Android before 17,
     * where the button is the library's own); [allowed] is told Android's answer where the
     * system itself drew the button and answered (Android 17 on).
     */
    @Composable
    fun Show(modifier: Modifier, ask: () -> Unit, allowed: (Boolean) -> Unit)
}
