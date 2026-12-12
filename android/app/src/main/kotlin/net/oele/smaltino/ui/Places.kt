package net.oele.smaltino.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build
import android.os.CancellationSignal
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import kotlinx.coroutines.delay
import androidx.compose.ui.draw.alpha
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.collectAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import kotlin.coroutines.resume
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.Built
import net.oele.smaltino.Client
import net.oele.smaltino.LocationSharing
import net.oele.smaltino.Timeline
import net.oele.smaltino.core.EventBody
import net.oele.smaltino.t

/** Whether places sent in encrypted rooms are drawn on a map, which shows OpenStreetMap roughly where they are. */
object Maps {
    private const val SEALED = "sealed"

    private fun settings(context: Context) = context.getSharedPreferences("maps", Context.MODE_PRIVATE)

    fun sealedToo(context: Context): Boolean = settings(context).getBoolean(SEALED, false)

    fun allowSealed(context: Context, allowed: Boolean) {
        settings(context).edit().putBoolean(SEALED, allowed).apply()
    }
}

/** Whether the room being shown is encrypted (as one is taken to be until known otherwise). */
val LocalRoomSealed = compositionLocalOf { true }

/** What a place sent in a message is called: in the sender's words, else what it is. */
fun placeTitle(body: EventBody.Location): String =
    body.description ?: if (body.senderWasThere) t("Location") else t("Place")

/**
 * A place sent in a message: on a map, unless the room is encrypted and the user has not
 * said that OpenStreetMap may see such places; under it what it is called, where it is in
 * degrees, and the way to open it in a map app (or on openstreetmap.org).
 */
@Composable
fun PlaceCard(body: EventBody.Location) {
    val place = body.place ?: return
    val context = LocalContext.current
    val opener = LocalUriHandler.current
    val drawn = !LocalRoomSealed.current || remember { Maps.sealedToo(context) }
    val title = placeTitle(body)
    // As wide as a map needs to be read, whatever the words under it.
    Column(Modifier.width(272.dp).padding(vertical = Space.xs).testTag("place"), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        if (drawn) {
            MapView(
                Sight(place.latitude, place.longitude, PLACE_ZOOM),
                t("Map of {place}", "place" to title),
                Modifier.fillMaxWidth().aspectRatio(1.6f),
            )
        } else {
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(64.dp)
                    .clip(RoundedCornerShape(Radius.s))
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest)
                    .testTag("place-plain"),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Drawing.Place.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(32.dp))
            }
        }
        Text(title, style = MaterialTheme.typography.titleSmall)
        Text(
            degrees(place.latitude, place.longitude) + (place.uncertainty?.let { " (± ${Math.round(it)} m)" } ?: ""),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        TextButton(
            onClick = { openPlace(context, place.latitude, place.longitude, title) { runCatching { opener.openUri(it) } } },
            modifier = Modifier.testTag("place-open"),
        ) { Text(t("Open in map")) }
    }
}

/** Whether a share of a place as it changes is going on, as time passes: it ends by itself. */
@Composable
private fun stillLive(body: EventBody.LiveLocation): Boolean {
    val until = body.until.toLong()
    var now by remember { mutableStateOf(System.currentTimeMillis()) }
    LaunchedEffect(body.live, until, now) {
        if (body.live && until > now) {
            delay(until - now + 500)
            now = System.currentTimeMillis()
        }
    }
    return body.live && until > now
}

/**
 * Someone's place as it changes (live location): the latest on a map (as a place is, and as
 * a place is not where the room is encrypted unless the user said so), whether it is still
 * shared and until when, and when it came; for the user's own share going on, the way to
 * stop it. As on the web.
 */
@Composable
fun LiveLocationCard(body: EventBody.LiveLocation, client: Client, own: Boolean) {
    val context = LocalContext.current
    val opener = LocalUriHandler.current
    val roomId = LocalRoomId.current
    val scope = rememberCoroutineScope()
    val drawn = !LocalRoomSealed.current || remember { Maps.sealedToo(context) }
    val live = stillLive(body)
    var busy by remember { mutableStateOf(false) }
    val place = body.place
    val title = body.description ?: t("Live location")
    Column(Modifier.width(272.dp).padding(vertical = Space.xs).testTag("live-location"), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        if (place != null && drawn) {
            Box(Modifier.fillMaxWidth().aspectRatio(1.6f).alpha(if (live) 1f else 0.6f)) {
                MapView(Sight(place.latitude, place.longitude, PLACE_ZOOM), t("Map of {place}", "place" to title), Modifier.fillMaxSize())
            }
        } else {
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(64.dp)
                    .clip(RoundedCornerShape(Radius.s))
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Drawing.Place.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(32.dp))
            }
        }
        Text(title, style = MaterialTheme.typography.titleSmall)
        val updated = body.updated?.let { t("Updated {time}", "time" to clockTime(context, it.toLong())) } ?: t("Waiting for a place…")
        Text(
            (if (live) t("Shared until {time}", "time" to clockTime(context, body.until.toLong())) else t("No longer shared")) + " · " + updated,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.testTag("live-location-state").semantics { liveRegion = LiveRegionMode.Polite },
        )
        if (place != null) {
            Text(
                degrees(place.latitude, place.longitude) + (place.uncertainty?.let { " (± ${Math.round(it)} m)" } ?: ""),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.testTag("live-location-place"),
            )
            TextButton(onClick = { openPlace(context, place.latitude, place.longitude, title) { runCatching { opener.openUri(it) } } }) {
                Text(t("Open in map"))
            }
        }
        if (own && live) {
            TextButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    scope.launch {
                        runCatching { LocationSharing.stop(context, client, roomId) }
                        busy = false
                    }
                },
                modifier = Modifier.testTag("live-location-stop"),
            ) { Text(t("Stop sharing")) }
        }
    }
}

/** Over a room the user shares their place in: that it is, until when, and the way to stop. */
@Composable
fun SharingHereBar(client: Client, roomId: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val shares by LocationSharing.shares.collectAsState()
    var busy by remember { mutableStateOf(false) }
    // (A band: it opens out as the sharing begins, and folds away as it ends.)
    BandOf(shares[client.userId()]?.find { it.roomId == roomId }) { share ->
        Banner(
            Tone.Info,
            t("You share your location here until {time}.", "time" to clockTime(context, share.until.toLong())),
            Modifier.testTag("sharing-here"),
            icon = Drawing.Place,
            actions = listOf(
                BannerAction(
                    t("Stop sharing"),
                    {
                        busy = true
                        scope.launch {
                            runCatching { LocationSharing.stop(context, client, roomId) }
                            busy = false
                        }
                    },
                    main = true,
                    enabled = !busy,
                    tag = "sharing-here-stop",
                ),
            ),
        )
    }
}

/** Opens a place in the phone's map app, or where there is none on openstreetmap.org. */
private fun openPlace(context: Context, latitude: Double, longitude: Double, title: String, otherwise: (String) -> Unit) {
    val lat = String.format(java.util.Locale.ROOT, "%.6f", latitude)
    val lon = String.format(java.util.Locale.ROOT, "%.6f", longitude)
    val label = android.net.Uri.encode(title)
    val intent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("geo:$lat,$lon?q=$lat,$lon($label)"))
    try {
        context.startActivity(intent)
    } catch (_: android.content.ActivityNotFoundException) {
        otherwise(placeLink(latitude, longitude))
    }
}

/** Where the device is, and how far off that may be. */
data class Here(val latitude: Double, val longitude: Double, val accuracy: Double?)

/** Finding where the device is: through Android's own location, no Google services. */
object Whereabouts {
    /** For the tests: where the device is said to be, without asking Android or the user. */
    @Volatile var forTests: Here? = null

    /** For the tests: whether the app is said to be allowed to know the place, whatever Android says. */
    @Volatile var allowedForTests: Boolean? = null

    fun allowed(context: Context): Boolean = allowedForTests ?: (
        forTests != null ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        )

    /** Where the device is now, or null when that cannot be found within half a minute. */
    @SuppressLint("MissingPermission") // asked for before, and checked by `allowed`
    suspend fun find(context: Context): Here? {
        forTests?.let { return it }
        if (!allowed(context)) return null
        val manager = context.getSystemService(LocationManager::class.java) ?: return null
        val providers = buildList {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) add(LocationManager.FUSED_PROVIDER)
            add(LocationManager.GPS_PROVIDER)
            add(LocationManager.NETWORK_PROVIDER)
        }.filter { runCatching { manager.isProviderEnabled(it) }.getOrDefault(false) }
        val provider = providers.firstOrNull() ?: return null
        val found = withTimeoutOrNull(30_000) {
            suspendCancellableCoroutine { going ->
                val cancel = CancellationSignal()
                going.invokeOnCancellation { cancel.cancel() }
                LocationManagerCompat.getCurrentLocation(manager, provider, cancel, ContextCompat.getMainExecutor(context)) { location ->
                    if (going.isActive) going.resume(location)
                }
            }
        }
        return found?.let { Here(it.latitude, it.longitude, if (it.hasAccuracy()) it.accuracy.toDouble() else null) }
    }
}

/** Where a map starts before the device's place is known: most of the world. */
private val WORLD = Sight(30.0, 10.0, 2.0)

/**
 * Sending a place, over the conversation: a map with a pin at its middle, opened where
 * the device is once that is found (Android asks the user first). "Send my location" sends
 * where the device is; moving the map puts the pin elsewhere, and "Send this place" sends
 * that. Words to go with it may be added.
 *
 * In Google Play's build (Distribution.kt) Android is not asked as the sheet opens: where the
 * place is not allowed yet, Android's location button stands in the place of "Send my
 * location", and pressed it finds the place and sends it, once. Sharing the place as it
 * changes asks Android the usual way, when its button is pressed.
 */
@Composable
fun LocationSheet(client: Client, roomId: String, timeline: Timeline, replyTo: String?, onSent: () -> Unit, onDone: () -> Unit) {
    val context = LocalContext.current
    var lasting by rememberSaveable { mutableIntStateOf(LocationSharing.shareFor.first()) }
    val opener = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    var sight by remember { mutableStateOf(WORLD) }
    var here by remember { mutableStateOf<Here?>(null) }
    var finding by remember { mutableStateOf(false) }
    var unknown by remember { mutableStateOf<String?>(null) }
    var words by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    // Android's location button, where the build has it; and whether Android lets the app
    // know where the device is (until then that button stands in the place of "Send my location").
    val button = Built.placeButton
    var permitted by remember { mutableStateOf(Whereabouts.allowed(context)) }
    // What a button that had to wait for the place does once it is found.
    var whenFound by remember { mutableStateOf<((Here) -> Unit)?>(null) }

    fun send(latitude: Double, longitude: Double, accuracy: Double?, whereIAm: Boolean) {
        busy = true
        problem = null
        SendOrder.launch(scope, roomId) {
            try {
                val description = words.trim().ifEmpty { null }
                timeline.sendLocation(latitude, longitude, accuracy, description, whereIAm, replyTo)
                onSent()
                onDone()
            } catch (e: Exception) {
                problem = e.message
                busy = false
            }
        }
    }
    fun share(at: Here) {
        busy = true
        problem = null
        scope.launch {
            try {
                LocationSharing.start(context, client, roomId, lasting, at)
                onSent()
                onDone()
            } catch (e: Exception) {
                problem = e.message
                busy = false
            }
        }
    }
    fun locate() {
        finding = true
        unknown = null
        scope.launch {
            val found = Whereabouts.find(context)
            finding = false
            val next = whenFound
            whenFound = null
            if (found == null) {
                unknown = t("Where you are could not be found: move the map to the place.")
            } else {
                here = found
                sight = Sight(found.latitude, found.longitude, PLACE_ZOOM)
                next?.invoke(found)
            }
        }
    }
    fun refused() {
        whenFound = null
        unknown = t("Where you are is not known: smaltino was not allowed to ask. Move the map to the place, or allow it in Android's settings.")
    }
    val asking = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        permitted = Whereabouts.allowed(context)
        if (granted.values.any { it }) locate() else refused()
    }
    fun ask() = asking.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION))
    // Asked at once: the user chose to send a place. (Where Android's location button is, only
    // when a button is pressed.)
    LaunchedEffect(Unit) {
        if (Whereabouts.allowed(context)) {
            locate()
        } else if (button == null) {
            ask()
        }
    }

    Dialog(onDismissRequest = onDone, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            // The bar of a dialog that fills the screen, shared with the others; under it the page.
            Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
                FullScreenDialogHeader(t("Location"), t("Cancel"), onDone)
                Column(
                    Modifier.fillMaxWidth().weight(1f).padding(start = Space.l, end = Space.l, bottom = Space.l).testTag("location"),
                    verticalArrangement = Arrangement.spacedBy(Space.s),
                ) {
                    Box(Modifier.fillMaxWidth().weight(1f)) {
                        MapView(sight, t("Map: the pin in its middle is the place that is sent"), Modifier.fillMaxSize()) { sight = it }
                        here?.let { found ->
                            // (Around the button, 4 dp out, a touch is the button's, not the map's.)
                            Box(Modifier.align(Alignment.BottomEnd).padding(end = Space.xxs, bottom = Space.xl).keepsTouches().padding(Space.xs)) {
                                FilledTonalIconButton(
                                    onClick = { sight = Sight(found.latitude, found.longitude, maxOf(sight.zoom, PLACE_ZOOM)) },
                                    modifier = Modifier.size(40.dp),
                                ) { Icon(Drawing.Locate.image, contentDescription = t("Back to where you are")) }
                            }
                        }
                    }
                    Text(
                        t("The map comes from OpenStreetMap, which sees the part of it you look at."),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    TextButton(onClick = { runCatching { opener.openUri(MapTiles.source.fix) } }) { Text(t("Report a mistake in the map")) }
                    val said = if (finding) t("Finding where you are…") else unknown
                    said?.let {
                        Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                    }
                    TextInput(words, { words = it }, Modifier.fillMaxWidth().testTag("location-words"), label = t("What it is (optional)"), limit = 200)
                    // Live sharing sets room state. A reply can share a single place.
                    if (replyTo == null) {
                        Text(t("Share my location as it changes"), style = MaterialTheme.typography.titleSmall)
                        Text(
                            t("Everyone in the room sees where you are until the time is up or you stop it."),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        // One of three short ones, seen at once: segmented, as on iOS and the web.
                        Segmented(
                            lasting,
                            LocationSharing.shareFor.map { minutes ->
                                minutes to if (minutes < 60) t("{n} minutes", "n" to minutes) else if (minutes == 60) t("1 hour") else t("{n} hours", "n" to minutes / 60)
                            },
                            { lasting = it },
                            label = t("For how long"),
                            tag = { "share-for-$it" },
                        )
                        Row(horizontalArrangement = Arrangement.End, modifier = Modifier.fillMaxWidth()) {
                            // (Not allowed yet where the location button is: Android is asked now.)
                            val waiting = button != null && !permitted && here == null
                            OutlinedButton(
                                enabled = !busy && !finding && (here != null || waiting),
                                onClick = {
                                    val at = here
                                    if (at != null) {
                                        share(at)
                                    } else {
                                        whenFound = ::share
                                        ask()
                                    }
                                },
                                modifier = Modifier.testTag("share-live"),
                            ) { Text(t("Share live location")) }
                        }
                    }
                    problem?.let { ErrorText(it) }
                    Row(horizontalArrangement = Arrangement.spacedBy(Space.s, Alignment.End), modifier = Modifier.fillMaxWidth()) {
                        OutlinedButton(
                            enabled = !busy,
                            onClick = { send(sight.latitude, sight.longitude, null, false) },
                            modifier = Modifier.testTag("send-place"),
                        ) { Text(t("Send this place")) }
                        if (button != null && !permitted && here == null && !finding) {
                            // Pressed, the place is found and sent: what "Send my location" does.
                            val sendWhenFound = { at: Here -> send(at.latitude, at.longitude, at.accuracy, true) }
                            button.Show(
                                Modifier.testTag("location-button"),
                                ask = {
                                    whenFound = sendWhenFound
                                    ask()
                                },
                                allowed = { granted ->
                                    permitted = Whereabouts.allowed(context)
                                    if (granted) {
                                        whenFound = sendWhenFound
                                        locate()
                                    } else {
                                        refused()
                                    }
                                },
                            )
                        } else {
                            Button(
                                enabled = !busy && here != null,
                                onClick = { here?.let { send(it.latitude, it.longitude, it.accuracy, true) } },
                                modifier = Modifier.testTag("send-my-location"),
                            ) { Text(t("Send my location")) }
                        }
                    }
                }
            }
        }
    }
}
