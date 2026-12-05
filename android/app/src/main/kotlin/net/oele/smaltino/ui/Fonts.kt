package net.oele.smaltino.ui

import android.content.Context
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.text.TextStyle
import androidx.compose.material3.Typography
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import net.oele.smaltino.R

/**
 * The typefaces to choose from, one for the interface and one for conversations (the
 * messages and the box they are written in). All of them come with the app (res/font);
 * the first is Android's own Roboto, which the interface is set in when nothing was
 * chosen; conversations are then set in Inter. The web client has the same list, and the
 * same two to begin with (web/src/fonts.ts).
 */
enum class Typeface(val id: String, val title: String, val family: FontFamily, val set: Measures? = null) {
    ROBOTO("roboto", "Roboto", FontFamily.Default),
    ROBOTO_FLEX("roboto-flex", "Roboto Flex", weights(R.font.roboto_flex)),
    ROBOTO_SERIF("roboto-serif", "Roboto Serif", weights(R.font.roboto_serif)),
    ROBOTO_MONO("roboto-mono", "Roboto Mono", weights(R.font.roboto_mono)),
    // Inter as Element sets it on the web, which is what one who chooses it knows it from:
    // 15 on lines of 22, its letters a trace closer together. (Element's own Android app
    // is no guide here: it is set in the system's typeface.)
    INTER("inter", "Inter", weights(R.font.inter), Measures(15.sp, 22.sp, (-0.0088).em)),
    VT323("vt323", "VT323", FontFamily(Font(R.font.vt323))),
    FIXEDSYS("fixedsys", "Fixedsys Excelsior", FontFamily(Font(R.font.fixedsys_excelsior))),
}

/**
 * How a typeface is set where that differs from Material's measures: the size and the line
 * of what is read in a conversation, and the room between its letters.
 */
class Measures(val size: TextUnit, val line: TextUnit, val spacing: TextUnit)

/**
 * The style with figures all of one width ("tnum"), for numbers that change in place (a
 * time that runs, a count, a percentage): what is beside them then does not move as they
 * change. A typeface without such figures is left as it is.
 */
fun TextStyle.tabular(): TextStyle = copy(fontFeatureSettings = "tnum")

/** One file that holds every weight from regular to bold: each asked for by its number. */
private fun weights(file: Int): FontFamily = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(file, weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)))
    },
)

/** The two choices, kept on the device, and read by whatever draws text. */
object Fonts {
    var ofInterface by mutableStateOf(Typeface.ROBOTO)
        private set
    // Conversations come in Inter, unless something else was chosen.
    var ofChat by mutableStateOf(Typeface.INTER)
        private set

    private fun kept(context: Context) = context.getSharedPreferences("fonts", Context.MODE_PRIVATE)

    private fun named(id: String?, unchosen: Typeface) = Typeface.entries.firstOrNull { it.id == id } ?: unchosen

    /** Reads what was chosen before; called once, when the app starts. */
    fun load(context: Context) {
        ofInterface = named(kept(context).getString("interface", null), Typeface.ROBOTO)
        ofChat = named(kept(context).getString("chat", null), Typeface.INTER)
    }

    fun chooseInterface(context: Context, face: Typeface) {
        ofInterface = face
        kept(context).edit().putString("interface", face.id).apply()
    }

    fun chooseChat(context: Context, face: Typeface) {
        ofChat = face
        kept(context).edit().putString("chat", face.id).apply()
    }
}

/**
 * A style for what is read in a conversation: in the typeface chosen for that, and in the
 * measures that typeface goes by, where it has its own.
 */
fun TextStyle.inChat(face: Typeface = Fonts.ofChat): TextStyle {
    val style = if (face == Typeface.ROBOTO) this else copy(fontFamily = face.family)
    val set = face.set ?: return style
    return style.copy(fontSize = set.size, lineHeight = set.line, letterSpacing = set.spacing)
}

/** Material's type scale, set in a typeface. */
fun Typography.setIn(face: Typeface): Typography {
    if (face == Typeface.ROBOTO) return this
    val family = face.family
    return copy(
        displayLarge = displayLarge.copy(fontFamily = family),
        displayMedium = displayMedium.copy(fontFamily = family),
        displaySmall = displaySmall.copy(fontFamily = family),
        headlineLarge = headlineLarge.copy(fontFamily = family),
        headlineMedium = headlineMedium.copy(fontFamily = family),
        headlineSmall = headlineSmall.copy(fontFamily = family),
        titleLarge = titleLarge.copy(fontFamily = family),
        titleMedium = titleMedium.copy(fontFamily = family),
        titleSmall = titleSmall.copy(fontFamily = family),
        bodyLarge = bodyLarge.copy(fontFamily = family),
        bodyMedium = bodyMedium.copy(fontFamily = family),
        bodySmall = bodySmall.copy(fontFamily = family),
        labelLarge = labelLarge.copy(fontFamily = family),
        labelMedium = labelMedium.copy(fontFamily = family),
        labelSmall = labelSmall.copy(fontFamily = family),
    )
}
