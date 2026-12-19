package net.oele.smaltino.ui

import android.Manifest
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import android.provider.Settings
import android.util.LruCache
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import net.oele.smaltino.PanelPhotos
import net.oele.smaltino.PhotoPart
import net.oele.smaltino.backOnMain
import net.oele.smaltino.t
import java.io.IOException

/*
 * The attach panel's photos in the website build (Distribution.kt): the device's most recent
 * photos and videos in a strip at its top, newest first, the camera before them: one touch
 * selects one, several may be, and "Add N" lays them ready with the message as the system's
 * picker does. Drawn up, the strip becomes a grid. As on iOS.
 *
 * The photos need Android's permission, asked for the first time the panel opens and never
 * at the start. Refused, a tile in the strip's place asks again, or opens the app's page in
 * Android's settings once Android will not ask any more. With some photos allowed (Android
 * 14), those are shown with a tile to choose more. Nothing leaves the device unless it is
 * picked and sent. (Google Play's build picks them in Android's own picker: PickedPhotos.kt.)
 */

/** One of the device's recent photos or videos: its address, and a video's length in ms. */
data class RecentItem(val id: Long, val uri: Uri, val video: Boolean, val length: Long?)

/** How much of the device's photos and videos smaltino may see. */
enum class PhotoAccess { ALL, SOME, NONE }

/** The device's recent photos and videos (MediaStore), and Android's permission for them. */
object RecentMedia {
    /** How many are fetched at a time: the strip's, and each further page of the grid. */
    const val PAGE = 60

    /** The side, in pixels, a small version is asked for at: a tile's on a dense screen. */
    private const val SIDE = 320

    /** What is asked for: all photos and videos, and on Android 14 the choice of some. */
    fun permissions(): Array<String> = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> arrayOf(
            Manifest.permission.READ_MEDIA_IMAGES,
            Manifest.permission.READ_MEDIA_VIDEO,
            Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
        )
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ->
            arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
        else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
    }

    fun access(context: Context): PhotoAccess {
        fun has(permission: String) = ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
        return when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                (has(Manifest.permission.READ_MEDIA_IMAGES) || has(Manifest.permission.READ_MEDIA_VIDEO)) -> PhotoAccess.ALL
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
                has(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED) -> PhotoAccess.SOME
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && has(Manifest.permission.READ_EXTERNAL_STORAGE) -> PhotoAccess.ALL
            else -> PhotoAccess.NONE
        }
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Whether Android was asked once already: the panel asks by itself only the first time. */
    fun asked(context: Context): Boolean = prefs(context).getBoolean(ASKED, false)

    fun markAsked(context: Context) {
        prefs(context).edit().putBoolean(ASKED, true).apply()
    }

    /** Whether Android will not ask again (refused twice): only its settings can allow them now. */
    fun refusedForGood(context: Context): Boolean {
        val activity = context.findActivity() ?: return false
        return asked(context) && permissions().none { ActivityCompat.shouldShowRequestPermissionRationale(activity, it) }
    }

    /** The page from [offset] of the device's photos and videos, newest first. */
    suspend fun page(context: Context, offset: Int): List<RecentItem> = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val files = MediaStore.Files.getContentUri("external")
        val columns = arrayOf(
            MediaStore.Files.FileColumns._ID,
            MediaStore.Files.FileColumns.MEDIA_TYPE,
            // ("duration" is a column of the files' table on every Android the app runs on;
            // its name in MediaColumns came with 10.)
            "duration",
        )
        val where = "${MediaStore.Files.FileColumns.MEDIA_TYPE} IN (?, ?)"
        val values = arrayOf(
            MediaStore.Files.FileColumns.MEDIA_TYPE_IMAGE.toString(),
            MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO.toString(),
        )
        val order = "${MediaStore.Files.FileColumns.DATE_ADDED} DESC, ${MediaStore.Files.FileColumns._ID} DESC"
        val found = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                resolver.query(
                    files,
                    columns,
                    Bundle().apply {
                        putString(ContentResolver.QUERY_ARG_SQL_SELECTION, where)
                        putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, values)
                        putString(ContentResolver.QUERY_ARG_SQL_SORT_ORDER, order)
                        putInt(ContentResolver.QUERY_ARG_LIMIT, PAGE)
                        putInt(ContentResolver.QUERY_ARG_OFFSET, offset)
                    },
                    null,
                )
            } else {
                // (Before 11 the store takes its limit in the order, as SQL.)
                resolver.query(files, columns, where, values, "$order LIMIT $PAGE OFFSET $offset")
            }
        } catch (_: RuntimeException) {
            // Taken away in the meantime, or a store that will not answer: nothing to show.
            null
        }
        found?.use { row ->
            buildList {
                while (row.moveToNext()) {
                    val id = row.getLong(0)
                    val video = row.getInt(1) == MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO
                    val base = if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
                    val length = if (video && !row.isNull(2)) row.getLong(2) else null
                    add(RecentItem(id, ContentUris.withAppendedId(base, id), video, length))
                }
            }
        } ?: emptyList()
    }

    // Small versions, kept while there is room: an eighth of what the app may use, in kilobytes.
    private val kept = object : LruCache<Long, ImageBitmap>((Runtime.getRuntime().maxMemory() / 1024 / 8).toInt()) {
        override fun sizeOf(key: Long, value: ImageBitmap): Int = value.width * value.height * 4 / 1024
    }

    fun thumbnailAtHand(item: RecentItem): ImageBitmap? = kept.get(item.id)

    /** A small version of [item], made by Android (and kept by it), or null where it cannot be. */
    suspend fun thumbnail(context: Context, item: RecentItem): ImageBitmap? = withContext(Dispatchers.IO) {
        kept.get(item.id)?.let { return@withContext it }
        val bitmap = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                context.contentResolver.loadThumbnail(item.uri, Size(SIDE, SIDE), null)
            } else {
                @Suppress("DEPRECATION")
                if (item.video) {
                    MediaStore.Video.Thumbnails.getThumbnail(context.contentResolver, item.id, MediaStore.Video.Thumbnails.MINI_KIND, null)
                } else {
                    MediaStore.Images.Thumbnails.getThumbnail(context.contentResolver, item.id, MediaStore.Images.Thumbnails.MINI_KIND, null)
                }
            }
        } catch (_: IOException) {
            null
        } catch (_: RuntimeException) {
            null
        }
        bitmap?.asImageBitmap()?.also { kept.put(item.id, it) }
    }

    private const val PREFS = "photos"
    private const val ASKED = "asked"
}

private tailrec fun Context.findActivity(): android.app.Activity? = when (this) {
    is android.app.Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}

/** The device's recent photos and videos at the top of the attach panel, with Android's permission. */
object RecentPhotos : PanelPhotos {
    @Composable
    override fun rememberPart(canAttach: Boolean): PhotoPart {
        val context = LocalContext.current
        val part = remember(canAttach) { Recent(canAttach, RecentMedia.access(context)) }
        val asking = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            part.answering = false
            part.access = RecentMedia.access(context)
            part.fresh++
        }
        part.ask = {
            RecentMedia.markAsked(context)
            part.answering = true
            asking.launch(RecentMedia.permissions())
        }
        // Asked the first time the panel opens for a message or reply, never before.
        LaunchedEffect(part) {
            if (canAttach && part.access == PhotoAccess.NONE && !RecentMedia.asked(context)) part.ask()
        }
        // Back from Android's settings, or from its question: what is allowed now.
        LifecycleResumeEffect(part) {
            val now = RecentMedia.access(context)
            if (now != part.access) {
                part.access = now
                part.fresh++
            }
            onPauseOrDispose {}
        }
        LaunchedEffect(part, part.access, part.fresh) {
            if (!canAttach || part.access == PhotoAccess.NONE) {
                part.items = emptyList()
                return@LaunchedEffect
            }
            val first = RecentMedia.page(context, 0)
            // Put on the main thread: they are read in the sheet's own composition, made anew as
            // its window comes, and in the tests they came back on the thread that read the
            // photos (backOnMain); written there as the sheet was first composed, they were missed.
            backOnMain {
                part.items = first
                part.more = first.size == RecentMedia.PAGE
            }
        }
        LaunchedEffect(part, part.items) { part.picked = part.picked.filter { one -> part.items.any { it.id == one.id } } }
        return part
    }
}

/** One opening of the panel: what may be seen, what was fetched of it, and what is chosen. */
private class Recent(private val canAttach: Boolean, access: PhotoAccess) : PhotoPart {
    var access by mutableStateOf(access)

    /** Android's question is on screen: nothing is said of a refusal before it is answered. */
    var answering by mutableStateOf(false)

    /** Counted up whenever what may be seen can have changed: the photos are read again. */
    var fresh by mutableIntStateOf(0)
    var items by mutableStateOf<List<RecentItem>>(emptyList())
    var more by mutableStateOf(true)

    /** What is selected, in the order it was. */
    var picked by mutableStateOf<List<RecentItem>>(emptyList())
    var ask: () -> Unit = {}

    override val fills: Boolean get() = canAttach && access != PhotoAccess.NONE
    override val chosen: List<Uri> get() = picked.map { it.uri }

    @Composable
    override fun ColumnScope.Show(
        grid: Boolean,
        camera: @Composable (Modifier) -> Unit,
        add: (List<Uri>) -> Unit,
        gallery: () -> Unit,
    ) {
        val context = LocalContext.current
        val tiles = @Composable { item: RecentItem, modifier: Modifier ->
            val at = picked.indexOfFirst { it.id == item.id }
            RecentTile(item, if (at >= 0) at + 1 else null, modifier) {
                picked = if (at >= 0) picked.filter { it.id != item.id } else picked + item
            }
        }
        val chooseMore = @Composable { modifier: Modifier ->
            PanelTile(Drawing.Plus, t("Choose more"), modifier.testTag("recent-more"), words = true) { ask() }
        }
        if (!fills) {
            // Not allowed (or not yet answered): the camera, and the way to allow them.
            Row(
                Modifier.fillMaxWidth().padding(horizontal = Space.l),
                horizontalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                camera(Modifier.size(PANEL_TILE))
                if (!answering) {
                    PanelTile(
                        Drawing.Gallery,
                        t("Show recent photos here"),
                        Modifier.weight(1f).height(PANEL_TILE).testTag("recent-allow"),
                        words = true,
                    ) {
                        if (RecentMedia.refusedForGood(context)) {
                            context.startActivity(
                                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        } else {
                            ask()
                        }
                    }
                }
            }
        } else if (grid) {
            val state = rememberLazyGridState()
            LazyVerticalGrid(
                GridCells.Adaptive(PANEL_TILE),
                state = state,
                modifier = Modifier.weight(1f).fillMaxWidth().testTag("recent-grid"),
                contentPadding = PaddingValues(horizontal = Space.l),
                horizontalArrangement = Arrangement.spacedBy(Space.xs),
                verticalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                item(key = "camera") { camera(Modifier.aspectRatio(1f)) }
                if (access == PhotoAccess.SOME) item(key = "more") { chooseMore(Modifier.aspectRatio(1f)) }
                gridItems(items, key = { it.id }) { item -> tiles(item, Modifier.aspectRatio(1f)) }
            }
            // Near the end of what was fetched, the next page.
            val nearEnd by remember {
                derivedStateOf { (state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) > items.size - 12 }
            }
            LaunchedEffect(nearEnd, more, items.size) {
                if (nearEnd && more && items.isNotEmpty()) {
                    val next = RecentMedia.page(context, items.size)
                    more = next.size == RecentMedia.PAGE
                    items = items + next.filter { one -> items.none { it.id == one.id } }
                }
            }
        } else {
            LazyRow(
                Modifier.fillMaxWidth().height(PANEL_TILE).testTag("recent-strip"),
                state = rememberLazyListState(),
                contentPadding = PaddingValues(horizontal = Space.l),
                horizontalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                item(key = "camera") { camera(Modifier.size(PANEL_TILE)) }
                if (access == PhotoAccess.SOME) item(key = "more") { chooseMore(Modifier.size(PANEL_TILE)) }
                items(items, key = { it.id }) { item -> tiles(item, Modifier.size(PANEL_TILE)) }
            }
        }
    }
}

/**
 * One photo or video: its small version, cut to the tile; a video's length at its foot; the
 * circle that says whether it is selected, with its number among those that are.
 */
@Composable
private fun RecentTile(item: RecentItem, number: Int?, modifier: Modifier, onToggle: () -> Unit) {
    val context = LocalContext.current
    val picture by produceState(RecentMedia.thumbnailAtHand(item), item.id) {
        if (value == null) value = RecentMedia.thumbnail(context, item)
    }
    val scheme = MaterialTheme.colorScheme
    val length = item.length?.takeIf { it > 0 }?.let { played(it.toInt()) }
    val said = if (item.video) {
        if (length != null) t("Video, {length}", "length" to length) else t("Video")
    } else {
        t("Photo")
    }
    val shape = RoundedCornerShape(Radius.s)
    Box(
        modifier
            .clip(shape)
            .background(scheme.surfaceContainerHighest)
            .toggleable(value = number != null, role = Role.Checkbox, onValueChange = { onToggle() })
            .semantics { contentDescription = said }
            .testTag("recent-tile")
            .then(if (number != null) Modifier.border(3.dp, scheme.primary, shape) else Modifier),
    ) {
        picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
        if (length != null) {
            // (On a dark ground of its own: white on a light photo would not be read.)
            Text(
                length,
                style = MaterialTheme.typography.labelSmall.tabular(),
                color = Color.White,
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .padding(Space.xs)
                    .background(Color.Black.copy(alpha = 0.6f), RoundedCornerShape(Radius.xs))
                    .padding(horizontal = Space.xs),
            )
        }
        // The circle: an open ring on the picture, or filled with its number.
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .padding(Space.xs)
                .size(24.dp)
                .then(
                    if (number != null) {
                        Modifier.background(scheme.primary, CircleShape)
                    } else {
                        Modifier.background(Color.Black.copy(alpha = 0.3f), CircleShape).border(2.dp, Color.White, CircleShape)
                    },
                ),
            contentAlignment = Alignment.Center,
        ) {
            if (number != null) Text("$number", style = MaterialTheme.typography.labelSmall, color = scheme.onPrimary)
        }
    }
}
