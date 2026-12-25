package net.oele.smaltino.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.Subscription
import net.oele.smaltino.ThemeChoiceListener
import net.oele.smaltino.core.ThemeChoice
import net.oele.smaltino.onMain
import kotlinx.coroutines.delay
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.Modifier
import androidx.compose.runtime.remember
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.unit.dp
import androidx.compose.material3.Typography
import android.content.Context
import android.content.res.Configuration
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.unit.Density
import androidx.compose.ui.platform.LocalDensity

/**
 * Light or dark: as the phone is set, or always the one, chosen in the settings. The web client has the same choice (web/src/appearance.ts).
 */
enum class Brightness(val id: String) { SYSTEM("system"), LIGHT("light"), DARK("dark"), BLACK("black") }

/**
 * The choices, read by whatever picks a colour: light or dark, kept on the device; and the
 * theme, smaltino's own with one of its accents or a known colour scheme (the design lead,
 * 2026-11-28), which the account keeps so that every device of it shows the same (the core's
 * theme choice, [FollowTheme]), kept on the device too, to start in it. A scheme that comes
 * in dark only is dark whatever was chosen, and only smaltino's own has black.
 */
object Appearance {
    var chosen by mutableStateOf(Brightness.SYSTEM)
        private set

    /** Only the badges in this device's conversation list, including folded sections. */
    var showUnreadCounts by mutableStateOf(true)
        private set

    /** The theme, by the name the account keeps it by: "smaltino", "nord", ... */
    var theme by mutableStateOf("smaltino")
        private set

    /** smaltino's accent, by the name the account keeps it by: "gold", "teal", ... */
    var accent by mutableStateOf("gold")
        private set

    private fun kept(context: Context) = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)

    /** Reads what was chosen before; called once, when the app starts. */
    fun load(context: Context) {
        chosen = Brightness.entries.firstOrNull { it.id == kept(context).getString("brightness", null) } ?: Brightness.SYSTEM
        showUnreadCounts = kept(context).getBoolean("unread-counts", true)
        theme = kept(context).getString("theme", null) ?: "smaltino"
        accent = kept(context).getString("accent", null) ?: "gold"
    }

    fun choose(context: Context, brightness: Brightness) {
        chosen = brightness
        kept(context).edit().putString("brightness", brightness.id).apply()
    }

    fun chooseUnreadCounts(context: Context, show: Boolean) {
        showUnreadCounts = show
        kept(context).edit().putBoolean("unread-counts", show).apply()
    }

    /** Shows the account's theme at once (chosen here, or heard of from another device), and keeps it here for the next start. */
    fun show(context: Context, theme: String, accent: String) {
        this.theme = theme
        this.accent = accent
        kept(context).edit().putString("theme", theme).putString("accent", accent).apply()
    }

    /** Whether a known colour scheme is shown, rather than smaltino's own (one not known is that). */
    val known: Boolean get() = theme != "smaltino" && Themes.offered.any { it.id == theme }

    /** Whether the theme shown comes in dark only. */
    val darkOnly: Boolean get() = !Themes.hasLight(theme)

    /** Whether the app is dark, for what is drawn outside Compose (the system bars). */
    fun darkIn(configuration: Configuration): Boolean = darkOnly || when (chosen) {
        Brightness.SYSTEM -> configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        Brightness.LIGHT -> false
        Brightness.DARK, Brightness.BLACK -> true
    }
}

/** Shows the theme `client`'s account keeps, now and as it is changed on any device. */
@Composable
fun FollowTheme(client: Client) {
    val context = LocalContext.current.applicationContext
    DisposableEffect(client) {
        var subscription: Subscription? = null
        var gone = false
        CoroutineScope(Dispatchers.IO).launch {
            val now = runCatching {
                client.subscribeThemeChoice(
                    object : ThemeChoiceListener {
                        override fun onChange(choice: ThemeChoice) = onMain { if (!gone) Appearance.show(context, choice.theme, choice.accent) }
                    },
                )
            }.getOrNull()
            onMain { if (gone) now?.cancel() else subscription = now }
        }
        onDispose {
            gone = true
            subscription?.cancel()
        }
    }
}

/** The colours of the theme shown, in light or dark as the app is now. */
@Composable
fun themeColours(): ThemeColours = Themes.colours(Appearance.theme, Appearance.accent, isDark())

/**
 * How large the text is, everywhere: as it comes (and as the phone's own setting makes it),
 * or larger, for whoever reads better that way. Kept on the device. As on the web
 * (textSize.ts).
 */
object TextSize {
    /** The choices, and how much larger each is than as it comes. */
    val choices = listOf("normal" to 1f, "larger" to 1.125f, "largest" to 1.25f)

    var chosen by mutableStateOf("normal")
        private set

    val scale: Float get() = choices.firstOrNull { it.first == chosen }?.second ?: 1f

    private fun kept(context: Context) = context.getSharedPreferences("appearance", Context.MODE_PRIVATE)

    fun load(context: Context) {
        chosen = kept(context).getString("text-size", "normal")?.takeIf { size -> choices.any { it.first == size } } ?: "normal"
    }

    fun choose(context: Context, size: String) {
        chosen = size
        kept(context).edit().putString("text-size", size).apply()
    }
}

/**
 * Whether the app is dark now: as chosen, or as the device is set; always in a theme that
 * comes in dark only. Asked in place of Compose's isSystemInDarkTheme.
 */
@Composable
fun isDark(): Boolean = Appearance.darkOnly || when (Appearance.chosen) {
    Brightness.SYSTEM -> isSystemInDarkTheme()
    Brightness.LIGHT -> false
    Brightness.DARK, Brightness.BLACK -> true
}

/**
 * Black (chosen in the settings, smaltino's own only): dark, with surfaces of pure black and
 * the raised ones only just lighter, for screens that light no black pixel. The same values
 * as the web's.
 */
private fun ColorScheme.black() = copy(
    background = Color.Black,
    surface = Color.Black,
    surfaceDim = Color.Black,
    surfaceBright = Color(0xFF222222),
    surfaceContainerLowest = Color.Black,
    surfaceContainerLow = Color(0xFF0A0A0A),
    surfaceContainer = Color(0xFF111111),
    surfaceContainerHigh = Color(0xFF1A1A1A),
    surfaceContainerHighest = Color(0xFF222222),
)

// Material 3 as it stands: its colour roles, of the theme chosen (Colors.kt, by
// scripts/make-theme.sh, the same as the web client's), and its own type scale and shapes.
@Composable
fun SmaltinoTheme(content: @Composable () -> Unit) {
    // Larger text where chosen: on top of the device's own size, for everything in sp.
    val density = LocalDensity.current
    val scheme = themeColours().scheme
    CompositionLocalProvider(LocalDensity provides Density(density.density, density.fontScale * TextSize.scale)) {
        MaterialTheme(
            colorScheme = if (Appearance.chosen == Brightness.BLACK && !Appearance.known) scheme.black() else scheme,
            // Material's type scale, in the typeface chosen for the interface.
            typography = Typography().setIn(Fonts.ofInterface),
            content = content,
        )
    }
}

/**
 * The conversation and the box it is written in, in the theme's colours for it (Colors.kt's
 * InChatRoles, by scripts/make-theme.sh): in smaltino's own black on white, or white on black
 * when the app is dark, not its grey surfaces; in a known colour scheme
 * the scheme's own grounds and words, as the rest of the app (the design lead, 2026-11-28).
 * The accents in here (links, marks, buttons) are the theme's. The same values as the web
 * client's (the block for `.messages` and `.composer` at the end of styles.css) and iOS's
 * (InChat).
 */
@Composable
fun InChatColours(content: @Composable () -> Unit) {
    val own = themeColours().inChat
    val neutral = MaterialTheme.colorScheme.copy(
        background = own.surface,
        onBackground = own.onSurface,
        surface = own.surface,
        onSurface = own.onSurface,
        surfaceVariant = own.surfaceVariant,
        onSurfaceVariant = own.onSurfaceVariant,
        outline = own.outline,
        outlineVariant = own.outlineVariant,
        surfaceContainerLowest = own.surfaceContainerLowest,
        surfaceContainerLow = own.surfaceContainerLow,
        surfaceContainer = own.surfaceContainer,
        surfaceContainerHigh = own.surfaceContainerHigh,
        surfaceContainerHighest = own.surfaceContainerHighest,
        surfaceBright = own.surfaceBright,
        surfaceDim = own.surfaceDim,
        // Raised surfaces are not tinted with the theme's colour either.
        surfaceTint = Color.Transparent,
    )
    MaterialTheme(colorScheme = neutral, content = content)
}

/**
 * Inside this, text is set in the typeface chosen for conversations: for the messages,
 * and for the box they are written in.
 */
@Composable
fun InChatType(content: @Composable () -> Unit) {
    val scale = Typography().setIn(Fonts.ofChat)
    // What is said is Material's large body, which a typeface may set to its own measures.
    MaterialTheme(typography = scale.copy(bodyLarge = scale.bodyLarge.inChat()), content = content)
}

/**
 * For a field on a screen, or in a dialog, that is opened to write in it: the cursor is put
 * there as soon as it shows, and the keyboard comes up, without a touch on the field first.
 * Only when `wanted`: a field that already holds what was sought before stays as it is.
 */
@Composable
fun Modifier.focusedAtOnce(wanted: Boolean = true): Modifier {
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) {
        if (wanted) {
            // Not before the field is laid out, and the window (of a dialog) is there.
            delay(150)
            // (And the keyboard asked for as well: focus given without a touch, in a dialog's
            // window that has only just come, need not bring it up by itself.)
            if (runCatching { focus.requestFocus() }.isSuccess) keyboard?.show()
        }
    }
    return focusRequester(focus)
}
