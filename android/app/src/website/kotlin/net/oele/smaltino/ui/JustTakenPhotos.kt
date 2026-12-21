package net.oele.smaltino.ui

import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import androidx.annotation.VisibleForTesting
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import net.oele.smaltino.FreshPhoto
import net.oele.smaltino.JustTaken

/*
 * The photo just taken, in the website build (Distribution.kt's JustTaken): the newest photo
 * in the camera's folder of the device (DCIM, where camera apps put what they take; not its
 * screenshots), if it was added in the last two minutes and has not been offered before. Only
 * with all the photos allowed (RecentPhotos.kt asks for them, as the attach panel first opens;
 * nothing here asks): with some allowed, a photo taken since is not among them. Each one
 * offered is remembered on the device, for every conversation and over a new start of the
 * app, so that it is offered once. Google Play's build has none of this.
 */
object JustTakenPhotos : JustTaken {
    /** How long after it is added a photo still counts as just taken. */
    private const val FRESH_MS = 2 * 60 * 1000L

    /** How many offered photos are remembered: the last few are enough. */
    private const val REMEMBERED = 20

    /** For the tests: added to the time now, to make a photo older than it is. */
    @VisibleForTesting
    @Volatile
    var laterForTests = 0L

    override suspend fun find(context: Context): FreshPhoto? = withContext(Dispatchers.IO) {
        if (RecentMedia.access(context) != PhotoAccess.ALL) return@withContext null
        val since = (System.currentTimeMillis() + laterForTests - FRESH_MS) / 1000
        // The camera's folder: RELATIVE_PATH from Android 10, before it the file's own path.
        val folder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) MediaStore.MediaColumns.RELATIVE_PATH else MediaStore.MediaColumns.DATA
        val camera = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) "DCIM/%" else "%/DCIM/%"
        val where = "${MediaStore.MediaColumns.DATE_ADDED} >= ? AND $folder LIKE ? AND $folder NOT LIKE ?"
        val values = arrayOf(since.toString(), camera, "%Screenshots%")
        val order = "${MediaStore.MediaColumns.DATE_ADDED} DESC, ${MediaStore.MediaColumns._ID} DESC"
        val images = MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val columns = arrayOf(MediaStore.MediaColumns._ID)
        val found = try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                context.contentResolver.query(
                    images,
                    columns,
                    Bundle().apply {
                        putString(ContentResolver.QUERY_ARG_SQL_SELECTION, where)
                        putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, values)
                        putString(ContentResolver.QUERY_ARG_SQL_SORT_ORDER, order)
                        putInt(ContentResolver.QUERY_ARG_LIMIT, 1)
                    },
                    null,
                )
            } else {
                context.contentResolver.query(images, columns, where, values, "$order LIMIT 1")
            }
        } catch (_: RuntimeException) {
            // Taken away in the meantime, or a store that will not answer: nothing to offer.
            null
        }
        val newest = found?.use { row -> if (row.moveToFirst()) row.getLong(0) else null } ?: return@withContext null
        if (newest in offered(context)) return@withContext null
        FreshPhoto(newest, ContentUris.withAppendedId(images, newest))
    }

    override suspend fun picture(context: Context, photo: FreshPhoto): ImageBitmap? =
        RecentMedia.thumbnail(context, RecentItem(photo.id, photo.uri, video = false, length = null))

    override fun offered(context: Context, photo: FreshPhoto) {
        val now = (offered(context) - photo.id + photo.id).takeLast(REMEMBERED)
        prefs(context).edit().putString(OFFERED, now.joinToString(",")).apply()
    }

    private fun offered(context: Context): List<Long> =
        prefs(context).getString(OFFERED, null).orEmpty().split(',').mapNotNull { it.toLongOrNull() }

    // (The same as the strip's, whose permission this goes by.)
    private fun prefs(context: Context) = context.getSharedPreferences("photos", Context.MODE_PRIVATE)

    private const val OFFERED = "offered"
}
