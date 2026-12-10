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
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import net.oele.smaltino.t
import java.io.IOException

/*
 * What the plus in the composer opens: a panel from below, as Signal, WhatsApp and Slack
 * have it (asked for on 2026-12-04; .lab/attach/spec.md). At its top, for a new message, the
 * device's most recent photos and videos in a strip, newest first, the camera before them:
 * one touch selects one, several may be, and "Add N" lays them ready with the message as
 * the system's picker does. Drawn up, the strip becomes a grid. Under it, round buttons
 * with their names, four to a row: Gallery (the system's picker of photos and videos),
 * Camera, Video, File, Poll, Location, Formatting. What the + menu did, and nothing more.
 *
 * The photos need Android's permission, asked for the first time the panel opens and never
 * at the start. Refused, a tile in the strip's place asks again, or opens the app's page in
 * Android's settings once Android will not ask any more. With some photos allowed (Android
 * 14), those are shown with a tile to choose more. Nothing leaves the device unless it is
 * picked and sent. The same on the web (no photos there: a browser cannot see them) and iOS.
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

/** A tile's side in the strip, and the least one in the grid. */
private val TILE = 96.dp

/** A round button's circle. */
private val ROUND = 56.dp

/**
 * The panel offers photos and other attachments for messages and replies. Editing a message
 * offers text formatting only.
 * [formatting] says whether the formatting bar is open. Each `on…` is one button's; the panel
 * is put away ([onDismiss]) before it is called. [onPhotos] gets what was selected, in the
 * order it was selected.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AttachPanel(
    canAttach: Boolean,
    formatting: Boolean,
    onDismiss: () -> Unit,
    onPhotos: (List<Uri>) -> Unit,
    onGallery: () -> Unit,
    onCamera: () -> Unit,
    onVideo: () -> Unit,
    onFile: () -> Unit,
    onPoll: () -> Unit,
    onLocation: () -> Unit,
    onFormatting: () -> Unit,
) {
    val context = LocalContext.current
    var access by remember { mutableStateOf(RecentMedia.access(context)) }
    // Android's question is on screen: nothing is said of a refusal before it is answered.
    var answering by remember { mutableStateOf(false) }
    // Counted up whenever what may be seen can have changed: the photos are read again.
    var fresh by remember { mutableIntStateOf(0) }
    val asking = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        answering = false
        access = RecentMedia.access(context)
        fresh++
    }
    fun ask() {
        RecentMedia.markAsked(context)
        answering = true
        asking.launch(RecentMedia.permissions())
    }
    // Asked the first time the panel opens for a message or reply, never before.
    LaunchedEffect(Unit) {
        if (canAttach && access == PhotoAccess.NONE && !RecentMedia.asked(context)) ask()
    }
    // Back from Android's settings, or from its question: what is allowed now.
    LifecycleResumeEffect(Unit) {
        val now = RecentMedia.access(context)
        if (now != access) {
            access = now
            fresh++
        }
        onPauseOrDispose {}
    }
    var items by remember { mutableStateOf<List<RecentItem>>(emptyList()) }
    var more by remember { mutableStateOf(true) }
    LaunchedEffect(access, fresh) {
        if (!canAttach || access == PhotoAccess.NONE) {
            items = emptyList()
            return@LaunchedEffect
        }
        val first = RecentMedia.page(context, 0)
        items = first
        more = first.size == RecentMedia.PAGE
    }
    // What is selected, in the order it was.
    var chosen by remember { mutableStateOf<List<RecentItem>>(emptyList()) }
    LaunchedEffect(items) { chosen = chosen.filter { one -> items.any { it.id == one.id } } }

    val photos = canAttach && access != PhotoAccess.NONE
    val sheet = rememberModalBottomSheetState()
    // With photos the panel reaches to the top of the screen: it opens half way, the strip
    // and the buttons in sight, and drawn up the strip is a grid.
    val grid = photos && sheet.targetValue == SheetValue.Expanded
    // Allowed while it was open, it was as high as it needed: back to half way.
    LaunchedEffect(photos) {
        if (photos && sheet.currentValue == SheetValue.Expanded && sheet.hasPartiallyExpandedState) {
            runCatching { sheet.partialExpand() }
        }
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
        modifier = Modifier.semantics { paneTitle = t("Attach") }.testTag("attach-panel"),
    ) {
        Column(
            (if (photos) Modifier.fillMaxHeight() else Modifier.verticalScroll(rememberScrollState()))
                .fillMaxWidth()
                .padding(bottom = Space.l),
        ) {
            if (canAttach) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = ROUND).padding(start = Space.l, end = Space.l),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        t("Photos & videos"),
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f).semantics { heading() },
                    )
                    AnimatedVisibility(chosen.isNotEmpty(), enter = fadeIn() + scaleIn(), exit = fadeOut() + scaleOut()) {
                        // The button's own content rather than Material's text slot, whose words
                        // are not in what TalkBack (and a test) reads of the button.
                        ExtendedFloatingActionButton(
                            onClick = {
                                val picked = chosen.map { it.uri }
                                onDismiss()
                                onPhotos(picked)
                            },
                            modifier = Modifier.testTag("recent-add"),
                        ) {
                            Icon(Drawing.Plus.image, contentDescription = null, modifier = Modifier.size(24.dp))
                            Spacer(Modifier.width(Space.m))
                            // (While it goes, the last one let go of was one.)
                            Text(t("Add {count}", "count" to chosen.size.coerceAtLeast(1)))
                        }
                    }
                }
                val tiles = @Composable { item: RecentItem, modifier: Modifier ->
                    val at = chosen.indexOfFirst { it.id == item.id }
                    RecentTile(item, if (at >= 0) at + 1 else null, modifier) {
                        chosen = if (at >= 0) chosen.filter { it.id != item.id } else chosen + item
                    }
                }
                val camera = @Composable { modifier: Modifier ->
                    PanelTile(Drawing.Photo, t("Take a photo"), modifier.testTag("recent-camera")) {
                        onDismiss()
                        onCamera()
                    }
                }
                val chooseMore = @Composable { modifier: Modifier ->
                    PanelTile(Drawing.Plus, t("Choose more"), modifier.testTag("recent-more"), words = true) { ask() }
                }
                if (!photos) {
                    // Not allowed (or not yet answered): the camera, and the way to allow them.
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = Space.l),
                        horizontalArrangement = Arrangement.spacedBy(Space.xs),
                    ) {
                        camera(Modifier.size(TILE))
                        if (!answering) {
                            PanelTile(
                                Drawing.Gallery,
                                t("Show recent photos here"),
                                Modifier.weight(1f).height(TILE).testTag("recent-allow"),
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
                        GridCells.Adaptive(TILE),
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
                        Modifier.fillMaxWidth().height(TILE).testTag("recent-strip"),
                        state = rememberLazyListState(),
                        contentPadding = PaddingValues(horizontal = Space.l),
                        horizontalArrangement = Arrangement.spacedBy(Space.xs),
                    ) {
                        item(key = "camera") { camera(Modifier.size(TILE)) }
                        if (access == PhotoAccess.SOME) item(key = "more") { chooseMore(Modifier.size(TILE)) }
                        items(items, key = { it.id }) { item -> tiles(item, Modifier.size(TILE)) }
                    }
                }
                Spacer(Modifier.height(Space.l))
            }
            RoundButtons(canAttach, formatting, onDismiss, onGallery, onCamera, onVideo, onFile, onPoll, onLocation, onFormatting)
            if (photos && !grid) Spacer(Modifier.weight(1f))
        }
    }
}

/**
 * The round buttons, four to a row, in the order of the spec; only Formatting when editing. At
 * an accessibility size of text (LargeText.kt) as many to a row as fit with their names whole,
 * and at least two, each then at most half of it: a quarter of the width broke their names
 * ("Formatt", "ing", "Galler", "y" at 2.0). As the web's panel has it.
 */
@Composable
internal fun ColumnScope.RoundButtons(
    canAttach: Boolean,
    formatting: Boolean,
    onDismiss: () -> Unit,
    onGallery: () -> Unit,
    onCamera: () -> Unit,
    onVideo: () -> Unit,
    onFile: () -> Unit,
    onPoll: () -> Unit,
    onLocation: () -> Unit,
    onFormatting: () -> Unit,
) {
    // (`on` is null for a button that switches nothing.)
    data class Round(val drawing: Drawing, val label: String, val tag: String, val on: Boolean?, val act: () -> Unit)
    val all = buildList {
        if (canAttach) {
            add(Round(Drawing.Gallery, t("Gallery"), "attach-gallery", null, onGallery))
            add(Round(Drawing.Photo, t("Camera"), "attach-photo", null, onCamera))
            add(Round(Drawing.Call, t("Video"), "attach-video", null, onVideo))
            add(Round(Drawing.File, t("File"), "attach-files", null, onFile))
            add(Round(Drawing.Poll, t("Poll"), "attach-poll", null, onPoll))
            add(Round(Drawing.Place, t("Location"), "attach-location", null, onLocation))
        }
        add(Round(Drawing.Format, t("Formatting"), "attach-formatting", formatting, onFormatting))
    }
    @Composable
    fun rows(perRow: Int) {
        for (row in all.chunked(perRow)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = Space.s, vertical = Space.xs)) {
                for (one in row) {
                    RoundButton(one.drawing, one.label, one.on, Modifier.weight(1f).testTag(one.tag)) {
                        onDismiss()
                        one.act()
                    }
                }
                // (A short last row keeps the places of a full one.)
                repeat(perRow - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
    if (!largeText) {
        rows(PER_ROW)
        return
    }
    // At an accessibility size: as many to a row as the widest of their names, with the room
    // around it, fits, and two at least.
    val measurer = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelMedium
    val density = LocalDensity.current
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val perRow = with(density) {
            val line = constraints.maxWidth - (Space.s * 2).roundToPx()
            val widest = all.maxOf { measurer.measure(it.label, style, maxLines = 1).size.width } + (Space.xs * 2).roundToPx()
            (line / maxOf(widest, ROUND.roundToPx())).coerceIn(2, PER_ROW)
        }
        Column { rows(perRow) }
    }
}

private const val PER_ROW = 4

/**
 * One round button: its drawing on a tonal circle, its name under it, the two one thing to
 * touch. [on] is for what is switched on (the formatting bar, while it is open): the circle
 * is then filled, and a screen reader hears it as chosen.
 */
@Composable
private fun RoundButton(drawing: Drawing, label: String, switched: Boolean?, modifier: Modifier, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val on = switched == true
    Column(
        modifier
            .clip(RoundedCornerShape(Radius.l))
            .clickable(role = Role.Button, onClick = onClick)
            .then(if (switched != null) Modifier.semantics { selected = on } else Modifier)
            .padding(vertical = Space.s),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        Box(
            Modifier.size(ROUND).background(if (on) scheme.primary else scheme.secondaryContainer, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                drawing.image,
                contentDescription = null,
                tint = if (on) scheme.onPrimary else scheme.onSecondaryContainer,
                modifier = Modifier.size(24.dp),
            )
        }
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            color = scheme.onSurface,
            textAlign = TextAlign.Center,
            maxLines = lines(2),
            modifier = Modifier.padding(horizontal = Space.xs),
        )
    }
}

/**
 * A tile in the strip or the grid that is not a photo: the camera, the way to allow the
 * photos, the way to choose more. Its drawing alone with [label] as its name, or with
 * [words] its drawing over its label.
 */
@Composable
private fun PanelTile(drawing: Drawing, label: String, modifier: Modifier, words: Boolean = false, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier
            .clip(RoundedCornerShape(Radius.s))
            .background(scheme.surfaceContainerHighest)
            .clickable(role = Role.Button, onClick = onClick)
            .then(if (words) Modifier else Modifier.semantics { contentDescription = label })
            .padding(Space.s),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.xs, Alignment.CenterVertically),
    ) {
        Icon(drawing.image, contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
        if (words) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = scheme.onSurface, textAlign = TextAlign.Center, maxLines = 3)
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
