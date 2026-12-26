package net.oele.smaltino

import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * What a push woke the app for: syncing, which rests while the app is out of sight ([Resting]),
 * until `event`, or an invitation to `room`, has been announced.
 *
 * A push that names neither says only how much is unread, as a homeserver may when the user
 * read something on another device. Nothing will be announced for it: the app is awake until
 * every account has heard from its server what was read, and its notification is gone
 * ([Notifier]).
 */
suspend fun wokenFor(app: SmaltinoApplication, event: String?, room: String?) {
    Resting.awakeFor {
        withTimeoutOrNull(WAIT) {
            if (event != null || room != null) {
                app.notifier.announced.wait(event, room)
            } else {
                // (Once every account that was kept is back: the app may have been started for this.)
                app.account.stage.first { it !is Stage.Starting }
                coroutineScope { for (client in backOnMain { app.account.everyone() }) launch { client.caughtUp() } }
                delay(SETTLES)
            }
        }
    }
}

/** Android lets the app live for some twenty seconds after a push. */
private const val WAIT = 18_000L

/** Caught up, an account's list of rooms says a moment later what was read. */
private const val SETTLES = 1_000L
