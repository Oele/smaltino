package net.oele.smaltino.ui

import android.util.Log
import android.view.ContextThemeWrapper
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.locationbutton.LocationButton
import net.oele.smaltino.PlaceButton
import net.oele.smaltino.R

/**
 * Android's location button (androidx.core.locationbutton), in the colours of the app's own
 * filled button: "Share precise location". From Android 17 Android draws it, in a surface of
 * its own, and pressed it lets the app know the device's precise place for a while, without a
 * question; before that it is the library's own button, and pressed it asks Android as the
 * app always did ([PlaceButton.Show]'s `ask`). Google Play wants this way for a place sent once.
 */
object AndroidPlaceButton : PlaceButton {
    @Composable
    override fun Show(modifier: Modifier, ask: () -> Unit, allowed: (Boolean) -> Unit) {
        val asking by rememberUpdatedState(ask)
        val told by rememberUpdatedState(allowed)
        val scheme = MaterialTheme.colorScheme
        // (Round ends, as a filled button has: half its height or more.)
        val round = with(LocalDensity.current) { Radius.xl.toPx() }
        AndroidView(
            factory = { context ->
                // (In a theme its own style can be read in: ThemeOverlay.Smaltino.LocationButton.)
                LocationButton(ContextThemeWrapper(context, R.style.ThemeOverlay_Smaltino_LocationButton)).apply {
                    // The button inside is what is pressed: this, its holder, takes the style
                    // of a button too, and would be a second one in the same place to TalkBack
                    // and a keyboard, which does nothing.
                    isClickable = false
                    isFocusable = false
                    setTextType(LocationButton.TEXT_TYPE_SHARE_PRECISE_LOCATION)
                    setBackgroundColor(scheme.primary.toArgb())
                    setTextColor(scheme.onPrimary.toArgb())
                    setIconTint(scheme.onPrimary.toArgb())
                    setCornerRadius(round)
                    setPressedCornerRadius(round)
                    setOnRequestPermissionsListener { asking() }
                    setOnPermissionResultListener { granted -> told(granted) }
                    setOnErrorListener { error -> Log.w("smaltino", "the location button failed: $error") }
                }
            },
            modifier = modifier,
        )
    }
}
