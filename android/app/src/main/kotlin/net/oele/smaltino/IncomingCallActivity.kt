package net.oele.smaltino

import android.app.KeyguardManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.ui.IncomingCall
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.isDark

/**
 * A call that rings, in a window that Android puts over the lock screen. It shows who calls
 * and nothing else of the account: no conversation and no message, nor where the call is.
 * Where notifications are to show nothing, that there is a call only. The conversation and
 * the microphone belong to [MainActivity], behind Android's lock and the app's own.
 */
class IncomingCallActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val call = intent ?: return finish()
        val rung = Ringing.live(call) ?: return finish()
        val app = application as SmaltinoApplication
        if (!app.notifier.enabled()) return finish()
        title = t("Incoming call")
        showWhileLocked()
        lifecycleScope.launch {
            // Over: declined, given up, run out, answered here or on another device, or signed out.
            withTimeoutOrNull(rung.ring.until.toLong() - System.currentTimeMillis()) {
                Ringing.rings.first { Ringing.live(call) == null }
            }
            finish()
        }
        val caller = rung.ring.caller.takeIf { app.notifier.shows() != NotificationShows.NOTHING }
        setContent {
            val dark = isDark()
            LaunchedEffect(dark) { barsFor(dark) }
            SmaltinoTheme {
                IncomingCall(
                    // The caller's picture is fetched by the account that is rung.
                    client = remember { app.account.everyone().firstOrNull { it.userId() == rung.account } },
                    caller = caller,
                    video = rung.ring.video,
                    onAnswer = { answer(call) },
                    onDecline = {
                        Ringing.live(call)?.let { Ringing.decline(it) }
                        finish()
                    },
                )
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun showWhileLocked() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        }
    }

    /** Only an explicit Answer may ask Android to unlock. The call may end while it asks. */
    private fun answer(call: Intent) {
        if (Ringing.live(call) == null) return finish()
        val keyguard = getSystemService(KeyguardManager::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && keyguard.isKeyguardLocked) {
            keyguard.requestDismissKeyguard(this, object : KeyguardManager.KeyguardDismissCallback() {
                override fun onDismissSucceeded() = open(call)
            })
        } else {
            open(call)
        }
    }

    private fun open(call: Intent) {
        if (isFinishing || isDestroyed) return
        val rung = Ringing.live(call) ?: return finish()
        startActivity(Ringing.opening(this, rung, answer = true))
        finish()
    }
}
