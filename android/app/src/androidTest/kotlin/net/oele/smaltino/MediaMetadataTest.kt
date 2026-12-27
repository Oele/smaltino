package net.oele.smaltino

import android.graphics.BitmapFactory
import android.media.ExifInterface
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.security.MessageDigest
import kotlin.math.abs
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.ui.PictureNotSent
import net.oele.smaltino.ui.withoutNotes
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Pictures, sounds and videos go without what they say of where, when and by whom they were
 * made ([withoutNotes]), and without anything else of them changing, but for a picture whose file
 * is damaged, which goes in a new one or is not sent. The samples, with such
 * metadata in them and nobody named, are tests/fixtures/metadata (made by make.py there, which
 * says in expected.json what each is and what it must lose); the web app's and iOS's tests
 * strip the same ones. No server is needed: FilesTest sends some through the lab.
 */
@RunWith(AndroidJUnit4::class)
class MediaMetadataTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val expected = JSONObject(sample("expected.json").toString(Charsets.UTF_8))

    private fun sample(name: String) = instrumentation.context.assets.open(name).use { it.readBytes() }

    private fun holds(bytes: ByteArray, text: String): Boolean {
        val sought = text.toByteArray(Charsets.ISO_8859_1)
        return (0..bytes.size - sought.size).any { at -> sought.indices.all { bytes[at + it] == sought[it] } }
    }

    private fun strings(about: JSONObject, key: String) = about.getJSONArray(key).let { list -> List(list.length()) { list.getString(it) } }

    /** How many frames a GIF, WebP or PNG has, by the blocks that begin them (stripping leaves those alone). */
    private fun frames(bytes: ByteArray, mime: String): Int {
        fun count(text: String): Int {
            val sought = text.toByteArray(Charsets.ISO_8859_1)
            return (0..bytes.size - sought.size).count { at -> sought.indices.all { bytes[at + it] == sought[it] } }
        }
        return when (mime) {
            "image/gif" -> count("\u0021\u00f9\u0004")
            "image/webp" -> count("ANMF").coerceAtLeast(1)
            "image/png" -> count("fcTL").coerceAtLeast(1)
            else -> 1
        }
    }

    /** What goes of a file. */
    private fun sent(name: String, mime: String, bytes: ByteArray) =
        withoutNotes(Attachment(name, mime, bytes, null, null, null, null, null, null))

    /** How a picture's EXIF note says it is to be turned, as Android reads it; 1 for not at all. */
    private fun orientation(bytes: ByteArray): Int = runCatching {
        ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)
    }.getOrDefault(1).coerceAtLeast(1)

    /** What Android draws of a picture: its size, turned as its EXIF note says, and its pixels; nothing if it cannot. */
    private fun drawn(bytes: ByteArray): Triple<Int, Int, IntArray>? {
        val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
        val turned = orientation(bytes) in 5..8
        val pixels = IntArray(bitmap.width * bitmap.height).also { bitmap.getPixels(it, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height) }
        return if (turned) Triple(bitmap.height, bitmap.width, pixels) else Triple(bitmap.width, bitmap.height, pixels)
    }

    private fun file(name: String, bytes: ByteArray) = File(instrumentation.targetContext.cacheDir, name).apply { writeBytes(bytes) }

    /**
     * Android's reading of a sound or a video: its length, its pictures' size, a checksum of
     * every track's kind and of the samples of its pictures and its sound, and the samples of
     * each other track it reads (timed metadata, which stripping blanks), one after another.
     */
    private fun played(file: File): Played {
        val reader = MediaMetadataRetriever()
        val (length, size) = try {
            reader.setDataSource(file.path)
            val width = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull()
            val height = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull()
            (reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: -1L) to
                (if (width != null && height != null) width to height else null)
        } finally {
            reader.release()
        }
        val digest = MessageDigest.getInstance("SHA-256")
        val others = mutableListOf<ByteArray>()
        val extractor = MediaExtractor()
        try {
            extractor.setDataSource(file.path)
            val buffer = ByteBuffer.allocate(1 shl 20)
            for (track in 0 until extractor.trackCount) {
                val mime = extractor.getTrackFormat(track).getString(MediaFormat.KEY_MIME).orEmpty()
                digest.update(mime.toByteArray())
                val pictureOrSound = mime.startsWith("video/") || mime.startsWith("audio/")
                val other = ByteArrayOutputStream()
                extractor.selectTrack(track)
                while (true) {
                    buffer.clear()
                    val read = extractor.readSampleData(buffer, 0)
                    if (read < 0) break
                    if (pictureOrSound) {
                        digest.update(buffer.array(), 0, read)
                        digest.update(extractor.sampleTime.toString().toByteArray())
                    } else {
                        other.write(buffer.array(), 0, read)
                    }
                    extractor.advance()
                }
                if (!pictureOrSound) others += other.toByteArray()
                extractor.unselectTrack(track)
                extractor.seekTo(0, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
            }
        } finally {
            extractor.release()
        }
        return Played(length, size, digest.digest().joinToString("") { "%02x".format(it) }, others)
    }

    private class Played(val length: Long, val size: Pair<Int, Int>?, val samples: String, val others: List<ByteArray>)

    @Test
    fun everySampleLosesItsMetadataAndKeepsItsPicturesFramesAndSound() {
        val names = expected.keys().asSequence().toList()
        assertTrue("all the samples: $names", names.size >= 21)
        for (name in names) {
            val about = expected.getJSONObject(name)
            val mime = about.getString("mime")
            val original = sample(name)
            if (about.optBoolean("refused")) {
                val refusal = assertThrows("$name is not sent", PictureNotSent::class.java) { sent(name, mime, sample(name)) }
                assertTrue("$name: ${refusal.message}", refusal.message.orEmpty().startsWith(name))
                continue
            }
            val file = sent(name, mime, sample(name))
            val stripped = file.bytes
            assertEquals("$name's kind", about.optString("anew", mime), file.mime)
            for (gone in strings(about, "forbidden")) assertFalse("$name without \"$gone\"", holds(stripped, gone))
            for (kept in strings(about, "kept")) assertTrue("$name still with \"$kept\"", holds(stripped, kept))
            assertTrue("$name stripped twice", sent(name, file.mime, stripped.copyOf()).bytes.contentEquals(stripped))
            if (mime.startsWith("image/")) assertEquals("$name's orientation", about.optInt("orientation", 1), orientation(stripped))

            // (Of one whose file was damaged Android may have shown nothing, or shown more black.)
            if (about.optBoolean("damaged")) {
                val after = drawn(stripped)
                assertEquals("$name's size", about.getInt("width") to about.getInt("height"), after?.let { it.first to it.second })
                assertEquals("$name's frames", about.getInt("frames"), frames(stripped, file.mime))
                if (about.has("anew")) {
                    assertEquals("$name's size, said", about.getInt("width") to about.getInt("height"), file.width?.toInt() to file.height?.toInt())
                }
            } else if (mime.startsWith("image/")) {
                assertEquals("$name's frames", about.getInt("frames"), frames(stripped, mime))
                assertEquals("$name's frames as before", frames(original, mime), frames(stripped, mime))
                val before = drawn(original)
                val after = drawn(stripped)
                // (HEIC from Android 9, AVIF from Android 12: before, neither is drawn at all.)
                val readable = when (mime) {
                    "image/heic" -> Build.VERSION.SDK_INT >= Build.VERSION_CODES.P
                    "image/avif" -> Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
                    else -> true
                }
                if (!readable) {
                    assertEquals("$name drawn neither before nor after", before == null, after == null)
                    continue
                }
                assertTrue("$name drawn", before != null && after != null)
                assertEquals("$name's size", about.getInt("width") to about.getInt("height"), after!!.first to after.second)
                assertEquals("$name's size as before", before!!.first to before.second, after.first to after.second)
                assertTrue("$name's pixels as before", before.third.contentEquals(after.third))
            } else {
                val before = played(file("before-$name", original))
                val after = played(file("after-$name", stripped))
                val length = after.length
                val wanted = about.getLong("durationMs")
                assertEquals("$name's length as before", before.length, length)
                // (Android counts an MP3's encoder padding as sound: 648 ms for 500. Of a movie
                // in fragments whose moov says no length, as a recording written as it goes
                // has none yet, it reads 0, before as after.)
                if (name != "tags.mp3" && name != "timed.mp4") assertTrue("$name's length: $length ms", abs(length - wanted) <= 60)
                if (about.has("width")) assertEquals("$name's pictures", about.getInt("width") to about.getInt("height"), after.size)
                assertEquals("$name's pictures as before", before.size, after.size)
                // The same tracks, and the same samples of the pictures and the sound, at the
                // same times. (An MP3 with an ID3v1 tag at its end is not compared: a decoder
                // may read that tag as a little more sound.)
                if (name != "tags.mp3") assertEquals("$name's samples", before.samples, after.samples)
                // Whatever Android reads of a track of timed metadata: as long, and zeros.
                assertEquals("$name's other tracks", before.others.map { it.size }, after.others.map { it.size })
                for (other in after.others) assertTrue("$name's timed metadata blanked", other.all { it.toInt() == 0 })
            }
        }
    }
}
