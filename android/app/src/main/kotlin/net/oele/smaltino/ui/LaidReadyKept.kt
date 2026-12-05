package net.oele.smaltino.ui

import android.content.Context
import android.util.Log
import androidx.annotation.VisibleForTesting
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.Collections
import java.util.IdentityHashMap
import java.util.UUID
import java.util.concurrent.Executors
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.suspendCancellableCoroutine
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.PackImage
import net.oele.smaltino.core.Thumbnail
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * The files and stickers laid ready beside the words of a draft ([Drafts.laidReady]), kept on
 * the device: there again, in the same order, after a new start of the app. As
 * on the web (drafts.ts) and on iOS (LaidReady, Attachments.swift).
 *
 * Each file's bytes, and those of its small version, lie in a folder of the app's own for
 * its conversation: files/drafts/<hash of the conversation's key>/<the file's own key>. The
 * bytes the app read when the file was picked, that is, not the address it was picked by,
 * which the app that lent it may stop lending after a new start. What lies ready in each
 * conversation, in order, with all else that the files and stickers carry, is a list of its
 * own in the shared preferences `laid-ready`. Written as it changes, by a thread of its own,
 * one thing after the other; read back when a conversation is first opened in a run of the
 * app.
 *
 * At most [CAP] is kept, the newest first: what does not fit lies ready for as long as the
 * app runs, as everything did before. Taken out, sent, or in a room that was left for good,
 * a thing is no longer kept; signing out removes all of it.
 */
internal object LaidReadyKept {
    /**
     * How much of what lies ready is kept, in all. A homeserver takes a file of up to 50 or
     * 100 MB (Synapse's default is 50 MB): this holds several of the largest a server takes,
     * across all conversations, and is a small part of a device's storage. As on the web.
     */
    const val CAP = 500L * 1024 * 1024

    /** What a sticker counts for: only its address and its words are kept. */
    private const val STICKER_SIZE = 1024L
    private const val LISTS = "laid-ready"
    private const val FOLDER = "drafts"
    private const val TAG = "smaltino-drafts"

    /** A thing laid ready, as it is kept: its own key, when it was laid ready, and its size. */
    private class Kept(val id: String, val laid: Long, val size: Long)

    /** A thing in a conversation's list: what is known of it there, and the rest of what it carries. */
    private class Entry(val kept: Kept, val about: JSONObject)

    /** What is kept of a conversation, in order: its files, and its stickers. */
    private class Listed(val files: List<Entry>, val stickers: List<Entry>) {
        val ids get() = (files + stickers).map { it.kept.id }
    }

    /** A thing that lies ready or is kept: in this run (`thing`), or only on the device (`entry`). */
    private class Thing(val kept: Kept, val thing: Any?, val entry: Entry?)

    // All of what follows is read and written under `lock`; the device's storage by `disk` only.
    private val lock = Any()

    /** What lies ready, by conversation: what the app shows. */
    private val ready = HashMap<String, LaidReady>()

    /** How each file and sticker that lies ready is kept, by the very object. */
    private val keptAs = IdentityHashMap<Any, Kept>()

    /** What the device keeps, by conversation; read once a run, when first wanted. */
    private var lists: HashMap<String, Listed>? = null

    /** The conversations whose kept things are taken up into what lies ready: there, it says what is kept. */
    private val restored = HashSet<String>()

    /** Raised by signing out: what was being read before is let go of. */
    private var era = 0

    private val disk = Executors.newSingleThreadExecutor { Thread(it, "laid-ready").apply { isDaemon = true } }

    fun of(conversation: String): LaidReady = synchronized(lock) { ready[conversation] ?: LaidReady() }

    fun keep(context: Context, conversation: String, laid: LaidReady) = synchronized(lock) {
        listed(context)
        if (laid.files.isEmpty() && laid.stickers.isEmpty()) ready.remove(conversation) else ready[conversation] = laid
        val now = System.currentTimeMillis()
        for (file in laid.files) keptAs.getOrPut(file) { Kept(UUID.randomUUID().toString(), now, sizeOf(file)) }
        for (sticker in laid.stickers) keptAs.getOrPut(sticker) { Kept(UUID.randomUUID().toString(), now, STICKER_SIZE) }
        bringInLine(context)
    }

    /**
     * What lies ready in a conversation once what was kept of it from an earlier run has been
     * read back, before whatever was laid ready there since. At once after the first time.
     */
    suspend fun restore(context: Context, conversation: String): LaidReady {
        val (kept, began) = synchronized(lock) {
            if (conversation in restored) return ready[conversation] ?: LaidReady()
            listed(context)[conversation] to era
        }
        // After whatever is being written now.
        val read = if (kept == null) null else onDisk { readBack(context, conversation, kept) }
        synchronized(lock) {
            if (era != began || conversation in restored) return ready[conversation] ?: LaidReady()
            restored += conversation
            val files = read?.first.orEmpty()
            val stickers = read?.second.orEmpty()
            for ((thing, entry) in files + stickers) keptAs[thing] = entry.kept
            val now = ready[conversation] ?: LaidReady()
            val all = LaidReady(files.map { it.first as Attachment } + now.files, stickers.map { it.first as PackImage } + now.stickers)
            if (all.files.isNotEmpty() || all.stickers.isNotEmpty()) ready[conversation] = all
            // (What could not be read back is taken out of the list.)
            if (kept != null && files.size + stickers.size < kept.files.size + kept.stickers.size) bringInLine(context)
            return all
        }
    }

    /** Forgets what lies ready in a room and in its threads: it was left for good. */
    fun left(context: Context, room: String) = synchronized(lock) {
        val kept = listed(context)
        for (conversation in (ready.keys + kept.keys).filter { it == room || it.startsWith("$room ") }) {
            ready.remove(conversation)
            restored += conversation
        }
        bringInLine(context)
    }

    /** Forgets all that lies ready: nobody is signed in any more. */
    fun forget(context: Context) {
        synchronized(lock) {
            era += 1
            ready.clear()
            keptAs.clear()
            restored.clear()
            lists = HashMap()
        }
        disk.execute {
            context.getSharedPreferences(LISTS, Context.MODE_PRIVATE).edit().clear().commit()
            File(context.filesDir, FOLDER).deleteRecursively()
        }
    }

    /** Waits until all that was asked to be written is. */
    @VisibleForTesting
    fun settled() {
        disk.submit {}.get()
    }

    /** Forgets what this run knows, as a new start of the app would find it: only what the device kept. */
    @VisibleForTesting
    fun startedAnew() {
        settled()
        synchronized(lock) {
            ready.clear()
            keptAs.clear()
            restored.clear()
            lists = null
        }
    }

    private fun sizeOf(file: Attachment) = file.bytes.size.toLong() + (file.thumbnail?.bytes?.size ?: 0)

    private fun folder(context: Context, conversation: String): File {
        val hash = MessageDigest.getInstance("SHA-256").digest(conversation.toByteArray()).joinToString("") { "%02x".format(it) }
        return File(File(context.filesDir, FOLDER), hash.take(32))
    }

    /** What the device keeps, read once a run; and anything in the folder that no list knows of is cleared away. */
    private fun listed(context: Context): HashMap<String, Listed> {
        lists?.let { return it }
        val read = HashMap<String, Listed>()
        for ((conversation, stored) in context.getSharedPreferences(LISTS, Context.MODE_PRIVATE).all) {
            try {
                val list = JSONObject(stored as? String ?: continue)
                fun entries(name: String): List<Entry> {
                    val all = list.optJSONArray(name) ?: return emptyList()
                    return (0 until all.length()).map { all.getJSONObject(it) }.map { Entry(Kept(it.getString("id"), it.getLong("laid"), it.getLong("size")), it) }
                }
                read[conversation] = Listed(entries("files"), entries("stickers"))
            } catch (_: JSONException) {
                // Not understood: dropped at the next write of the conversation, or left alone.
            }
        }
        lists = read
        // (A file written just before the app stopped, and not yet in its list.)
        val known = read.mapKeys { folder(context, it.key).name }.mapValues { (_, listed) -> listed.ids.toSet() }
        disk.execute {
            for (dir in File(context.filesDir, FOLDER).listFiles().orEmpty()) {
                val ids = known[dir.name]
                if (ids == null) dir.deleteRecursively() else dir.listFiles().orEmpty().filter { it.name.removeSuffix(".thumb") !in ids }.forEach { it.delete() }
            }
        }
        return read
    }

    /**
     * Writes what is to be kept, and takes out what is not, in each conversation where that
     * changed. The newest first, as long as they fit; one too large for what room is left is
     * passed over for older, smaller ones.
     */
    private fun bringInLine(context: Context) {
        // What no longer lies ready anywhere is let go of, bytes and all. (Put back after it
        // could not be sent, it is kept anew.)
        val lying = Collections.newSetFromMap(IdentityHashMap<Any, Boolean>())
        for (one in ready.values) {
            lying.addAll(one.files)
            lying.addAll(one.stickers)
        }
        keptAs.keys.retainAll(lying)
        val kept = listed(context)
        val things = HashMap<String, Pair<List<Thing>, List<Thing>>>()
        for (conversation in ready.keys + kept.keys) {
            things[conversation] = if (conversation in restored || conversation !in kept) {
                val laid = ready[conversation] ?: LaidReady()
                laid.files.map { Thing(keptAs.getValue(it), it, null) } to laid.stickers.map { Thing(keptAs.getValue(it), it, null) }
            } else {
                // Not opened in this run: as it was kept.
                val listed = kept.getValue(conversation)
                listed.files.map { Thing(it.kept, null, it) } to listed.stickers.map { Thing(it.kept, null, it) }
            }
        }
        var room = CAP
        val fits = HashSet<String>()
        for (one in things.values.flatMap { it.first + it.second }.sortedByDescending { it.kept.laid }) {
            if (one.kept.size > room) continue
            room -= one.kept.size
            fits += one.kept.id
        }
        for ((conversation, both) in things) {
            val files = both.first.filter { it.kept.id in fits }
            val stickers = both.second.filter { it.kept.id in fits }
            val were = kept[conversation]
            val wereIds = were?.ids.orEmpty()
            val now = (files + stickers).map { it.kept.id }
            if (now == wereIds) continue
            fun entry(one: Thing): Entry = one.entry
                ?: were?.let { (it.files + it.stickers).firstOrNull { e -> e.kept.id == one.kept.id } }
                ?: Entry(one.kept, about(one.kept, one.thing))
            val listed = Listed(files.map(::entry), stickers.map(::entry))
            if (now.isEmpty()) kept.remove(conversation) else kept[conversation] = listed
            val written = files.filter { it.kept.id !in wereIds }.map { it.kept.id to it.thing as Attachment }
            val gone = wereIds.filter { it !in now }
            val list = if (now.isEmpty()) null else JSONObject()
                .put("files", JSONArray(listed.files.map { it.about }))
                .put("stickers", JSONArray(listed.stickers.map { it.about }))
                .toString()
            disk.execute {
                val dir = folder(context, conversation)
                try {
                    for ((id, file) in written) {
                        dir.mkdirs()
                        writeWhole(File(dir, id), file.bytes)
                        file.thumbnail?.let { writeWhole(File(dir, "$id.thumb"), it.bytes) }
                    }
                    context.getSharedPreferences(LISTS, Context.MODE_PRIVATE).edit()
                        .apply { if (list == null) remove(conversation) else putString(conversation, list) }
                        .commit()
                    for (id in gone) {
                        File(dir, id).delete()
                        File(dir, "$id.thumb").delete()
                    }
                    if (list == null) dir.deleteRecursively()
                } catch (e: IOException) {
                    // The device is full, perhaps: what lies ready lasts as long as the app runs.
                    Log.w(TAG, "what lies ready could not be kept", e)
                }
            }
        }
    }

    /** Writes a file whole or not at all: a file half written is not taken for one. */
    private fun writeWhole(to: File, bytes: ByteArray) {
        val part = File(to.parentFile, "${to.name}.part")
        part.writeBytes(bytes)
        if (!part.renameTo(to)) throw IOException("$to could not be written")
    }

    /** All that a file or sticker carries, but the bytes, for its conversation's list. */
    private fun about(kept: Kept, thing: Any?): JSONObject {
        val about = JSONObject().put("id", kept.id).put("laid", kept.laid).put("size", kept.size)
        when (thing) {
            is Attachment -> {
                about.put("filename", thing.filename).put("mime", thing.mime)
                thing.width?.let { about.put("width", it.toLong()) }
                thing.height?.let { about.put("height", it.toLong()) }
                thing.duration?.let { about.put("duration", it.toLong()) }
                thing.caption?.let { about.put("caption", it) }
                thing.voice?.let { loudness -> about.put("voice", JSONArray(loudness.map { it.toDouble() })) }
                thing.thumbnail?.let { about.put("thumbnail", JSONObject().put("mime", it.mime).put("width", it.width.toLong()).put("height", it.height.toLong())) }
            }
            is PackImage -> {
                about.put("name", thing.name).put("url", thing.url).put("body", thing.body)
                thing.mime?.let { about.put("mime", it) }
                thing.width?.let { about.put("width", it.toLong()) }
                thing.height?.let { about.put("height", it.toLong()) }
                thing.size?.let { about.put("packSize", it.toLong()) }
            }
        }
        return about
    }

    private fun JSONObject.number(name: String): Long? = if (has(name) && !isNull(name)) getLong(name) else null

    private fun JSONObject.words(name: String): String? = if (has(name) && !isNull(name)) getString(name) else null

    /** The files and stickers kept of a conversation, each with its entry; those that cannot be read back left out. */
    private fun readBack(context: Context, conversation: String, kept: Listed): Pair<List<Pair<Any, Entry>>, List<Pair<Any, Entry>>> {
        val dir = folder(context, conversation)
        val files = kept.files.mapNotNull { entry ->
            try {
                val about = entry.about
                val thumbnail = about.optJSONObject("thumbnail")?.let {
                    Thumbnail(it.getString("mime"), File(dir, "${entry.kept.id}.thumb").readBytes(), it.getLong("width").toUInt(), it.getLong("height").toUInt())
                }
                val voice = about.optJSONArray("voice")?.let { all -> (0 until all.length()).map { all.getDouble(it).toFloat() } }
                Attachment(
                    about.getString("filename"),
                    about.getString("mime"),
                    File(dir, entry.kept.id).readBytes(),
                    about.number("width")?.toUInt(),
                    about.number("height")?.toUInt(),
                    about.number("duration")?.toULong(),
                    about.words("caption"),
                    thumbnail,
                    voice,
                ) to entry
            } catch (e: IOException) {
                Log.w(TAG, "a file laid ready could not be read back", e)
                null
            } catch (_: JSONException) {
                null
            }
        }
        val stickers = kept.stickers.mapNotNull { entry ->
            try {
                val about = entry.about
                PackImage(
                    about.getString("name"),
                    about.getString("url"),
                    about.getString("body"),
                    about.words("mime"),
                    about.number("width")?.toUInt(),
                    about.number("height")?.toUInt(),
                    about.number("packSize")?.toULong(),
                ) to entry
            } catch (_: JSONException) {
                null
            }
        }
        return files to stickers
    }

    /** Does [work] on the thread that reads and writes the device's storage, after what is waiting there. */
    private suspend fun <T> onDisk(work: () -> T): T = suspendCancellableCoroutine { going ->
        disk.execute {
            try {
                going.resume(work())
            } catch (e: Exception) {
                going.resumeWithException(e)
            }
        }
    }
}
