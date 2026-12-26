package net.oele.smaltino

import android.os.ParcelFileDescriptor
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CompletableDeferred
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.Person
import net.oele.smaltino.ui.AnswerGreen
import net.oele.smaltino.ui.Avatar
import net.oele.smaltino.ui.CallDevices
import net.oele.smaltino.ui.CallOver
import net.oele.smaltino.ui.DraftCard
import net.oele.smaltino.ui.Drawing
import net.oele.smaltino.ui.IdentityWays
import net.oele.smaltino.ui.IncomingCall
import net.oele.smaltino.ui.PanelTile
import net.oele.smaltino.ui.PhotoPromptRow
import net.oele.smaltino.ui.RingCard
import net.oele.smaltino.ui.RoundButtons
import net.oele.smaltino.ui.RoundDrawnButton
import net.oele.smaltino.ui.Setting
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.Sound
import net.oele.smaltino.ui.Space
import net.oele.smaltino.ui.inChat
import net.oele.smaltino.ui.ringKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * At the accessibility sizes of text (a font scale of 1.45 or more, LargeText.kt), what is not
 * a list's row keeps its words whole too: a call that rings, the attach panel's round buttons,
 * the card of what is answered over the message box, a shared sound's name (docs/STYLE.md,
 * "Large text"). Each drawn alone, with no server, in a width of 360 at the usual size and at
 * twice it (a LocalDensity with a font scale of 2), as ListRowTest and FieldsTest draw theirs.
 * With `-e smaltinoShots 1` each is kept as a picture at both sizes (`large-…`).
 */
@RunWith(AndroidJUnit4::class)
class LargeTextTest {
    @get:Rule
    val compose = createComposeRule()

    /** A client that is never called: a picture without an address is drawn from the name. */
    private val nobody = Client(NoHandle)

    private fun bounds(tag: String) = compose.onNodeWithTag(tag, useUnmergedTree = true).getUnclippedBoundsInRoot()

    private fun words(text: String) = compose.onNode(hasText(text), useUnmergedTree = true).getUnclippedBoundsInRoot()

    /** How the words `text` are laid out. */
    private fun layout(text: String): TextLayoutResult {
        val laid = mutableListOf<TextLayoutResult>()
        compose.onNode(hasText(text), useUnmergedTree = true).fetchSemanticsNode()
            .config[SemanticsActions.GetTextLayoutResult].action?.invoke(laid)
        return laid.first()
    }

    /** Whether the words `text` are laid out with no word broken: each line but the last ends after a space. */
    private fun wholeWords(text: String): Boolean {
        val layout = layout(text)
        return (0 until layout.lineCount - 1).all { text[layout.getLineEnd(it) - 1] == ' ' }
    }

    /**
     * A call that rings: at twice the size its two answers stand under who is calling, where
     * the words begin, together, so that the caller's name keeps its words whole; at the usual
     * size beside them.
     */
    @Test
    fun aRingsAnswersStandUnderWordsTheyWouldBreak() {
        var scale by mutableStateOf(1f)
        val told = "Bartholomew Vermeer is calling, in Mosaic workshop"
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Column(Modifier.widthIn(max = 360.dp).padding(horizontal = Space.m, vertical = Space.s)) {
                        Surface(shape = MaterialTheme.shapes.large, color = MaterialTheme.colorScheme.surfaceContainerHighest) {
                            RingCard(picture = { Avatar(nobody, "@bart:example.org", null, "Bartholomew Vermeer", 36.dp) }, words = told, kind = ringKind(video = true)) {
                                RoundDrawnButton(
                                    Drawing.Phone, "Answer", ground = AnswerGreen, ink = Color.White, onClick = {},
                                    modifier = tagged("ring-answer"), size = 48.dp,
                                )
                                RoundDrawnButton(
                                    Drawing.HangUp, "Decline", ground = MaterialTheme.colorScheme.error, ink = MaterialTheme.colorScheme.onError,
                                    onClick = {}, modifier = tagged("ring-decline"), size = 48.dp,
                                )
                            }
                        }
                    }
                }
            }
        }
        assertTrue("the answers beside the words at the usual size", bounds("ring-answer").left >= words(told).right)
        shot("large-ring-usual")
        scale = 2f
        compose.waitForIdle()
        shot("large-ring-large")
        val said = words(told)
        val answer = bounds("ring-answer")
        val decline = bounds("ring-decline")
        assertTrue("no word of who is calling broken", wholeWords(told))
        assertTrue("the answer under the words: $answer, the words $said", answer.top >= said.bottom)
        assertTrue("the answer where the words begin: $answer, the words $said", abs(answer.left.value - said.left.value) < 1f)
        assertTrue("the two answers side by side: $answer, $decline", abs(answer.top.value - decline.top.value) < 1f && decline.left > answer.right)
    }

    /**
     * The window of a ringing call, over the lock screen: the caller's name wraps between its
     * words at twice the size, and the two answers stay side by side under it, in reach on a
     * narrow screen; at the usual size the same. Each has its word under it, and they stand far
     * apart, at the window's foot.
     */
    @Test
    fun aCallersNameStaysWholeInTheCallsWindow() {
        var scale by mutableStateOf(1f)
        val name = "Bartholomew Vermeer"
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Column(Modifier.widthIn(max = 360.dp)) {
                        IncomingCall(nobody, Person("@bart:example.org", name, null), video = true, onAnswer = {}, onDecline = {})
                    }
                }
            }
        }
        for (size in listOf(1f, 2f)) {
            scale = size
            compose.waitForIdle()
            shot(if (size == 1f) "incoming-call-usual" else "incoming-call-large")
            val window = bounds("incoming-call")
            assertTrue("$size: the name whole", wholeWords(name))
            for (tag in listOf("incoming-decline", "incoming-answer")) compose.onNodeWithTag(tag).performScrollTo().assertIsDisplayed()
            val decline = bounds("incoming-decline")
            val answer = bounds("incoming-answer")
            assertTrue("$size: side by side, declining first: $decline, $answer", abs(answer.top.value - decline.top.value) < 1f && answer.left > decline.right)
            assertTrue("$size: within the window: $decline, $answer, $window", decline.left >= window.left && answer.right <= window.right)
            assertTrue("$size: under the name", decline.top >= words(name).bottom)
            words(ringKind(video = true))
            assertTrue("$size: far apart: $decline, $answer", answer.left - decline.right >= 64.dp)
            for ((word, button) in listOf(t("Decline") to decline, t("Answer") to answer)) {
                val said = words(word)
                assertTrue("$size: $word under its button: $said, $button", said.top >= button.bottom && abs((said.left + said.right - button.left - button.right).value) < 3f)
            }
            if (size == 1f) assertTrue("at the window's foot: $decline, $window", window.bottom - decline.bottom < 96.dp)
        }
    }

    /**
     * The attach panel's round buttons: four to a line at the usual size; at twice it as many
     * as fit whole, each at most half the line, their names whole.
     */
    @Test
    fun theAttachPanelsButtonsKeepTheirNamesWhole() {
        var scale by mutableStateOf(1f)
        val names = listOf("Gallery", "Camera", "Video", "File", "Poll", "Location", "Formatting").map { t(it) }
        val tags = listOf("attach-gallery", "attach-photo", "attach-video", "attach-files", "attach-poll", "attach-location", "attach-formatting")
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.surfaceContainerLow) {
                        Column(Modifier.widthIn(max = 360.dp).then(tagged("panel"))) {
                            RoundButtons(true, false, {}, {}, {}, {}, {}, {}, {}, {})
                        }
                    }
                }
            }
        }
        val usual = tags.map { bounds(it) }
        assertEquals("four to a line at the usual size", 1, usual.take(4).map { it.top.value.roundToInt() }.distinct().size)
        assertTrue("the fifth on the next line", usual[4].top >= usual[0].bottom)
        shot("large-attach-usual")
        scale = 2f
        compose.waitForIdle()
        shot("large-attach-large")
        val panel = bounds("panel")
        for ((tag, name) in tags.zip(names)) {
            val button = bounds(tag)
            assertTrue("$name: its name whole", wholeWords(name))
            assertEquals("$name: on one line", 1, layout(name).lineCount)
            assertTrue("$name: within the panel: $button, $panel", button.left >= panel.left - 1.dp && button.right <= panel.right + 1.dp)
            assertTrue("$name: at most half the line: $button", button.width <= panel.width / 2)
        }
    }

    /** The website's denied tile and Play's fallback picker share the space beside the camera. */
    @Test
    fun thePhotoPromptFitsBesideTheCameraAtTwiceTheTextSize() {
        val labels = listOf("Show recent photos here", "Choose photos and videos")
        var label by mutableStateOf(labels.first())
        var width by mutableStateOf(320.dp)
        var scale by mutableStateOf(1f)
        val clicks = mutableListOf<String>()
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Box(Modifier.fillMaxSize().testTag("viewport")) {
                        Column(Modifier.width(width).testTag("panel")) {
                            PhotoPromptRow(
                                camera = { modifier ->
                                    PanelTile(Drawing.Photo, "Take a photo", modifier.testTag("camera")) { clicks.add("camera") }
                                },
                                label = label,
                                tag = "prompt",
                            ) { clicks.add("prompt") }
                        }
                    }
                }
            }
        }
        for (size in listOf(1f, 2f)) for (panel in listOf(320.dp, 360.dp)) for (name in labels) {
            compose.runOnIdle {
                scale = size
                width = panel
                label = name
                clicks.clear()
            }
            val row = bounds("panel")
            val camera = bounds("camera")
            val prompt = bounds("prompt")
            val text = layout(name)
            val what = "$name at $size in $panel"
            assertEquals(what, minOf(panel, bounds("viewport").width).value, row.width.value, 1f)
            assertEquals(what, size, text.layoutInput.density.fontScale, 0f)
            assertEquals(what, 96f, camera.width.value, 1f)
            assertEquals(what, 96f, camera.height.value, 1f)
            assertTrue(what, camera.right < prompt.left && prompt.right <= row.right)
            if (size == 1f) {
                assertEquals(what, 96f, prompt.height.value, 1f)
            } else {
                assertTrue(what, text.lineCount > 1 && prompt.height > camera.height)
                assertEquals(what, Int.MAX_VALUE, text.layoutInput.maxLines)
            }
            assertTrue(what, !text.didOverflowHeight && (0 until text.lineCount).none { text.isLineEllipsized(it) })
            assertEquals(what, name.length, text.getLineEnd(text.lineCount - 1, visibleEnd = true))
            val node = compose.onNode(hasText(name), useUnmergedTree = true).assertIsDisplayed().fetchSemanticsNode()
            val tile = compose.onNodeWithTag("prompt").fetchSemanticsNode()
            val visible = node.boundsInRoot.intersect(tile.boundsInRoot)
            // Semantics can rebuild a short centred label at the full available width.
            // Compare each glyph in pixels at the measured centre, as in FieldsTest.
            assertEquals(what, TextAlign.Center, text.layoutInput.style.textAlign)
            val shift = (text.size.width - text.multiParagraph.width) / 2f
            for ((index, letter) in name.withIndex()) {
                if (letter.isWhitespace()) continue
                val glyph = text.getBoundingBox(index).translate(node.positionInRoot).translate(shift, 0f)
                assertTrue(
                    "$what letter '$letter' at $index has bounds $glyph outside $visible",
                    !glyph.isEmpty && glyph.left >= visible.left - 1f && glyph.right <= visible.right + 1f &&
                        glyph.top >= visible.top - 1f && glyph.bottom <= visible.bottom + 1f,
                )
            }
            for (tag in listOf("camera", "prompt")) {
                compose.onNodeWithTag(tag).assertIsDisplayed().assertIsEnabled().performTouchInput { click() }
            }
            compose.runOnIdle { assertEquals(what, listOf("camera", "prompt"), clicks) }
        }
    }

    /**
     * The card of what is answered: at twice the size its heading (who sent it) wraps rather
     * than being cut short, and it keeps three lines of the message, as a reply's quote does;
     * at the usual size one line and two.
     */
    @Test
    fun theCardOfWhatIsAnsweredKeepsThreeLinesAndAWholeHeading() {
        var scale by mutableStateOf(1f)
        var heading = 0f
        var line = 0f
        val long = "The kiln reached cone six overnight and the glazes came out glossier than the test tiles promised, " +
            "so the whole shelf of bowls can go to the market on Saturday after all"
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    heading = MaterialTheme.typography.labelLarge.lineHeight.value
                    line = MaterialTheme.typography.bodyMedium.inChat().lineHeight.value
                    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
                        Column(Modifier.widthIn(max = 360.dp)) {
                            Column(tagged("quoted")) { DraftCard("Ada", long, "Replying to Ada", onCancel = {}) }
                            Column(tagged("named")) { DraftCard("Bartholomew Vermeer-Oosterhuis van der Linden", "Yes", "Replying to Bartholomew", onCancel = {}) }
                        }
                    }
                }
            }
        }
        // How many lines of the message, and of the heading, each card holds: from the height
        // of its words (the card's column, tagged `draft-card`), less the other's one line.
        fun cards() = compose.onAllNodes(hasTestTag("draft-card"), useUnmergedTree = true)
            .fetchSemanticsNodes().map { it.boundsInRoot.height / compose.density.density }
        fun counted(scale: Float): Pair<Int, Int> {
            val (quoted, named) = cards()
            val quotedLines = ((quoted - heading * scale) / (line * scale)).roundToInt()
            val namedLines = ((named - line * scale) / (heading * scale)).roundToInt()
            return quotedLines to namedLines
        }
        assertEquals("two lines of the message and one of the heading at the usual size", 2 to 1, counted(1f))
        shot("large-draft-usual")
        scale = 2f
        compose.waitForIdle()
        shot("large-draft-large")
        val (quoted, named) = counted(2f)
        assertEquals("three lines of the message at twice the size", 3, quoted)
        assertTrue("the heading on more lines than one at twice the size: $named", named > 1)
    }

    /**
     * A shared sound (not a voice message): "Save" beside its name at the usual size; at twice
     * it, in a message as wide as one on a device 360 wide (Room.kt: 78 % of it less the halo),
     * under the name, where the name begins, rather than beside it with a word of it broken. As
     * the web has it (screens.spec.ts, the walk at 200 % text).
     */
    @Test
    fun aSoundsSaveStandsUnderANameItWouldBreak() {
        var scale by mutableStateOf(1f)
        val name = "birdsong.ogg"
        val sound = EventBody.Media(
            media = MediaKind.AUDIO, text = "", html = null, filename = name, source = "mxc://example.org/birdsong",
            thumbnail = null, mime = "audio/ogg", size = 4_000u, width = null, height = null, duration = 12_000u,
            voice = false, waveform = emptyList(),
        )
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
                        Column(Modifier.widthIn(max = 260.dp).then(tagged("sound"))) {
                            Sound(nobody, sound, onKeep = {}, onProblem = {})
                        }
                    }
                }
            }
        }
        val usualName = words(name)
        val usualSave = words(t("Save"))
        assertTrue("Save beside the name at the usual size: $usualSave, the name $usualName", usualSave.left >= usualName.right)
        shot("large-sound-usual")
        scale = 2f
        compose.waitForIdle()
        shot("large-sound-large")
        val said = words(name)
        val save = words(t("Save"))
        val box = bounds("sound")
        assertTrue("the name whole", wholeWords(name))
        assertEquals("the name on one line", 1, layout(name).lineCount)
        assertTrue("Save under the name: $save, the name $said", save.top >= said.bottom)
        assertTrue("Save where the name begins: $save, the name $said", save.left >= said.left && save.left <= said.left + Space.s + 1.dp)
        assertTrue("Save within the message: $save, $box", save.right <= box.right + 1.dp)
    }

    /**
     * Effects' words in the settings name six commands, /confetti to /bubbles. Where they wrap
     * in a narrow column at a large size of text, a line ends before a command, never between
     * its slash and its name, and never inside one (as iOS's EffectsWordsTests). In English,
     * Dutch and Spanish, in widths of 200 to 360 at font scales 1.3, 1.5 and 2. What TalkBack
     * reads of the row is the words as they are written, without the marks that steer where a
     * line ends.
     */
    @Test
    fun theCommandsInEffectsKeepTheirSlashWhereTheyWrap() {
        val languages = listOf(
            "Effects" to "A message with 🎉, 🎆, ❄️, 💝, 🎈 or 🫧 plays confetti, fireworks, snow, hearts, balloons or bubbles over the conversation as it arrives. Also with /confetti, /fireworks, /snow, /hearts, /balloons and /bubbles. Never where the device asks for less motion.",
            "Effecten" to "Een bericht met 🎉, 🎆, ❄️, 💝, 🎈 of 🫧 speelt confetti, vuurwerk, sneeuw, hartjes, ballonnen of zeepbellen af over het gesprek als het binnenkomt. Ook met /confetti, /fireworks, /snow, /hearts, /balloons en /bubbles. Nooit als het apparaat om minder beweging vraagt.",
            "Efectos" to "Un mensaje con 🎉, 🎆, ❄️, 💝, 🎈 o 🫧 muestra confeti, fuegos artificiales, nieve, corazones, globos o burbujas sobre la conversación al llegar. También con /confetti, /fireworks, /snow, /hearts, /balloons y /bubbles. Nunca si el dispositivo pide menos movimiento.",
        )
        var scale by mutableStateOf(1.3f)
        var width by mutableStateOf(200)
        var shown by mutableStateOf(languages.first())
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
                        Column(Modifier.width(width.dp)) {
                            Setting(shown.first, shown.second, true, "effects") {}
                        }
                    }
                }
            }
        }
        val cut = mutableListOf<String>()
        var layouts = 0
        for ((title, means) in languages) {
            shown = title to means
            scale = 1.3f
            width = 200
            compose.waitForIdle()
            // What TalkBack reads: the switch's name and its words, as they are written.
            val row = compose.onNodeWithTag("effects-off").fetchSemanticsNode().config
            val read = row.getOrNull(SemanticsProperties.Text)?.map { it.text }
            assertEquals("$title: what TalkBack reads of the row", listOf(title, means), read)
            assertTrue("$title: a mark for where a line ends, in what TalkBack reads", read.orEmpty().none { words -> words.any { it == '\u200B' || it == '\u2060' } })
            for (size in listOf(1.3f, 1.5f, 2f)) {
                for (wide in 200..360 step 4) {
                    scale = size
                    width = wide
                    compose.waitForIdle()
                    val laid = layout(means)
                    layouts++
                    // Where each command stands in the words as they are laid out: from its slash
                    // to its last letter (a mark that keeps the two together in between).
                    val drawn = laid.layoutInput.text.text
                    val commands = Regex("/\u2060?\\p{L}+").findAll(drawn).map { it.range }.toList()
                    assertEquals("$title: the six commands in the words laid out", 6, commands.size)
                    val ends = (0 until laid.lineCount - 1).map { laid.getLineEnd(it) }
                    for (command in commands) {
                        val inside = ends.firstOrNull { it > command.first && it <= command.last }
                        if (inside != null) cut += "$title, $size×, $wide dp: ${drawn.substring(command.first, inside)}|${drawn.substring(inside, command.last + 1)}"
                    }
                }
            }
        }
        assertEquals("every language, width and size laid out", 3 * 3 * 41, layouts)
        assertTrue("commands cut where a line ends, ${cut.size}: ${cut.take(12)}", cut.isEmpty())
    }

    /** The emulator has no headset. Exercise the same sheet with a headset coming and going. */
    @Test
    fun callDevicesFollowTheHeadsetAndRemainReachableAtTwiceTheTextSize() {
        val speaker = CallDevice("speaker", "Loudspeaker", true)
        val headset = CallDevice("headset", "Bluetooth headset", false)
        val phone = CallDevice("phone", "Built-in microphone", false)
        var call by mutableStateOf(
            CallState(
                "ann", "wheel", "Wheel", connected = true, muted = true, camera = true,
                outputs = listOf(speaker),
                microphones = listOf(phone),
                cameras = listOf(CallDevice("front", "Front camera", true), CallDevice("back", "Back camera", false)),
            ),
        )
        var scale by mutableStateOf(1f)
        fun List<CallDevice>.choose(id: String) = map { it.copy(selected = it.id == id) }
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, scale)) {
                    CallDevices(
                        call, onDismiss = {},
                        chooseOutput = { call = call.copy(outputs = call.outputs.choose(it)) },
                        preferMicrophone = { call = call.copy(microphones = call.microphones.choose(it)) },
                        chooseCamera = { call = call.copy(cameras = call.cameras.choose(it)) },
                    )
                }
            }
        }
        fun row(tag: String) = compose.onNodeWithTag("call-$tag").performScrollTo().assertIsDisplayed()
        row("output-speaker").assertIsSelected()
        compose.onNodeWithTag("call-output-headset").assertDoesNotExist()
        compose.runOnIdle {
            call = call.copy(outputs = listOf(speaker, headset), microphones = listOf(phone, headset))
        }
        row("output-headset").assertIsNotSelected().performClick()
        row("output-headset").assertIsSelected()
        row("output-speaker").assertIsNotSelected()
        row("input-headset").assertIsNotSelected()
        // Measure the label in the sheet's own window. Changing the activity's density
        // alone used to leave the choices at their usual size in both pictures.
        val usual = layout(speaker.name)
        assertEquals("usual scale inside the sheet", 1f, usual.layoutInput.density.fontScale, 0f)
        shot("call-devices-usual")
        compose.runOnIdle { scale = 2f }
        row("output-speaker").assertIsNotSelected()
        val large = layout(speaker.name)
        assertEquals("double scale inside the sheet", 2f, large.layoutInput.density.fontScale, 0f)
        assertTrue("the L in Loudspeaker grew", large.getBoundingBox(0).height > usual.getBoundingBox(0).height)
        row("output-speaker").performClick()
        row("output-speaker").assertIsSelected()
        row("output-headset").assertIsNotSelected().performClick()
        row("output-headset").assertIsSelected()
        row("input-headset").performClick()
        row("input-headset").assertIsSelected()
        row("camera-back").performClick()
        row("camera-front").assertIsNotSelected()
        row("camera-back").assertIsSelected()
        shot("call-devices-large")
        compose.runOnIdle {
            assertTrue(call.muted)
            call = call.copy(outputs = listOf(speaker), microphones = listOf(phone), camera = false)
        }
        row("output-speaker").assertIsSelected()
        compose.onNodeWithTag("call-output-headset").assertDoesNotExist()
        compose.onNodeWithTag("call-input-headset").assertDoesNotExist()
        compose.onNodeWithTag("call-camera-back").assertDoesNotExist()
        // Without permission there are no inputs to offer. The output remains available.
        compose.runOnIdle { call = call.copy(microphones = emptyList()) }
        compose.onNodeWithTag("call-input-phone").assertDoesNotExist()
        row("output-speaker").assertIsSelected()
    }

    /**
     * Hands that are up over a call, at twice the size where little room is left above the
     * call's bar: none is out of reach, and none is drawn over the edge.
     */
    @Test
    fun everyRaisedHandIsReachedWhereThereIsLittleRoom() {
        val names = listOf("Annabel van der Berg", "Ben", "Carolien", "Dirk", "Esther", "Femke")
        val call = CallState("ann", "wheel", "Wheel", connected = true, hands = names)
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                    Box(Modifier.size(320.dp, 200.dp).testTag("call-room")) { CallOver(call, nameOf = { it }) }
                }
            }
        }
        val room = bounds("call-room")
        for (name in names + names.first()) {
            val hand = compose.onNodeWithContentDescription(t("{name} raised a hand", "name" to name), useUnmergedTree = true).performScrollTo().assertIsDisplayed()
            val at = hand.getUnclippedBoundsInRoot()
            assertTrue("$name: $at in $room", at.left >= room.left && at.right <= room.right && at.top >= room.top - 1.dp && at.bottom <= room.bottom + 1.dp)
        }
        shot("large-call-hands")
    }

    /**
     * Who hears and sees nothing of us, over a call at twice the size: all the words, the first
     * by name and the others counted, and both ways to settle it in reach and about the one who
     * is named; while one is on its way neither can be pressed again, and what went wrong is said.
     */
    @Test
    fun whoIsUnheardInACallIsSaidWithTheWaysToSettleIt() {
        val people = listOf("Annabel van der Berg", null, "Carolien").mapIndexed { at, name -> Person("@person$at:example.org", name, null) }
        var call by mutableStateOf(CallState("ann", "wheel", "Wheel", connected = true, unheard = people))
        val asked = mutableListOf<String>()
        val going = CompletableDeferred<Unit>()
        val ways = IdentityWays(
            withdraw = {
                asked += "withdraw $it"
                going.await()
            },
            verify = {
                asked += "verify $it"
                throw ClientException.Failed("no way there")
            },
        )
        compose.setContent {
            SmaltinoTheme {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                    Box(Modifier.size(320.dp, 480.dp).testTag("call-room")) { CallOver(call, nameOf = { it }, ways = ways) }
                }
            }
        }
        val room = bounds("call-room")
        fun says(words: String) = compose.onNodeWithText(words).performScrollTo().assertIsDisplayed()
        fun way(tag: String) = compose.onNodeWithTag(tag).performScrollTo().assertIsDisplayed().also {
            val at = it.getUnclippedBoundsInRoot()
            assertTrue("$tag: $at in $room", at.left >= room.left && at.right <= room.right)
        }
        says(t("{name} and {n} others can't hear or see you: their identity changed.", "name" to "Annabel van der Berg", "n" to 2))
        shot("large-call-unheard")
        way("call-identity-settle").performClick()
        compose.waitForIdle()
        way("call-identity-settle").assertIsNotEnabled()
        way("call-identity-verify").assertIsNotEnabled()
        // Settled: the next is named, and can be settled in turn.
        going.complete(Unit)
        compose.runOnIdle { call = call.copy(unheard = people.drop(1)) }
        says(t("{name} and 1 other can't hear or see you: their identity changed.", "name" to "person1"))
        way("call-identity-verify").assertIsEnabled().performClick()
        says("no way there")
        assertEquals(listOf("withdraw @person0:example.org", "verify @person1:example.org"), asked)
        compose.runOnIdle { call = call.copy(unheard = people.drop(2)) }
        says(t("{name} can't hear or see you: their identity changed.", "name" to "Carolien"))
        compose.onNodeWithText("no way there").assertDoesNotExist()
        compose.runOnIdle { call = call.copy(unheard = emptyList()) }
        compose.onNodeWithTag("call-unheard").assertDoesNotExist()
    }

    private fun tagged(tag: String) = Modifier.testTag(tag)

    /** A picture of the screen, when asked for (`-e smaltinoShots 1`): as StatesTest's, through the shell. */
    private fun shot(name: String) {
        if (InstrumentationRegistry.getArguments().getString("smaltinoShots") == null) return
        compose.waitForIdle()
        Thread.sleep(400)
        val folder = "/sdcard/Download/smaltino-shots"
        for (command in listOf("mkdir -p $folder", "screencap -p $folder/$name.png")) {
            ParcelFileDescriptor.AutoCloseInputStream(InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)).use { it.readBytes() }
        }
    }
}
