package net.oele.smaltino

import android.os.Handler
import android.os.Looper
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

private val main = Handler(Looper.getMainLooper())

/**
 * Runs [block] on the main thread, in the order asked.
 *
 * The core calls its listeners on threads of its own. What a listener does there is this
 * and nothing else: the app's own code, and whatever it sets going, belongs on the app's
 * thread, where it can call the core again without standing in the core's way.
 */
fun onMain(block: () -> Unit) {
    main.post(block)
}

/**
 * Does [change] on the main thread, from a coroutine that asked the core, and goes on when it
 * is done: for what such a coroutine puts on the screen (Compose's state) with the answer.
 *
 * In the app a coroutine that Compose started goes on on the main thread after a call of the
 * core, and this costs nothing. In the instrumented tests Compose's test dispatcher lets it go
 * on on whichever thread the answer came on, one of the core's, and what it wrote there could
 * cross what the main thread was composing or drawing in that moment: a room's sheet then never
 * showed the answer it had been given (RoomsTest, 2026-11-28), and, as it looks, the sign-in
 * form was once laid out on two threads at the same time (LanguageWalkTest, the same day).
 */
suspend fun <T> backOnMain(change: () -> T): T = withContext(Dispatchers.Main.immediate) { change() }

/**
 * Has the core do [call] to its end, even when the coroutine that asked is cancelled on the
 * way: for a change of the user's rooms (a join, a leave, an invitation answered, a room or a
 * conversation of two made) asked for on a screen that may go before the change is done.
 * Accepting an invitation itself turns its screen into the conversation (the room list says
 * the room is joined before the core's join is through), a leave closes the room, and the
 * back key sends a sheet away; a call to the core stopped there stops in the middle of the
 * SDK's steps (2026-12-12: a conversation of two not listed as one for whoever accepted it,
 * history shared with them not taken in). What the screen is to do with the answer goes
 * after this, and happens only while the screen is still there: the coroutine, cancelled,
 * goes no further.
 */
suspend fun <T> carriedThrough(call: suspend () -> T): T {
    val answer = withContext(NonCancellable) { call() }
    // (A context with the same dispatcher hands the answer back without asking whether the
    // coroutine was cancelled meanwhile; asked here.)
    currentCoroutineContext().ensureActive()
    return answer
}
