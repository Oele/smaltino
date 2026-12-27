package net.oele.smaltino

import androidx.compose.ui.test.hasText
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.atomic.AtomicReference
import net.oele.smaltino.core.SyncState
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Syncing rests while the app is out of sight, as Element X's does: a while after the app's screen has gone it stops, and it runs again
 * when the screen is back. (Push wakes it in between; that takes Google or a distributor.)
 */
@RunWith(AndroidJUnit4::class)
class RestingTest : AppTest() {
    @After
    fun usualWait() {
        Resting.after = 30_000
    }

    @Test
    fun syncingRestsOutOfSightAndRunsAgainOnScreen() {
        Resting.after = 1_000
        // (Staying connected keeps it going: not chosen here, whatever a test before left.)
        Built.staying?.want(instrumentation.targetContext, false)
        register("rho$run", "rho-secret-1")
        signIn("rho$run", "rho-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val state = AtomicReference<SyncState?>(null)
        val seen = state
        val watching = client.subscribeSyncState(
            object : SyncStateListener {
                override fun onChange(state: SyncState) = seen.set(state)
            },
        ).kept()
        waitUntil("syncing") { state.get() is SyncState.Running }

        // The app out of sight: its screen stopped, as when another app is opened.
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        waitUntil("syncing at rest") { state.get().let { it is SyncState.Stopped || it is SyncState.Idle } }
        // Back on screen.
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitUntil("syncing again") { state.get() is SyncState.Running }
        watching.cancel()
    }
}
