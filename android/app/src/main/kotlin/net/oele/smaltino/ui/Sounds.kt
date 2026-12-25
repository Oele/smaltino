package net.oele.smaltino.ui

import net.oele.smaltino.t
import android.content.Context
import android.media.MediaPlayer
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EventBody

/**
 * The sound of messages, voice messages among them. One is in the player at a time: it
 * plays, or waits paused where it was, until another is played or the room is left.
 */
/** The speeds a voice message can play at, in the order a touch goes through them. */
val SPEEDS = listOf(1f, 1.5f, 2f, 0.5f)

/** A speed as it is written on its button: "1×", "1.5×". */
fun speedText(speed: Float): String = (if (speed % 1f == 0f) speed.toInt().toString() else speed.toString()) + "×"

/** What the player calls a voice message recorded here and not sent yet, which has no place on the server. */
internal const val RECORDED_HERE = "recorded here"

object Sounds {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val turn = Mutex()
    private var player: MediaPlayer? = null
    private var counting: Job? = null

    /** The sound in the player, playing or paused, by what the core calls its file; null when none is. */
    var loaded by mutableStateOf<String?>(null)
        private set

    /** The sound that is playing now; null when none is, also while one is paused. */
    var playing by mutableStateOf<String?>(null)
        private set

    /** How far the sound in the player has played, in milliseconds. */
    var position by mutableIntStateOf(0)
        private set

    /** How long the sound in the player is, in milliseconds, as the player found it. */
    var length by mutableIntStateOf(0)
        private set

    /** How fast voice messages play: one of [SPEEDS], kept for as long as the app runs. */
    var speed by mutableFloatStateOf(1f)
        private set

    /** The next speed, as Element X has them: 1×, 1.5×, 2×, 0.5×, and round again. */
    fun faster() {
        speed = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.size]
        // Set on a paused player, the speed would start it: it waits for the next start.
        player?.takeIf { it.isPlaying && loaded != RECORDED_HERE }?.let(::paced)
    }

    private fun paced(on: MediaPlayer) {
        try {
            on.playbackParams = on.playbackParams.setSpeed(speed)
        } catch (_: IllegalStateException) {
            // Not ready for it: it plays as it is.
        } catch (_: IllegalArgumentException) {
            // A speed this player cannot do: likewise.
        }
    }

    /**
     * Plays the sound of a message; pauses it if it is the one playing, and goes on from
     * there if it is the one paused. The core fetches it (and decrypts it).
     */
    @Throws(ClientException::class, IOException::class)
    suspend fun toggle(context: Context, client: Client, sound: EventBody.Media) = toggle(context, sound.source) { client.media(sound.source) }

    /** The same for a voice message recorded here and not sent yet, whose sound is at hand. */
    @Throws(IOException::class)
    suspend fun toggle(context: Context, recorded: Attachment) = toggle(context, RECORDED_HERE) { recorded.bytes }

    private suspend fun toggle(context: Context, source: String, read: suspend () -> ByteArray) = turn.withLock {
        val here = player?.takeIf { loaded == source }
        if (here == null) {
            play(load(context, source, read))
        } else if (here.isPlaying) {
            here.pause()
            playing = null
            counting?.cancel()
            position = here.currentPosition
        } else {
            play(here)
        }
    }

    /**
     * Moves to a place in the sound of a message, `fraction` of the way through, and plays
     * from there; one that is paused stays paused, at the new place.
     */
    @Throws(ClientException::class, IOException::class)
    suspend fun seek(context: Context, client: Client, sound: EventBody.Media, fraction: Float) = turn.withLock {
        if (loaded != sound.source) play(load(context, sound.source) { client.media(sound.source) })
        seekLoaded(sound, fraction)
    }

    /** A drag finishing after playback ended or another file started must not restart this one. */
    fun seekLoaded(sound: EventBody.Media, fraction: Float) {
        val here = player?.takeIf { loaded == sound.source && length > 0 } ?: return
        val to = (fraction.coerceIn(0f, 1f) * length).toInt()
        here.seekTo(to)
        position = to
    }

    private suspend fun load(context: Context, source: String, read: suspend () -> ByteArray): MediaPlayer {
        stop()
        val bytes = read()
        val starting = MediaPlayer()
        try {
            withContext(Dispatchers.IO) {
                // (Once the player has it open its name can go: no copy of what was said, or not
                // even sent yet, stays among the app's passing files.)
                val file = File(context.cacheDir, "playing")
                try {
                    file.writeBytes(bytes)
                    starting.setDataSource(file.path)
                    starting.prepare()
                } finally {
                    file.delete()
                }
            }
        } catch (e: IllegalStateException) {
            starting.release()
            if (e is CancellationException) throw e
            throw IOException(e)
        } catch (e: IOException) {
            starting.release()
            throw e
        }
        // At its end it is put away: played again, it starts from the beginning.
        starting.setOnCompletionListener { if (player === it) stop() }
        player = starting
        loaded = source
        position = 0
        length = starting.duration.coerceAtLeast(0)
        return starting
    }

    private fun play(on: MediaPlayer) {
        on.start()
        // (One's own recording, listened to before it goes, plays as it was said.)
        if (speed != 1f && loaded != RECORDED_HERE) paced(on)
        playing = loaded
        counting?.cancel()
        counting = scope.launch {
            while (true) {
                delay(100)
                position = try {
                    player?.currentPosition ?: 0
                } catch (_: IllegalStateException) {
                    0
                }
            }
        }
    }

    fun stop() {
        counting?.cancel()
        counting = null
        player?.release()
        player = null
        loaded = null
        playing = null
        position = 0
        length = 0
    }
}

/** Minutes and seconds, as a player shows them. */
internal fun played(milliseconds: Int): String = "%d:%02d".format(milliseconds / 60_000, milliseconds / 1000 % 60)

/**
 * A voice message recorded here and not sent yet, in place of the box: played and paused, its
 * loudness filling as it plays, its length, and the two ways on, deleting and sending it.
 * It lies ready in the conversation as a picked file does ([Drafts.laidReady]), so that it is
 * there again after another conversation, a call, the app lock or a new start of the app.
 */
@Composable
internal fun RecordedPreview(
    recorded: Attachment,
    canSend: Boolean,
    onDelete: () -> Unit,
    onSend: () -> Unit,
    onProblem: (String?) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var starting by remember(recorded) { mutableStateOf<Job?>(null) }
    fun silence() {
        starting?.cancel()
        if (Sounds.loaded == RECORDED_HERE) Sounds.stop()
    }
    DisposableEffect(recorded) { onDispose { silence() } }
    // Sending stands where stopping stood: the second of two quick touches must not send.
    val doubleTap = LocalViewConfiguration.current.doubleTapTimeoutMillis
    var settled by remember(recorded) { mutableStateOf(false) }
    LaunchedEffect(recorded) {
        delay(doubleTap)
        settled = true
    }
    val here = Sounds.loaded == RECORDED_HERE
    val playing = Sounds.playing == RECORDED_HERE
    val length = recorded.duration?.toInt() ?: 0
    val levels = remember(recorded) { recorded.voice.orEmpty().map { (it.coerceIn(0f, 1f) * 1024).toInt().toUShort() } }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.s).testTag("recording-preview"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        DrawnButton(
            if (playing) Drawing.Pause else Drawing.Play,
            if (playing) t("Pause voice message") else t("Play voice message"),
            onClick = {
                if (starting?.isActive == true) return@DrawnButton
                onProblem(null)
                starting = scope.launch {
                    try {
                        Sounds.toggle(context, recorded)
                    } catch (_: IOException) {
                        onProblem(t("That sound could not be played."))
                    }
                }
            },
        )
        Waveform(
            levels,
            if (here && Sounds.length > 0) Sounds.position.toFloat() / Sounds.length else 0f,
            Modifier.weight(1f).height(40.dp).semantics {
                contentDescription = listOf(t("Voice message"), played(length)).joinToString(", ")
            },
        )
        Text(
            played(if (here) Sounds.position else length),
            style = MaterialTheme.typography.labelMedium.tabular(),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        DrawnButton(Drawing.Delete, t("Delete recording"), onClick = {
            silence()
            onDelete()
        })
        DrawnButton(Drawing.Send, t("Send recording"), filled = true, enabled = settled && canSend, onClick = {
            silence()
            onSend()
        })
    }
}

/**
 * A sound in a message. A voice message is drawn as its loudness, which fills with colour
 * as it plays and is touched or dragged to move through it. Other sounds have a slider
 * under their name, time and controls.
 */
@Composable
fun Sound(client: Client, sound: EventBody.Media, onKeep: () -> Unit, onProblem: (String) -> Unit, slider: Modifier = Modifier) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    fun act(what: suspend () -> Unit) {
        scope.launch {
            try {
                what()
            } catch (e: ClientException) {
                onProblem(e.message ?: t("That sound could not be fetched."))
            } catch (_: IOException) {
                onProblem(t("That sound could not be played."))
            }
        }
    }
    val here = Sounds.loaded == sound.source
    val isPlaying = Sounds.playing == sound.source
    val length = Sounds.length.takeIf { here && it > 0 } ?: sound.duration?.toInt() ?: 0
    val toggle = { act { Sounds.toggle(context, client, sound) } }
    if (sound.voice) {
        Voice(sound, here, isPlaying, length, toggle) { fraction -> act { Sounds.seek(context, client, sound, fraction) } }
        return
    }
    // Keep the measured length in the row even when the file ends. Some senders give none.
    var duration by remember(sound.source) { mutableIntStateOf(length) }
    val canSeek = here && Sounds.length > 0
    if (canSeek && duration != length) SideEffect { duration = length }
    val total = if (canSeek) length else duration
    val position = if (here) Sounds.position.coerceAtLeast(0) else 0
    // Preview a drag without the player's updates moving the thumb under the finger.
    var dragged by remember(sound.source, here) { mutableStateOf<Float?>(null) }
    val shown = dragged ?: if (canSeek) (position.toFloat() / total).coerceIn(0f, 1f) else 0f
    val elapsed = dragged?.let { (it * total).toInt() } ?: position
    val time = played(elapsed) + " / " + (total.takeIf { it > 0 }?.let(::played) ?: "–:––")
    Column(Modifier.widthIn(min = 260.dp, max = 300.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
            DrawnButton(if (isPlaying) Drawing.Pause else Drawing.Play, if (isPlaying) t("Pause") else t("Play"), onClick = toggle)
            // "Save" grows with the text: at twice the size, beside the name, it left even a short
            // name too little room and broke it. It stands beside the name where the name's longest
            // word fits there, and otherwise under it, where it begins (as on the web).
            BesideOrUnder(
                Modifier.weight(1f),
                top = false,
                words = {
                    Column {
                        Text(sound.filename)
                        Text(time, style = MaterialTheme.typography.labelMedium.tabular(), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                },
                control = {
                    TextButton(onClick = onKeep, contentPadding = PaddingValues(horizontal = Space.s)) { Text(t("Save")) }
                },
                gap = Space.s,
            )
        }
        Slider(
            value = shown,
            enabled = canSeek,
            onValueChange = { dragged = it },
            onValueChangeFinished = {
                dragged?.let { Sounds.seekLoaded(sound, it) }
                dragged = null
            },
            modifier = slider.testTag("sound-position").semantics {
                contentDescription = t("Playback position")
                stateDescription = time
            },
        )
    }
}

/**
 * A voice message, as messaging apps draw one: a round button that plays and pauses it,
 * its loudness as bars that fill with colour as far as it has played, and the time. A
 * touch on the bars, or a drag along them, moves to that place.
 */
@Composable
private fun Voice(
    sound: EventBody.Media,
    here: Boolean,
    isPlaying: Boolean,
    length: Int,
    onToggle: () -> Unit,
    onSeek: (Float) -> Unit,
) {
    // Where a drag along the bars has come to, before it is let go.
    var dragged by remember(sound.source) { mutableStateOf<Float?>(null) }
    val reached = if (here && length > 0) Sounds.position.toFloat() / length else 0f
    val shown = dragged ?: reached
    val time = if (here) Sounds.position else length
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.s),
        modifier = Modifier.widthIn(min = 200.dp, max = 300.dp).testTag("voice"),
    ) {
        FilledIconButton(
            onClick = onToggle,
            modifier = Modifier.size(40.dp).semantics { contentDescription = if (isPlaying) t("Pause") else t("Play") },
        ) {
            Icon((if (isPlaying) Drawing.Pause else Drawing.Play).image, contentDescription = null, modifier = Modifier.size(20.dp))
        }
        Waveform(
            levels = sound.waveform,
            played = shown,
            modifier = Modifier
                .weight(1f)
                .height(40.dp)
                // Its own place for a screen reader, as a slider, not part of the message's.
                .semantics(mergeDescendants = true) {
                    contentDescription = listOfNotNull(t("Voice message"), length.takeIf { it > 0 }?.let(::played)).joinToString(", ")
                    stateDescription = played(time)
                    progressBarRangeInfo = ProgressBarRangeInfo(shown.coerceIn(0f, 1f), 0f..1f)
                    setProgress { target ->
                        onSeek(target)
                        true
                    }
                }
                .pointerInput(sound.source) {
                    detectTapGestures { at -> onSeek(at.x / size.width) }
                }
                .pointerInput(sound.source) {
                    detectHorizontalDragGestures(
                        onDragStart = { at -> dragged = (at.x / size.width).coerceIn(0f, 1f) },
                        onDragEnd = {
                            dragged?.let(onSeek)
                            dragged = null
                        },
                        onDragCancel = { dragged = null },
                    ) { change, _ -> dragged = (change.position.x / size.width).coerceIn(0f, 1f) }
                }
                .testTag("waveform"),
        )
        // (Figures of one width, here and in the speed: the waveform beside them keeps its width as they change.)
        Text(played(time), style = MaterialTheme.typography.labelMedium.tabular(), color = MaterialTheme.colorScheme.onSurfaceVariant)
        // Faster or slower, as Element X has it: for every voice message from then on.
        TextButton(
            onClick = Sounds::faster,
            contentPadding = PaddingValues(horizontal = Space.s),
            modifier = Modifier.semantics { contentDescription = t("Playback speed: {speed}", "speed" to speedText(Sounds.speed)) }.testTag("voice-speed"),
        ) { Text(speedText(Sounds.speed), style = MaterialTheme.typography.labelMedium.tabular()) }
    }
}

/**
 * Loudness over time as bars, as many as fit, each the loudest of its stretch: coloured as
 * far as `played` (0 to 1), faint after. Without measured loudness, a low even line.
 */
@Composable
private fun Waveform(levels: List<UShort>, played: Float, modifier: Modifier) {
    val playedColour = MaterialTheme.colorScheme.primary
    val restColour = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.4f)
    Canvas(modifier) {
        val bar = 3.dp.toPx()
        val gap = 2.dp.toPx()
        val count = ((size.width + gap) / (bar + gap)).toInt().coerceAtLeast(1)
        val tallest = size.height * 0.8f
        for (index in 0 until count) {
            val level = if (levels.isEmpty()) {
                0.15f
            } else {
                val from = index * levels.size / count
                val to = ((index + 1) * levels.size / count).coerceAtLeast(from + 1).coerceAtMost(levels.size)
                (from until to).maxOf { levels[it].toInt() } / 1024f
            }
            val height = (level.coerceIn(0f, 1f) * tallest).coerceAtLeast(bar)
            drawRoundRect(
                color = if ((index + 0.5f) / count <= played) playedColour else restColour,
                topLeft = Offset(index * (bar + gap), (size.height - height) / 2),
                size = Size(bar, height),
                cornerRadius = CornerRadius(bar / 2),
            )
        }
    }
}
