package net.oele.smaltino

import android.app.Activity
import android.app.Application
import android.os.Bundle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Syncing rests while the app is out of sight, as Element X's does: a while after the last of
 * its screens has gone, every account stops syncing, and starts again when one comes back. What
 * arrives meanwhile comes through push, which wakes the syncing for as long as it takes to
 * announce it ([awakeFor]). It goes on out of sight where something needs it: "Stay connected",
 * a call, a place shared as it changes, a ring.
 *
 * A ring, because what becomes of it comes only through syncing: the one who called giving up,
 * or the user answering on another device, is no event that a homeserver pushes. The syncing
 * rested half a minute after the push that woke it for the ring, ringing or not, and a ring
 * given up after that rang on until it was over by itself, up to a minute later (3 December
 * 2026). It rests again a while after the last ring has gone ([ringsOver]).
 *
 * Pausing background sync avoids keeping the full sync, crypto and storage pipelines active.
 */
object Resting : Application.ActivityLifecycleCallbacks {
    /** How long after the last screen has gone the syncing rests. */
    @Volatile var after: Long = 30_000

    private lateinit var app: SmaltinoApplication
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var inFront = 0
    private var awake = 0
    private var resting: Job? = null

    fun start(app: SmaltinoApplication) {
        this.app = app
        app.registerActivityLifecycleCallbacks(this)
    }

    private fun clients(): List<Client> = if (::app.isInitialized) app.account.everyone() else emptyList()

    /** Every account syncing (again). */
    private fun wake() {
        resting?.cancel()
        resting = null
        for (client in clients()) scope.launch(Dispatchers.IO) { runCatching { client.startSync() } }
    }

    /** Rests a while from now, if nothing keeps the syncing going by then. */
    private fun restSoon() {
        resting?.cancel()
        resting = scope.launch {
            delay(after)
            if (mayRest()) for (client in clients()) launch(Dispatchers.IO) { runCatching { client.stopSync() } }
        }
    }

    private fun mayRest(): Boolean {
        val inCall = Calls.state.value?.let { !it.over } == true
        val ringing = Ringing.rings.value.any { it.ring.rings }
        return inFront == 0 && awake == 0 && !inCall && !ringing && Built.staying?.wanted(app) != true &&
            LocationSharing.shares.value.isEmpty()
    }

    /** The last ring has gone: syncing rests a while from now, if out of sight, as after a push. */
    fun ringsOver() {
        if (::app.isInitialized && inFront == 0 && awake == 0) restSoon()
    }

    /** Syncs while `work` runs (a push being announced), and rests again after, if out of sight. */
    suspend fun <T> awakeFor(work: suspend () -> T): T {
        scope.launch {
            awake += 1
            wake()
        }.join()
        try {
            return work()
        } finally {
            scope.launch {
                awake -= 1
                if (inFront == 0) restSoon()
            }
        }
    }

    override fun onActivityStarted(activity: Activity) {
        inFront += 1
        wake()
    }

    override fun onActivityStopped(activity: Activity) {
        inFront -= 1
        if (inFront == 0) restSoon()
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
    override fun onActivityResumed(activity: Activity) = Unit
    override fun onActivityPaused(activity: Activity) = Unit
    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
    override fun onActivityDestroyed(activity: Activity) = Unit
}
