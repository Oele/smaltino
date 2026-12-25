package net.oele.smaltino.ui

import android.content.Context
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import java.io.File
import java.io.IOException
import net.oele.smaltino.core.Attachment

/** How many values of loudness go out with a voice message at most. */
private const val LOUDNESS_VALUES = 100

/**
 * A voice message while it is being recorded: [start] begins, [sample] is called a few
 * times a second, and [finish] or [cancel] ends it.
 *
 * Recorded as Opus in an Ogg file, which is what other Matrix apps record; before Android
 * 10, which cannot write that, as AAC in an MPEG-4 file.
 */
class Recording private constructor(
    private val recorder: MediaRecorder,
    private val file: File,
    private val mime: String,
) {
    private val began = SystemClock.elapsedRealtime()
    private val loudness = mutableListOf<Float>()

    /** How long it has been recording, in milliseconds. */
    val length: Long get() = SystemClock.elapsedRealtime() - began

    /** Notes how loud it was since the last time this was called. */
    fun sample() {
        val loudest = try {
            recorder.maxAmplitude
        } catch (_: IllegalStateException) {
            0
        }
        loudness += (loudest / 32767f).coerceIn(0f, 1f)
    }

    /** Ends the recording, lets go of the microphone and returns what was recorded, to be listened to and sent. */
    @Throws(IOException::class)
    fun finish(): Attachment {
        val lasted = length
        try {
            recorder.stop()
        } catch (e: RuntimeException) {
            // Nothing was recorded: stopped at once, or no microphone answered.
            file.delete()
            throw IOException(e)
        } finally {
            recorder.release()
        }
        // (Without whatever Android wrote into it besides the sound: its version, in an MP4.)
        val bytes = try {
            MediaMetadata.withoutMetadata(file.readBytes())
        } finally {
            file.delete()
        }
        if (bytes.isEmpty()) throw IOException("nothing was recorded")
        return Attachment(
            "Voice message.${file.extension}",
            mime,
            bytes,
            null,
            null,
            lasted.toULong(),
            null,
            null,
            evenedOut(loudness),
        )
    }

    /** Ends the recording and throws it away. */
    fun cancel() {
        try {
            recorder.stop()
        } catch (_: RuntimeException) {
            // Nothing recorded yet.
        }
        recorder.release()
        file.delete()
    }

    companion object {
        /** Begins to record from the microphone, which the user must have allowed. */
        @Throws(IOException::class)
        fun start(context: Context): Recording {
            val ogg = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q
            val file = File(context.cacheDir, if (ogg) "recording.ogg" else "recording.m4a")
            val recorder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                MediaRecorder(context)
            } else {
                @Suppress("DEPRECATION")
                MediaRecorder()
            }
            try {
                recorder.setAudioSource(MediaRecorder.AudioSource.MIC)
                if (ogg) {
                    recorder.setOutputFormat(MediaRecorder.OutputFormat.OGG)
                    recorder.setAudioEncoder(MediaRecorder.AudioEncoder.OPUS)
                    recorder.setAudioSamplingRate(48_000)
                    recorder.setAudioEncodingBitRate(32_000)
                } else {
                    recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
                    recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
                    recorder.setAudioSamplingRate(44_100)
                    recorder.setAudioEncodingBitRate(64_000)
                }
                recorder.setAudioChannels(1)
                recorder.setOutputFile(file.path)
                recorder.prepare()
                recorder.start()
            } catch (e: RuntimeException) {
                recorder.release()
                file.delete()
                throw IOException(e)
            } catch (e: IOException) {
                recorder.release()
                file.delete()
                throw e
            }
            return Recording(recorder, file, if (ogg) "audio/ogg" else "audio/mp4")
        }

        /** The loudness over time in at most [LOUDNESS_VALUES] steps, each the mean of its stretch. */
        private fun evenedOut(loudness: List<Float>): List<Float> {
            if (loudness.size <= LOUDNESS_VALUES) return loudness.toList()
            return List(LOUDNESS_VALUES) { step ->
                val from = step * loudness.size / LOUDNESS_VALUES
                val to = maxOf(from + 1, (step + 1) * loudness.size / LOUDNESS_VALUES)
                loudness.subList(from, to).average().toFloat()
            }
        }
    }
}
