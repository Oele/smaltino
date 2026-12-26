package net.oele.smaltino.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentResolver
import android.content.Context
import android.database.Cursor
import android.graphics.drawable.Drawable
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns
import android.util.Base64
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.EmojiFile
import net.oele.smaltino.core.EmojiZipPreview
import net.oele.smaltino.t

private const val IMPORT_LIMIT = 16 * 1024 * 1024
private const val ENTRY_LIMIT = 2048
private const val PATH_LIMIT = 1024
private const val PACK_NAME_LIMIT = 80

internal sealed interface EmojiSelection {
    class Zip(val uri: Uri) : EmojiSelection
    sealed interface Files : EmojiSelection
    class Pictures(val uris: List<Uri>) : Files
    class Folder(val tree: Uri) : Files
    class Paste(val read: suspend () -> List<EmojiFile>) : Files
}

/** Read a document once. The provider may not know its size, or change it between reads. */
private suspend fun readDocument(resolver: ContentResolver, uri: Uri, remaining: Int): Pair<String?, ByteArray> {
    currentCoroutineContext().ensureActive()
    if (!givenByAnotherApp(uri)) throw IOException()
    val filename = runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            val column = it.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (column >= 0 && it.moveToFirst()) it.getString(column) else null
        }
    }.getOrNull()
    return filename to readBytes(resolver.openInputStream(uri), remaining)
}

private suspend fun readBytes(stream: InputStream?, remaining: Int): ByteArray {
    val bytes = ByteArrayOutputStream()
    stream?.use { source ->
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        while (true) {
            currentCoroutineContext().ensureActive()
            val left = remaining - bytes.size()
            val n = source.read(buffer, 0, minOf(buffer.size, left + 1))
            if (n < 0) break
            if (n == 0 || n > left) throw IOException()
            bytes.write(buffer, 0, n)
        }
    } ?: throw IOException()
    return bytes.toByteArray()
}

private suspend fun readPictures(resolver: ContentResolver, uris: List<Uri>): List<EmojiFile> {
    if (uris.size !in 1..ENTRY_LIMIT) throw IOException()
    var remaining = IMPORT_LIMIT
    return uris.map { uri ->
        val (name, bytes) = readDocument(resolver, uri, remaining)
        remaining -= bytes.size
        // Never suggest a URI as a shortcode. Core counts missing names and pictures that are too large as skipped.
        EmojiFile(name?.takeIf { it.length <= PATH_LIMIT }.orEmpty(), bytes)
    }
}

private val pastedExtensions = mapOf("image/png" to "png", "image/gif" to "gif", "image/jpeg" to "jpg", "image/webp" to "webp")

private fun pastedName(display: String?, extension: String): String {
    val fallback = "emoji.$extension"
    if (display == null || display.length > PATH_LIMIT || ':' in display) return fallback
    val name = display.substringAfterLast('/').substringAfterLast('\\').trim()
    if (name.startsWith('.') || name.toByteArray().size > PATH_LIMIT || name.any { it.isISOControl() }) return fallback
    val stem = name.substringBeforeLast('.').trim()
    if (name.substringAfterLast('.', "").lowercase() !in pictureExtensions ||
        stem.take(100).none { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' }) return fallback
    return name
}

/**
 * Take the clip once on the user's tap, while this window has focus. Never follow text, links or intents.
 * Keep only external picture references. All provider access happens later on the importer's IO dispatcher.
 */
internal fun pasteEmojiPictures(
    context: Context,
    current: () -> ClipData? = { context.getSystemService(ClipboardManager::class.java)?.primaryClip },
    type: (Uri) -> String? = context.contentResolver::getType,
    query: (Uri, Array<String>) -> Cursor? = { uri, columns -> context.contentResolver.query(uri, columns, null, null, null) },
    open: (Uri) -> InputStream? = context.contentResolver::openInputStream,
): EmojiSelection.Paste {
    val uris = try {
        val clip = current()
        if (clip == null) return EmojiSelection.Paste { emptyList() }
        if (clip.itemCount > ENTRY_LIMIT) throw IOException()
        val description = clip.description
        val pictures = (0 until description.mimeTypeCount).any { index ->
            val mime = description.getMimeType(index).lowercase()
            mime == "image/*" || mime in pastedExtensions
        }
        if (!pictures) emptyList() else {
            (0 until clip.itemCount).mapNotNull { index ->
                val item = clip.getItemAt(index)
                val uri = item.uri ?: return@mapNotNull null
                val authority = uri.authority ?: return@mapNotNull null
                if (item.intent != null || !givenByAnotherApp(uri) || authority.isBlank() || '@' in authority ||
                    authority.equals(context.packageName, true) || authority.startsWith(context.packageName + ".", true)) {
                    return@mapNotNull null
                }
                uri
            }
        }
    } catch (_: Exception) {
        return EmojiSelection.Paste { throw IOException() }
    }
    return EmojiSelection.Paste {
        var remaining = IMPORT_LIMIT
        uris.mapNotNull { uri ->
            currentCoroutineContext().ensureActive()
            val mime = type(uri)?.lowercase() ?: throw IOException()
            val extension = pastedExtensions[mime] ?: return@mapNotNull null
            var name: String? = null
            var expected: Long? = null
            query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE))?.use { row ->
                if (!row.moveToFirst()) throw IOException()
                val display = row.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val size = row.getColumnIndex(OpenableColumns.SIZE)
                if (display >= 0) name = row.getString(display)
                if (size >= 0 && !row.isNull(size)) expected = row.getLong(size).takeIf { it >= 0 }
            }
            val length = expected
            if (length != null && length > remaining) throw IOException()
            val bytes = readBytes(open(uri), remaining)
            if (length != null && length != bytes.size.toLong()) throw IOException()
            remaining -= bytes.size
            EmojiFile(pastedName(name, extension), bytes)
        }
    }
}

private class FolderPicture(val path: String, val id: String, val expected: Long?) : Comparable<FolderPicture> {
    private val utf8 = path.toByteArray()

    override fun compareTo(other: FolderPicture): Int {
        for (i in 0 until minOf(utf8.size, other.utf8.size)) {
            val difference = (utf8[i].toInt() and 255) - (other.utf8[i].toInt() and 255)
            if (difference != 0) return difference
        }
        return utf8.size - other.utf8.size
    }
}

private val pictureExtensions = setOf("png", "jpg", "jpeg", "gif", "webp")

/** Only names come from display columns. Opaque IDs are used solely with the selected tree's provider. */
internal suspend fun readEmojiFolder(
    tree: Uri,
    query: (Uri, Array<String>) -> Cursor?,
    open: (Uri) -> InputStream?,
): List<EmojiFile> {
    if (!givenByAnotherApp(tree) || tree.authority.isNullOrEmpty() ||
        !DocumentsContract.isTreeUri(tree) || tree.pathSegments.size != 2) throw IOException()
    val root = DocumentsContract.getTreeDocumentId(tree)
    if (root.isEmpty()) throw IOException()
    val columns = arrayOf(
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
        Document.COLUMN_FLAGS, Document.COLUMN_SIZE,
    )
    val directories = ArrayDeque<Pair<String, String>>()
    directories.add(root to "")
    val seen = mutableSetOf(root)
    val pictures = mutableListOf<FolderPicture>()
    var entries = ENTRY_LIMIT
    var declared = IMPORT_LIMIT.toLong()
    while (directories.isNotEmpty()) {
        currentCoroutineContext().ensureActive()
        val (id, prefix) = directories.removeFirst()
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
        val rows = query(children, columns) ?: throw IOException()
        rows.use {
            val count = rows.count
            if (count !in 0..entries || rows.extras.getBoolean(DocumentsContract.EXTRA_LOADING) ||
                rows.extras.getString(DocumentsContract.EXTRA_ERROR) != null) throw IOException()
            entries -= count
            val names = mutableSetOf<String>()
            val identifier = rows.getColumnIndexOrThrow(Document.COLUMN_DOCUMENT_ID)
            val display = rows.getColumnIndexOrThrow(Document.COLUMN_DISPLAY_NAME)
            val type = rows.getColumnIndexOrThrow(Document.COLUMN_MIME_TYPE)
            val flags = rows.getColumnIndexOrThrow(Document.COLUMN_FLAGS)
            val size = rows.getColumnIndex(Document.COLUMN_SIZE)
            repeat(count) {
                currentCoroutineContext().ensureActive()
                if (!rows.moveToNext()) throw IOException()
                val name = rows.getString(display) ?: throw IOException()
                if (name.isEmpty() || name.length > PATH_LIMIT || name.startsWith('.') || name == "__MACOSX" ||
                    name.any { it == '/' || it == '\\' || it == ':' || it == '\u0000' }) return@repeat
                val path = prefix + name
                if (path.toByteArray().size > PATH_LIMIT) return@repeat
                val mime = rows.getString(type) ?: throw IOException()
                val directory = mime == Document.MIME_TYPE_DIR
                if (!directory) {
                    val extension = name.substringAfterLast('.', "")
                    if (extension.any { it.code > 127 } || extension.lowercase() !in pictureExtensions) return@repeat
                }
                val properties = rows.getInt(flags)
                if (properties and Document.FLAG_VIRTUAL_DOCUMENT != 0 || mime.startsWith("inode/", ignoreCase = true) ||
                    mime.contains("symlink", ignoreCase = true) || mime.contains("symbolic-link", ignoreCase = true)) return@repeat
                val child = rows.getString(identifier) ?: throw IOException()
                // Incomplete documents, cycles and ambiguous paths must not give a partial preview.
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && properties and Document.FLAG_PARTIAL != 0) throw IOException()
                if (child.isEmpty() || !seen.add(child) || !names.add(name)) throw IOException()
                if (directory) {
                    directories.add(child to "$path/")
                } else {
                    val expected = if (size >= 0 && !rows.isNull(size)) rows.getLong(size).takeIf { it >= 0 } else null
                    if (expected != null) {
                        if (expected > declared) throw IOException()
                        declared -= expected
                    }
                    pictures.add(FolderPicture(path, child, expected))
                }
            }
        }
    }
    var remaining = IMPORT_LIMIT
    return pictures.sorted().map { picture ->
        currentCoroutineContext().ensureActive()
        val uri = DocumentsContract.buildDocumentUriUsingTree(tree, picture.id)
        val bytes = readBytes(open(uri), remaining)
        // A provider can stop early without reporting an error, or replace a file after listing it.
        if (picture.expected != null && bytes.size.toLong() != picture.expected) throw IOException()
        remaining -= bytes.size
        EmojiFile(picture.path, bytes)
    }
}

private suspend fun readFiles(resolver: ContentResolver, selection: EmojiSelection.Files): List<EmojiFile> =
    when (selection) {
        is EmojiSelection.Pictures -> readPictures(resolver, selection.uris)
        is EmojiSelection.Paste -> selection.read()
        is EmojiSelection.Folder -> readEmojiFolder(
            selection.tree,
            { uri, columns -> resolver.query(uri, columns, null, null, null) },
            resolver::openInputStream,
        )
    }

private class PreparedImport(
    val title: String,
    val preview: EmojiZipPreview,
    val importPack: suspend (String, List<String>) -> UInt,
)

/** A new room pack. Only the preview's exact bytes and names can be confirmed. */
@Composable
internal fun EmojiImportDialog(
    client: Client,
    roomId: String,
    selection: EmojiSelection,
    onAdded: () -> Unit,
    onCancel: () -> Unit,
) {
    val resolver = LocalContext.current.contentResolver
    val scope = rememberCoroutineScope()
    val pictures = selection is EmojiSelection.Files
    val folder = selection is EmojiSelection.Folder
    val pasted = selection is EmojiSelection.Paste
    var name by remember { mutableStateOf("") }
    var ready by remember { mutableStateOf<PreparedImport?>(null) }
    var importing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(selection) {
        try {
            val prepared = withContext(Dispatchers.Default) {
                when (selection) {
                    is EmojiSelection.Zip -> {
                        val (display, bytes) = withContext(Dispatchers.IO) { readDocument(resolver, selection.uri, IMPORT_LIMIT) }
                        val filename = display ?: selection.uri.lastPathSegment?.substringAfterLast('/').orEmpty()
                        val suggested = filename.substringBeforeLast('.').trim().ifBlank { t("Emoji") }
                        PreparedImport(suggested, client.previewEmojiZip(roomId, bytes)) { title, names ->
                            client.importEmojiZip(roomId, title, bytes, names)
                        }
                    }
                    is EmojiSelection.Files -> {
                        val files = withContext(Dispatchers.IO) { readFiles(resolver, selection) }
                        if (files.isEmpty()) null else {
                            PreparedImport(t("Emoji"), client.previewEmojiFiles(roomId, files)) { title, names ->
                                client.importEmojiFiles(roomId, title, files, names)
                            }
                        }
                    }
                }
            }
            backOnMain {
                if (prepared == null || prepared.preview.images.isEmpty()) {
                    problem = when {
                        pasted -> t("No usable pictures on the clipboard.")
                        folder -> t("No usable pictures in this folder.")
                        pictures -> t("No usable pictures selected.")
                        else -> t("No usable pictures in this ZIP.")
                    }
                }
                if (prepared == null) return@backOnMain
                name = prepared.title
                ready = prepared
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            backOnMain {
                problem = when {
                    pasted -> t("Could not paste pictures. Check access and copy up to 16 MiB of pictures.")
                    folder -> t("Could not read the folder. Check access and select up to 16 MiB of pictures.")
                    pictures -> t("Could not read the pictures. Check the format and size (up to 16 MiB in total).")
                    else -> t("Could not read the ZIP. Check the format and size (up to 16 MiB).")
                }
            }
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
                    selected.importPack(title, selected.preview.images.map { it.name })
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
        title = {
            Text(
                when {
                    pasted -> t("Paste pictures")
                    folder -> t("Import folder")
                    pictures -> t("Import pictures")
                    else -> t("Import ZIP")
                },
            )
        },
        text = {
            when {
                error != null -> Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    ErrorText(error, urgent = true)
                    if (preview == null || preview.images.isEmpty()) {
                        count?.let { Text(it) }
                        Text(
                            if (pictures) t("PNG, GIF, JPEG or WebP up to 1 MiB each, or 4 MiB if it moves. Select up to 16 MiB in total.")
                            else t("PNG, GIF, JPEG or WebP up to 1 MiB each, or 4 MiB if it moves. ZIP up to 16 MiB.")
                        )
                    }
                }
                importing -> LoadingInline(words = t("Importing emoji…"))
                preview == null -> LoadingInline(words = if (pictures) t("Reading pictures…") else t("Reading ZIP…"))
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
                TextButton(
                    onClick = ::confirm,
                    enabled = !importing && validTitle,
                    modifier = Modifier.testTag("emoji-zip-import").semantics { stateDescription = packPictureNotice },
                ) {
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
    val picture by produceState<Drawable?>(null, base64) {
        value = null
        val decoded = withContext(Dispatchers.Default) {
            decodePackPicture(Base64.decode(base64, Base64.DEFAULT), 96)
        }
        backOnMain { value = decoded }
    }
    Box(Modifier.size(32.dp)) {
        picture?.let { PackDrawing(it, null, Modifier.matchParentSize().testTag("emoji-zip-picture")) }
    }
}
