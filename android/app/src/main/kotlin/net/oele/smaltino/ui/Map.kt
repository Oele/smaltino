package net.oele.smaltino.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import android.util.LruCache
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.io.IOException
import java.math.BigDecimal
import java.math.RoundingMode
import java.util.Locale
import kotlin.math.PI
import kotlin.math.atan
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.log2
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sinh
import kotlin.math.tan
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import net.oele.smaltino.BuildConfig
import net.oele.smaltino.Platform
import net.oele.smaltino.t
import okhttp3.Cache
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject

/**
 * Maps of places: OpenStreetMap's own tiles, used as their
 * tile usage policy asks (operations.osmfoundation.org/policies/tiles), as on the web:
 *
 * - only the tiles of what is on screen are fetched, never ahead and never for later;
 * - they are kept on the device as their caching headers say, and asked for again only
 *   when those say so, conditionally (OkHttp's cache);
 * - every request names the app, the same way every time (`Platform.userAgent`);
 * - "© OpenStreetMap contributors" stands on every map, leading to their copyright page;
 * - where the tiles come from can be said in a `map.json` at the project's own host
 *   ([settings]), so that it can be changed without a new version; without one they are
 *   OpenStreetMap's.
 *
 * OpenStreetMap learns which part of the map is looked at. For a place sent in an
 * encrypted room only its people should know that, so there a map is drawn only where the
 * user has said so ([Maps.sealedToo]).
 */
object MapTiles {
    private const val TAG = "smaltino-map"

    /** Where tiles come from, and whose they are. `{z}`, `{x}` and `{y}` in `tiles` become a tile's zoom, column and row. */
    data class Source(val tiles: String, val attribution: String, val copyright: String, val fix: String)

    val OPENSTREETMAP = Source(
        "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
        "© OpenStreetMap contributors",
        "https://www.openstreetmap.org/copyright",
        "https://www.openstreetmap.org/fixthemap",
    )

    /** The source in use. */
    var source by mutableStateOf(OPENSTREETMAP)
        private set

    @Volatile private var asked = false

    /** For the tests, which must never ask OpenStreetMap: tiles from the lab instead, and nothing asked. */
    fun useForTests(tiles: String) {
        source = OPENSTREETMAP.copy(tiles = tiles)
        asked = true
    }

    private var http: OkHttpClient? = null

    private fun http(context: Context): OkHttpClient = synchronized(this) {
        http ?: Platform.http.newBuilder()
            .cache(Cache(File(context.cacheDir, "map-tiles"), 50L * 1024 * 1024))
            .build()
            .also { http = it }
    }

    /**
     * Where `map.json` is, if there is one: at the host of the project's links, which is
     * Smaltino's own and keeps no logs (deploy/links.smaltino.org.conf), and not at the web app's
     * address at [home], which is one server's. Null for a build that was given no home
     * (`smaltino.home`), such as a test's: it asks nowhere.
     */
    internal fun settings(home: String = BuildConfig.HOME): String? =
        if (home.toHttpUrlOrNull()?.host?.endsWith(".invalid") != false) null else "https://links.smaltino.org/map.json"

    /** Asks once, where the build has a home, whether tiles come from elsewhere now. */
    suspend fun ask(context: Context) {
        if (asked) return
        asked = true
        val address = settings() ?: return
        withContext(Dispatchers.IO) {
            try {
                http(context).newCall(Request.Builder().url(address).build()).execute().use { answer ->
                    if (!answer.isSuccessful) return@use
                    val said = JSONObject(answer.body?.string() ?: return@use)
                    val tiles = said.optString("tiles")
                    if (!Regex("^https?://.*\\{z}.*\\{x}.*\\{y}").containsMatchIn(tiles)) return@use
                    fun text(name: String, otherwise: String) = said.optString(name).ifBlank { otherwise }
                    source = Source(
                        tiles,
                        text("attribution", OPENSTREETMAP.attribution),
                        text("copyright", OPENSTREETMAP.copyright),
                        text("fix", OPENSTREETMAP.fix),
                    )
                }
            } catch (e: Exception) {
                Log.i(TAG, "map.json not read, OpenStreetMap it is: ${e.message}")
            }
        }
    }

    /** Tiles drawn lately, so that a map scrolled back into sight is not decoded again. */
    private val kept = LruCache<String, ImageBitmap>(48)

    fun atHand(key: String): ImageBitmap? = kept.get(key)

    /** One tile, from the device's cache or the tile server; null where it cannot be had. */
    suspend fun tile(context: Context, zoom: Int, x: Int, y: Int): ImageBitmap? {
        val url = source.tiles.replace("{z}", "$zoom").replace("{x}", "$x").replace("{y}", "$y")
        kept.get(url)?.let { return it }
        return withContext(Dispatchers.IO) {
            try {
                http(context).newCall(Request.Builder().url(url).build()).execute().use { answer ->
                    if (!answer.isSuccessful) return@use null
                    val bytes = answer.body?.bytes() ?: return@use null
                    val options = BitmapFactory.Options().apply { inPreferredConfig = Bitmap.Config.RGB_565 }
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()?.also { kept.put(url, it) }
                }
            } catch (_: IOException) {
                null
            }
        }
    }

    fun keyOf(zoom: Int, x: Int, y: Int): String =
        source.tiles.replace("{z}", "$zoom").replace("{x}", "$x").replace("{y}", "$y")
}

/** What a map shows: the place at its middle, and how far in it is zoomed (fractions too). */
data class Sight(val latitude: Double, val longitude: Double, val zoom: Double)

/** Pixels on a side of a tile. */
private const val TILE = 256.0

/** How far in a map may be zoomed: OpenStreetMap's tiles go to 19. */
const val MAX_ZOOM = 19.0
const val MIN_ZOOM = 1.0

/** The zoom a place is shown at: streets and their names. */
const val PLACE_ZOOM = 16.0

/** The farthest north and south the map goes: Web Mercator ends there. */
private const val EDGE = 85.05112878

/** Where a place lies on the whole map at `zoom` (Web Mercator), in pixels from its top left. */
fun project(latitude: Double, longitude: Double, zoom: Double): Pair<Double, Double> {
    val size = TILE * 2.0.pow(zoom)
    val phi = latitude.coerceIn(-EDGE, EDGE) * PI / 180
    return (longitude + 180) / 360 * size to (1 - ln(tan(phi) + 1 / cos(phi)) / PI) / 2 * size
}

/** The place at a point of the whole map at `zoom`; west and east go round. */
fun unproject(x: Double, y: Double, zoom: Double): Pair<Double, Double> {
    val size = TILE * 2.0.pow(zoom)
    val longitude = ((x / size * 360) % 360 + 540) % 360 - 180
    val n = PI - 2 * PI * y.coerceIn(0.0, size) / size
    return 180 / PI * atan(sinh(n)) to longitude
}

/**
 * A place in degrees, as people write it: "52.37022° N, 4.89517° E". Of the place as it is
 * sent, to six decimals (its `geo:` URI, crates/smaltino-core/src/places.rs), so that a map
 * says what the message it sends will say: rounded once, 52.3947449 would be 52.39474 on the
 * map and, sent as 52.394745, 52.39475 in the message.
 */
fun degrees(latitude: Double, longitude: Double): String {
    val (north, east) = asSent(latitude) to asSent(longitude)
    val lat = String.format(Locale.ROOT, "%.5f° %s", kotlin.math.abs(north), if (north < 0) "S" else "N")
    val lon = String.format(Locale.ROOT, "%.5f° %s", kotlin.math.abs(east), if (east < 0) "W" else "E")
    return "$lat, $lon"
}

/** Degrees as a place is sent: to six decimals, from the exact value. */
private fun asSent(degrees: Double): Double = BigDecimal(degrees).setScale(6, RoundingMode.HALF_EVEN).toDouble()

/** A place as openstreetmap.org shows it, to open it there. */
fun placeLink(latitude: Double, longitude: Double): String {
    val lat = String.format(Locale.ROOT, "%.6f", latitude)
    val lon = String.format(Locale.ROOT, "%.6f", longitude)
    return "https://www.openstreetmap.org/?mlat=$lat&mlon=$lon#map=${PLACE_ZOOM.toInt()}/$lat/$lon"
}

/**
 * A map around `sight`, with a pin at its middle and whose map it is in a corner. Only the
 * tiles on screen are asked for. With `onSight` it moves: dragged, zoomed with two fingers,
 * a double tap or its buttons (and moved and zoomed by a screen reader's actions); each
 * move is told. Without it, it stands still.
 */
@Composable
fun MapView(sight: Sight, label: String, modifier: Modifier = Modifier, onSight: ((Sight) -> Unit)? = null) {
    val context = LocalContext.current
    val opener = LocalUriHandler.current
    LaunchedEffect(Unit) { MapTiles.ask(context) }
    val source = MapTiles.source
    // (In the dark the map is drawn dark too: [DARK_MAP].)
    val dark = isDark()
    val told by rememberUpdatedState(onSight)
    // The sight as last told, for the moves that come before the next drawing.
    val latest = remember { mutableStateOf(sight) }
    latest.value = sight
    // (Its size as laid out, not asked of its constraints: in a message it is measured as
    // the message's other parts are, which BoxWithConstraints cannot answer.)
    var laidOut by remember { mutableStateOf(IntSize.Zero) }
    Box(
        modifier
            .clip(RoundedCornerShape(Radius.s))
            .background(MaterialTheme.colorScheme.surfaceContainerHighest)
            .onSizeChanged { laidOut = it },
    ) {
        val width = laidOut.width.toDouble()
        val height = laidOut.height.toDouble()

        /** Moves the map by (dx, dy) screen pixels, then zooms it by `zoomBy` around `at` (the middle when absent). */
        fun move(dx: Double, dy: Double, zoomBy: Double = 0.0, at: Offset? = null) {
            val tell = told ?: return
            val was = latest.value
            val zoom = (was.zoom + zoomBy).coerceIn(MIN_ZOOM, MAX_ZOOM)
            val (mx, my) = project(was.latitude, was.longitude, was.zoom)
            val ax = at?.let { it.x - width / 2 } ?: 0.0
            val ay = at?.let { it.y - height / 2 } ?: 0.0
            // The point under `at` once moved stays under it once zoomed.
            val k = 2.0.pow(zoom - was.zoom)
            val (latitude, longitude) = unproject((mx - dx + ax) * k - ax, (my - dy + ay) * k - ay, zoom)
            val now = Sight(latitude, longitude, zoom)
            latest.value = now
            tell(now)
        }

        val level = sight.zoom.roundToInt().coerceIn(0, MAX_ZOOM.toInt())
        val scale = 2.0.pow(sight.zoom - level)
        val side = TILE * scale
        val (cx, cy) = project(sight.latitude, sight.longitude, level.toDouble())
        val left = width / 2 - cx * scale
        val top = height / 2 - cy * scale
        val n = 1 shl level
        // The tiles on screen, by where they are drawn.
        val seen = buildList {
            if (width > 0 && height > 0) {
                var row = max(0, floor(-top / side).toInt())
                while (row < n && row * side + top < height) {
                    var column = floor(-left / side).toInt()
                    while (column * side + left < width) {
                        add(Triple(column, row, ((column % n) + n) % n))
                        column++
                    }
                    row++
                }
            }
        }
        val drawn = remember { mutableStateMapOf<String, ImageBitmap>() }
        val keys = seen.map { (_, row, x) -> MapTiles.keyOf(level, x, row) }
        LaunchedEffect(keys, source) {
            for ((_, row, x) in seen) {
                val key = MapTiles.keyOf(level, x, row)
                if (key in drawn) continue
                MapTiles.atHand(key)?.let { drawn[key] = it } ?: MapTiles.tile(context, level, x, row)?.let { drawn[key] = it }
            }
            // Only what is on screen is kept to be drawn.
            drawn.keys.retainAll(keys.toSet())
        }
        val moving = onSight != null
        Canvas(
            Modifier
                .fillMaxSize()
                .testTag("map")
                .semantics {
                    contentDescription = label
                    stateDescription = degrees(sight.latitude, sight.longitude)
                    if (moving) {
                        customActions = listOf(
                            CustomAccessibilityAction(t("Zoom in")) { move(0.0, 0.0, 1.0); true },
                            CustomAccessibilityAction(t("Zoom out")) { move(0.0, 0.0, -1.0); true },
                            CustomAccessibilityAction(t("Move north")) { move(0.0, height / 4); true },
                            CustomAccessibilityAction(t("Move south")) { move(0.0, -height / 4); true },
                            CustomAccessibilityAction(t("Move west")) { move(width / 4, 0.0); true },
                            CustomAccessibilityAction(t("Move east")) { move(-width / 4, 0.0); true },
                        )
                    } else {
                        role = Role.Image
                    }
                }
                .then(
                    if (moving) {
                        Modifier
                            .pointerInputFor(width, height) { centroid, pan, zoom ->
                                move(pan.x.toDouble(), pan.y.toDouble(), log2(zoom.toDouble()), centroid)
                            }
                    } else {
                        Modifier
                    },
                ),
        ) {
            for ((column, row, x) in seen) {
                val image = drawn[MapTiles.keyOf(level, x, row)] ?: continue
                val x0 = (column * side + left).roundToInt()
                val y0 = (row * side + top).roundToInt()
                drawImage(
                    image,
                    dstOffset = IntOffset(x0, y0),
                    dstSize = IntSize(((column + 1) * side + left).roundToInt() - x0, ((row + 1) * side + top).roundToInt() - y0),
                    colorFilter = if (dark) DARK_MAP else null,
                )
            }
        }
        // The pin, its point at the middle.
        val pin = MaterialTheme.colorScheme.error
        val density = LocalDensity.current
        Canvas(
            Modifier
                .align(Alignment.Center)
                .offset(y = (-18).dp)
                .size(28.dp, 36.dp),
        ) {
            val w = size.width
            val h = size.height
            val path = androidx.compose.ui.graphics.Path().apply {
                moveTo(w / 2, h)
                cubicTo(w / 2, h, 0f, h * 0.62f, 0f, w / 2)
                arcTo(androidx.compose.ui.geometry.Rect(0f, 0f, w, w), 180f, 180f, false)
                cubicTo(w, h * 0.62f, w / 2, h, w / 2, h)
                close()
            }
            drawPath(path, pin)
            drawPath(path, Color.White, style = androidx.compose.ui.graphics.drawscope.Stroke(with(density) { 1.5.dp.toPx() }))
            drawCircle(Color.White, radius = w / 6, center = Offset(w / 2, w / 2))
        }
        if (moving) {
            // (Around the buttons, out to the column's edge, a touch is a button's, not the map's.)
            Column(
                Modifier.align(Alignment.TopEnd).keepsTouches().padding(Space.s),
                verticalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                FilledTonalIconButton(onClick = { move(0.0, 0.0, 1.0) }, enabled = sight.zoom < MAX_ZOOM, modifier = Modifier.size(40.dp).testTag("map-zoom-in")) {
                    Icon(Drawing.Plus.image, contentDescription = t("Zoom in"))
                }
                FilledTonalIconButton(onClick = { move(0.0, 0.0, -1.0) }, enabled = sight.zoom > MIN_ZOOM, modifier = Modifier.size(40.dp).testTag("map-zoom-out")) {
                    Icon(Drawing.Minus.image, contentDescription = t("Zoom out"))
                }
            }
        }
        Text(
            source.attribution,
            fontSize = 11.sp,
            color = if (dark) Color(0xFFDDDDDD) else Color(0xFF222222),
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .clip(RoundedCornerShape(topStart = Radius.xs))
                .background((if (dark) Color(0xFF1E1E1E) else Color.White).copy(alpha = 0.85f))
                .clickable { runCatching { opener.openUri(source.copyright) } }
                .padding(horizontal = Space.xs),
        )
    }
}

/**
 * How a map is drawn in the dark: the same tiles, their light and dark turned about and their
 * colours turned back, so that water stays blue and parks green; a little softer. As the web's
 * filter does it (styles.css, `--map-dark`).
 */
private val DARK_MAP = ColorFilter.colorMatrix(
    ColorMatrix(
        floatArrayOf(
            0.464f, -1.155f, -0.116f, 0f, 225f,
            -0.344f, -0.347f, -0.116f, 0f, 225f,
            -0.344f, -1.155f, 0.691f, 0f, 225f,
            0f, 0f, 0f, 1f, 0f,
        ),
    ),
)

/** Dragging and pinching, and a double tap to zoom in there, told as one kind of move. */
private fun Modifier.pointerInputFor(
    width: Double,
    height: Double,
    moved: (centroid: Offset, pan: Offset, zoom: Float) -> Unit,
): Modifier = this
    .then(
        Modifier.pointerInput(width, height) {
            detectTransformGestures { centroid, pan, zoom, _ -> moved(centroid, pan, zoom) }
        },
    )
    .then(
        Modifier.pointerInput(width, height) {
            detectTapGestures(onDoubleTap = { at -> moved(at, Offset.Zero, 2f) })
        },
    )
