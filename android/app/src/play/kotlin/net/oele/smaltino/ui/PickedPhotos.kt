package net.oele.smaltino.ui

import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.ext.SdkExtensions
import android.util.Log
import android.widget.photopicker.EmbeddedPhotoPickerFeatureInfo
import android.widget.photopicker.EmbeddedPhotoPickerProvider
import android.widget.photopicker.EmbeddedPhotoPickerProviderFactory
import android.widget.photopicker.EmbeddedPhotoPickerSession
import androidx.annotation.RequiresApi
import androidx.annotation.RequiresExtension
import androidx.annotation.VisibleForTesting
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.doOnLayout
import androidx.photopicker.embedded.EmbeddedPhotoPickerView
import androidx.photopicker.embedded.ExperimentalPhotoPickerApi
import net.oele.smaltino.PanelPhotos
import net.oele.smaltino.PhotoPart
import net.oele.smaltino.t

/*
 * The attach panel's photos in Google Play's build (Distribution.kt). Play lets an app read
 * the device's photos (READ_MEDIA_IMAGES, READ_MEDIA_VIDEO) only where Android's own picker
 * will not do, and a strip of one's own does not count: so this build asks for none of it.
 *
 * Where Android has its photo picker to embed (Android 14 with the SDK extension 15 on), that
 * picker stands at the top of the panel, beside the camera: drawn by Android, in a surface of
 * its own, it shows the photos and videos without the app seeing any until one is chosen.
 * Each one chosen there is the app's to read ([Embedded.chosen]), in the order chosen; let go
 * of, it is no longer. "Add N", or the picker's own "done", lays them ready, as the website
 * build's strip does. Drawn up, the picker opens out over the panel.
 *
 * Where there is none, the strip's place has the camera and a tile that opens Android's
 * picker of photos and videos (the panel's Gallery), as a screen of its own.
 */

/** Android's photo picker, in the attach panel or (where it cannot be) a touch away. */
object PickedPhotos : PanelPhotos {
    /** For the tests: stands in for Android's picker (an EmbeddedPhotoPickerProvider). */
    @VisibleForTesting
    @Volatile
    var providerForTests: Any? = null

    /** Whether Android has the picker that can be embedded: Android 14 with the SDK extension 15 on. */
    val embeddable: Boolean
        get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
            SdkExtensions.getExtensionVersion(Build.VERSION_CODES.UPSIDE_DOWN_CAKE) >= 15

    @Composable
    override fun rememberPart(canAttach: Boolean): PhotoPart =
        remember(canAttach) { if (canAttach && embeddable) Embedded() else Elsewhere }
}

/** Where Android has no picker to embed: the camera, and a tile that opens its picker. */
private object Elsewhere : PhotoPart {
    override val fills = false
    override val chosen = emptyList<Uri>()

    @Composable
    override fun ColumnScope.Show(
        grid: Boolean,
        camera: @Composable (Modifier) -> Unit,
        add: (List<Uri>) -> Unit,
        gallery: () -> Unit,
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = Space.l),
            horizontalArrangement = Arrangement.spacedBy(Space.xs),
        ) {
            camera(Modifier.size(PANEL_TILE))
            PanelTile(
                Drawing.Gallery,
                t("Choose photos and videos"),
                Modifier.weight(1f).height(PANEL_TILE).testTag("recent-pick"),
                words = true,
                onClick = gallery,
            )
        }
    }
}

/** Android's picker in the panel: what is chosen in it, in the order chosen. */
private class Embedded : PhotoPart {
    private var picked by mutableStateOf<List<Uri>>(emptyList())

    override val fills = true
    override val chosen: List<Uri> get() = picked

    @Composable
    override fun ColumnScope.Show(
        grid: Boolean,
        camera: @Composable (Modifier) -> Unit,
        add: (List<Uri>) -> Unit,
        gallery: () -> Unit,
    ) {
        // Half way, two rows of tiles high; drawn up, the rest of the panel.
        Row(
            (if (grid) Modifier.weight(1f) else Modifier.height(PANEL_TILE * 2 + Space.xs)).fillMaxWidth().padding(horizontal = Space.l),
            horizontalArrangement = Arrangement.spacedBy(Space.xs),
            verticalAlignment = Alignment.Top,
        ) {
            camera(Modifier.size(PANEL_TILE))
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
                SdkExtensions.getExtensionVersion(Build.VERSION_CODES.UPSIDE_DOWN_CAKE) >= 15
            ) {
                Picker(
                    Modifier.weight(1f).fillMaxHeight(),
                    expanded = grid,
                    granted = { uris -> picked = picked + uris.filter { it !in picked } },
                    revoked = { uris -> picked = picked - uris.toSet() },
                    done = { if (picked.isNotEmpty()) add(picked) },
                )
            }
        }
    }
}

/**
 * Android's picker itself: a view of the photopicker library, which shows in a surface what
 * Android draws, and says what is chosen and let go of. Opened once the view has its size;
 * told when the panel is drawn up ([expanded]) or let down again.
 */
@OptIn(ExperimentalPhotoPickerApi::class)
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
@RequiresExtension(extension = Build.VERSION_CODES.UPSIDE_DOWN_CAKE, version = 15)
@Composable
private fun Picker(
    modifier: Modifier,
    expanded: Boolean,
    granted: (List<Uri>) -> Unit,
    revoked: (List<Uri>) -> Unit,
    done: () -> Unit,
) {
    val accent = MaterialTheme.colorScheme.primary.toArgb()
    val night = if (isDark()) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
    var session by remember { mutableStateOf<EmbeddedPhotoPickerSession?>(null) }
    val told by rememberUpdatedState(Triple(granted, revoked, done))
    AndroidView(
        factory = { context ->
            EmbeddedPhotoPickerView(context).apply {
                addEmbeddedPhotoPickerStateChangeListener(
                    object : EmbeddedPhotoPickerView.EmbeddedPhotoPickerStateChangeListener {
                        override fun onSessionOpened(newSession: EmbeddedPhotoPickerSession) {
                            session = newSession
                        }

                        override fun onSessionError(throwable: Throwable) {
                            Log.w("smaltino", "the photo picker failed: $throwable")
                        }

                        override fun onUriPermissionGranted(uris: List<Uri>) = told.first(uris)

                        override fun onUriPermissionRevoked(uris: List<Uri>) = told.second(uris)

                        override fun onSelectionComplete() = told.third()
                    },
                )
                setProvider(
                    PickedPhotos.providerForTests as? EmbeddedPhotoPickerProvider
                        ?: EmbeddedPhotoPickerProviderFactory.create(context.applicationContext),
                )
                // Opened at its size: a session opened before the first layout would be 0 by 0.
                doOnLayout {
                    val info = EmbeddedPhotoPickerFeatureInfo.Builder()
                        .setOrderedSelection(true)
                        .setThemeNightMode(night)
                    // (The theme's own colour, where Android takes it: not too light or dark.)
                    runCatching { info.setAccentColor(accent.toLong() and 0xFFFFFFL) }
                    setEmbeddedPhotoPickerFeatureInfo(info.build())
                }
            }
        },
        modifier = modifier.testTag("photo-picker"),
    )
    LaunchedEffect(session, expanded) {
        session?.notifyPhotoPickerExpanded(expanded)
    }
}
