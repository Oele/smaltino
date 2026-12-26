package net.oele.smaltino.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.IntOffset
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.activity.compose.BackHandler
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.Icon
import androidx.compose.material3.Tab
import androidx.compose.material3.PrimaryTabRow
import net.oele.smaltino.t
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.window.DialogProperties
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.os.Build
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.ui.semantics.selected
import java.io.IOException
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.BuildConfig
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.Timeline
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.Gif
import net.oele.smaltino.core.ImagePack
import net.oele.smaltino.core.PackImage
import net.oele.smaltino.core.PackUse
import org.json.JSONObject

/** Said wherever a picture is chosen for a pack: nothing in a pack is encrypted, not even in an encrypted room. */
internal val packPictureNotice: String
    get() = t("Pack pictures are not encrypted. The server can see them.")

@Composable
internal fun PackPictureNotice() {
    Text(
        packPictureNotice,
        Modifier.testTag("pack-notice"),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** Whether pictures can be added to this pack, and taken out of it, in [room]'s picker. */
internal fun ImagePack.editableIn(room: String) = mayChange && (roomId == room || roomId == null)

/**
 * The stickers that can be sent here: the packs of this room, those of the space it belongs
 * to and those the user has with them everywhere. A touch on one sends it. Who may change
 * the room adds pictures to its pack, and takes one out after a long press on it; anyone has
 * a pack of a room with them in every room, or not.
 */
@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3Api::class)
@Composable
fun Picker(
    client: Client,
    roomId: String,
    /** Where words only can go, as in a correction: no GIFs and no stickers. */
    onlyEmoji: Boolean,
    /** An emoji was picked: it goes into what is being written, and the picker stays. */
    onEmoji: (String) -> Unit,
    /** What stands before the cursor in it goes, a character at a time: the keyboard is not there for that. */
    onErase: () -> Unit,
    /** A sticker or a GIF was chosen: the caller's to lay ready and send. */
    onSticker: (PackImage) -> Unit,
    onGif: (Attachment) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    /** Told while an emoji, or stickers, are being added: that dialog has the keyboard, and the picker stays. */
    onAddingEmoji: (Boolean) -> Unit = {},
    /** Told while one of its searches (emoji, GIFs) has the keyboard: the picker stays then too. */
    onSearching: (Boolean) -> Unit = {},
    /** The conversation it stands in, which its height is measured against (PickerSize.kt). */
    room: PickerRoom? = null,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var packs by remember { mutableStateOf<List<ImagePack>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    // Which picture is asked about, to take it out of its pack.
    var leaving by remember { mutableStateOf<Pair<ImagePack, PackImage>?>(null) }
    var fromSignal by remember { mutableStateOf(false) }
    suspend fun load() {
        packs = client.imagePacks(roomId)
    }
    // One thing at a time, and the packs are read again after each change.
    fun change(what: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                what()
                load()
            } catch (e: Exception) {
                problem = e.message
            } finally {
                busy = false
            }
        }
    }
    var addingTo by remember { mutableStateOf<ImagePack?>(null) }
    val adding = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        val pack = addingTo ?: return@rememberLauncherForActivityResult
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        change {
            val own = mutableListOf<PackImage>()
            for (uri in uris) {
                val read = readPicked(context, uri)
                require(read.mime.startsWith("image/")) { t("{name} is not a picture.", "name" to read.filename) }
                // Named after the file, without what follows its last dot.
                val name = read.filename.substringBeforeLast('.').ifEmpty { read.filename }
                if (pack.roomId != null) {
                    client.addToPack(roomId, pack.key, name, read.mime, read.bytes, read.width, read.height, PackUse.BOTH)
                } else {
                    // One's own pack is changed as a whole: the pictures first, then all at once.
                    val url = client.uploadForPack(read.mime, read.bytes)
                    own += PackImage(name, url, name, read.mime, read.width, read.height, read.bytes.size.toULong())
                }
            }
            if (own.isNotEmpty()) client.putInOwnPack(own, null, PackUse.BOTH)
        }
    }
    // The stickers that come with the app, put into one's own pack: read from what the
    // app carries, and uploaded once.
    var bundling by remember { mutableStateOf<String?>(null) }
    fun addBundled() = change {
        try {
            val listed = withContext(Dispatchers.IO) {
                JSONObject(context.assets.open("stickers/openmoji/index.json").use { it.readBytes().decodeToString() })
            }
            val size = listed.getInt("size").toUInt()
            val all = listed.getJSONArray("images")
            val images = mutableListOf<PackImage>()
            for (n in 0 until all.length()) {
                val image = all.getJSONObject(n)
                bundling = "${n + 1} of ${all.length()}"
                val bytes = withContext(Dispatchers.IO) {
                    context.assets.open("stickers/openmoji/" + image.getString("file")).use { it.readBytes() }
                }
                val url = client.uploadForPack("image/png", bytes)
                images += PackImage(image.getString("name"), url, image.getString("body"), "image/png", size, size, bytes.size.toULong())
            }
            client.putInOwnPack(images, listed.getString("attribution"), PackUse.BOTH)
        } finally {
            bundling = null
        }
    }

    // GIFs are offered where the build was given a key for Giphy.
    val giphy = GifSearch.key
    // One tab for each thing it holds, emoji first; GIFs only where this build may ask Giphy.
    val tabs = when {
        onlyEmoji -> emptyList()
        giphy.isEmpty() -> listOf(PickerTab.EMOJI, PickerTab.STICKERS)
        else -> listOf(PickerTab.EMOJI, PickerTab.GIFS, PickerTab.STICKERS)
    }
    // It opens on the tab that was used last, if that one is on offer here.
    val kept = remember { context.getSharedPreferences("picker", android.content.Context.MODE_PRIVATE) }
    var tab by remember {
        mutableStateOf(tabs.firstOrNull { it.name == kept.getString("tab", null) } ?: PickerTab.EMOJI)
    }
    // (Read again with each way back to the stickers: an emoji taken out may have been one too.)
    LaunchedEffect(client, roomId, tab == PickerTab.STICKERS) {
        try {
            load()
        } catch (e: Exception) {
            problem = e.message
        }
    }
    // Under the box, where the keyboard would be, as WhatsApp has it:
    // what is being written stays in sight, and an emoji goes into it with each touch. The
    // back key puts it away, as it does the keyboard.
    BackHandler(onBack = onDismiss)
    // As tall as the keyboard was, and at least nearly half the window; taller or lower by
    // the handle on its top edge, which it then keeps (PickerSize.kt).
    val size = rememberPickerSize()
    var top by remember { mutableStateOf<Float?>(null) }
    val stops = pickerStopsHere(room, top)
    val high = with(LocalDensity.current) { size.height(stops).toDp() }
    Column(
        modifier.fillMaxWidth().height(high).semantics { paneTitle = t("Emoji, GIFs and stickers") }
            .onGloballyPositioned { top = it.positionInRoot().y }
            .testTag("picker")
            // A search field is what takes the focus in here, and with it the keyboard.
            .onFocusChanged { onSearching(it.hasFocus) },
    ) {
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
        PickerHandle(size, stops)
        run {
          Column(Modifier.fillMaxWidth().weight(1f).padding(start = Space.m, end = Space.m, bottom = Space.xs)) {
            if (tabs.isNotEmpty()) {
                // A row of tabs like any other here: the one that is chosen is underlined.
                // Each is a drawing of what it holds, named for who cannot see it.
                PrimaryTabRow(selectedTabIndex = tabs.indexOf(tab), containerColor = Color.Transparent) {
                    for (one in tabs) {
                        Tab(
                            selected = tab == one,
                            onClick = {
                                tab = one
                                kept.edit().putString("tab", one.name).apply()
                            },
                            icon = { Icon(one.drawing.image, contentDescription = t(one.title), modifier = Modifier.size(22.dp)) },
                            modifier = Modifier.testTag(one.tag),
                        )
                    }
                }
            }
            if (tab == PickerTab.EMOJI) {
                Spacer(Modifier.height(Space.s))
                EmojiBody(onEmoji, CustomEmoji(client, roomId, onAddingEmoji) { image -> onEmoji(":${image.name}:") }, onErase = onErase)
                return@Column
            }
            if (tab == PickerTab.GIFS) {
                Gifs(
                    client,
                    giphy,
                    onPicked = {
                        onGif(it)
                        onDismiss()
                    },
                )
                return@Column
            }
            val save = rememberPackZip(client, roomId, personal = true)
            Column(
                Modifier.fillMaxWidth().weight(1f).scrolling(),
                verticalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                problem?.let { ErrorText(it) }
                val all = packs
                // Once, before the packs that pictures can be added to: what is chosen goes up at once.
                if (all?.any { it.editableIn(roomId) } == true) PackPictureNotice()
                if (all != null) {
                    TextButton(
                        onClick = {
                            onAddingEmoji(true)
                            fromSignal = true
                        },
                        enabled = !busy,
                        modifier = Modifier.testTag("stickers-from-signal"),
                    ) { Text(t("Stickers from Signal")) }
                }
                when {
                    all == null -> if (problem == null) Text(t("Fetching the stickers…"), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    all.isEmpty() -> Text(
                        t("There are no stickers here yet, and this room is not yours to add any to. Make a room of your own (the + under the list, then New room): there this button offers “+ Add”, and “Use in every room” takes what you add along to all your rooms."),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    else -> for (pack in all) {
                        val here = pack.editableIn(roomId)
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            // The pack's name: a heading, as the emoji's groups are (Emoji.kt),
                            // and the packs' names on the web and iOS.
                            Text(
                                pack.name,
                                style = MaterialTheme.typography.labelLarge,
                                fontWeight = FontWeight.SemiBold,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f).semantics { heading() },
                            )
                            val room = pack.roomId
                            if (room == null && pack.images.isNotEmpty()) save?.Personal(enabled = !busy)
                            if (room == null && pack.images.none { it.name.startsWith("openmoji_") }) {
                                TextButton(
                                    enabled = !busy,
                                    onClick = { addBundled() },
                                    modifier = Modifier.testTag("add-openmoji").semantics { stateDescription = packPictureNotice },
                                ) {
                                    Text(bundling?.let { t("Adding {bundling}…", "bundling" to it) } ?: t("Add the OpenMoji stickers"))
                                }
                            }
                            if (room != null && pack.images.isNotEmpty()) {
                                // In every room: a tick before the words, as Material's text button with
                                // a drawing has it (a character after them before).
                                TextButton(
                                    enabled = !busy,
                                    onClick = { change { client.setPackEverywhere(room, pack.key, !pack.everywhere) } },
                                    modifier = Modifier.testTag("pack-everywhere"),
                                    contentPadding = if (pack.everywhere) ButtonDefaults.TextButtonWithIconContentPadding else ButtonDefaults.TextButtonContentPadding,
                                ) {
                                    if (pack.everywhere) {
                                        Icon(Drawing.Save.image, contentDescription = null, modifier = Modifier.size(ButtonDefaults.IconSize).testTag("pack-everywhere-drawing"))
                                        Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                                    }
                                    Text(if (pack.everywhere) t("In every room") else t("Use in every room"))
                                }
                            }
                        }
                        PackOrigin(pack)
                        // In columns that share the whole width, each picture as large as its place.
                        val cells: List<PackImage?> = pack.images + if (here) listOf(null) else emptyList()
                        for (line in cells.chunked(STICKER_COLUMNS)) {
                            Row(Modifier.fillMaxWidth().padding(bottom = Space.xs), horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
                                for (image in line) {
                                    if (image == null) {
                                        Box(
                                            Modifier
                                                .weight(1f)
                                                .aspectRatio(1f)
                                                .clip(RoundedCornerShape(Radius.s))
                                                .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(Radius.s))
                                                .clickable(enabled = !busy, role = Role.Button) {
                                                    addingTo = pack
                                                    adding.launch("image/*")
                                                }
                                                // (A screen reader can come straight to Add, at the end of a long pack.)
                                                .semantics { stateDescription = packPictureNotice }
                                                .testTag("sticker-add"),
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            // A plus over the word, where it was a character before it.
                                            if (busy) {
                                                Text("…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                                            } else {
                                                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                                    Icon(
                                                        Drawing.Plus.image,
                                                        contentDescription = null,
                                                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                                        modifier = Modifier.size(24.dp).testTag("sticker-add-drawing"),
                                                    )
                                                    Text(t("Add"), color = MaterialTheme.colorScheme.onSurfaceVariant)
                                                }
                                            }
                                        }
                                    } else {
                                        Box(
                                            Modifier
                                                .weight(1f)
                                                .aspectRatio(1f)
                                                .clip(RoundedCornerShape(Radius.s))
                                                .combinedClickable(
                                                    role = Role.Button,
                                                    onClickLabel = t("Send sticker"),
                                                    onLongClickLabel = if (here) t("Take out of the pack") else null,
                                                    onLongClick = if (here) ({ leaving = pack to image }) else null,
                                                    onClick = {
                                                        onSticker(image)
                                                        onDismiss()
                                                    },
                                                )
                                                .testTag("sticker"),
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            PackPicture(client, image, Modifier.fillMaxSize().padding(Space.xs))
                                        }
                                    }
                                }
                                // A last line that is not full keeps its pictures the size of the others.
                                repeat(STICKER_COLUMNS - line.size) { Spacer(Modifier.weight(1f)) }
                            }
                        }
                        pack.attribution?.let {
                            Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
          }
        }
    }
    if (fromSignal) {
        val done = {
            fromSignal = false
            onAddingEmoji(false)
        }
        key(client, roomId) {
            SignalStickersDialog(
                client,
                roomId,
                onAdded = {
                    done()
                    change {}
                },
                onDismiss = done,
            )
        }
    }
    leaving?.let { (pack, image) ->
        AlertDialog(
            onDismissRequest = { leaving = null },
            title = { Text(t("Take this sticker out of the pack?")) },
            text = { Text(t("Where it was sent before, it stays.")) },
            confirmButton = {
                DangerTextButton(onClick = {
                    leaving = null
                    change {
                        if (pack.roomId != null) client.removeFromPack(roomId, pack.key, image.name) else client.removeFromOwnPack(image.name)
                    }
                }) { Text(t("Take out")) }
            },
            dismissButton = { TextButton(onClick = { leaving = null }) { Text(t("Cancel")) } },
        )
    }
}

/** What the picker holds, each on a tab of its own. */
private enum class PickerTab(val drawing: Drawing, val title: String, val tag: String) {
    EMOJI(Drawing.Emoji, "Emoji", "tab-Emoji"),
    GIFS(Drawing.Gif, "GIFs", "tab-GIFs"),
    STICKERS(Drawing.Sticker, "Stickers", "tab-Stickers"),
}

/** How many stickers, and how many GIFs, stand side by side. */
private const val STICKER_COLUMNS = 4
private const val GIF_COLUMNS = 2

/** How long after the last letter a search is sent: not one for every letter. */
private const val SEARCH_AFTER_MS = 400L

/** A picture from its bytes: one that moves where the bytes and this Android allow it. */
private fun drawn(bytes: ByteArray): Drawable? = try {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes)))
    } else {
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { BitmapDrawable(null, it) }
    }
} catch (_: IOException) {
    null
}

/**
 * GIFs from Giphy: those much used right now, or those found for what is typed. A touch
 * fetches one and sends it as a picture, so that whoever reads it asks Giphy for nothing.
 */
@Composable
private fun ColumnScope.Gifs(client: Client, giphy: String, onPicked: (Attachment) -> Unit) {
    val scope = rememberCoroutineScope()
    var sought by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<Gif>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var sending by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(client, sought) {
        if (sought.isNotEmpty()) delay(SEARCH_AFTER_MS)
        if (!GifSearch.asks) return@LaunchedEffect
        try {
            found = client.gifSearch(giphy, sought)
            problem = null
        } catch (e: ClientException) {
            problem = e.message
        }
    }
    SearchField(sought, { sought = it }, t("Search Giphy"), "gif-search", size = SearchSize.Compact)
    problem?.let { ErrorText(it) }
    Column(Modifier.fillMaxWidth().weight(1f).padding(top = Space.s).scrolling()) {
        val all = found
        when {
            all == null -> if (problem == null) Text(t("Asking Giphy…"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            all.isEmpty() -> Text(t("Giphy has nothing by that name."), color = MaterialTheme.colorScheme.onSurfaceVariant)
            // Columns side by side that share the whole width; each picture as wide as its
            // column and as tall as its shape asks, put where the columns are shortest.
            else -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
                val columns = List(GIF_COLUMNS) { ArrayList<Gif>() }
                val tall = FloatArray(GIF_COLUMNS)
                for (gif in all) {
                    val to = tall.indices.minBy { tall[it] }
                    columns[to] += gif
                    tall[to] += (gif.previewHeight.toFloat() / gif.previewWidth.toFloat().coerceAtLeast(1f)).coerceIn(0.4f, 2.5f)
                }
                for (column in columns) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                        for (gif in column) {
                            val picture by produceState<Drawable?>(null, client, gif.previewUrl) {
                                value = withContext(Dispatchers.Default) {
                                    runCatching { drawn(client.gifBytes(gif.previewUrl)) }.getOrNull()
                                }
                            }
                            val shape = (gif.previewWidth.toFloat() / gif.previewHeight.toFloat().coerceAtLeast(1f)).coerceIn(0.4f, 2.5f)
                            Box(
                                Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(shape)
                                    .clip(RoundedCornerShape(Radius.s))
                                    .background(MaterialTheme.colorScheme.surfaceVariant)
                                    .clickable(enabled = sending == null, role = Role.Button, onClickLabel = t("Send GIF")) {
                                        sending = gif.id
                                        problem = null
                                        scope.launch {
                                            try {
                                                // (Without what a program wrote into it, as every picture sent.)
                                                val bytes = MediaMetadata.withoutMetadata(client.gifBytes(gif.url))
                                                // Named after what it shows, as far as that makes a file name.
                                                val name = gif.title.filter { it.isLetterOrDigit() || it in " _-" }.trim().ifEmpty { "giphy" } + ".gif"
                                                // Handed over as a file, to be sent like one: with words, or taken back.
                                                onPicked(Attachment(name, "image/gif", bytes, gif.width, gif.height, null, null, null, null))
                                            } catch (e: ClientException) {
                                                problem = e.message
                                            } finally {
                                                sending = null
                                            }
                                        }
                                    }
                                    .testTag("gif"),
                                contentAlignment = Alignment.Center,
                            ) {
                                picture?.let { Moving(it, gif.title.ifEmpty { t("GIF") }, Modifier.fillMaxSize()) }
                            }
                        }
                    }
                }
            }
        }
    }
    // Giphy asks that its name stands wherever its pictures are offered.
    Text(
        t("Powered by GIPHY"),
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.align(Alignment.End),
    )
}

/**
 * The search for GIFs: the key the build was given for it, without which there is none.
 * A test can have the tab shown without anything being asked of Giphy.
 */
object GifSearch {
    var key: String = BuildConfig.GIPHY
    var asks: Boolean = true
}

/** A pack's emoji or sticker, sized by its caller. */
@Composable
fun PackPicture(client: Client, image: PackImage, modifier: Modifier = Modifier) {
    PackArtwork(client, image.url, image.body, modifier)
}

/** What a reaction is called, for what reads it out. */
fun reactionName(key: String): String = if (key.startsWith("mxc://")) t("Custom emoji") else key

/**
 * A reaction as it is drawn: its emoji, or the picture of an emoji of someone's own, then
 * [after] (how many gave it). Where [counted] is that number, a change of it rolls in place
 * ([Counting]); it reads all the same as one line of words.
 */
@Composable
fun ReactionLabel(
    client: Client,
    key: String,
    after: String,
    style: androidx.compose.ui.text.TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
    counted: Long? = null,
) {
    if (!key.startsWith("mxc://")) {
        if (counted == null) {
            Text("$key$after", style = style, color = color, modifier = modifier)
            return
        }
        Row(
            modifier.semantics(mergeDescendants = true) { text = AnnotatedString("$key$after") },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(key, style = style, color = color, modifier = Modifier.clearAndSetSemantics {})
            Counting(after, counted, style, color, Modifier.clearAndSetSemantics {})
        }
        return
    }
    Row(
        modifier.semantics(mergeDescendants = true) { contentDescription = reactionName(key) + after },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PackArtwork(client, key, null, Modifier.size(18.dp), "custom-emoji")
        if (counted == null) {
            Text(after, style = style, color = color)
        } else {
            Counting(after, counted, style, color, Modifier.clearAndSetSemantics { text = AnnotatedString(after) })
        }
    }
}

/**
 * [said], which says how many ([counted]), changed in place at `short` as that changes: the
 * new figure rolls up into its place as the old one leaves upwards, or down where there are
 * fewer.
 */
@Composable
private fun Counting(said: String, counted: Long, style: androidx.compose.ui.text.TextStyle, color: Color, modifier: Modifier) {
    AnimatedContent(
        said to counted,
        modifier,
        transitionSpec = {
            val more = targetState.second >= initialState.second
            val pace = tween<IntOffset>(Motion.short, easing = Motion.standard)
            val fade = tween<Float>(Motion.short, easing = Motion.standard)
            ((slideInVertically(pace) { if (more) it else -it } + fadeIn(fade)) togetherWith
                (slideOutVertically(pace) { if (more) -it else it } + fadeOut(fade)))
                .using(SizeTransform(clip = true) { _, _ -> tween(Motion.short, easing = Motion.standard) })
        },
        contentAlignment = Alignment.CenterStart,
        label = "count",
    ) { (shown, _) -> Text(shown, style = style, color = color) }
}

/**
 * Scrolls what is in it up and down, and says so: a bar along the right edge, as long as
 * the part that is in view is of the whole, where it stands. Nothing is drawn when all
 * of it fits. (A list that looks complete is not looked through to its end.)
 */
@Composable
private fun Modifier.scrolling(): Modifier {
    val state = rememberScrollState()
    val bar = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f)
    return this
        .drawWithContent {
            drawContent()
            val hidden = state.maxValue.toFloat()
            if (hidden <= 0f) return@drawWithContent
            val whole = size.height + hidden
            val length = (size.height * size.height / whole).coerceAtLeast(24.dp.toPx())
            val top = (size.height - length) * (state.value / hidden)
            drawRoundRect(
                color = bar,
                topLeft = Offset(size.width - 3.dp.toPx(), top),
                size = Size(3.dp.toPx(), length),
                cornerRadius = CornerRadius(1.5.dp.toPx()),
            )
        }
        .verticalScroll(state)
}
