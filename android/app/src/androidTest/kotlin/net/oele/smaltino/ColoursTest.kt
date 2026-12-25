package net.oele.smaltino

import android.content.res.Configuration
import android.view.Window
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import net.oele.smaltino.ui.DarkColors
import net.oele.smaltino.ui.InChatColours
import net.oele.smaltino.ui.LightColors
import net.oele.smaltino.ui.ListSheet
import net.oele.smaltino.ui.SmaltinoTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The conversation and the box it is written in are black on white, and white on black
 * when the phone is set to dark (InChatColours); the rest of the app keeps the theme's
 * colours, and the accents stay the theme's in the conversation too. The phone's setting
 * is given to the colours here, as switching it for the whole app would start the app's
 * screen anew; ChatTest looks at the conversation as it is drawn.
 */
@RunWith(AndroidJUnit4::class)
class ColoursTest {
    @get:Rule
    val compose = createComposeRule()

    /** The theme's colours, and those of the conversation, with the phone light or dark. */
    private fun schemes(dark: Boolean): Pair<ColorScheme, ColorScheme> {
        var outside: ColorScheme? = null
        var inside: ColorScheme? = null
        compose.setContent {
            val set = Configuration(LocalConfiguration.current).apply {
                uiMode = (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
                    if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
            }
            CompositionLocalProvider(LocalConfiguration provides set) {
                SmaltinoTheme {
                    outside = MaterialTheme.colorScheme
                    InChatColours { inside = MaterialTheme.colorScheme }
                }
            }
        }
        compose.waitForIdle()
        return outside!! to inside!!
    }

    @Test
    fun blackOnWhiteWhenLight() {
        val (theme, chat) = schemes(dark = false)
        assertEquals(LightColors.surface, theme.surface)
        assertEquals(Color.White, chat.surface)
        assertEquals(Color.Black, chat.onSurface)
        assertEquals(Color.White, chat.background)
        assertEquals(Color.Black, chat.onBackground)
        assertEquals(theme.primary, chat.primary)
    }

    @Test
    fun whiteOnBlackWhenDark() {
        val (theme, chat) = schemes(dark = true)
        assertEquals(DarkColors.surface, theme.surface)
        assertEquals(Color.Black, chat.surface)
        assertEquals(Color.White, chat.onSurface)
        assertEquals(Color.Black, chat.background)
        assertEquals(Color.White, chat.onBackground)
        assertEquals(theme.primary, chat.primary)
    }

    /** The light icons over a dark sheet turn dark with it, and back, without a new sheet. */
    @Test
    fun theStatusIconsFollowTheColoursOfAnOpenSheet() {
        var dark by mutableStateOf(true)
        var dialog: Window? = null
        compose.setContent {
            val set = Configuration(LocalConfiguration.current).apply {
                uiMode = (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
                    if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
            }
            CompositionLocalProvider(LocalConfiguration provides set) {
                SmaltinoTheme {
                    ListSheet("Pinned messages", onDismiss = {}) {
                        val window = (LocalView.current.parent as DialogWindowProvider).window
                        SideEffect { dialog = window }
                        Text("One message")
                    }
                }
            }
        }
        fun checkSheet(light: Boolean): Window {
            compose.waitForIdle()
            compose.waitUntil(5_000) {
                compose.runOnUiThread {
                    val window = dialog ?: return@runOnUiThread false
                    val bars = WindowCompat.getInsetsController(window, window.decorView)
                    window.decorView.isAttachedToWindow &&
                        bars.isAppearanceLightStatusBars == light && bars.isAppearanceLightNavigationBars == light
                }
            }
            compose.onNodeWithText("One message").assertIsDisplayed()
            return compose.runOnIdle { checkNotNull(dialog) }
        }
        val first = checkSheet(light = false)
        compose.runOnIdle { dark = false }
        assertSame(first, checkSheet(light = true))
        compose.runOnIdle { dark = true }
        assertSame(first, checkSheet(light = false))
    }
}
