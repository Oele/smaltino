package net.oele.smaltino.ui

import java.nio.ByteBuffer
import java.io.IOException
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.viewinterop.AndroidView
import android.widget.ImageView
import android.os.Build
import android.graphics.drawable.Drawable
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Animatable
import android.graphics.ImageDecoder
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.material3.LocalTextStyle
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.style.LineHeightStyle
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onVisibilityChanged
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.annotation.VisibleForTesting
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.TextButton
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.text.style.TextAlign
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.t
import org.json.JSONObject

/**
 * Pictures the core fetches (and decrypts), decoded once and kept while there is room.
 * Each is known by the address the server gave it, which never gets other contents.
 */
object Pictures {
    /** The side, in pixels, at which people's and rooms' pictures are asked for. */
    private const val AVATAR = 128

    // A quarter of what the app may use at most, in kilobytes.
    private val kept = object : LruCache<String, ImageBitmap>((Runtime.getRuntime().maxMemory() / 1024 / 4).toInt()) {
        // Even a tiny emoji must count towards the limit.
        override fun sizeOf(key: String, value: ImageBitmap): Int = (value.width * value.height + 255) / 256
    }

    fun avatarAtHand(url: String?): ImageBitmap? = url?.let { kept.get("avatar $it") }

    suspend fun avatar(client: Client, url: String): ImageBitmap? =
        fetched("avatar $url") { client.avatar(url, AVATAR.toUInt()) }

    /**
     * A picture that moves (a GIF, or a WebP that does), ready to be played; null for one
     * that stands still, that could not be fetched, or on an Android before 9, which
     * cannot play them. Each caller gets a drawing of its own: one cannot be in two places.
     * With `fresh`, asked of the server anew (see [media]).
     */
    suspend fun moving(client: Client, source: String, mime: String?, fresh: Boolean = false): Drawable? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P || !mayMove(mime)) return null
        return withContext(Dispatchers.Default) {
            try {
                val bytes = client.media(source, fresh)
                ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) as? AnimatedImageDrawable
            } catch (_: ClientException) {
                null
            } catch (_: IOException) {
                null
            }
        }
    }

    /** Whether a picture of this kind may be one that moves. */
    fun mayMove(mime: String?): Boolean = mime == "image/gif" || mime == "image/webp" || mime == "image/apng"

    /** A picture from a message as [media] has it kept, if it has. */
    fun mediaAtHand(source: String, mime: String? = null, whole: Boolean = false): ImageBitmap? = kept.get(keyOf(source, mime, whole))

    /** Where a picture from a message is kept: an SVG drawing's, by the size it is drawn at. */
    private fun keyOf(source: String, mime: String?, whole: Boolean) =
        if (Svg.isSvg(mime)) "svg ${if (whole) Svg.WHOLE_SIDE else Svg.SMALL_SIDE} $source" else "media $source"

    /**
     * A picture from a message; `source` is what the core gave for it, `mime` what it is.
     * With `fresh` it is asked of the server anew, not of what the core kept, which it then
     * replaces: for one that is tried again ([rememberPicture]). An SVG drawing is drawn here
     * ([Svg]), as large as a small version, or `whole`, as large as a picture is sent.
     */
    suspend fun media(client: Client, source: String, fresh: Boolean = false, mime: String? = null, whole: Boolean = false): ImageBitmap? {
        if (!Svg.isSvg(mime)) return fetched(keyOf(source, mime, whole), fresh) { client.media(source, fresh) }
        val side = if (whole) Svg.WHOLE_SIDE else Svg.SMALL_SIDE
        return made(keyOf(source, mime, whole), fresh) { Svg.bitmap(client.media(source, fresh), side) }
    }

    /**
     * Inline emoji and reactions have an MXC address but no MIME type. Decode the original
     * bytes as a drawable. Only a still may be shared: a moving drawable has a single owner
     * to tell when to draw its next frame. The core already caches the underlying file.
     */
    internal suspend fun packPicture(client: Client, url: String): Drawable? {
        val key = "pack $url"
        kept.get(key)?.let { return BitmapDrawable(null, it.asAndroidBitmap()) }
        return withContext(Dispatchers.Default) {
            val bytes = try {
                client.media(JSONObject().put("url", url).toString())
            } catch (_: ClientException) {
                return@withContext null
            }
            val drawing = decodePackPicture(bytes, 256)
            if (drawing is BitmapDrawable) kept.put(key, drawing.bitmap.asImageBitmap())
            drawing
        }
    }

    /** Lets go of the pictures kept here, so that the next ones come from the core again. */
    @VisibleForTesting
    internal fun forget() = kept.evictAll()

    private suspend fun fetched(key: String, fresh: Boolean = false, fetch: suspend () -> ByteArray): ImageBitmap? =
        made(key, fresh) { fetch().let { bytes -> BitmapFactory.decodeByteArray(bytes, 0, bytes.size) } }

    private suspend fun made(key: String, fresh: Boolean, make: suspend () -> Bitmap?): ImageBitmap? {
        if (!fresh) kept.get(key)?.let { return it }
        return withContext(Dispatchers.Default) {
            try {
                make()?.asImageBitmap()?.also { kept.put(key, it) }
            } catch (_: ClientException) {
                null
            }
        }
    }
}

/**
 * Where a picture of a message stands: on its way; slow to come, [SLOW_PICTURE] after it was
 * asked for (it may still come, until it is tried again); not to be had, or not to be shown
 * (what came is no picture); or there.
 */
sealed interface PictureLoad {
    data object Loading : PictureLoad
    data object Slow : PictureLoad
    data object Failed : PictureLoad
    class Ready(val picture: ImageBitmap) : PictureLoad
}

/** How long a picture may take before the user is told, and offered to try again: as on the web. */
const val SLOW_PICTURE = 10_000L

/** A picture of a message as it stands, how often it was tried again, and how to ([rememberPicture]). */
class PictureState(val load: PictureLoad, val tries: Int, val retry: () -> Unit)

/**
 * The picture at `source` (none: [PictureLoad.Loading] for good), of the kind `mime` (an SVG
 * drawing is drawn: [Pictures.media]), fetched as long as this
 * stays on screen. Tried again, the attempt under way is called off, and with it its answer:
 * one that comes late cannot undo the new one, neither here nor in what the core keeps.
 * The new one asks the server, not what the core kept, which may be what could not be shown.
 * As the web's `usePictureMedia` (media.ts).
 */
@Composable
fun rememberPicture(client: Client, source: String?, mime: String? = null, whole: Boolean = false): PictureState {
    var tries by remember(client, source) { mutableIntStateOf(0) }
    val load by produceState<PictureLoad>(
        source?.let { Pictures.mediaAtHand(it, mime, whole) }?.let(PictureLoad::Ready) ?: PictureLoad.Loading,
        client,
        source,
        mime,
        whole,
        tries,
    ) {
        if (source == null) return@produceState
        if (tries == 0) {
            Pictures.mediaAtHand(source, mime, whole)?.let {
                value = PictureLoad.Ready(it)
                return@produceState
            }
        }
        value = PictureLoad.Loading
        val slow = launch {
            delay(SLOW_PICTURE)
            value = PictureLoad.Slow
        }
        val got = Pictures.media(client, source, fresh = tries > 0, mime = mime, whole = whole)
        slow.cancel()
        value = got?.let(PictureLoad::Ready) ?: PictureLoad.Failed
    }
    return PictureState(load, tries) { tries++ }
}

/**
 * What stands in a picture's place that is slow to come ([slow]) or could not be had: said
 * so, with a way to try again, and where only its small version failed, a way to look at the
 * original by itself ([onOpenOriginal]). In [ink], an error in [error]. As the web's
 * PictureRetry.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PictureRetry(
    slow: Boolean,
    onRetry: () -> Unit,
    onOpenOriginal: (() -> Unit)?,
    modifier: Modifier = Modifier,
    ink: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    error: Color = MaterialTheme.colorScheme.error,
) {
    Column(
        modifier.padding(horizontal = Space.s).testTag("picture-retry"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.xxs),
    ) {
        Text(
            if (slow) t("This picture is taking longer to load.") else t("This picture could not be loaded."),
            style = MaterialTheme.typography.bodySmall,
            color = if (slow) ink else error,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.CenterHorizontally)) {
            TextButton(onClick = onRetry, modifier = Modifier.testTag("picture-try-again")) { Text(t("Try again")) }
            if (onOpenOriginal != null) {
                TextButton(onClick = onOpenOriginal, modifier = Modifier.testTag("picture-open-original")) { Text(t("Open original")) }
            }
        }
    }
}

/** Keep even large originals small in the picker and in the local ZIP preview. */
internal fun decodePackPicture(bytes: ByteArray, side: Int): Drawable? {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        try {
            return ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
                val size = info.size
                val longest = maxOf(size.width, size.height)
                if (longest > side) {
                    fun scaled(n: Int) = (n.toLong() * side / longest).toInt().coerceAtLeast(1)
                    decoder.setTargetSize(scaled(size.width), scaled(size.height))
                }
            }
        } catch (_: IOException) {
            // Some files that the drawable decoder rejects still have a usable first frame.
        }
    }
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    val options = BitmapFactory.Options().apply {
        inSampleSize = Integer.highestOneBit(maxOf(1, maxOf(bounds.outWidth, bounds.outHeight) / side))
    }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.let { BitmapDrawable(null, it) }
}

/** Some pack grids lay out a whole collection at once. Only keep visible animations alive. */
@Composable
internal fun PackArtwork(client: Client, url: String, description: String?, modifier: Modifier, tag: String? = null) {
    var visible by remember { mutableStateOf(false) }
    Box(modifier.onVisibilityChanged(minFractionVisible = 0.01f) { visible = it }) {
        if (visible) key(client, url) {
            val drawing by produceState<Drawable?>(null) {
                val got = Pictures.packPicture(client, url)
                backOnMain { value = got }
            }
            val shown = drawing
            if (shown != null) {
                val fill = Modifier.matchParentSize()
                PackDrawing(shown, description, if (tag == null) fill else fill.testTag(tag))
            } else if (description != null) {
                Box(
                    Modifier.matchParentSize().background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(Radius.s))
                        .semantics { contentDescription = description },
                )
            }
        }
    }
}

@Composable
internal fun PackDrawing(drawing: Drawable, description: String?, modifier: Modifier) {
    if (drawing is BitmapDrawable) {
        Image(drawing.bitmap.asImageBitmap(), contentDescription = description, contentScale = ContentScale.Fit, modifier = modifier)
    } else {
        Moving(drawing, description, modifier)
    }
}

/**
 * A picture that moves, playing for as long as it is on screen. Its description is one of the
 * button or row it stands in, as a still picture's is: a view by itself is read apart from
 * those, which would leave a button with only a moving picture in it without a name.
 */
@Composable
fun Moving(drawing: Drawable, description: String?, modifier: Modifier = Modifier) {
    Box(if (description == null) modifier else modifier.semantics { contentDescription = description }, propagateMinConstraints = true) {
        AndroidView(
            factory = { context ->
                ImageView(context).apply {
                    scaleType = ImageView.ScaleType.FIT_CENTER
                    // Named once, by the box around it: not again by the view inside.
                    importantForAccessibility = ImageView.IMPORTANT_FOR_ACCESSIBILITY_NO
                }
            },
            update = { view ->
                view.contentDescription = description
                if (view.drawable !== drawing) {
                    (view.drawable as? Animatable)?.stop()
                    view.setImageDrawable(drawing)
                    (drawing as? Animatable)?.start()
                }
            },
            onRelease = { view ->
                (view.drawable as? Animatable)?.stop()
                view.setImageDrawable(null)
            },
            modifier = Modifier.clearAndSetSemantics {},
        )
    }
}

/**
 * Someone's or a room's picture; the first letter of the name until it is there, or if
 * there is none. `id` is whose it is, as a Matrix ID: it decides the letter's colour.
 */
@Composable
fun Avatar(client: Client, id: String, url: String?, name: String, size: Dp, modifier: Modifier = Modifier) {
    val hue = hueOf(id)
    val picture by produceState(Pictures.avatarAtHand(url), client, url) {
        value = Pictures.avatarAtHand(url) ?: url?.let { Pictures.avatar(client, it) }
    }
    Box(
        // Decoration: the name is always written beside it.
        modifier.size(size).clip(CircleShape).background(hue.ground).clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        val shown = picture
        if (shown != null) {
            Image(shown, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(size))
        } else {
            Text(
                initial(name),
                color = hue.ink,
                fontSize = (size.value * 0.44f).sp,
                fontWeight = FontWeight.SemiBold,
                // A line as tall as the letter, with nothing above or below it: the line
                // of the text around is taller than a small circle, and the letter then
                // sits at its bottom. Free to be measured larger than the circle, so that
                // it is its middle that is put in the middle.
                style = LocalTextStyle.current.copy(
                    lineHeight = (size.value * 0.44f).sp,
                    platformStyle = PlatformTextStyle(includeFontPadding = false),
                    lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
                ),
                maxLines = 1,
                softWrap = false,
                modifier = Modifier.wrapContentSize(unbounded = true),
            )
        }
    }
}
