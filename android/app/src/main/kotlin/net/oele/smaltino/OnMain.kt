package net.oele.smaltino

import android.os.Handler
import android.os.Looper
import kotlinx.coroutines.Dispatchers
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
