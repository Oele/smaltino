package net.oele.smaltino.ui

import android.content.ActivityNotFoundException
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.HeldPacks
import net.oele.smaltino.core.ImagePack
import net.oele.smaltino.core.PackUse
import net.oele.smaltino.t

/**
 * The packs of pictures a room holds (MSC2545), and whether the user may change them, as the
 * room's info has them: asked of the server as it opens, since packs do not come with sync;
 * `null` while that is under way, and again whenever [asked] changes. A failure is none.
 */
@Composable
internal fun rememberRoomPacks(client: Client, roomId: String, asked: Int = 0): HeldPacks? {
    val held by produceState<HeldPacks?>(null, client, roomId, asked) {
        val all = try {
            client.roomPacks(roomId)
        } catch (e: ClientException) {
            HeldPacks(false, emptyList())
        }
        backOnMain { value = all }
    }
    return held
}

/** How many pictures a pack holds, in words. */
internal fun pictureCount(n: Int): String = when (n) {
    0 -> t("No pictures yet")
    1 -> t("1 picture")
    else -> t("{n} pictures", "n" to n)
}

/** What a pack can be for, by the word for it, in the order of the choice. */
internal fun packUses(): List<Pair<PackUse, String>> =
    listOf(PackUse.BOTH to t("Emoji and stickers"), PackUse.EMOJI to t("Emoji"), PackUse.STICKER to t("Stickers"))

/** What stands under a pack's name: how much is in it, what it is for where that is one thing, and whom it is owed to. */
internal fun packAbout(pack: ImagePack): String = listOfNotNull(
    pictureCount(pack.images.size),
    packUses().firstOrNull { it.first == pack.usage && pack.usage != PackUse.BOTH }?.second,
    pack.attribution,
).joinToString(" · ")

/** Where a pack comes from, in words, where that is a space of the room's and not the room or its reader. */
internal fun packOrigin(pack: ImagePack): String? = pack.space?.let { t("From the space {name}", "name" to it) }

/** [packOrigin] as it stands under a pack's name, or nothing. */
@Composable
internal fun PackOrigin(pack: ImagePack, modifier: Modifier = Modifier) {
    packOrigin(pack)?.let {
        Text(it, modifier.testTag("pack-origin"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/**
 * The room's packs, on a page of its info, as on the web: each under its name, with how many
 * pictures it holds (and whom they are owed to, if the pack says), the switch that takes it
 * along to every room of the user's, as the sticker sheet has it, and its pictures, each over
 * its name as it is written (`:name:`). Whoever may change the room's packs makes a new one
 * here, puts pictures in, says what a pack is, and deletes it; taking a picture out stays in
 * the sticker sheet. The link to the room is how its packs are given to others ([onShare]). A
 * space's are the same ([isSpace]): they are offered in its rooms as well, and its link is
 * shared from its info.
 */
@Composable
internal fun RoomPacks(client: Client, roomId: String, joined: Boolean, onShare: () -> Unit, modifier: Modifier, isSpace: Boolean = false) {
    val context = LocalContext.current
    var problem by remember { mutableStateOf<String?>(null) }
    var asked by remember { mutableStateOf(0) }
    var changing by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val held by produceState<HeldPacks?>(null, client, roomId, asked) {
        try {
            val all = client.roomPacks(roomId)
            backOnMain { value = all }
        } catch (e: ClientException) {
            backOnMain {
                problem = errorWords(e)
                if (value == null) value = HeldPacks(false, emptyList())
            }
        }
    }
    // One change at a time: the list is asked again after each.
    fun change(key: String, what: suspend () -> Unit) {
        if (changing != null) return
        changing = key
        problem = null
        scope.launch {
            val failed = try {
                what()
                null
            } catch (e: ClientException) {
                errorWords(e)
            } catch (e: IllegalArgumentException) {
                e.message
            } catch (_: java.io.IOException) {
                t("That picture could not be read.")
            }
            backOnMain {
                problem = failed
                changing = null
                asked += 1
            }
        }
    }
    // Which pack the pictures being picked are for; what is open over the page.
    var addingTo by rememberSaveable { mutableStateOf<String?>(null) }
    val adding = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        val key = addingTo ?: return@rememberLauncherForActivityResult
        addingTo = null
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        change(key) {
            for (uri in uris) {
                val read = readPicked(context, uri)
                require(read.mime.startsWith("image/")) { t("{name} is not a picture.", "name" to read.filename) }
                // Named after the file, without what follows its last dot.
                val name = read.filename.substringBeforeLast('.').ifEmpty { read.filename }
                client.fillPack(roomId, key, name, read.mime, read.bytes, read.width, read.height)
            }
        }
    }
    var making by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf<ImagePack?>(null) }
    var deleting by remember { mutableStateOf<ImagePack?>(null) }
    val shown = held?.packs
    val mayChange = held?.mayChange == true
    val save = if (joined) rememberPackZip(client, roomId, personal = false) else null
    LazyColumn(
        modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).testTag("room-packs"),
        contentPadding = PaddingValues(vertical = Space.s),
    ) {
        problem?.let { item { ErrorText(it, Modifier.padding(start = Space.l, end = Space.s), onRetry = { problem = null; asked += 1 }) } }
        if (isSpace) {
            item {
                Text(
                    t("The rooms made in this space offer its packs too, to those who are in the space."),
                    Modifier.padding(horizontal = Space.l, vertical = Space.xs),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (mayChange) {
            item {
                ListRow(t("New pack"), Modifier.testTag("pack-new"), leading = Leading.Icon(Drawing.Plus), onClick = { making = true })
            }
        }
        if (joined && !isSpace && shown?.any { it.images.isNotEmpty() } == true) {
            item {
                ListRow(
                    t("Share these packs"),
                    Modifier.testTag("packs-share"),
                    supporting = t("Give others the link to this room."),
                    leading = Leading.Icon(Drawing.Share),
                    wrap = true,
                    onClick = onShare,
                )
            }
        }
        when {
            shown == null -> item { LoadingRows(RowShape.OneLine, 2, t("Loading the emoji and stickers…")) }
            shown.isEmpty() && problem == null -> item {
                val none = if (isSpace) t("This space has no emoji or stickers of its own.") else t("This room has no emoji or stickers of its own.")
                EmptyState(none, size = EmptySize.Page, icon = Drawing.Sticker)
            }
            else -> {
                if (mayChange && shown.isNotEmpty()) item { Column(Modifier.padding(horizontal = Space.l, vertical = Space.xs)) { PackPictureNotice() } }
                items(shown, key = { it.key }) { pack ->
                    Column(Modifier.testTag("room-pack").padding(bottom = Space.l)) {
                        PackHead(client, pack)
                        if (pack.images.isNotEmpty()) {
                            ListRow(
                                t("Use in every room"),
                                Modifier.testTag("pack-everywhere"),
                                leading = Leading.Icon(Drawing.Sticker),
                                trailing = Trailing.Switch(pack.everywhere) { on ->
                                    change(pack.key) { client.setPackEverywhere(roomId, pack.key, on) }
                                },
                            )
                        }
                        if (save != null && pack.roomId == roomId && pack.images.isNotEmpty()) {
                            ListRow(
                                if (save.pending == pack.key) t("Preparing ZIP…") else t("Save as ZIP"),
                                Modifier.testTag("room-pack-save").semantics { liveRegion = LiveRegionMode.Polite },
                                leading = Leading.Icon(Drawing.Download),
                                enabled = save.pending == null,
                                wrap = true,
                                onClickLabel = t("Save {name}", "name" to pack.name),
                                onClick = { save.choose(pack.key) },
                            )
                        }
                        if (pack.mayChange) {
                            ListRow(
                                t("Add pictures"),
                                Modifier.testTag("pack-add").semantics { stateDescription = packPictureNotice },
                                leading = Leading.Icon(Drawing.Gallery),
                                enabled = changing == null,
                                onClickLabel = t("Add pictures to {name}", "name" to pack.name),
                                onClick = {
                                    addingTo = pack.key
                                    try {
                                        adding.launch("image/*")
                                    } catch (_: ActivityNotFoundException) {
                                        addingTo = null
                                        problem = t("That picture could not be read.")
                                    }
                                },
                            )
                            ListRow(
                                t("Edit pack"),
                                Modifier.testTag("pack-edit"),
                                leading = Leading.Icon(Drawing.Edit),
                                enabled = changing == null,
                                onClickLabel = t("Edit {name}", "name" to pack.name),
                                onClick = { editing = pack },
                            )
                        }
                        PackPictures(client, pack)
                    }
                }
            }
        }
    }
    val done = {
        making = false
        editing = null
        asked += 1
    }
    if (making) PackDialog(client, roomId, null, onDone = done, onDelete = {}, onDismiss = { making = false })
    editing?.let { pack ->
        PackDialog(
            client,
            roomId,
            pack,
            onDone = done,
            onDelete = {
                editing = null
                deleting = pack
            },
            onDismiss = { editing = null },
        )
    }
    deleting?.let { pack ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text(t("Delete {name}?", "name" to pack.name)) },
            text = {
                Text(
                    if (isSpace) {
                        t("The pack goes for everyone in this space and its rooms. Messages sent with its pictures keep them.")
                    } else {
                        t("The pack goes for everyone in this room. Messages sent with its pictures keep them.")
                    },
                )
            },
            confirmButton = {
                DangerTextButton(
                    onClick = {
                        deleting = null
                        change(pack.key) { client.deletePack(roomId, pack.key) }
                    },
                    modifier = Modifier.testTag("pack-delete-sure"),
                ) { Text(t("Delete")) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text(t("Cancel")) } },
        )
    }
}

/** A pack's name, with its own picture before it where it has one, and what there is to say of it. */
@Composable
private fun PackHead(client: Client, pack: ImagePack) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        pack.picture?.let { PackArtwork(client, it, null, Modifier.padding(start = Space.l).size(40.dp)) }
        Column(Modifier.weight(1f)) {
            SectionHeader(pack.name)
            Text(
                packAbout(pack),
                Modifier.padding(horizontal = Space.l),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** A pack's pictures side by side, each over its name as it is written (`:name:`). */
@Composable
private fun PackPictures(client: Client, pack: ImagePack) {
    FlowRow(
        Modifier.padding(horizontal = Space.l).semantics { contentDescription = t("Pictures in {name}", "name" to pack.name) },
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        for (image in pack.images) {
            Column(
                Modifier.width(72.dp).testTag("pack-picture"),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Space.xxs),
            ) {
                PackPicture(client, image, Modifier.size(56.dp))
                Text(
                    ":${image.name}:",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
