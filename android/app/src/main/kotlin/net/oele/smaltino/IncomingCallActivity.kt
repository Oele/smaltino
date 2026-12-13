package net.oele.smaltino

import android.app.KeyguardManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.ui.AnswerGreen
import net.oele.smaltino.ui.Drawing
import net.oele.smaltino.ui.RoundDrawnButton
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.Space

/**
 * Android can put this window over the keyguard. A window of our own cannot tell
 * whether Android redacted the notification, so it never shows names or pictures.
 * The conversation and microphone belong to MainActivity, behind both locks.
 */
class IncomingCallActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val call = intent ?: return finish()
        val rung = Ringing.live(call) ?: return finish()
        if (!(application as SmaltinoApplication).notifier.enabled()) return finish()
        showWhileLocked()
        lifecycleScope.launch {
            // Including a hangup, a sign-out, or an answer on a different device.
            withTimeoutOrNull(rung.ring.until.toLong() - System.currentTimeMillis()) {
                Ringing.rings.first { Ringing.live(call) == null }
            }
            finish()
        }
        setContent {
            SmaltinoTheme {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    Column(
                        modifier = Modifier.fillMaxSize().safeDrawingPadding()
                            .verticalScroll(rememberScrollState()).padding(Space.xl).testTag("incoming-call"),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        Text(t("Incoming call"), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
                        Row(Modifier.padding(top = Space.xxl), horizontalArrangement = Arrangement.spacedBy(Space.xxl)) {
                            RoundDrawnButton(
                                Drawing.HangUp, t("Decline"), MaterialTheme.colorScheme.error, MaterialTheme.colorScheme.onError,
                                onClick = {
                                    Ringing.live(call)?.let { Ringing.decline(it.account, it.ring.roomId) }
                                    finish()
                                },
                                size = 64.dp,
                            )
                            RoundDrawnButton(
                                Drawing.Phone, t("Answer"), AnswerGreen, Color.White,
                                onClick = { answer(call) },
                                size = 64.dp,
                            )
                        }
                    }
                }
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
