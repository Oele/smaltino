package net.oele.smaltino.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.ImagePack
import net.oele.smaltino.t

/**
 * The packs of pictures a room holds (MSC2545), as the room's info has them: asked of the
 * server as it opens, since packs do not come with sync; `null` while that is under way, and
 * again whenever [asked] changes. A failure is an empty list.
 */
@Composable
internal fun rememberRoomPacks(client: Client, roomId: String, asked: Int = 0): List<ImagePack>? {
    val packs by produceState<List<ImagePack>?>(null, client, roomId, asked) {
        value = try {
            client.roomPacks(roomId)
        } catch (e: ClientException) {
            emptyList()
        }
    }
    return packs
}

/** How many pictures a pack holds, in words. */
internal fun pictureCount(n: Int): String = if (n == 1) t("1 picture") else t("{n} pictures", "n" to n)

/**
 * The room's packs, on a page of its info, as on the web: each under its name, with how many
 * pictures it holds (and whom they are owed to, if the pack says), the switch that takes it
 * along to every room of the user's, as the sticker sheet has it, and its pictures, each over
 * its name as it is written (`:name:`). Adding and taking out stays in the sticker sheet, for
 * whoever may change the room.
 */
@Composable
internal fun RoomPacks(client: Client, roomId: String, joined: Boolean, modifier: Modifier) {
    var problem by remember { mutableStateOf<String?>(null) }
    var asked by remember { mutableStateOf(0) }
    var changing by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val packs by produceState<List<ImagePack>?>(null, client, roomId, asked) {
        problem = null
        value = try {
            client.roomPacks(roomId)
        } catch (e: ClientException) {
            problem = e.message
            emptyList()
        }
    }
    fun takeAlong(pack: ImagePack, on: Boolean) {
        // (One change at a time: the list is asked again after each.)
        if (changing != null) return
        changing = pack.key
        scope.launch {
            try {
                client.setPackEverywhere(roomId, pack.key, on)
                asked += 1
            } catch (e: ClientException) {
                problem = e.message
            }
            changing = null
        }
    }
    val shown = packs
    val save = if (joined) rememberPackZip(client, roomId, personal = false) else null
    LazyColumn(modifier.fillMaxSize().background(MaterialTheme.colorScheme.background), contentPadding = PaddingValues(vertical = Space.s)) {
        problem?.let { item { ErrorText(it, Modifier.padding(start = Space.l, end = Space.s), onRetry = { asked += 1 }) } }
        when {
            shown == null -> item { LoadingRows(RowShape.OneLine, 2, t("Loading the emoji and stickers…")) }
            shown.isEmpty() && problem == null -> item {
                EmptyState(t("This room has no emoji or stickers of its own."), size = EmptySize.Page, icon = Drawing.Sticker)
            }
            else -> items(shown, key = { it.key }) { pack ->
                Column(Modifier.testTag("room-pack").padding(bottom = Space.l)) {
                    SectionHeader(pack.name)
                    Text(
                        listOfNotNull(pictureCount(pack.images.size), pack.attribution).joinToString(" · "),
                        Modifier.padding(horizontal = Space.l),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    ListRow(
                        t("Use in every room"),
                        Modifier.testTag("pack-everywhere"),
                        leading = Leading.Icon(Drawing.Sticker),
                        trailing = Trailing.Switch(pack.everywhere) { on -> takeAlong(pack, on) },
                    )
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
            }
        }
    }
}
