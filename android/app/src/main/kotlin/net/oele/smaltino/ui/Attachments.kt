package net.oele.smaltino.ui

import android.media.ExifInterface
import java.io.ByteArrayInputStream
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import android.content.ContentResolver
import android.content.ClipData
import android.content.Intent
import android.media.MediaExtractor
import android.media.MediaFormat
import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.style.TextOverflow
import androidx.core.content.FileProvider
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import net.oele.smaltino.t
import android.graphics.drawable.Drawable
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.widget.MediaController
import android.widget.VideoView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.EmojiFile
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.core.MediaKind
import net.oele.smaltino.core.PictureForMessage
import net.oele.smaltino.core.Thumbnail
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.effect.Presentation
import androidx.media3.transformer.Composition
import androidx.media3.transformer.DefaultEncoderFactory
import androidx.media3.transformer.EditedMediaItem
import androidx.media3.transformer.EditedMediaItemSequence
import androidx.media3.transformer.Effects
import androidx.media3.transformer.ExportException
import androidx.media3.transformer.ExportResult
import androidx.media3.transformer.Transformer
import androidx.media3.transformer.VideoEncoderSettings
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.suspendCancellableCoroutine
import android.content.ActivityNotFoundException
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.UUID
import net.oele.smaltino.AppLock
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.Stage
import net.oele.smaltino.pictureForMessage
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.TimelineItem

/** The longer side, in pixels, of the small version that goes along with a large picture. */
private const val THUMBNAIL_SIDE = 800

/** A picture up to this many bytes and no larger than [THUMBNAIL_SIDE] needs no small version. */
private const val SMALL_ENOUGH = 300_000

/** The side, in pixels, that one's own picture is brought down to before it is sent. */
private const val AVATAR_SIDE = 512

/** The longer side, in pixels, of a picture as it is sent, unless it is sent as it is. */
private const val SENT_SIDE = 2048

/** The shorter side, in pixels, of a video as it is sent when videos go smaller: 720p. */
private const val SENT_VIDEO_SIDE = 720

/** How many bits a second such a video's picture takes, about. */
private const val SENT_VIDEO_BITRATE = 2_500_000

/** Whether pictures are made smaller before they are sent: they are unless switched off. */
object Sending {
    private fun kept(context: Context) = context.getSharedPreferences("sending", Context.MODE_PRIVATE)

    var smaller by mutableStateOf(true)
        private set

    /** Reads what was chosen before; called once, when the app starts. */
    fun load(context: Context) {
        smaller = kept(context).getBoolean("smaller", true)
    }

    fun choose(context: Context, on: Boolean) {
        smaller = on
        kept(context).edit().putBoolean("smaller", on).apply()
    }
}

/**
 * Whether a file another app hands over (shared to smaltino, pasted, dragged in, given by a
 * keyboard) is given in a way that lends it: by a content provider's address. A `file:`
 * address is read with smaltino's own rights, whoever names it: an app that shared
 * `file:///data/data/net.oele.smaltino/...` had smaltino's drafts, settings or session laid
 * ready to be sent, in the next conversation opened.
 */
fun givenByAnotherApp(uri: Uri): Boolean = uri.scheme == ContentResolver.SCHEME_CONTENT

/**
 * Reads the file the user picked, to send it: its name, its kind and its bytes, and for a
 * picture its size and a small version to show before the whole is fetched; a photo made
 * smaller where pictures go smaller ([Sending]); a picture, a sound or a video without its
 * private metadata either way ([withoutNotes]).
 */
@Throws(IOException::class)
suspend fun readPicked(context: Context, uri: Uri): Attachment = withContext(Dispatchers.IO) {
    var (name, mime) = nameAndKind(context, uri)
    // A photo whose orientation note says it is to be turned goes upright, as it was taken:
    // that note is read by browsers, not by every app, nor by the sizes and the small
    // version made here. (Turned, it is a new picture: its other notes, such as where it
    // was taken, do not go with it.)
    var bytes = allOf(context, uri).let { read -> if (mime == "image/jpeg") upright(read) ?: read else read }
    if (Sending.smaller && mime.startsWith("image/")) {
        madeSmaller(bytes, mime)?.let { (smaller, made) ->
            if (made != mime) name = endingAs(made, name)
            bytes = smaller
            mime = made
        }
    } else if (mime == "image/heic" || mime == "image/heif") {
        // Not made smaller, a HEIC photo goes as JPEG all the same, at its full size: a
        // browser other than Safari cannot show HEIC, which is how many cameras keep their
        // photos (an iPhone's among them). Saved anew, it is upright and without the
        // camera's notes, as a JPEG put upright above is.
        asJpeg(bytes)?.let { jpeg ->
            name = name.substringBeforeLast('.', name) + ".jpg"
            bytes = jpeg
            mime = "image/jpeg"
        }
    }
    var width: UInt? = null
    var height: UInt? = null
    var duration: ULong? = null
    var thumbnail: Thumbnail? = null
    if (mime.startsWith("video/")) {
        // Larger than 720p, where pictures go smaller, it goes as 720p (Element X sends one so).
        // One that is no larger is made anew where many could not play it (HEVC), at its own size.
        val smaller = if (Sending.smaller) {
            videoFacts(context, uri)
                ?.let { minOf(it.width ?: 0, it.height ?: 0) > SENT_VIDEO_SIDE }
                ?.let { large ->
                    val tracks = videoTracks(context, uri)
                    if (large || tracks?.picture in PLAYED_BY_FEW) smallerVideo(context, uri, large, tracks?.sound != false) else null
                }
        } else {
            null
        }
        if (smaller != null) {
            bytes = smaller.readBytes()
            mime = "video/mp4"
            name = name.substringBeforeLast('.', name) + ".mp4"
        }
        // Its shape, its length and its first picture go with it: the other side shows
        // them before it plays the video, and fetches nothing of it until then.
        videoFacts(context, smaller?.let(Uri::fromFile) ?: uri)?.let { facts ->
            width = facts.width?.toUInt()
            height = facts.height?.toUInt()
            duration = facts.duration?.toULong()
            thumbnail = facts.still?.let { still ->
                shrunk(still, THUMBNAIL_SIDE).let { (jpeg, w, h) -> Thumbnail("image/jpeg", jpeg, w.toUInt(), h.toUInt()) }
            }
        }
    }
    if (Svg.isSvg(mime)) {
        // An SVG drawing goes as it is, with the size it says it has, and a PNG of it as its
        // small version: servers make none of SVG, and other apps show that ([Svg]). Where it
        // cannot be drawn, it goes without, as it went before.
        Svg.size(bytes)?.let { size ->
            width = size.width.toUInt()
            height = size.height.toUInt()
        }
        thumbnail = Svg.png(bytes, THUMBNAIL_SIDE)
    } else if (mime.startsWith("image/")) {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth > 0 && bounds.outHeight > 0) {
            width = bounds.outWidth.toUInt()
            height = bounds.outHeight.toUInt()
            if (maxOf(bounds.outWidth, bounds.outHeight) > THUMBNAIL_SIDE || bytes.size > SMALL_ENOUGH) {
                thumbnail = smaller(bytes, THUMBNAIL_SIDE)?.let { (jpeg, w, h) -> Thumbnail("image/jpeg", jpeg, w.toUInt(), h.toUInt()) }
            }
        }
    }
    withoutNotes(Attachment(name, mime, bytes, width, height, duration, null, thumbnail, null))
}

/**
 * A picture whose file is so damaged that its private metadata cannot be taken out of it: it is
 * not to be sent, and the message says so, in words for the user.
 */
class PictureNotSent(why: String) : IOException(why)

/** What is said of a file that could not be read, [words]; or why a picture is not to be sent. */
fun notRead(e: IOException, words: String): String = (e as? PictureNotSent)?.message ?: words

/**
 * What goes of [file]: whatever goes as it is, or was made here, goes without what it says of
 * where, when and by whom it was made: a picture's EXIF, XMP and comments, which the core takes
 * out of the kinds that every app can show; a sound's tags, a video's place and dates and its
 * timed metadata (where it was, moment by moment), and what a HEIC photo says ([MediaMetadata]).
 * Without anything of the picture or the sound being coded again, but for a picture whose file
 * is damaged. Takes a while: not for the main thread.
 */
@Throws(PictureNotSent::class)
fun withoutNotes(file: Attachment): Attachment {
    val media = file.mime.substringBefore('/')
    val picture = try {
        if (media == "image") pictureForMessage(file.bytes, file.filename) else PictureForMessage.Other
    } catch (e: ClientException) {
        throw PictureNotSent(e.message ?: t("That picture could not be read."))
    }
    return when (picture) {
        is PictureForMessage.AsItWas -> file.copy(bytes = picture.bytes)
        is PictureForMessage.Anew -> file.copy(
            filename = if (picture.mime == file.mime) file.filename else endingAs(picture.mime, file.filename),
            mime = picture.mime,
            bytes = picture.bytes,
            width = picture.width,
            height = picture.height,
        )
        PictureForMessage.Other -> if (media in setOf("image", "audio", "video")) {
            file.copy(bytes = MediaMetadata.withoutMetadata(file.bytes))
        } else {
            file
        }
    }
}

/** A file's name with the ending that says what kind of picture was made of it: a JPEG, or a PNG. */
private fun endingAs(mime: String, name: String): String {
    val endings = if (mime == "image/png") listOf(".png") else listOf(".jpg", ".jpeg")
    return if (endings.any { name.endsWith(it, ignoreCase = true) }) name else name.substringBeforeLast('.', name) + endings[0]
}

/**
 * Reads a picture chosen for a pack, for the core, which takes out its private metadata, makes a
 * large one smaller and refuses what not every app can show: as it is. Only a photo larger than
 * one goes in a message, and a HEIC one, which the core cannot read, is made a JPEG of that size
 * first. As on the web and iOS.
 */
@Throws(IOException::class)
suspend fun readForPack(context: Context, uri: Uri): EmojiFile = withContext(Dispatchers.IO) {
    val (name, mime) = nameAndKind(context, uri)
    val read = allOf(context, uri)
    val large = mime == "image/jpeg" && BitmapFactory.Options().let { bounds ->
        bounds.inJustDecodeBounds = true
        BitmapFactory.decodeByteArray(read, 0, read.size, bounds)
        maxOf(bounds.outWidth, bounds.outHeight) > SENT_SIDE
    }
    val photo = if (large || mime == "image/heic" || mime == "image/heif") madeSmaller(read, mime)?.first else null
    EmojiFile(name, photo ?: read)
}

/** What a file that was picked is called, and its kind. */
private fun nameAndKind(context: Context, uri: Uri): Pair<String, String> {
    val resolver = context.contentResolver
    val named = runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { row ->
            if (row.moveToFirst()) row.getString(0) else null
        }
    }.getOrNull()
    val name = named ?: uri.lastPathSegment?.substringAfterLast('/') ?: "file"
    val mime = resolver.getType(uri)
        ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
        ?: "application/octet-stream"
    return name to mime
}

private fun allOf(context: Context, uri: Uri): ByteArray =
    context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: throw IOException("nothing to read at $uri")

/**
 * How a video's picture may be coded that many browsers and devices cannot play: Firefox and
 * Chrome on Windows and Linux only with a video card and a system that do it for them.
 */
private val PLAYED_BY_FEW = setOf(MimeTypes.VIDEO_H265, MimeTypes.VIDEO_DOLBY_VISION)

/** How a video's picture is coded, and whether it has sound. */
private class VideoTracks(val picture: String?, val sound: Boolean)

private fun videoTracks(context: Context, uri: Uri): VideoTracks? {
    val reader = MediaExtractor()
    return try {
        reader.setDataSource(context, uri, null)
        val tracks = (0 until reader.trackCount).map(reader::getTrackFormat)
        val picture = tracks.firstOrNull { it.getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true }
        VideoTracks(
            picture?.getString(MediaFormat.KEY_MIME),
            sound = tracks.any { it.getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true },
        )
    } catch (_: IOException) {
        null
    } finally {
        reader.release()
    }
}

/**
 * A video as H.264 with AAC sound in MP4, by Android's own encoders (Media3's Transformer),
 * and where it is `large` brought down to [SENT_VIDEO_SIDE] on its shorter side: in a file
 * among the app's passing ones, which is the caller's to use and that goes with the next of
 * these. Nothing where it cannot be made: it is then sent as it is.
 *
 * One in HDR, as the cameras of many phones film, gets plain colours: H.264 does not hold HDR,
 * and left to itself Media3 keeps the HDR and makes HEVC of it, whatever it was asked for,
 * which did not play for someone in Firefox on Windows (2026-12-24). Colours are changed with
 * OpenGL, or where that fails by the decoder. Where the device can do neither, its colours are
 * taken for plain ones: somewhat pale then, but it plays everywhere.
 */
private suspend fun smallerVideo(context: Context, uri: Uri, large: Boolean, sound: Boolean): File? {
    for (way in COLOURS_OF_HDR) {
        try {
            return madeVideo(context, uri, large, sound, way)
        } catch (e: ExportException) {
            android.util.Log.w("smaltino", "the video could not be made smaller", e)
            // Another way with the colours helps only where the pictures could not be read (3000s)
            // or worked on (5000s). (Whether it is in HDR is not asked first: Android itself did
            // not say so of one that Media3 found to be.)
            if (e.errorCode / 1000 !in setOf(3, 5)) return null
        }
    }
    return null
}

/** How a video in HDR gets plain colours, the best way first. */
private val COLOURS_OF_HDR = listOf(
    Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_OPEN_GL,
    Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_MEDIACODEC,
    Composition.HDR_MODE_EXPERIMENTAL_FORCE_INTERPRET_HDR_AS_SDR,
)

/** Makes the video anew, with the colours of HDR as [hdrMode] says, or throws an [ExportException]. */
private suspend fun madeVideo(context: Context, uri: Uri, large: Boolean, sound: Boolean, hdrMode: Int): File {
    val folder = File(context.cacheDir, "sending").apply { mkdirs() }
    // Those of earlier times have been read already.
    folder.listFiles()?.forEach(File::delete)
    val out = File(folder, "video-${System.currentTimeMillis()}.mp4")
    // (A Transformer is driven from a thread with a looper: the main one.)
    return withContext(Dispatchers.Main) {
        suspendCancellableCoroutine { going ->
            val transformer = Transformer.Builder(context)
                .setVideoMimeType(MimeTypes.VIDEO_H264)
                .setAudioMimeType(MimeTypes.AUDIO_AAC)
                .setEncoderFactory(
                    DefaultEncoderFactory.Builder(context)
                        .setRequestedVideoEncoderSettings(VideoEncoderSettings.Builder().setBitrate(SENT_VIDEO_BITRATE).build())
                        .build(),
                )
                .addListener(
                    object : Transformer.Listener {
                        override fun onCompleted(composition: Composition, exportResult: ExportResult) {
                            if (going.isActive) going.resume(out)
                        }

                        override fun onError(composition: Composition, exportResult: ExportResult, exportException: ExportException) {
                            out.delete()
                            if (going.isActive) going.resumeWithException(exportException)
                        }
                    },
                )
                .build()
            val size = if (large) listOf(Presentation.createForShortSide(SENT_VIDEO_SIDE)) else emptyList()
            val item = listOf(EditedMediaItem.Builder(MediaItem.fromUri(uri)).setEffects(Effects(emptyList(), size)).build())
            val tracks = if (sound) EditedMediaItemSequence.withAudioAndVideoFrom(item) else EditedMediaItemSequence.withVideoFrom(item)
            transformer.start(Composition.Builder(tracks).setHdrMode(hdrMode).build(), out.path)
            going.invokeOnCancellation {
                transformer.cancel()
                out.delete()
            }
        }
    }
}

/** Whether a PNG or WebP picture moves (APNG, animated WebP): one that does is sent as it is. */
private fun moves(bytes: ByteArray, mime: String): Boolean {
    val mark = if (mime == "image/png") "acTL" else "ANIM"
    // Both say so near their start, before the pictures themselves.
    return mark in String(bytes, 0, minOf(bytes.size, 4096), Charsets.ISO_8859_1)
}

/**
 * A picture as it is sent when pictures go smaller (Element X does the same): a photo at
 * most [SENT_SIDE] pixels on its longer side, saved again as JPEG, which also leaves out
 * the notes the camera wrote into it (where it was taken among them) and puts it the right
 * way up; a PNG only brought down where it is larger than that, keeping its clear parts.
 * Nothing for one that is sent as it is: a GIF, one that moves, or one that cannot be read.
 */
private fun madeSmaller(bytes: ByteArray, mime: String): Pair<ByteArray, String>? {
    val photo = mime == "image/jpeg" || mime == "image/heic" || mime == "image/heif" || (mime == "image/webp" && !moves(bytes, mime))
    val png = mime == "image/png" && !moves(bytes, mime)
    if (!photo && !png) return null
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    val longer = maxOf(bounds.outWidth, bounds.outHeight)
    if (longer <= 0 || png && longer <= SENT_SIDE) return null
    // Read at no more than twice the size it goes at: a phone's photos are large.
    var sample = 1
    while (longer / (sample * 2) >= SENT_SIDE) sample *= 2
    val read = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
        ?: return null
    // (A HEIC photo says how to turn it as a JPEG does. For a message a JPEG was put upright
    // already, and says nothing any more.)
    val upright = turnOf(bytes)?.let { turn ->
        Bitmap.createBitmap(read, 0, 0, read.width, read.height, turn, true)
    } ?: read
    val (made, _, _) = shrunk(upright, SENT_SIDE, quality = 88, png = !photo)
    return made to if (photo) "image/jpeg" else "image/png"
}

/**
 * A HEIC or HEIF photo saved again as JPEG at its full size, upright; nothing for one that
 * cannot be read (or does not fit in memory as a whole), which then goes as it is.
 */
private fun asJpeg(heic: ByteArray): ByteArray? = runCatching {
    val read = BitmapFactory.decodeByteArray(heic, 0, heic.size) ?: return@runCatching null
    val upright = turnOf(heic)?.let { turn -> Bitmap.createBitmap(read, 0, 0, read.width, read.height, turn, true) } ?: read
    ByteArrayOutputStream().also { upright.compress(Bitmap.CompressFormat.JPEG, 92, it) }.toByteArray()
}.getOrNull()

/** How a picture's orientation note asks for it to be turned and mirrored; nothing for none. */
private fun turnOf(picture: ByteArray): Matrix? {
    val orientation = runCatching {
        ExifInterface(ByteArrayInputStream(picture)).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
    }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)
    val turn = Matrix()
    when (orientation) {
        ExifInterface.ORIENTATION_ROTATE_90 -> turn.postRotate(90f)
        ExifInterface.ORIENTATION_ROTATE_180 -> turn.postRotate(180f)
        ExifInterface.ORIENTATION_ROTATE_270 -> turn.postRotate(270f)
        ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> turn.postScale(-1f, 1f)
        ExifInterface.ORIENTATION_FLIP_VERTICAL -> turn.postScale(1f, -1f)
        ExifInterface.ORIENTATION_TRANSPOSE -> turn.apply { postRotate(90f); postScale(-1f, 1f) }
        ExifInterface.ORIENTATION_TRANSVERSE -> turn.apply { postRotate(270f); postScale(-1f, 1f) }
        else -> return null
    }
    return turn
}

/**
 * A JPEG turned and mirrored as its orientation note asks, and saved again without the
 * note; nothing for one that needs no turning (or cannot be read).
 */
private fun upright(jpeg: ByteArray): ByteArray? {
    val turn = turnOf(jpeg) ?: return null
    val read = BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size) ?: return null
    val turned = Bitmap.createBitmap(read, 0, 0, read.width, read.height, turn, true)
    return ByteArrayOutputStream().also { turned.compress(Bitmap.CompressFormat.JPEG, 92, it) }.toByteArray()
}

/**
 * Where a photo or a video taken from the app is written by the camera app: a file of the
 * app's own among its passing files, handed over through its FileProvider.
 */
fun cameraFile(context: Context, video: Boolean): Uri {
    val folder = File(context.cacheDir, "camera").apply { mkdirs() }
    // Those of earlier times have been sent, or were not wanted.
    folder.listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > 24 * 60 * 60 * 1000L }?.forEach { it.delete() }
    val file = File(folder, if (video) "video-${System.currentTimeMillis()}.mp4" else "photo-${System.currentTimeMillis()}.jpg")
    return FileProvider.getUriForFile(context, "${context.packageName}.files", file)
}

/** What Android's own reader finds of a video: its shape as it is shown, its length, and its first picture. */
private class VideoFacts(val width: Int?, val height: Int?, val duration: Long?, val still: Bitmap?)

private fun videoFacts(context: Context, uri: Uri): VideoFacts? {
    val reader = MediaMetadataRetriever()
    return try {
        reader.setDataSource(context, uri)
        val turned = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
        var width = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull()
        var height = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull()
        // A phone films lying down and says how to turn it: what is shown is turned.
        if (turned % 180 != 0) width = height.also { height = width }
        val duration = reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
        var still = reader.getFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
        // A picture that came out the other way round from how the video is shown is turned too.
        if (still != null && width != null && height != null && turned % 360 != 0 &&
            (still.width >= still.height) != (width >= height)
        ) {
            still = Bitmap.createBitmap(still, 0, 0, still.width, still.height, Matrix().apply { postRotate(turned.toFloat()) }, true)
        }
        VideoFacts(width, height, duration, still)
    } catch (_: RuntimeException) {
        // Not a video Android can read: it goes as it is.
        null
    } finally {
        reader.release()
    }
}

/** A picture brought down to at most `side` pixels on its longer side, as JPEG (or PNG), with its size. */
private fun shrunk(picture: Bitmap, side: Int, quality: Int = 82, png: Boolean = false): Triple<ByteArray, Int, Int> {
    val scale = side.toFloat() / maxOf(picture.width, picture.height)
    val small = if (scale < 1f) {
        Bitmap.createScaledBitmap(
            picture,
            (picture.width * scale).roundToInt().coerceAtLeast(1),
            (picture.height * scale).roundToInt().coerceAtLeast(1),
            true,
        )
    } else {
        picture
    }
    val out = ByteArrayOutputStream()
    small.compress(if (png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, quality, out)
    return Triple(out.toByteArray(), small.width, small.height)
}

/** Reads a picture the user picked for themselves, brought down to a size that suits one. */
@Throws(IOException::class)
suspend fun readOwnPicture(context: Context, uri: Uri): Pair<String, ByteArray> = withContext(Dispatchers.IO) {
    val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        ?: throw IOException("nothing to read at $uri")
    val (jpeg, _, _) = smaller(bytes, AVATAR_SIDE) ?: throw IOException("not a picture")
    "image/jpeg" to jpeg
}

/** `picture` as a JPEG whose longer side is `side` pixels at most, with its width and height. */
private fun smaller(picture: ByteArray, side: Int): Triple<ByteArray, Int, Int>? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(picture, 0, picture.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    // Read at a power of two below its size first: a photo need not be held in full.
    val roughly = BitmapFactory.Options().apply {
        inSampleSize = Integer.highestOneBit(maxOf(1, maxOf(bounds.outWidth, bounds.outHeight) / side))
    }
    val read = BitmapFactory.decodeByteArray(picture, 0, picture.size, roughly) ?: return null
    val scale = side.toFloat() / maxOf(read.width, read.height)
    val small = if (scale < 1f) {
        Bitmap.createScaledBitmap(
            read,
            (read.width * scale).roundToInt().coerceAtLeast(1),
            (read.height * scale).roundToInt().coerceAtLeast(1),
            true,
        )
    } else {
        read
    }
    val out = ByteArrayOutputStream()
    small.compress(Bitmap.CompressFormat.JPEG, 82, out)
    return Triple(out.toByteArray(), small.width, small.height)
}

/**
 * Keeping the file of a message: the result is called with the message's file, asks the
 * user where to keep it, fetches it (and decrypts it) and writes it there. `onProblem`
 * hears what went wrong, if anything did.
 */
@Composable
fun rememberSaver(client: Client, onProblem: (String) -> Unit): (EventBody.Media) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var keeping by remember { mutableStateOf<EventBody.Media?>(null) }
    val asking = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { where ->
        val file = keeping
        keeping = null
        if (where != null && file != null) {
            scope.launch {
                try {
                    val bytes = client.media(file.source)
                    withContext(Dispatchers.IO) {
                        context.contentResolver.openOutputStream(where)?.use { it.write(bytes) }
                            ?: throw IOException("nothing to write to at $where")
                    }
                } catch (e: ClientException) {
                    onProblem(e.message ?: t("The file could not be fetched."))
                } catch (_: IOException) {
                    onProblem(t("The file could not be saved there."))
                }
            }
        }
    }
    return { file ->
        keeping = file
        asking.launch(file.filename)
    }
}

/**
 * Sharing the file of a message with another app: the result is called with the message's
 * file, fetches it (and decrypts it), keeps it among the app's passing files under its
 * name, and offers it through Android's share sheet. With [open], it is a picture or video
 * that the app chosen shows. `onProblem` hears what went wrong, if anything did.
 *
 * [current] says whether it is still wanted once it is here; [finished] is called when it was
 * offered, or was not.
 */
@Composable
fun rememberSharer(
    client: Client,
    open: Boolean = false,
    current: () -> Boolean = { true },
    finished: () -> Unit = {},
    onProblem: (String) -> Unit,
): (EventBody.Media) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return { file ->
        scope.launch {
            try {
                val bytes = client.media(file.source)
                val kept = withContext(Dispatchers.IO) {
                    // A folder of its own for each: another app is let in to one file by its
                    // address, and a later one of the same name, of another account even,
                    // would be read by who was let in to the first.
                    val shared = File(context.cacheDir, "shared/${UUID.randomUUID()}").apply { mkdirs() }
                    // (Its own name, without what would make it a path.)
                    val name = file.filename.replace('/', '_').replace('\\', '_').replace('\u0000', '_').trim().trim('.').ifEmpty { "file" }
                    File(shared, name).apply { writeBytes(bytes) }
                }
                // Not once the app was locked meanwhile, or the account is no longer the one here.
                val account = (context.applicationContext as SmaltinoApplication).account
                if (!current() || AppLock.locked.value || (account.stage.value as? Stage.SignedIn)?.client !== client) return@launch
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", kept)
                val send = if (open) {
                    // (What its sender says it is, only as far as the app shows it as that.)
                    val kind = if (file.media == MediaKind.IMAGE) "image/" else "video/"
                    Intent(Intent.ACTION_VIEW).setDataAndType(uri, file.mime?.lowercase()?.takeIf { it.startsWith(kind) } ?: "$kind*")
                } else {
                    Intent(Intent.ACTION_SEND).setType(file.mime ?: "application/octet-stream").putExtra(Intent.EXTRA_STREAM, uri)
                }
                send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                send.clipData = ClipData.newRawUri(file.filename, uri)
                context.startActivity(Intent.createChooser(send, null))
            } catch (e: ClientException) {
                onProblem(e.message ?: t("The file could not be fetched."))
            } catch (_: IOException) {
                onProblem(t("The file could not be shared."))
            } catch (_: ActivityNotFoundException) {
                onProblem(t("The file could not be shared."))
            } finally {
                finished()
            }
        }
    }
}

/** How long a file decrypted for another app ([rememberSharer]) is kept: long enough to have been read there. */
private const val SHARED_KEPT = 60 * 60 * 1000L

/**
 * Takes away the files decrypted for other apps ([rememberSharer]) longer ago than
 * [SHARED_KEPT]: called each time the app comes to the front. They stayed for good, a
 * message's file readable to whoever reads the app's files, long after it was shared.
 * (Android tells the app nothing of when the other app is done with one.)
 */
fun clearSharedOnward(context: Context) {
    val now = System.currentTimeMillis()
    for (file in File(context.cacheDir, "shared").listFiles().orEmpty()) {
        if (now - file.lastModified() > SHARED_KEPT) file.deleteRecursively()
    }
}

/** How far a picture must be swiped before letting go of it closes it. */
private val SWIPED_AWAY = 96.dp

/** A swipe this fast (per second) closes the picture however short it was. */
private val FLUNG_AWAY = 900.dp

/** Fingers that leave a picture below this size meant the size that fits. */
private const val NEARLY_FITS = 1.12f

/** How large a double tap makes a picture that was at the size that fits. */
private const val TAPPED_LARGE = 2.5f

/**
 * An entry in the open room's viewer, called [title], of the message [eventId] once the server
 * has it. The same file can occur in more than one message. [caption] is what was said under it.
 */
class Viewed(
    val id: String,
    val eventId: String?,
    val media: EventBody.Media,
    val title: String,
    val sender: String,
    val sent: Long,
    val caption: String? = null,
)

/**
 * The pictures and videos already in the conversation or files list, oldest first.
 * Only the selected one is opened. Follow its message as the list changes, and close
 * the viewer if it goes away (for example, when the message is removed).
 *
 * [here] is the conversation the one in sight is found in, where it is open ([inspect] asks
 * for that): from the bar's menu it is shown there ([onShow]) and forwarded ([onForward],
 * with its message and what the file goes by).
 */
@Composable
internal fun MediaViewer(
    client: Client,
    roomId: String,
    entries: List<Viewed>,
    opened: String,
    backTo: String,
    share: (EventBody.Media) -> Unit,
    save: (EventBody.Media) -> Unit,
    here: OpenTimeline?,
    inspect: (String) -> Unit = {},
    onShow: (String) -> Unit,
    onForward: (TimelineItem.Event, String, List<RoomSummary>, String) -> Unit,
    onProblem: (String) -> Unit,
    /** What the page under it says for a moment, said over this too: that a file could not be kept or shared. */
    told: MutableState<Told?>,
    onClose: () -> Unit,
) {
    var selected by remember(client, opened) { mutableStateOf(opened) }
    val index = entries.indexOfFirst { it.id == selected }
    val viewed = entries.getOrNull(index)
    if (viewed == null) {
        LaunchedEffect(Unit) { onClose() }
        return
    }
    fun step(by: Int): (() -> Unit)? {
        val to = entries.getOrNull(index + by) ?: return null
        return { if (selected == viewed.id) selected = to.id }
    }
    val pages = if (entries.size > 1) Pages(step(-1), step(1)) else null
    val media = viewed.media
    val name = viewed.title
    val context = LocalContext.current
    // Moved on with the buttons or a swipe: who hears the screen is told what is shown now.
    var stepped by remember(client, opened) { mutableStateOf(false) }
    LaunchedEffect(viewed.id) { if (viewed.id != opened) stepped = true }
    // One window for all of them, so that moving on is not closing one and opening another,
    // and TalkBack stays on the button that moved; each file gets its own zoom, rotation,
    // details, download and player.
    ViewerWindow(onClose, told) { arriving, close ->
        key(viewed.id, media.source) {
            // (Not for one that has not gone out yet: there is no message to do it to.)
            val actions: (@Composable (List<ViewerWay>) -> Unit)? = if (viewed.eventId == null) null else {
                { behind ->
                    ViewerActions(client, roomId, viewed, here, inspect, { selected == viewed.id }, onShow, onForward, onProblem, onClose, behind) {
                        rememberRooms(client)
                    }
                }
            }
            if (media.media == MediaKind.VIDEO) {
                VideoViewer(client, viewed, backTo, pages, arriving, onShare = { share(media) }, onSave = { save(media) }, actions = actions, onBack = close)
            } else {
                PictureViewer(
                    client,
                    media.source,
                    media.thumbnail,
                    name,
                    onSave = { save(media) },
                    here = arriving,
                    onBack = close,
                    onGone = onClose,
                    mime = media.mime,
                    backTo = backTo,
                    from = viewed,
                    onShare = { share(media) },
                    details = { whole -> detailsOf(context, viewed, whole?.let { it.width to it.height }) },
                    pages = pages,
                    actions = actions,
                )
            }
        }
        if (pages != null) PageButtons(pages, if (stepped) name else null, Modifier.align(Alignment.TopCenter))
    }
}

/**
 * The window a picture or video is looked at in, over the conversation: it comes in a moment
 * and goes in one ([here], from 0 to 1 and back), a little smaller on its way, not at once.
 * What is in it is given the way to close it so ([close]); Android's own back does the same.
 */
@Composable
private fun ViewerWindow(
    onClose: () -> Unit,
    told: MutableState<Told?>? = null,
    content: @Composable BoxScope.(here: Animatable<Float, AnimationVector1D>, close: () -> Unit) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val here = remember { Animatable(0f) }
    LaunchedEffect(Unit) { here.animateTo(1f, tween(160)) }
    val closing by rememberUpdatedState(onClose)
    val close: () -> Unit = remember(scope) {
        {
            scope.launch {
                here.animateTo(0f, tween(140))
                closing()
            }
        }
    }
    Dialog(onDismissRequest = close, properties = WholeScreen) {
        // (Black under the system's bars too, so their icons are light.)
        CompositionLocalProvider(LocalContentColor provides Color.White) { BarsOfWindow() }
        Box(Modifier.fillMaxSize()) {
            content(here, close)
            if (told != null) Toast(told, Modifier.align(Alignment.BottomCenter).clearOfBars(WindowInsetsSides.Bottom))
        }
    }
}

/** Clear of the system's bars (and a camera in the screen) at the [side] it lies at, and left and right. */
@Composable
private fun Modifier.clearOfBars(side: WindowInsetsSides) = windowInsetsPadding(WindowInsets.safeDrawing.only(side + WindowInsetsSides.Horizontal))

/** The very file [seen] among those [item] still holds: another put in its place is not the one looked at. */
private fun fileIn(item: TimelineItem.Event, seen: EventBody.Media): OneFile? = filesOf(item).firstOrNull {
    it.body.source == seen.source && it.body.media == seen.media && it.body.filename == seen.filename && it.body.mime == seen.mime
}

/**
 * What else can be done with the picture or video in sight, in a menu at the end of its bar:
 * forwarded (where it can be, to where one may send), found back in the conversation, and
 * opened with another app of the device. It is about this one alone: moved on to another,
 * its chooser and the fetching of its file are over.
 *
 * What is on screen can be an older list (the room's files), so the message itself is looked
 * at ([here], opened by [inspect] where it was not), as a way is offered and again as it is
 * taken: one that was deleted or changed meanwhile has none.
 *
 * Under them, what the bar itself has no room for ([behind]).
 */
@Composable
internal fun ViewerActions(
    client: Client,
    roomId: String,
    viewed: Viewed,
    here: OpenTimeline?,
    inspect: (String) -> Unit,
    selected: () -> Boolean,
    onShow: (String) -> Unit,
    onForward: (TimelineItem.Event, String, List<RoomSummary>, String) -> Unit,
    onProblem: (String) -> Unit,
    onClose: () -> Unit,
    behind: List<ViewerWay> = emptyList(),
    destinationPage: @Composable () -> Rooms,
) {
    val event = viewed.eventId ?: return
    var menu by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    var opening by remember { mutableStateOf(false) }
    Box {
        DrawnButton(Drawing.More, t("More"), onClick = {
            inspect(event)
            menu = true
        }, enabled = !opening, modifier = Modifier.testTag("viewer-more"))
        if (!menu && !choosing && !opening) return@Box

        val account = (LocalContext.current.applicationContext as SmaltinoApplication).account
        // (The room it is in can be past the first page of the rooms to send to: asked for by
        // its ID.)
        val source = rememberRooms(client, RoomListFilter.ALL, listOf(roomId)).list
        val sourceList = source.collectAsStateWithLifecycle().value
        val listed = destinationPage().list
        val list = listed.collectAsStateWithLifecycle().value
        fun current(): TimelineItem.Event? {
            if (!selected() || AppLock.locked.value || here?.timeline == null) return null
            if ((account.stage.value as? Stage.SignedIn)?.client !== client || account.accountState.value is AccountState.Locked) return null
            if (source.value?.rooms?.any { it.id == roomId && it.membership == Membership.JOINED } != true) return null
            // (Read from state, so that the menu follows what happens to the message.)
            return here.changes.items.value.firstOrNull {
                if (it !is TimelineItem.Event || it.eventId != event) return@firstOrNull false
                fileIn(it, viewed.media) != null
            } as? TimelineItem.Event
        }
        val item = current()
        val suspended = LocalSuspended.current
        val rooms = if (item != null && forwardable(item) && !suspended) destinations(list?.rooms.orEmpty(), roomId) else emptyList()
        val open = rememberSharer(client, open = true, current = { current() != null }, finished = { opening = false }) { words ->
            onClose()
            onProblem(words)
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, modifier = Modifier.testTag("viewer-menu")) {
            if (item == null) {
                val loading = sourceList == null || (here?.timeline == null && here?.problem == null)
                DropdownMenuItem(text = { Text(if (loading) t("Loading…") else t("That message cannot be shown.")) }, enabled = false, onClick = {})
            } else {
                if (rooms.isNotEmpty()) DropdownMenuItem(
                    text = { Text(t("Forward")) },
                    leadingIcon = { Icon(Drawing.Forward.image, null) },
                    modifier = Modifier.testTag("viewer-forward"),
                    onClick = {
                        menu = false
                        choosing = current()?.let(::forwardable) == true && !suspended
                    },
                )
                DropdownMenuItem(
                    text = { Text(t("Show in conversation")) },
                    leadingIcon = { Icon(Drawing.Chat.image, null) },
                    modifier = Modifier.testTag("viewer-show"),
                    onClick = {
                        if (current() != null) {
                            onClose()
                            onShow(event)
                        }
                    },
                )
                DropdownMenuItem(
                    text = { Text(t("Open with another app")) },
                    leadingIcon = { Icon(Drawing.Open.image, null) },
                    modifier = Modifier.testTag("viewer-open"),
                    onClick = {
                        menu = false
                        if (current() != null) {
                            opening = true
                            open(viewed.media)
                        }
                    },
                )
            }
            for (way in behind) {
                DropdownMenuItem(
                    text = { Text(way.words) },
                    leadingIcon = { Icon(way.drawing.image, null) },
                    onClick = {
                        menu = false
                        way.onClick()
                    },
                )
            }
        }
        if (choosing) {
            if (rooms.isEmpty()) {
                LaunchedEffect(Unit) { choosing = false }
            } else ChooseRooms(client, rooms, SendingWay.FORWARD, onChosen = { to, words ->
                val target = current()
                val file = target?.let { fileIn(it, viewed.media) }
                val available = destinations(listed.value?.rooms.orEmpty(), roomId)
                if (choosing && file != null && forwardable(target) && !suspended && account.accountState.value is AccountState.Usable &&
                    to.isNotEmpty() && to.all { room -> available.any { it.id == room.id } }
                ) {
                    choosing = false
                    onForward(target, file.id, to, words)
                    onClose()
                }
            }, onDismiss = { choosing = false })
        }
    }
}

private class Pages(val previous: (() -> Unit)?, val next: (() -> Unit)?) {
    fun swipe(x: Float) = if (x < 0f) next else previous
}

/**
 * The ways to the file before and after, for who does not swipe, as TalkBack's users: both
 * there, one at an end disabled (not gone, so that TalkBack stays on it), under the bar and
 * clear of the picture's middle and the video's controls. [said], once the viewer has moved
 * on, is what it shows now, said to who hears the screen.
 */
@Composable
private fun PageButtons(pages: Pages, said: String?, modifier: Modifier) {
    CompositionLocalProvider(LocalContentColor provides Color.White) {
        Row(
            modifier.fillMaxWidth().clearOfBars(WindowInsetsSides.Top).padding(start = Space.s, end = Space.s, top = Space.xxxl + Space.m),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val button = Modifier.background(Color.Black.copy(alpha = 0.6f), RoundedCornerShape(Radius.full))
            DrawnButton(Drawing.Back, t("Previous picture or video"), { pages.previous?.invoke() }, button, enabled = pages.previous != null)
            Box(
                Modifier.weight(1f).semantics {
                    liveRegion = LiveRegionMode.Polite
                    if (said != null) contentDescription = said
                },
            )
            DrawnButton(Drawing.Onward, t("Next picture or video"), { pages.next?.invoke() }, button, enabled = pages.next != null)
        }
    }
}

/** A video or a picture still loading. Leave taps to the native player's controls. */
@Composable
private fun Modifier.swipeMedia(pages: Pages?): Modifier {
    if (pages == null) return this
    val latest by rememberUpdatedState(pages)
    return pointerInput(Unit) {
        awaitEachGesture {
            val first = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            val speed = VelocityTracker()
            speed.addPosition(first.uptimeMillis, first.position)
            while (true) {
                val point = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: break
                val delta = point.position - first.position
                speed.addPosition(point.uptimeMillis, point.position)
                val sideways = abs(delta.x) > maxOf(abs(delta.y), viewConfiguration.touchSlop)
                if (sideways) point.consume()
                if (!point.pressed) {
                    val velocity = speed.calculateVelocity().x
                    if (sideways && (abs(delta.x) > SWIPED_AWAY.toPx() ||
                            (abs(velocity) > FLUNG_AWAY.toPx() && delta.x * velocity > 0f))) {
                        latest.swipe(delta.x)?.invoke()
                    }
                    break
                }
            }
        }
    }
}

/** Someone's or a room's own picture by itself, whole: `url` is its `mxc://` address. */
@Composable
fun OwnPictureViewer(client: Client, url: String, name: String, onClose: () -> Unit) =
    ViewerWindow(onClose) { here, close ->
        PictureViewer(
            client,
            JSONObject().put("url", url).toString(),
            null,
            name,
            null,
            here = here,
            onBack = close,
            onGone = onClose,
            standIn = Pictures.avatarAtHand(url),
            backTo = name,
        )
    }

/**
 * A picture by itself, as large as the screen: two fingers make it larger and move it,
 * with what is between them staying there, and a double tap makes it larger where it was
 * tapped, or brings back the size that fits. At that size, one finger carries it along in
 * any direction while what is behind shows through; let go far enough or fast enough and
 * it flies off that way and is closed. With other files to look at, a horizontal swipe
 * goes to the adjacent one instead. `source` is what the core gave for
 * the picture; without `onSave` it cannot be kept from here, without `onShare` not shared,
 * and without `details` (given the whole picture, once it is there) it has none to show.
 * One that was sent has who sent it and when in the bar, and what was said under it at the foot
 * ([from]).
 * Back, in the bar over it or Android's own, leads to `backTo` ([onBack], in its own time);
 * flown off, it is gone at once ([onGone]). Shown in a [ViewerWindow], which brings it in and
 * takes it away ([here]).
 */
@Composable
private fun PictureViewer(
    client: Client,
    source: String,
    thumbnail: String?,
    name: String,
    onSave: (() -> Unit)?,
    here: Animatable<Float, AnimationVector1D>,
    onBack: () -> Unit,
    onGone: () -> Unit,
    standIn: ImageBitmap? = null,
    mime: String? = null,
    backTo: String? = null,
    from: Viewed? = null,
    onShare: (() -> Unit)? = null,
    details: ((ImageBitmap?) -> List<Pair<String, String>>)? = null,
    pages: Pages? = null,
    actions: (@Composable (List<ViewerWay>) -> Unit)? = null,
) {
    val latestPages by rememberUpdatedState(pages)
    // Slow to come or not to be had, the whole picture can be tried again from here (as on
    // the web, and as in the conversation).
    // (An SVG drawing as large as a picture is sent: [Svg].)
    val loading = rememberPicture(client, source, mime, whole = true)
    val whole = (loading.load as? PictureLoad.Ready)?.picture
    val delayed = loading.load is PictureLoad.Slow || loading.load is PictureLoad.Failed
    val moving by produceState<Drawable?>(null, client, source, loading.tries) {
        value = Pictures.moving(client, source, mime, fresh = loading.tries > 0)
    }
    var detailing by remember { mutableStateOf(false) }
    // A small version stands in until the whole picture is there, and if it never comes.
    val small = thumbnail?.let(Pictures::mediaAtHand) ?: Pictures.mediaAtHand(source, mime).takeIf { Svg.isSvg(mime) } ?: standIn
    val scope = rememberCoroutineScope()
    var scale by remember { mutableFloatStateOf(1f) }
    var moved by remember { mutableStateOf(Offset.Zero) }
    // How far one finger has carried the picture from its place, and whether it is flying off.
    var swiped by remember { mutableStateOf(Offset.Zero) }
    var leaving by remember { mutableStateOf(false) }
    var reach by remember { mutableFloatStateOf(1f) }
    // Turned a quarter at a time from the bar, clockwise, as the web's viewer does: only as it
    // is shown here, for as long as it is (the picture itself stays as it was sent). It turns
    // in sight, as what moves within a screen does, and is as large as fits either way up.
    var turns by remember { mutableIntStateOf(0) }
    val turned by animateFloatAsState(turns * 90f, tween(Motion.medium, easing = Motion.standard), label = "turn")
    var area by remember { mutableStateOf(IntSize.Zero) }
    // Show the conversation behind a picture dragged away, but not between files.
    val paging = pages != null && abs(swiped.x) > abs(swiped.y)
    val fade = if (paging) here.value else (1f - (swiped.getDistance() / reach).coerceIn(0f, 1f)) * here.value
    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = fade))
            .semantics { paneTitle = t("Picture") },
    ) {
        val shown = whole ?: small
        val playing = moving
        if (shown != null || playing != null) {
            val handled = Modifier
                    .fillMaxSize()
                    .pointerInput(Unit) {
                        reach = maxOf(size.width, size.height) * 0.6f
                        val middle = Offset(size.width / 2f, size.height / 2f)
                        // When and where the last single tap was, to know a double one.
                        var tappedAt = 0L
                        var tappedWhere = Offset.Zero
                        awaitEachGesture {
                            val first = awaitFirstDown(requireUnconsumed = false)
                            if (leaving) return@awaitEachGesture
                            val speed = VelocityTracker()
                            var two = false
                            var travelled = 0f
                            var last = first.uptimeMillis
                            do {
                                val event = awaitPointerEvent()
                                val down = event.changes.count { it.pressed }
                                val pan = event.calculatePan()
                                travelled += pan.getDistance()
                                event.changes.firstOrNull()?.let { last = it.uptimeMillis }
                                if (down > 1) two = true
                                if (two || scale > 1f) {
                                    swiped = Offset.Zero
                                    val was = scale
                                    scale = (scale * event.calculateZoom()).coerceIn(1f, 8f)
                                    // What is between the fingers stays between them.
                                    val at = if (down > 1) event.calculateCentroid(useCurrent = false) - middle else Offset.Zero
                                    moved = if (scale == 1f) Offset.Zero else at - (at - moved) * (scale / was) + pan
                                } else {
                                    swiped += pan
                                    event.changes.firstOrNull()?.let { speed.addPosition(it.uptimeMillis, it.position) }
                                }
                                event.changes.forEach { it.consume() }
                            } while (down > 0)
                            // Nearly the size that fits is taken for it: left a hair
                            // larger, the picture would look as before but only move
                            // about, not swipe away.
                            if (scale > 1f && scale < NEARLY_FITS) {
                                scale = 1f
                                moved = Offset.Zero
                            }
                            if (!two && travelled < viewConfiguration.touchSlop && last - first.uptimeMillis < 300) {
                                // A tap: the second of two close together zooms.
                                val double = first.uptimeMillis - tappedAt < viewConfiguration.doubleTapTimeoutMillis &&
                                    (first.position - tappedWhere).getDistance() < viewConfiguration.touchSlop * 4
                                tappedAt = if (double) 0L else last
                                tappedWhere = first.position
                                swiped = Offset.Zero
                                if (double) {
                                    val from = scale
                                    val to = if (from > 1f) 1f else TAPPED_LARGE
                                    val start = moved
                                    val at = first.position - middle
                                    val end = if (to == 1f) Offset.Zero else at - (at - start) * (to / from)
                                    scope.launch {
                                        animate(0f, 1f, animationSpec = tween(160)) { part, _ ->
                                            scale = from + (to - from) * part
                                            moved = start + (end - start) * part
                                        }
                                    }
                                }
                                return@awaitEachGesture
                            }
                            if (swiped == Offset.Zero) return@awaitEachGesture
                            val flung = speed.calculateVelocity().let { Offset(it.x, it.y) }
                            val far = swiped.getDistance() > SWIPED_AWAY.toPx()
                            // A fling counts when it goes the way the picture was carried.
                            val fast = flung.getDistance() > FLUNG_AWAY.toPx() &&
                                flung.x * swiped.x + flung.y * swiped.y > 0f
                            val from = swiped
                            val neighbours = latestPages
                            val sideways = neighbours != null && abs(from.x) > abs(from.y)
                            val step = if (sideways) neighbours?.swipe(from.x) else null
                            if ((far || fast) && step != null) {
                                step()
                            } else if (!sideways && (far || fast)) {
                                leaving = true
                                val off = from / from.getDistance() * (size.width + size.height).toFloat()
                                scope.launch {
                                    animate(Offset.VectorConverter, from, off, animationSpec = tween(180)) { at, _ -> swiped = at }
                                    onGone()
                                }
                            } else {
                                scope.launch {
                                    animate(Offset.VectorConverter, from, Offset.Zero) { at, _ -> swiped = at }
                                }
                            }
                        }
                    }
            // The picture itself as large as fits, in its own shape, in the middle; turned,
            // as large as fits on its side, and between the two as it turns.
            val (wide, high) = playing?.let { it.intrinsicWidth to it.intrinsicHeight } ?: (shown!!.width to shown.height)
            val sideways = sidewaysFit(area, wide, high)
            val drawn = Modifier
                    .fitted(wide, high)
                    .graphicsLayer {
                        val side = abs(sin(Math.toRadians(turned.toDouble()))).toFloat()
                        val fit = 1f + (sideways - 1f) * side
                        scaleX = scale * fit * (0.92f + 0.08f * here.value)
                        scaleY = scale * fit * (0.92f + 0.08f * here.value)
                        rotationZ = turned
                        alpha = here.value
                        translationX = moved.x + swiped.x
                        translationY = moved.y + swiped.y
                    }
            Box(handled.onSizeChanged { area = it }, contentAlignment = Alignment.Center) {
                // A GIF plays here as it does in the conversation.
                if (playing != null) {
                    Moving(playing, t("{name}, full size", "name" to name), drawn)
                } else if (shown != null) {
                    Image(shown, contentDescription = t("{name}, full size", "name" to name), contentScale = ContentScale.Fit, modifier = drawn)
                }
            }
        } else {
            Box(Modifier.fillMaxSize().swipeMedia(pages), contentAlignment = Alignment.Center) {
                if (!delayed) Text(t("Loading picture…"), color = Color.White)
            }
        }
        // Slow or not to be had: said at the foot, over what stands in, with a way to try again;
        // and under that what was said under it.
        Column(Modifier.align(Alignment.BottomCenter), horizontalAlignment = Alignment.CenterHorizontally) {
            if (delayed) {
                PictureRetry(
                    slow = loading.load is PictureLoad.Slow,
                    onRetry = loading.retry,
                    onOpenOriginal = null,
                    modifier = Modifier
                        .then(if (from?.caption == null) Modifier.clearOfBars(WindowInsetsSides.Bottom) else Modifier)
                        .padding(start = Space.l, end = Space.l, bottom = Space.l)
                        .clip(RoundedCornerShape(Radius.s))
                        .background(MaterialTheme.colorScheme.surfaceContainer)
                        .padding(vertical = Space.s),
                    ink = MaterialTheme.colorScheme.onSurface,
                )
            }
            from?.caption?.let {
                ViewerCaption(it, Modifier.graphicsLayer { alpha = fade }.background(Color.Black.copy(alpha = 0.5f)).clearOfBars(WindowInsetsSides.Bottom))
            }
        }
        ViewerBar(
            backTo,
            from,
            onBack = onBack,
            onTurn = { turns += it },
            onShare = onShare,
            onDetails = details?.let { { detailing = true } },
            onSave = onSave,
            actions = actions,
            modifier = Modifier.align(Alignment.TopCenter).graphicsLayer { alpha = fade },
        )
        if (detailing && details != null) MediaDetails(details(whole), onDismiss = { detailing = false })
    }
}

/**
 * As large as fits in the room it is given, in the shape of a picture [wide] by [high], so
 * that what is drawn of it is all of it (and a screen reader's bounds are the picture's); all
 * of the room where its shape is not known.
 */
private fun Modifier.fitted(wide: Int, high: Int) = layout { measurable, constraints ->
    val (w, h) = if (wide > 0 && high > 0 && constraints.hasBoundedWidth && constraints.hasBoundedHeight) {
        val by = minOf(constraints.maxWidth / wide.toFloat(), constraints.maxHeight / high.toFloat())
        (wide * by).roundToInt().coerceAtLeast(1) to (high * by).roundToInt().coerceAtLeast(1)
    } else {
        constraints.maxWidth to constraints.maxHeight
    }
    val placeable = measurable.measure(Constraints.fixed(w, h))
    layout(w, h) { placeable.place(0, 0) }
}

/**
 * How many times its size as it fits upright a picture [wide] by [high] is shown on its side,
 * to be as large as fits in [area] that way (as the web's viewer has it, `.sideways`).
 */
private fun sidewaysFit(area: IntSize, wide: Int, high: Int): Float {
    if (wide <= 0 || high <= 0 || area.width <= 0 || area.height <= 0) return 1f
    val upright = minOf(area.width / wide.toFloat(), area.height / high.toFloat())
    val onItsSide = minOf(area.width / high.toFloat(), area.height / wide.toFloat())
    return onItsSide / upright
}

/**
 * A video by itself: fetched whole (and decrypted) by the core, kept among the app's
 * passing files while it is looked at, and played by Android's own player with its own
 * controls. Shown in a [ViewerWindow], which brings it in and takes it away ([here]).
 */
@Composable
private fun VideoViewer(
    client: Client,
    viewed: Viewed,
    backTo: String,
    pages: Pages?,
    here: Animatable<Float, AnimationVector1D>,
    onShare: () -> Unit,
    onSave: () -> Unit,
    actions: (@Composable (List<ViewerWay>) -> Unit)?,
    onBack: () -> Unit,
) {
    val video = viewed.media
    val context = LocalContext.current
    var detailing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var playing by remember { mutableStateOf(false) }
    val file by produceState<File?>(null, client, video.source) {
        // A slow write from the last video must never replace the one now playing.
        val local = File(context.cacheDir, "watching-" + java.util.UUID.randomUUID())
        try {
            val bytes = client.media(video.source)
            withContext(Dispatchers.IO) { local.writeBytes(bytes) }
            value = local
            awaitCancellation()
        } catch (e: ClientException) {
            problem = e.message ?: t("That video could not be fetched.")
        } catch (_: IOException) {
            problem = t("That video could not be kept to play it.")
        } finally {
            local.delete()
        }
    }
    // How its picture and sound are coded, once it is here.
    val inside by produceState(emptyList<Pair<String, String>>(), file) {
        file?.let { value = withContext(Dispatchers.IO) { tracksOf(it) } }
    }
    val name = viewed.title
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = here.value }.background(Color.Black).semantics { paneTitle = t("Video") }) {
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Box(Modifier.weight(1f).fillMaxWidth().testTag("video-stage").swipeMedia(pages)) {
            val ready = file
            when {
                problem != null -> Text(problem.orEmpty(), color = Color.White, modifier = Modifier.align(Alignment.Center))
                ready == null -> Text(t("Loading…"), color = Color.White, modifier = Modifier.align(Alignment.Center))
                else -> AndroidView(
                    factory = { made ->
                        VideoView(made).apply {
                            // Named for who has the screen read to them.
                            contentDescription = t("Video: {name}", "name" to video.filename)
                            setMediaController(MediaController(made).also { it.setAnchorView(this) })
                            setOnPreparedListener {
                                playing = true
                                start()
                            }
                            setOnErrorListener { _, _, _ ->
                                problem = t("This device cannot play that video. It can still be saved.")
                                true
                            }
                            setVideoPath(ready.path)
                        }
                    },
                    onRelease = { player ->
                        player.setMediaController(null)
                        player.stopPlayback()
                    },
                    // (The player fits the video in what it is given. Left as small as a small
                    // video is, its controls, as wide as it, had no room for their slider.)
                    modifier = Modifier
                        .align(Alignment.Center)
                        .fillMaxSize()
                        .semantics { contentDescription = if (playing) t("{name}, playing", "name" to name) else t("{name}, loading", "name" to name) },
                )
            }
        }
        viewed.caption?.let { ViewerCaption(it) }
        }
        ViewerBar(
            backTo,
            viewed,
            onBack = onBack,
            onShare = onShare,
            onDetails = { detailing = true },
            onSave = onSave,
            actions = actions,
            modifier = Modifier.align(Alignment.TopCenter),
        )
        if (detailing) MediaDetails(detailsOf(context, viewed, null) + inside, onDismiss = { detailing = false })
    }
}

/** What was said under a picture or a video, at the foot of the viewer: a long one is scrolled. */
@Composable
private fun ViewerCaption(caption: String, modifier: Modifier = Modifier) {
    val highest = with(LocalDensity.current) { (LocalWindowInfo.current.containerSize.height / 4).toDp() }
    Box(modifier.fillMaxWidth().heightIn(max = highest).verticalScroll(rememberScrollState()), contentAlignment = Alignment.Center) {
        Text(
            caption,
            color = Color.White,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.widthIn(max = 640.dp).padding(horizontal = Space.l, vertical = Space.m).testTag("viewer-caption"),
        )
    }
}

/**
 * The bar over a picture or a video by itself, as Element X has it:
 * on the left, back, named after where it leads ([backTo], the conversation), as Android's
 * own back is, and beside it who sent it and when ([from]; of a picture that nobody sent, where
 * back leads); on the right, what can be done with it, where it can: turn it a quarter left
 * or right ([onTurn], given -1 or 1: a picture), share it, look at its details, keep it, and
 * what else there is behind the menu at its end ([actions]). Where all of them would leave the
 * way back too little room ([BACK_ROOM]: a narrow screen, a window beside another), that menu
 * takes some of them: turning first, then the details, keeping and sharing it.
 */
@Composable
private fun ViewerBar(
    backTo: String?,
    from: Viewed?,
    onBack: () -> Unit,
    onTurn: ((Int) -> Unit)? = null,
    onShare: (() -> Unit)?,
    onDetails: (() -> Unit)?,
    onSave: (() -> Unit)?,
    actions: (@Composable (List<ViewerWay>) -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val turning = onTurn?.let { turn ->
        listOf(
            ViewerWay(Drawing.TurnLeft, t("Turn left")) { turn(-1) },
            ViewerWay(Drawing.TurnRight, t("Turn right")) { turn(1) },
        )
    }.orEmpty()
    val sharing = listOfNotNull(onShare?.let { ViewerWay(Drawing.Share, t("Share"), it) })
    val details = listOfNotNull(onDetails?.let { ViewerWay(Drawing.Info, t("Details"), it) })
    val saving = listOfNotNull(onSave?.let { ViewerWay(Drawing.Download, t("Download"), it) })
    CompositionLocalProvider(LocalContentColor provides Color.White) {
      BoxWithConstraints(
        modifier
            .fillMaxWidth()
            .background(Color.Black.copy(alpha = 0.5f))
            // (A touch on the bar is not one on the picture under it: one beside the way
            // back is the way back's.)
            .keepsTouches()
            .clearOfBars(WindowInsetsSides.Top)
            .padding(horizontal = Space.xs, vertical = Space.xs),
      ) {
        val inBar = (turning + sharing + details + saving).toMutableList()
        val behind = mutableListOf<ViewerWay>()
        if (actions != null) {
            for (some in listOf(turning, details, saving, sharing)) {
                if (maxWidth - BAR_BUTTON * (inBar.size + 1) >= BACK_ROOM) break
                inBar -= some
                behind += some
            }
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            val back = if (backTo != null) t("Back to {room}", "room" to backTo) else t("Back")
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Row(
                    Modifier
                        .clip(RoundedCornerShape(Radius.full))
                        .clickable(onClick = onBack)
                        .clearAndSetSemantics {
                            contentDescription = back
                            role = Role.Button
                            onClick { onBack(); true }
                        }
                        .padding(start = Space.s, end = Space.m, top = Space.s, bottom = Space.s),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Space.m),
                ) {
                    Icon(Drawing.Back.image, contentDescription = null, modifier = Modifier.size(24.dp))
                    if (backTo != null && from == null) {
                        Text(
                            backTo,
                            style = MaterialTheme.typography.titleMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (from != null) {
                    Column(Modifier.semantics(mergeDescendants = true) {}.testTag("viewer-from")) {
                        Text(from.sender, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(readAt(LocalContext.current, from.sent), style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            for (way in inBar) DrawnButton(way.drawing, way.words, onClick = way.onClick)
            actions?.invoke(behind)
        }
      }
    }
}

/** One of the things to do in the viewer's bar: a button there, or a line in the menu at its end. */
internal class ViewerWay(val drawing: Drawing, val words: String, val onClick: () -> Unit)

/** What a button takes of the viewer's bar, and what its start needs at the least: the arrow back, and who sent it and when. */
private val BAR_BUTTON = 48.dp
private val BACK_ROOM = 176.dp

/** [MediaDetails] of a file in the list of a room's files, which was not looked at by itself. */
@Composable
internal fun FileDetails(viewed: Viewed, onDismiss: () -> Unit) = MediaDetails(detailsOf(LocalContext.current, viewed, null), onDismiss)

/**
 * The details of a picture or a video, coming up from below as what can be done with a
 * message does: one under the other, what each is above it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MediaDetails(details: List<Pair<String, String>>, onDismiss: () -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.semantics { paneTitle = t("Details") }.padding(start = Space.xl, end = Space.xl, bottom = Space.xl)
                .verticalScroll(rememberScrollState()),
        ) {
            Text(t("Details"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(bottom = Space.s))
            for ((what, value) in details) {
                Column(Modifier.padding(vertical = Space.s).semantics(mergeDescendants = true) {}.testTag("detail")) {
                    Text(what, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(value, style = MaterialTheme.typography.bodyLarge)
                }
            }
        }
    }
}

/**
 * What is known of a message's picture or video, for its details as Element X shows them:
 * who sent it and when, its name, its kind, its size, its width and
 * height (as its sender gave them, else as [measured]) and how long it plays.
 */
private fun detailsOf(context: Context, viewed: Viewed, measured: Pair<Int, Int>?): List<Pair<String, String>> {
    val media = viewed.media
    // (Not a drawing's: what is shown of it is drawn larger or smaller than it is, [Svg].)
    val read = measured.takeUnless { Svg.isSvg(media.mime) }
    val wide = media.width?.toInt() ?: read?.first
    val high = media.height?.toInt() ?: read?.second
    val sent = DateUtils.formatDateTime(
        context,
        viewed.sent,
        DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR or DateUtils.FORMAT_SHOW_TIME,
    )
    return listOfNotNull(
        t("Sent by") to viewed.sender,
        t("Sent") to sent,
        t("File name") to media.filename,
        media.mime?.let { t("Type") to it },
        media.size?.let { t("Size") to fileSize(it.toLong()) },
        if (wide != null && high != null && wide > 0 && high > 0) t("Resolution") to "$wide × $high" else null,
        media.duration?.toInt()?.takeIf { it > 0 }?.let { t("Length") to played(it) },
    )
}

/** The usual names of the codings Android names by their MIME type. */
private val CODINGS = mapOf(
    "video/avc" to "H.264",
    "video/hevc" to "H.265",
    "video/x-vnd.on2.vp8" to "VP8",
    "video/x-vnd.on2.vp9" to "VP9",
    "video/av01" to "AV1",
    "video/mp4v-es" to "MPEG-4",
    "video/3gpp" to "H.263",
    "video/mpeg2" to "MPEG-2",
    "audio/mp4a-latm" to "AAC",
    "audio/opus" to "Opus",
    "audio/vorbis" to "Vorbis",
    "audio/mpeg" to "MP3",
    "audio/3gpp" to "AMR",
    "audio/amr-wb" to "AMR-WB",
    "audio/flac" to "FLAC",
    "audio/raw" to "PCM",
    "audio/ac3" to "AC-3",
    "audio/eac3" to "E-AC-3",
)

/** A number Android keeps either as a whole number or as a fraction. */
private fun MediaFormat.number(key: String): Number? = when {
    !containsKey(key) -> null
    else -> runCatching<Number> { getInteger(key) }.getOrNull() ?: runCatching<Number> { getFloat(key) }.getOrNull()
}

/**
 * What a video file holds, track by track, as Android reads it: how its picture is coded,
 * and at how many frames a second; how its sound is, in how many channels, at what rate.
 * Nothing where Android cannot read the file.
 */
private fun tracksOf(file: File): List<Pair<String, String>> {
    val extractor = MediaExtractor()
    return try {
        extractor.setDataSource(file.path)
        (0 until extractor.trackCount).mapNotNull { track ->
            val format = extractor.getTrackFormat(track)
            val mime = format.getString(MediaFormat.KEY_MIME) ?: return@mapNotNull null
            val coding = CODINGS[mime]?.let { "$it ($mime)" } ?: mime
            when {
                mime.startsWith("video/") -> {
                    val frames = format.number(MediaFormat.KEY_FRAME_RATE)?.toInt()?.takeIf { it > 0 }
                    t("Video coding") to listOfNotNull(coding, frames?.let { t("{n} frames a second", "n" to it) }).joinToString(", ")
                }
                mime.startsWith("audio/") -> {
                    val channels = format.number(MediaFormat.KEY_CHANNEL_COUNT)?.toInt()?.takeIf { it > 0 }
                    val rate = format.number(MediaFormat.KEY_SAMPLE_RATE)?.toInt()?.takeIf { it > 0 }
                    val heard = when (channels) {
                        null -> null
                        1 -> t("mono")
                        2 -> t("stereo")
                        else -> t("{n} channels", "n" to channels)
                    }
                    t("Sound coding") to listOfNotNull(coding, heard, rate?.let { "%.1f kHz".format(it / 1000.0) }).joinToString(", ")
                }
                else -> null
            }
        }
    } catch (_: IOException) {
        emptyList()
    } catch (_: IllegalArgumentException) {
        emptyList()
    } finally {
        extractor.release()
    }
}
