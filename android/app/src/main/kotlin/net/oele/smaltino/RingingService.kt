package net.oele.smaltino

import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Keeps the app going while a call rings out of sight, on Android 14 and later: a service "in
 * the foreground" that shows the ring's own notification.
 *
 * Android 14 and later freeze an app that has nothing on screen and no service ten seconds
 * after its last work for a push. A call's window counts as something on screen, but Android
 * shows that only over a dark or locked screen; elsewhere the ring is a notification, which
 * does not count. Frozen, the app does not hear that the one who called gave up, or that the
 * call was answered on another device: the notification stayed and the ringtone went on. (Before
 * Android 14 it took ten minutes, longer than any call rings.)
 *
 * Of the type for what is short: it needs no permission of its own, and may last some three
 * minutes. Android may refuse it (the app was woken by a push that did not count as urgent, or
 * the ring was heard too long after it). The ring then has its notification all the same, put
 * up before this is asked for, and rings for as long as Android lets the app be.
 */
class RingingService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        starting = false
        // Also where the ring was over before the service came this far: Android stops the
        // whole app where a service started for the foreground never gets there.
        val carried = carry(wanted ?: (OVER to Ringing.over(this)))
        if (!carried || wanted == null) leave()
        return START_NOT_STICKY
    }

    /** Shows this ring's notification as the service's own, in the place of the one before. */
    private fun carry(ring: Pair<Int, Notification>): Boolean = try {
        ServiceCompat.startForeground(this, ring.first, ring.second, ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
        carrying = this
        true
    } catch (e: Exception) {
        Log.w("smaltino-ring", "no foreground service for the ring: $e")
        false
    }

    /** Done, and its notification with it. A start that follows goes to a new service. */
    private fun leave(notification: Int = ServiceCompat.STOP_FOREGROUND_REMOVE) {
        if (carrying === this) carrying = null
        ServiceCompat.stopForeground(this, notification)
        stopSelf()
    }

    /** It lasted for as long as Android allows, longer than a call should ring: the notification stays without it. */
    override fun onTimeout(startId: Int) = leave(ServiceCompat.STOP_FOREGROUND_DETACH)

    override fun onDestroy() {
        if (carrying === this) carrying = null
        super.onDestroy()
    }

    /** (All on the main thread.) */
    companion object {
        /** The number of the notification of a ring that was over before the service was there. */
        private const val OVER = 4

        /** The ring the service is to show: the number of its notification, and that itself. */
        private var wanted: Pair<Int, Notification>? = null

        /** Whether a service was asked for that is not there yet. */
        private var starting = false

        /** The service, once it is in the foreground, and until it is told to stop. */
        private var carrying: RingingService? = null

        /** Has the service run while there are such [rings] (their notifications, by number, already up), and not after. */
        fun want(context: Context, rings: Map<Int, Notification>) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return
            val before = wanted?.first
            val next = before?.let { id -> rings[id]?.let { id to it } } ?: rings.entries.firstOrNull()?.toPair()
            wanted = next
            if (next?.first == before) return
            val service = carrying
            when {
                service != null -> if (next == null) service.leave() else service.carry(next)
                // (On its way, it finds what is wanted by then.)
                next == null || starting -> Unit
                else -> try {
                    ContextCompat.startForegroundService(context, Intent(context, RingingService::class.java))
                    starting = true
                } catch (e: Exception) {
                    Log.w("smaltino-ring", "the ring's service could not be started: $e")
                }
            }
        }
    }
}
