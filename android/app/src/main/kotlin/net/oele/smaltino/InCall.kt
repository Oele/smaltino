package net.oele.smaltino

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Says to Android, for as long as a call lasts, that the app is in one: a service "in the
 * foreground", with a notification that leads back to the call and can end it, and stop
 * showing the screen while it is shown.
 *
 * Without it Android takes the microphone and the camera from an app that is not on
 * screen, and soon stops the app altogether. The service itself does nothing: the call
 * lives in [Calls], in this same process. (While the screen is shown, LiveKit's own service
 * that captures it is in the foreground too, with this same notification: see Calls.kt.)
 */
class InCall : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            LEAVE -> {
                Calls.leave()
                return START_NOT_STICKY
            }
            STOP_SCREEN -> {
                Calls.share(false)
                return START_NOT_STICKY
            }
        }
        try {
            ServiceCompat.startForeground(this, NOTIFICATION, notification(this, Calls.state.value?.screen == true), uses(this))
            foreground = true
        } catch (e: Exception) {
            // Refused (the app was not on screen when the call began, say): the call goes
            // on for as long as Android lets the app be.
            Log.w("smaltino-call", "no foreground service for the call: $e")
            stopSelf()
        }
        // A call that was over before the service came this far (refused at once, say)
        // stops it only now: see [want].
        if (running == null) stopSelf()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        foreground = false
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "calls"

        /** The number of the call's notification, which the service that captures the screen shows too. */
        const val NOTIFICATION = 3
        private const val LEAVE = "net.oele.smaltino.LEAVE_CALL"
        private const val STOP_SCREEN = "net.oele.smaltino.STOP_SCREEN"

        /**
         * What the call's notification says: that the app is in a call, which a touch leads
         * back to, and the ways to leave it and, while [screen] is shown, to stop that.
         */
        fun notification(context: Context, screen: Boolean): Notification {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                    // Low: it is there to be found, not to ring over the call it is about.
                    NotificationChannel(CHANNEL, t("Calls"), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) },
                )
            }
            // Back to the conversation the call is in, of the account that is in it.
            val call = Calls.state.value
            val open = PendingIntent.getActivity(
                context,
                0,
                Notifier.opening(context)
                    .apply { if (call != null) putExtra(Notifier.ROOM, call.roomId).putExtra(Notifier.ACCOUNT, call.account).putExtra(Calls.SCREEN, true) }
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            fun told(action: String, code: Int) =
                PendingIntent.getService(context, code, Intent(context, InCall::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE)
            return NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setColor(0xFFC98A12.toInt())
                .setContentTitle(t("Smaltino is in a call"))
                .setContentText(t("Touch to go back to it."))
                .setCategory(NotificationCompat.CATEGORY_CALL)
                .setPriority(NotificationCompat.PRIORITY_LOW)
                .setOngoing(true)
                .setShowWhen(false)
                .setContentIntent(open)
                .apply { if (screen) addAction(0, t("Stop showing your screen"), told(STOP_SCREEN, 2)) }
                .addAction(0, t("Leave the call"), told(LEAVE, 1))
                // At once: Android would otherwise wait ten seconds before it shows this.
                .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
                .build()
        }

        /**
         * What the service was last started as using, and whether the screen was shown then:
         * none while it does not run.
         */
        @Volatile private var running: Pair<Int, Boolean>? = null

        /** Whether the service, once started, has gone into the foreground as Android asks. */
        @Volatile private var foreground = false

        /**
         * What a call uses that Android wants named: the microphone and the camera, each if
         * the user has allowed it (a service may not claim what the app may not use), and
         * otherwise that sound is played.
         */
        private fun uses(context: Context): Int {
            fun allowed(permission: String) = ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return 0
            var uses = 0
            if (allowed(Manifest.permission.RECORD_AUDIO)) uses = uses or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            if (allowed(Manifest.permission.CAMERA)) uses = uses or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
            return if (uses == 0) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else uses
        }

        /** Has the service run while a call lasts, and not after; asked as often as anything changes. */
        fun want(context: Context, inCall: Boolean) {
            if (!inCall) {
                val was = running
                running = null
                // Not before the service has gone into the foreground: Android stops the
                // whole app where a service started for that is stopped before it did
                // (ForegroundServiceDidNotStartInTimeException), as a call that is refused at
                // once ends in milliseconds. The service stops itself then (onStartCommand).
                if (was != null && foreground) context.stopService(Intent(context, InCall::class.java))
                return
            }
            // Started once, and again when the call comes to use more (the camera, once allowed),
            // and when the screen comes to be shown or stops being shown: what the notification
            // offers changes then.
            val uses = uses(context) to (Calls.state.value?.screen == true)
            if (running == uses) return
            running = uses
            try {
                ContextCompat.startForegroundService(context, Intent(context, InCall::class.java))
            } catch (e: Exception) {
                Log.w("smaltino-call", "the call's service could not be started: $e")
            }
        }
    }
}
