package net.oele.smaltino.ui

import android.content.Context
import androidx.compose.runtime.mutableStateMapOf
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.Mention
import net.oele.smaltino.core.PackImage
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * What was written in a conversation and not sent: kept on this device, for each
 * conversation by itself, so that it is there again when the conversation is opened
 * again, also after a new start of the app. Signing out removes all of it.
 */
class Drafts(context: Context, private val userId: String) {
    private val app = context.applicationContext
    private val kept = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    operator fun get(roomId: String): String = kept.getString("$userId $roomId", null).orEmpty()

    operator fun set(roomId: String, words: String) {
        if (words == this[roomId]) return
        kept.edit().apply { if (words.isBlank()) remove("$userId $roomId") else putString("$userId $roomId", words) }.apply()
    }

    /**
     * The people named in what was written: who each is, and the words that stand for them.
     * Kept with the words, so that a name chosen from those offered is still a mention when
     * the conversation is opened again.
     */
    fun mentions(roomId: String): List<Mention> {
        val stored = kept.getString("$userId $roomId$NAMED", null) ?: return emptyList()
        return try {
            val all = JSONArray(stored)
            (0 until all.length()).map { all.getJSONObject(it) }.map { Mention(it.getString("user"), it.getString("text")) }
        } catch (_: JSONException) {
            emptyList()
        }
    }

    fun keepMentions(roomId: String, mentions: List<Mention>) {
        val all = JSONArray()
        for (one in mentions) all.put(JSONObject().put("user", one.userId).put("text", one.text))
        kept.edit().apply { if (mentions.isEmpty()) remove("$userId $roomId$NAMED") else putString("$userId $roomId$NAMED", all.toString()) }.apply()
    }

    /**
     * What lies ready to be sent in a conversation beside its words: files and stickers, as
     * far as this run of the app knows them yet (see [restored]). They are kept on the device
     * too, and are there again when one comes back to the conversation, also after a new
     * start of the app ([LaidReadyKept]).
     */
    fun laidReady(roomId: String): LaidReady = LaidReadyKept.of("$userId $roomId")

    /**
     * What lies ready in a conversation once what was kept of it from an earlier run of the
     * app has been read back (at once, after the first time): what the box does not hold yet
     * goes before what it does.
     */
    suspend fun restored(roomId: String): LaidReady = LaidReadyKept.restore(app, "$userId $roomId")

    /** The next correction in a conversation that could not be sent, if any: see [giveBack]. */
    fun correction(roomId: String): Draft.Edit? = corrections["$userId $roomId"]?.firstOrNull()

    /**
     * Keeps the new words of a message that could not be sent, for as long as this run of the
     * app: the conversation's box takes them up again once it is free ([taken]).
     */
    fun giveBack(roomId: String, correction: Draft.Edit) {
        val of = "$userId $roomId"
        corrections[of] = corrections[of].orEmpty() + correction
    }

    fun taken(roomId: String, correction: Draft.Edit) {
        val of = "$userId $roomId"
        val rest = corrections[of].orEmpty() - correction
        if (rest.isEmpty()) corrections.remove(of) else corrections[of] = rest
    }

    fun keep(roomId: String, laid: LaidReady) = LaidReadyKept.keep(app, "$userId $roomId", laid)

    companion object {
        private const val FILE = "drafts"

        /** After the conversation's key: the key of the people named in its draft. */
        private const val NAMED = " named"

        /** The corrections that could not be sent, by conversation, in the order in which they were made. */
        private val corrections = mutableStateMapOf<String, List<Draft.Edit>>()

        /** Forgets every draft: nobody is signed in any more. */
        fun forget(context: Context) {
            corrections.clear()
            context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().clear().apply()
            LaidReadyKept.forget(context.applicationContext)
        }

        /** Forgets what lies ready in a room and in its threads: `userId` left it for good. */
        fun left(context: Context, userId: String, roomId: String) = LaidReadyKept.left(context.applicationContext, "$userId $roomId")
    }
}

/** Files and stickers that lie ready to be sent. */
class LaidReady(val files: List<Attachment> = emptyList(), val stickers: List<PackImage> = emptyList())
