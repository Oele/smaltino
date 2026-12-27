package net.oele.smaltino

import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.first

/**
 * What was announced lately, shown or not: the event of a message or a ring, the room of an
 * invitation (which has no event here). A push that woke the app keeps it awake until what it
 * was sent for is among these.
 */
class Announced(private val now: () -> Long) {
    private class Said(val what: String, val at: Long)

    private val said = MutableSharedFlow<Said>(replay = 32, extraBufferCapacity = 32)

    fun add(what: String) {
        said.tryEmit(Said(what, now()))
    }

    /**
     * Until `event`, or an invitation to `room`, has been announced. An event may have been long
     * before its push came. A room is one that was invited to just now: of one the user has been
     * in since, the invitation is remembered here too, and with that for an answer the app would
     * go to rest again before what the push was sent for had come.
     */
    suspend fun wait(event: String?, room: String?) {
        val since = now() - JUST_NOW
        said.first { it.what == event || (it.what == room && it.at >= since) }
    }

    private companion object {
        /** How long before its push an invitation may have come by itself. */
        const val JUST_NOW = 3_000L
    }
}
