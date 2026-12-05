package net.oele.smaltino.ui

import android.content.Context

/**
 * The rooms the reader chose the reading view for (Room.kt, [ReaderRow]): kept on this
 * device, as on the web in the browser. Signing out forgets them with the rest.
 */
object Reading {
    private const val FILE = "reading"

    private fun kept(context: Context) = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    fun isOn(context: Context, roomId: String): Boolean = kept(context).getBoolean(roomId, false)

    fun set(context: Context, roomId: String, on: Boolean) {
        kept(context).edit().apply { if (on) putBoolean(roomId, true) else remove(roomId) }.apply()
    }

    fun forget(context: Context) {
        kept(context).edit().clear().apply()
    }
}
