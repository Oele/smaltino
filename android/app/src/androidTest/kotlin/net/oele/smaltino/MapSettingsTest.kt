package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import net.oele.smaltino.ui.MapTiles
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Where the app reads where its map tiles come from (ui/Map.kt): in the web app's `map.json`, at
 * the address the build is at home at, in both of the app's builds. A build without a home, such
 * as this one, asks nowhere.
 */
@RunWith(AndroidJUnit4::class)
class MapSettingsTest {
    @Test
    fun theTilesAreSaidByTheWebAppAtTheBuildsHome() {
        assertEquals("https://chat.example.org/map.json", MapTiles.settings("https://chat.example.org/"))
        assertEquals("https://example.org/chat/map.json", MapTiles.settings("https://example.org/chat"))
        assertNull("a build without a home", MapTiles.settings("https://smaltino.invalid/"))
        assertNull("this build", MapTiles.settings())
        assertNull(MapTiles.settings(""))
    }
}
