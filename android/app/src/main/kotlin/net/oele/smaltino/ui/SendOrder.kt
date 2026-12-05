package net.oele.smaltino.ui

import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * What is sent in a room goes out in the order in which it was sent. The core keeps that
 * order among the calls it is given (turns.rs), but each send runs in a coroutine of its
 * own, and some make something ready before they call the core: a sticker that goes with
 * words is fetched, and the second of two files waits until the first is queued. Words sent
 * meanwhile went to the core first, and to the room before the file (December 2026). So each
 * send takes its place in its room when the user sends, and calls the core once the one
 * before it has (as the web does, sendOrder.ts).
 */
object SendOrder {
    /** Per room, the place of the last send asked for: done once it has reached the core. */
    private val last = ConcurrentHashMap<String, CompletableDeferred<Unit>>()

    /**
     * Runs [send] in [scope] once everything sent in [roomId] before it has reached the core
     * (or failed). To be called at the moment the user sends: that is its place.
     */
    fun launch(scope: CoroutineScope, roomId: String, send: suspend () -> Unit): Job {
        val mine = CompletableDeferred<Unit>()
        val before = last.put(roomId, mine)
        val job = scope.launch {
            before?.await()
            send()
        }
        // However it ends, also when the screen went before it began: a place that is never
        // let go of would hold up the room's sending for good.
        job.invokeOnCompletion {
            mine.complete(Unit)
            last.remove(roomId, mine)
        }
        return job
    }
}
