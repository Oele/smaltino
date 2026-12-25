package net.oele.smaltino

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Process
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * What another app handed over to be sent on: words, files in the order they were given, or
 * both. (Each is one of its own, never equal to another: the same files shared again are asked
 * about again.) With [shortcut], the ID of the conversation chosen for it in Android's share sheet
 * ([ShareShortcuts]), as the other app says.
 */
class Shared(val text: String?, val files: List<Uri>, val shortcut: String? = null)

/** Whether this is something shared: one thing, or several files together. */
internal val Intent.isShare: Boolean
    get() = action == Intent.ACTION_SEND || action == Intent.ACTION_SEND_MULTIPLE

/**
 * [uri] where the app that shares it lends it; else none, in its place among the others, to be
 * told of as one that cannot be read. What smaltino may read by a permission of its own (the
 * device's photos), the sharer need not have a right to. Android notes no loan of what any app
 * may read, nor of smaltino's own, shared from one of its conversations to another.
 */
private fun Context.lent(uri: Uri): Uri = try {
    fun open() = packageManager.resolveContentProvider(uri.authority.orEmpty(), 0)?.let { from ->
        uri.authority == "$packageName.files" || from.exported && from.readPermission == null && from.pathPermissions.isNullOrEmpty()
    } == true
    val lent = uri.scheme == ContentResolver.SCHEME_CONTENT &&
        (checkUriPermission(uri, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED || open())
    if (lent) uri else Uri.EMPTY
} catch (_: RuntimeException) {
    Uri.EMPTY
}

/**
 * What was shared with this intent; null where there is nothing in it. The files as the sharer
 * put them, from the extras, or from the clip where they are in that alone (Android puts them
 * in both).
 */
internal fun Intent.readShare(context: Context): Shared? {
    val text = getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.takeIf { it.isNotBlank() }
    // (Not read as a list of addresses: what the list holds is not looked at, before Android 13.)
    @Suppress("DEPRECATION")
    val streams = extras?.get(Intent.EXTRA_STREAM)
    val files = when {
        streams is Uri -> listOf(streams)
        streams is ArrayList<*> && action == Intent.ACTION_SEND_MULTIPLE -> streams.map { it as? Uri ?: Uri.EMPTY }
        else -> clipData?.let { clip ->
            (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
        }.orEmpty()
    }
    if (files.isEmpty() && text == null) return null
    val shortcut = getStringExtra(Intent.EXTRA_SHORTCUT_ID)?.takeIf { it.startsWith(ShareShortcuts.PREFIX) && it.length < 100 }
    return Shared(text, (if (action == Intent.ACTION_SEND) files.take(1) else files).map { context.lent(it) }, shortcut)
}

/** What was shared, laid ready in the box of the one conversation chosen for it, by its account and room ID. */
data class Laid(val account: String, val roomId: String, val shared: Shared)

/**
 * What was shared to the app from another one ("Share" there, smaltino chosen), while it
 * waits for the user to say which conversations it is for ([waiting], ui/SendTo.kt). To
 * several, it is sent at once; to one, that conversation opens with it laid ready ([laid]):
 * the conversation takes it into its box, where it can still be changed or left unsent.
 */
object Sharing {
    val waiting = MutableStateFlow<Shared?>(null)
    val laid = MutableStateFlow<Laid?>(null)
}
