package net.oele.smaltino.ui

import java.nio.ByteBuffer
import java.io.IOException
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.viewinterop.AndroidView
import android.widget.ImageView
import android.os.Build
import android.graphics.drawable.Drawable
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Animatable
import android.graphics.ImageDecoder
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.material3.LocalTextStyle
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.style.LineHeightStyle
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException

/**
 * Pictures the core fetches (and decrypts), decoded once and kept while there is room.
 * Each is known by the address the server gave it, which never gets other contents.
 */
object Pictures {
    /** The side, in pixels, at which people's and rooms' pictures are asked for. */
    private const val AVATAR = 128

    // A quarter of what the app may use at most, in kilobytes.
    private val kept = object : LruCache<String, ImageBitmap>((Runtime.getRuntime().maxMemory() / 1024 / 4).toInt()) {
        override fun sizeOf(key: String, value: ImageBitmap): Int = value.width * value.height * 4 / 1024
    }

    fun avatarAtHand(url: String?): ImageBitmap? = url?.let { kept.get("avatar $it") }

    suspend fun avatar(client: Client, url: String): ImageBitmap? =
        fetched("avatar $url") { client.avatar(url, AVATAR.toUInt()) }

    /**
     * A picture that moves (a GIF, or a WebP that does), ready to be played; null for one
     * that stands still, that could not be fetched, or on an Android before 9, which
     * cannot play them. Each caller gets a drawing of its own: one cannot be in two places.
     */
    suspend fun moving(client: Client, source: String, mime: String?): Drawable? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P || !mayMove(mime)) return null
        return withContext(Dispatchers.Default) {
            try {
                val bytes = client.media(source)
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

    fun mediaAtHand(source: String): ImageBitmap? = kept.get("media $source")

    /** A picture from a message; `source` is what the core gave for it. */
    suspend fun media(client: Client, source: String): ImageBitmap? = fetched("media $source") { client.media(source) }

    private suspend fun fetched(key: String, fetch: suspend () -> ByteArray): ImageBitmap? {
        kept.get(key)?.let { return it }
        return withContext(Dispatchers.Default) {
            try {
                val bytes = fetch()
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()?.also { kept.put(key, it) }
            } catch (_: ClientException) {
                null
            }
        }
    }
}

/** A picture that moves, playing for as long as it is on screen. */
@Composable
fun Moving(drawing: Drawable, description: String, modifier: Modifier = Modifier) {
    AndroidView(
        factory = { context ->
            ImageView(context).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                // Named once, by the modifier below: not again by the view inside.
                importantForAccessibility = ImageView.IMPORTANT_FOR_ACCESSIBILITY_NO
            }
        },
        update = { view ->
            view.contentDescription = description
            view.setImageDrawable(drawing)
            (drawing as? Animatable)?.start()
        },
        onRelease = { (drawing as? Animatable)?.stop() },
        modifier = modifier.semantics { contentDescription = description },
    )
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
