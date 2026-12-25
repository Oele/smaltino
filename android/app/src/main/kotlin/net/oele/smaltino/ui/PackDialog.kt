package net.oele.smaltino.ui

import android.content.ActivityNotFoundException
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.ImagePack
import net.oele.smaltino.core.PackDetails
import net.oele.smaltino.t

/** As long as the core lets them be (stickers/manage.rs). */
private const val NAME_LIMIT = 80
private const val CREDIT_LIMIT = 200

/**
 * A new pack of a room, or what [pack] says of itself: its name, its picture, whom it is owed
 * to and what it is for. Only for who may change the room's packs. The pictures in it are not
 * changed here; from here it can be deleted, which is asked about first ([onDelete]). As the
 * web's PackDialog.tsx and iOS's PackForm.swift.
 */
@Composable
internal fun PackDialog(
    client: Client,
    roomId: String,
    pack: ImagePack?,
    onDone: () -> Unit,
    onDelete: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf(pack?.name.orEmpty()) }
    var credit by rememberSaveable { mutableStateOf(pack?.attribution.orEmpty()) }
    var usage by rememberSaveable { mutableStateOf(pack?.usage ?: packUses().first().first) }
    // The picture it has, or one chosen now, which goes up when it is saved.
    var kept by rememberSaveable { mutableStateOf(pack?.picture) }
    var chosen by remember { mutableStateOf<Attachment?>(null) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val picking = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        problem = null
        scope.launch {
            try {
                val read = readPicked(context, uri)
                if (read.mime.startsWith("image/")) chosen = read else problem = t("{name} is not a picture.", "name" to read.filename)
            } catch (_: java.io.IOException) {
                problem = t("That picture could not be read.")
            }
        }
    }
    fun save() {
        if (busy || name.isBlank()) return
        busy = true
        problem = null
        scope.launch {
            try {
                val picture = chosen?.let { client.uploadPackPicture(roomId, it.bytes) } ?: kept
                val details = PackDetails(name, credit.trim().ifEmpty { null }, usage, picture)
                if (pack != null) client.changePack(roomId, pack.key, details) else client.makePack(roomId, details)
                backOnMain { onDone() }
            } catch (e: ClientException) {
                backOnMain {
                    problem = errorWords(e)
                    busy = false
                }
            }
        }
    }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(if (pack != null) t("Edit pack") else t("New pack")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                TextInput(name, { name = it }, Modifier.fillMaxWidth().testTag("pack-name"), label = t("Name"), limit = NAME_LIMIT)
                PackPictureNotice()
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(Space.s),
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) {
                    if (chosen == null) kept?.let { PackArtwork(client, it, null, Modifier.size(40.dp), "pack-face") }
                    OutlinedButton(
                        onClick = {
                            try {
                                picking.launch("image/*")
                            } catch (_: ActivityNotFoundException) {
                                problem = t("That picture could not be read.")
                            }
                        },
                        enabled = !busy,
                        modifier = Modifier.testTag("pack-picture-pick").semantics { stateDescription = packPictureNotice },
                    ) { Text(chosen?.filename ?: t("Picture (optional)")) }
                    if (chosen != null || kept != null) {
                        TextButton(
                            onClick = {
                                chosen = null
                                kept = null
                            },
                            enabled = !busy,
                            modifier = Modifier.testTag("pack-picture-remove"),
                        ) { Text(t("Remove picture")) }
                    }
                }
                TextInput(
                    credit,
                    { credit = it },
                    Modifier.fillMaxWidth().testTag("pack-credit"),
                    label = t("Credit (optional)"),
                    supporting = t("Who made the pictures, or where they are from."),
                    limit = CREDIT_LIMIT,
                )
                SectionHeader(t("What it is for"), Modifier.outset(), tone = HeaderTone.Primary)
                for ((use, word) in packUses()) {
                    ListRow(
                        word,
                        Modifier.outset().testTag("pack-use-$use"),
                        leading = Leading.Radio(usage == use) { usage = use },
                        density = RowDensity.Compact,
                        wrap = true,
                    )
                }
                problem?.let { ErrorText(it) }
                if (pack != null) {
                    DangerTextButton(onClick = onDelete, modifier = Modifier.testTag("pack-delete"), enabled = !busy) { Text(t("Delete pack")) }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = ::save, enabled = name.isNotBlank() && !busy, modifier = Modifier.testTag("pack-save")) {
                Text(if (pack != null) t("Save") else t("Make"))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss, enabled = !busy) { Text(t("Cancel")) } },
    )
}
