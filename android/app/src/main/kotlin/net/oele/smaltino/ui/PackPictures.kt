package net.oele.smaltino.ui

import android.content.Context
import android.net.Uri
import java.io.IOException
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.EmojiFile
import net.oele.smaltino.t

/** Of how many pictures it is said why they did not go into a pack. */
private const val REASONS = 3

/**
 * Puts the pictures chosen into a pack, one after the other ([put]), each named after its file,
 * without what follows its last dot; [put] also has the file's whole name, by which one that is
 * refused is named. One that cannot go into a pack does not keep the others out. Returns what
 * is to be said at the end: nothing where all are in, which shows; else how many are, and why
 * another is not. As the web's packPictures.ts and iOS's PackPictures.swift.
 */
internal suspend fun putPictures(context: Context, uris: List<Uri>, put: suspend (EmojiFile, String) -> Unit): String? {
    val problems = mutableListOf<String>()
    var added = 0
    for (uri in uris) {
        try {
            val read = readForPack(context, uri)
            put(EmojiFile(read.name.substringBeforeLast('.').ifEmpty { read.name }, read.bytes), read.name)
            added += 1
        } catch (_: IOException) {
            problems += t("That picture could not be read.")
        } catch (e: ClientException) {
            problems += errorWords(e)
            // Anything else (no connection, no longer allowed) is as wrong for the next.
            if (e !is ClientException.PictureRefused) break
        }
    }
    if (uris.size == 1 || problems.isEmpty()) return problems.firstOrNull()
    val said = listOf(t("Pictures added: {n} of {all}.", "n" to added, "all" to uris.size)) + problems.take(REASONS)
    return said.joinToString(" ") + if (problems.size > REASONS) " …" else ""
}
