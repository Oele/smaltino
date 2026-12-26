package net.oele.smaltino

import android.graphics.Bitmap
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.ThemeChoice
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import net.oele.smaltino.ui.Themes
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The theme is the account's (the design lead, 2026-11-28): smaltino's own with one of its
 * accents, or one of the known colour schemes, chosen in the settings. Each is drawn in its
 * own ground and accent, a scheme that comes in dark only is dark whatever was chosen, and
 * what is chosen here is the account's, which another device of it (the core alone, a peer)
 * reads; what that one chooses, this one shows.
 *
 * With `-e smaltinoShots 1` it also pictures the room list and a conversation in each theme,
 * light and dark where it has both (`theme-<name>-rooms`, `theme-<name>-conversation`).
 */
@RunWith(AndroidJUnit4::class)
class ThemesTest : AppTest() {
    private val context get() = instrumentation.targetContext

    @After
    fun asItComes() {
        // The next tests see smaltino's own again, as the device has it.
        instrumentation.runOnMainSync {
            Appearance.show(context, "smaltino", "gold")
            Appearance.choose(context, Brightness.SYSTEM)
        }
    }

    /** The colour of the window's corner, under the status bar: the page's ground. */
    private fun ground(): Int = app.onAllNodes(isRoot()).onFirst().captureToImage().asAndroidBitmap().getPixel(4, 4)

    /** Whether the heading `title` has the colour `accent` in its words, as drawn. */
    private fun drawnIn(title: String, accent: Color): Boolean {
        val words = app.onAllNodes(hasText(title) and hasAnyAncestor(isHeading()), useUnmergedTree = true).onFirst()
        val image = words.captureToImage().asAndroidBitmap()
        for (x in 0 until image.width) {
            for (y in 0 until image.height) {
                val drawn = Color(image.getPixel(x, y))
                if (abs(drawn.red - accent.red) + abs(drawn.green - accent.green) + abs(drawn.blue - accent.blue) < 0.03f) return true
            }
        }
        return false
    }

    private fun chooseTheme(id: String) {
        app.onNodeWithTag("theme-$id").performScrollTo().performClick()
        app.waitForIdle()
    }

    /** That the page's ground and an accent are `theme`'s, light or dark. */
    private fun shows(what: String, theme: String, accent: String, dark: Boolean) {
        val colours = Themes.colours(theme, accent, dark).scheme
        waitUntil("$what: the ground") { ground() == colours.surface.toArgb() }
        app.onAllNodes(hasText(t("Theme")) and hasAnyAncestor(isHeading()), useUnmergedTree = true).onFirst().performScrollTo()
        waitUntil("$what: the header in the accent") { drawnIn(t("Theme"), colours.primary) }
    }

    @Test
    fun aThemeIsChosenAndIsTheAccountsOnEveryDevice() {
        register("tilde$run", "tilde-secret-1")
        signIn("tilde$run", "tilde-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        // Another device of the account: the core alone.
        val other = peer("tilde$run", "tilde-secret-1")
        instrumentation.runOnMainSync { Appearance.choose(context, Brightness.LIGHT) }
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        waitFor("the themes", hasTestTag("theme-solarized"))
        // As it comes: Smaltino's own, with the gold, by the app's name as it is written.
        shows("smaltino", "smaltino", "gold", dark = false)
        waitFor("Smaltino's own theme, by its name", hasTestTag("theme-smaltino") and hasText("Smaltino"))

        // Solarized, in light as light is chosen: the account keeps it.
        chooseTheme("solarized")
        shows("Solarized Light", "solarized", "gold", dark = false)
        waitUntil("the other device to know of Solarized") { runBlocking { other.themeChoice() } == ThemeChoice("solarized", "gold") }
        // No accent of smaltino's in it, and no black.
        assertTrue("no accents in Solarized", app.onAllNodes(hasTestTag("accents")).fetchSemanticsNodes().isEmpty())
        assertTrue("no black in Solarized", app.onAllNodes(hasTestTag("appearance-black")).fetchSemanticsNodes().isEmpty())

        // Dracula is dark only: dark although light is chosen, and no choice of light or dark.
        chooseTheme("dracula")
        shows("Dracula", "dracula", "gold", dark = true)
        waitFor("word that it is dark only", hasText(t("{name} comes in dark only.", "name" to "Dracula")))
        assertTrue("no choice of light or dark", app.onAllNodes(hasTestTag("appearance")).fetchSemanticsNodes().isEmpty())
        waitUntil("the other device to know of Dracula") { runBlocking { other.themeChoice() } == ThemeChoice("dracula", "gold") }

        // smaltino's own again, with teal: its grey grounds, the teal as the accent.
        chooseTheme("smaltino")
        app.onNodeWithTag("accent-teal").performScrollTo().performClick()
        shows("smaltino with teal", "smaltino", "teal", dark = false)
        waitUntil("the other device to know of the teal") { runBlocking { other.themeChoice() } == ThemeChoice("smaltino", "teal") }

        // Chosen on the other device: shown here as it arrives.
        runBlocking { other.setThemeChoice(ThemeChoice("nord", "teal")) }
        shows("Nord, chosen elsewhere", "nord", "teal", dark = true)
        assertEquals("Nord", "nord", Appearance.theme)
    }

    /** Pictures of the room list and a conversation in every theme: only with `-e smaltinoShots 1`. */
    @Test
    fun everyThemePictured() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("smaltinoShots") != null)
        val ada = register("ada$run", "ada-secret-1")
        register("bob$run", "bob-secret-1")
        signIn("ada$run", "ada-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val bob = peer("bob$run", "bob-secret-1")
        val ownOther = peer("ada$run", "ada-secret-1")
        val room = runBlocking { bob.createRoom("Glaze notes", listOf(ada), false, null) }
        runBlocking { bob.createRoom("Kiln log", listOf(ada), false, null) }
        waitFor("the invitation", hasText("Glaze notes"))
        runBlocking { ownOther.joinRoom(room) }
        val bobs = runBlocking { bob.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }.kept()
        val adas = runBlocking { ownOther.openTimeline(room, object : TimelineListener { override fun onUpdate(items: List<TimelineItem>) {} }) }.kept()
        runBlocking { bobs.sendText("The celadon came out greener than the test tile.") }
        runBlocking { adas.sendText("Two coats on the rim next time?") }
        runBlocking { bobs.sendText("**Yes**: and fire it to cone 10. Notes at https://example.org/glaze") }
        waitFor("the room in the list", hasText("Glaze notes"))
        val looks = buildList {
            add(Triple("smaltino-light", "smaltino" to "gold", Brightness.LIGHT))
            add(Triple("smaltino-dark", "smaltino" to "gold", Brightness.DARK))
            add(Triple("smaltino-teal-light", "smaltino" to "teal", Brightness.LIGHT))
            for (offered in Themes.offered.drop(1)) {
                if (offered.light) {
                    add(Triple("${offered.id}-light", offered.id to "gold", Brightness.LIGHT))
                    add(Triple("${offered.id}-dark", offered.id to "gold", Brightness.DARK))
                } else {
                    add(Triple(offered.id, offered.id to "gold", Brightness.SYSTEM))
                }
            }
        }
        for ((name, theme, brightness) in looks) {
            instrumentation.runOnMainSync {
                Appearance.show(context, theme.first, theme.second)
                Appearance.choose(context, brightness)
            }
            app.waitForIdle()
            Thread.sleep(800)
            shotNow("theme-$name-rooms")
            app.onNodeWithText("Glaze notes").performClick()
            waitFor("the conversation", hasTestTag("composer"))
            waitFor("what was said", hasText("Two coats on the rim next time?"))
            app.waitForIdle()
            Thread.sleep(800)
            shotNow("theme-$name-conversation")
            back()
            waitFor("the list", hasText("Kiln log"))
        }
    }

    /**
     * Words in the accent on the ground of a message that names the user (in.mention) and of
     * one a search led to (tertiaryContainer), in every look, light, dark and black: a link, a
     * voice message's speed, a picture that waits (its words the accent's, as on the web and
     * iOS: docs/STYLE.md); 4.5:1 or more on the ground under them, as drawn (pairs.json). A link
     * stood at 3.97:1 on Nord's mention ground and at 4.31:1 on Dracula's, and a picture that
     * waited said so in the quiet grey. Each look pictured as `accent-<look>` with
     * `-e smaltinoShots 1`.
     */
    @Test
    fun accentWordsReadOnAMessageThatNamesTheUserAndOnOneASearchLedTo() {
        val ada = register("adaw$run", "adaw-secret-1")
        register("bow$run", "bow-secret-1")
        signIn("adaw$run", "adaw-secret-1")
        waitFor("an empty room list", hasText("No conversations yet."))
        val bo = peer("bow$run", "bow-secret-1")
        val adaElsewhere = peer("adaw$run", "adaw-secret-1")
        val room = runBlocking { bo.createRoom("Glaze shelf", listOf(ada), false, null) }
        waitFor("the invitation", hasText("Glaze shelf"))
        runBlocking { adaElsewhere.joinRoom(room) }
        val boToken = JSONObject(bo.session()).getString("access_token")
        val adaToken = JSONObject(adaElsewhere.session()).getString("access_token")
        fun path(part: String) = URLEncoder.encode(part, "UTF-8").replace("+", "%20")
        // Others' pictures wait until they are asked for, in every room: Ada's choice.
        for (type in listOf("m.media_preview_config", "io.element.msc4278.media_preview_config")) {
            send("PUT", "/_matrix/client/v3/user/${path(ada)}/account_data/$type", JSONObject().put("media_previews", "off").put("invite_avatars", "on"), adaToken)
        }
        var sent = 0
        fun say(content: JSONObject) {
            send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/accent-${sent++}-$run", content, boToken)
        }
        fun naming(content: JSONObject) = content.put("m.mentions", JSONObject().put("user_ids", JSONArray(listOf(ada))))
        fun link(words: String, address: String, before: String = "") = JSONObject().put("msgtype", "m.text").put("body", "$before$address")
            .put("format", "org.matrix.custom.html").put("formatted_body", "$before<a href=\"$address\">$words</a>")
        // What a search will lead to, with a link in it; then Bo names Ada in a link alone, a
        // voice message and a picture.
        say(link("example.org/firing", "https://example.org/firing", "The celadon firing log: "))
        say(naming(link("example.org/glaze", "https://example.org/glaze")))
        val sound = JSONObject(send("POST", "/_matrix/media/v3/upload", "not a sound", boToken)).getString("content_uri")
        say(
            naming(
                JSONObject().put("msgtype", "m.audio").put("body", "Voice message.ogg").put("url", sound)
                    .put("info", JSONObject().put("mimetype", "audio/ogg").put("duration", 5000))
                    .put("org.matrix.msc1767.audio", JSONObject().put("duration", 5000).put("waveform", JSONArray(listOf(200, 600, 1000, 600, 200))))
                    .put("org.matrix.msc3245.voice", JSONObject()),
            ),
        )
        val bitmap = Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.rgb(230, 120, 20)) }
        val png = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        val picture = runBlocking { bo.uploadForPack("picture", png).url }
        say(
            naming(
                JSONObject().put("msgtype", "m.image").put("body", "glaze.png").put("url", picture)
                    .put("info", JSONObject().put("mimetype", "image/png").put("size", png.size).put("w", 64).put("h", 48)),
            ),
        )

        val glaze = hasText("example.org/glaze")
        val firing = hasText("The celadon firing log", substring = true)
        val speed = hasTestTag("voice-speed")
        val waiting = hasTestTag("media-hidden")
        app.onNodeWithText("Glaze shelf").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the link that names Ada", glaze)
        waitFor("the voice message that names her", speed)
        waitFor("the picture that names her, waiting", waiting)
        // What the search leads to: marked on the tertiary container while it is in sight.
        app.onNodeWithContentDescription("Search").performClick()
        waitFor("the search", hasTestTag("search"))
        app.onNodeWithTag("search").performTextReplacement("celadon")
        val result = hasText("The celadon firing log", substring = true) and hasAnyAncestor(hasTestTag("results"))
        waitFor("what the server found", result)
        app.onAllNodes(result).onFirst().performClick()
        waitFor("the message found, in the conversation", firing and hasAnyAncestor(hasTestTag("messages")))

        val looks = buildList {
            add(Triple("smaltino-light", "smaltino", Brightness.LIGHT))
            add(Triple("smaltino-dark", "smaltino", Brightness.DARK))
            add(Triple("smaltino-black", "smaltino", Brightness.BLACK))
            for (offered in Themes.offered.drop(1)) {
                if (offered.light) {
                    add(Triple("${offered.id}-light", offered.id, Brightness.LIGHT))
                    add(Triple("${offered.id}-dark", offered.id, Brightness.DARK))
                } else {
                    add(Triple(offered.id, offered.id, Brightness.DARK))
                }
            }
        }
        val short = mutableListOf<String>()
        for ((look, theme, brightness) in looks) {
            instrumentation.runOnMainSync {
                Appearance.show(context, theme, "gold")
                Appearance.choose(context, brightness)
            }
            app.waitForIdle()
            Thread.sleep(800)
            val accent = Themes.colours(theme, "gold", brightness != Brightness.LIGHT).scheme.primary
            val inConversation = hasAnyAncestor(hasTestTag("messages"))
            for ((what, matcher) in listOf(
                "a link in a message that names the user" to (glaze and inConversation),
                "a link in a message a search led to" to (firing and inConversation),
                "a voice message's speed in a message that names the user" to speed,
                "Show the picture, in a message that names the user" to waiting,
            )) {
                val words = accentWords(matcher, accent)
                val said = "$look: $what, " +
                    (words?.let { (ink, ground, ratio) -> "%.2f:1, %s on %s".format(ratio, hex(ink), hex(ground)) } ?: "not in the accent ${hex(accent)}")
                android.util.Log.i("smaltino-test", "measured $said")
                if (words == null || words.third < 4.5) short += said
            }
            shotNow("accent-$look")
        }
        assertTrue("accent words under 4.5:1, or not in the accent: $short", short.isEmpty())
    }

    /** `colour` as #RRGGBB. */
    private fun hex(colour: Color): String = "#%06X".format(colour.toArgb() and 0xFFFFFF)

    /**
     * The words in the accent in what `matcher` finds, as drawn: the most common colour there
     * is its ground, and its words are the colour near `accent` (each channel within 8 of 255)
     * that is drawn most often, at least 6 times; with their contrast (WCAG's). Null where no
     * words are near the accent.
     */
    private fun accentWords(matcher: SemanticsMatcher, accent: Color): Triple<Color, Color, Double>? {
        val shown = app.onAllNodes(matcher, useUnmergedTree = true).onFirst().captureToImage().toPixelMap()
        val counts = HashMap<Int, Int>()
        for (x in 0 until shown.width) for (y in 0 until shown.height) counts.merge(shown[x, y].toArgb(), 1, Int::plus)
        val ground = Color(counts.maxBy { it.value }.key)
        val near = { colour: Color -> listOf(colour.red - accent.red, colour.green - accent.green, colour.blue - accent.blue).all { abs(it) <= 8f / 255 } }
        val ink = counts.filter { (argb, count) -> count >= 6 && near(Color(argb)) }.maxByOrNull { it.value }?.let { Color(it.key) } ?: return null
        val (light, dark) = listOf(ink.luminance(), ground.luminance()).sortedDescending()
        return Triple(ink, ground, (light + 0.05) / (dark + 0.05))
    }
}
