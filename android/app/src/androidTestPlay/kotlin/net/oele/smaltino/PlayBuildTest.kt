package net.oele.smaltino

import android.Manifest
import android.content.pm.PackageManager
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.UiDevice
import net.oele.smaltino.ui.Here
import net.oele.smaltino.ui.Whereabouts
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

/**
 * What Google Play's build leaves out, and does otherwise (Distribution.kt): no updater and no
 * permission to install, no "Stay connected" and no service of the "special use" kind, and a
 * place sent once through Android's location button, which the sheet shows in the place of
 * "Send my location" instead of asking Android as it opens.
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class PlayBuildTest : PanelTest() {
    private fun nothingThere(vararg tags: String) {
        for (tag in tags) assertTrue("no $tag", app.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isEmpty())
    }

    /** In its manifest: none of what Play forbids or limits; what sharing a place takes, and the button. */
    @Test
    fun aTheManifestHasNoUpdaterNoStayingConnectedAndTheLocationButton() {
        assertEquals("play", Built.name)
        val asked = requested()
        for (permission in listOf(
            "android.permission.REQUEST_INSTALL_PACKAGES",
            "android.permission.FOREGROUND_SERVICE_SPECIAL_USE",
        )) {
            assertTrue("$permission asked for", permission !in asked)
        }
        for (permission in listOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
            Manifest.permission.FOREGROUND_SERVICE_LOCATION,
            "android.permission.USE_LOCATION_BUTTON",
        )) {
            assertTrue("$permission not asked for", permission in asked)
        }
        val info = context.packageManager.getPackageInfo(
            context.packageName,
            PackageManager.GET_SERVICES or PackageManager.GET_RECEIVERS,
        )
        val parts = info.services.orEmpty().map { it.name } + info.receivers.orEmpty().map { it.name }
        for (part in listOf("net.oele.smaltino.StayConnected", "net.oele.smaltino.StayConnected\$Again", "net.oele.smaltino.Updater\$Answer")) {
            assertTrue("$part in the manifest", part !in parts)
        }
        // Not built in at all.
        for (name in listOf(
            "net.oele.smaltino.Updater",
            "net.oele.smaltino.UpdateSource",
            "net.oele.smaltino.GitHubReleases",
            "net.oele.smaltino.OwnSite",
            "net.oele.smaltino.StayConnected",
            "net.oele.smaltino.ui.RecentMedia",
        )) {
            assertTrue("$name built in", runCatching { Class.forName(name) }.isFailure)
        }
        // Nor told where newer versions are to be found.
        val told = BuildConfig::class.java.fields.map { it.name }
        assertEquals(emptyList<String>(), told.filter { it == "RELEASES" || it == "UPDATES" })
    }

    /** Nothing offers a newer version, and the settings have no "Stay connected". */
    @Test
    fun bNoOfferOfANewVersionAndNoStayingConnected() {
        assertNull(Built.updates)
        assertNull(Built.staying)
        register("ana$run", "ana-secret-1")
        signIn("ana$run", "ana-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        nothingThere("new-version", "new-version-fetching", "new-version-fetched", "new-version-asking")
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        waitFor("what push does here", hasTestTag("push"))
        waitFor("no push in this build", hasText(t("This version of Smaltino has no push: nothing is announced while it is not on screen.")))
        nothingThere("stay-on", "stay-off")
        shot("settings-play")
    }

    /**
     * Sending one's place: the sheet asks Android nothing as it opens, and shows Android's
     * location button. Pressed, Android is asked (before Android 17 as the app always did;
     * the permission is granted here beforehand, so Android answers at once), and the place
     * is found and sent, as "Send my location" sends it.
     */
    @Test
    fun cAPlaceIsSentOnceThroughTheLocationButton() {
        Whereabouts.forTests = Here(52.3702, 4.8952, 12.0)
        Whereabouts.allowedForTests = false
        inARoom("Kiln")
        openPanel()
        app.onNodeWithTag("attach-location").performClick()
        panelGone("after Location")
        waitFor("the map", hasTestTag("map"))
        waitFor("Android's location button", hasTestTag("location-button"))
        nothingThere("send-my-location")
        // Android asked nothing: the app is still in front.
        assertEquals(context.packageName, UiDevice.getInstance(instrumentation).currentPackageName)
        shot("location-button")
        app.onNodeWithTag("location-words").performTextReplacement("The kiln")
        grant(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
        app.onNodeWithTag("location-button").performClick()
        waitFor("the place", hasText("52.37020° N, 4.89520° E (± 12 m)"))
        waitFor("its words", hasText("The kiln"))
    }
}
