package net.oele.smaltino.ui

import android.content.ContentResolver
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Base64
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.EmojiZipPreview
import net.oele.smaltino.t

private const val ZIP_LIMIT = 16 * 1024 * 1024
private const val PACK_NAME_LIMIT = 80

/** Read the document once. The provider may not know its size, or change it between reads. */
private suspend fun readZip(resolver: ContentResolver, uri: Uri): Pair<String, ByteArray> {
    if (!givenByAnotherApp(uri)) throw IOException()
    val filename = runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    }.getOrNull() ?: uri.lastPathSegment?.substringAfterLast('/').orEmpty()
    val bytes = ByteArrayOutputStream()
    resolver.openInputStream(uri)?.use { source ->
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        while (true) {
            currentCoroutineContext().ensureActive()
            val n = source.read(buffer)
            if (n < 0) break
            if (bytes.size() + n > ZIP_LIMIT) throw IOException()
            bytes.write(buffer, 0, n)
        }
    } ?: throw IOException()
    val name = filename.substringBeforeLast('.').trim().ifBlank { t("Emoji") }
    return name to bytes.toByteArray()
}

private class PreparedZip(val bytes: ByteArray, val preview: EmojiZipPreview)

/** A new room pack. Only the preview's exact bytes and names can be confirmed. */
@Composable
internal fun EmojiZipDialog(client: Client, roomId: String, uri: Uri, onAdded: () -> Unit, onCancel: () -> Unit) {
    val resolver = LocalContext.current.contentResolver
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    var ready by remember { mutableStateOf<PreparedZip?>(null) }
    var importing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(uri) {
        try {
            val (suggested, bytes) = withContext(Dispatchers.IO) { readZip(resolver, uri) }
            val preview = withContext(Dispatchers.Default) { client.previewEmojiZip(roomId, bytes) }
            backOnMain {
                if (preview.images.isEmpty()) problem = t("No usable pictures in this ZIP.")
                name = suggested
                ready = PreparedZip(bytes, preview)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            backOnMain { problem = t("Could not read the ZIP. Check the format and size (up to 16 MiB).") }
        }
    }

    val title = name.trim()
    val tooLong = title.codePointCount(0, title.length) > PACK_NAME_LIMIT
    val validTitle = title.isNotEmpty() && !tooLong
    fun confirm() {
        val selected = ready ?: return
        if (importing || problem != null || !validTitle) return
        importing = true
        scope.launch {
            try {
                withContext(Dispatchers.Default) {
                    client.importEmojiZip(roomId, title, selected.bytes, selected.preview.images.map { it.name })
                }
                backOnMain { onAdded() }
            } catch (_: ClientException) {
                backOnMain {
                    problem = t("Could not finish importing. Check the room’s emoji before trying again.")
                    importing = false
                }
            }
        }
    }

    fun close() {
        if (importing) return
        // A failed import may already have written some packs. Refresh the picker.
        if (problem != null && ready?.preview?.images?.isNotEmpty() == true) onAdded() else onCancel()
    }

    val preview = ready?.preview
    val count = preview?.let { t("Ready to import {count} emoji. Skipped {skipped}.", "count" to it.images.size, "skipped" to it.skipped) }
    val error = problem
    AlertDialog(
        onDismissRequest = ::close,
        title = { Text(t("Import ZIP")) },
        text = {
            when {
                error != null -> Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    ErrorText(error, urgent = true)
                    if (preview == null || preview.images.isEmpty()) {
                        count?.let { Text(it) }
                        Text(t("PNG, GIF, JPEG or WebP up to 1 MiB each. ZIP up to 16 MiB."))
                    }
                }
                importing -> LoadingInline(words = t("Importing emoji…"))
                preview == null -> LoadingInline(words = t("Reading ZIP…"))
                else -> LazyColumn(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    item {
                        TextInput(
                            name, { name = it }, Modifier.fillMaxWidth().testTag("emoji-zip-name"),
                            label = t("Pack name"), error = if (tooLong) t("Use up to 80 characters.") else null,
                        )
                    }
                    item { Text(t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them.")) }
                    item { Text(count.orEmpty()) }
                    items(preview.images) { image ->
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                            PreviewImage(image.base64)
                            Text(":${image.name}:")
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (preview != null && error == null) {
                TextButton(onClick = ::confirm, enabled = !importing && validTitle, modifier = Modifier.testTag("emoji-zip-import")) {
                    Text(t("Import"))
                }
            }
        },
        dismissButton = {
            TextButton(onClick = ::close, enabled = !importing) { Text(if (error == null) t("Cancel") else t("Close")) }
        },
    )
}

/** Only decode the visible rows, at thumbnail size even for a large compressed picture. */
@Composable
private fun PreviewImage(base64: String) {
    val picture by produceState<ImageBitmap?>(null, base64) {
        val decoded = withContext(Dispatchers.Default) {
            val bytes = Base64.decode(base64, Base64.DEFAULT)
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            val options = BitmapFactory.Options().apply {
                inSampleSize = Integer.highestOneBit(maxOf(1, maxOf(bounds.outWidth, bounds.outHeight) / 96))
            }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
        }
        backOnMain { value = decoded }
    }
    Box(Modifier.size(32.dp)) {
        picture?.let { Image(it, contentDescription = null, modifier = Modifier.matchParentSize().testTag("emoji-zip-picture")) }
    }
}
