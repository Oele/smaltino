package net.oele.smaltino

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * Keeps the app running while it is not on screen, so that it goes on hearing from the
 * server and can announce what comes.
 *
 * Android stops an app some minutes after the user leaves it, and there is no push that
 * would wake it. A service "in the foreground" is Android's way of saying that an app is
 * doing something the user knows about: it is left running, and in return shows a
 * notification for as long as it does. The service itself does nothing: the account's
 * connection lives in [Account], in this same process, and goes on because the process
 * does.
 *
 * It runs only when the user asked for it ([want]) and someone is signed in, and is
 * started again after the phone is ([Again]). In the emulator, on Android 15, such an
 * app also kept the network with the phone forced into its idle state.
 */
class StayConnected : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            getSystemService(NotificationManager::class.java).createNotificationChannel(
                // Low: it is there to be found, not to draw the eye.
                NotificationChannel(CHANNEL, t("Staying connected"), NotificationManager.IMPORTANCE_LOW)
                    .apply { setShowBadge(false) },
            )
        }
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setContentTitle(t("Smaltino stays connected"))
            .setContentText(t("To tell you of new messages."))
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setOngoing(true)
            .setShowWhen(false)
            // In a group of its own, so that Android does not bundle it with a message's
            // notification under a summary of its own making (it does with two ungrouped
            // ones): that summary has no actions, and Android Auto complains of it.
            .setGroup(GROUP)
            // At once: Android would otherwise wait ten seconds before it shows this.
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .setContentIntent(open)
            .build()
        val kind = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        try {
            ServiceCompat.startForeground(this, NOTIFICATION, notification, kind)
            running.value = true
        } catch (e: RuntimeException) {
            // Android refuses when the app is asked to begin this from the background at a
            // moment it does not allow. The next time the app is opened it begins again.
            Log.w("smaltino", "not staying connected: $e")
            stopSelf()
        }
        // Stopped for want of memory, Android starts it again, and with it the app.
        return START_STICKY
    }

    override fun onDestroy() {
        running.value = false
        super.onDestroy()
    }

    /** After the phone was started, or the app replaced by a newer one: begin again. */
    class Again : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED -> follow(context, signedIn(context))
            }
        }
    }

    companion object : Staying {
        private const val CHANNEL = "connection"
        private const val GROUP = "net.oele.smaltino.connection"
        private const val NOTIFICATION = 1
        private const val WANTED = "stay-connected"

        /** Whether the service is up, for screens and tests. */
        override val running = MutableStateFlow(false)

        private fun settings(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

        /** Whether the user asked for this. */
        override fun wanted(context: Context): Boolean = settings(context).getBoolean(WANTED, false)

        /** The user's word on it, acted on at once. */
        override fun want(context: Context, stay: Boolean) {
            settings(context).edit().putBoolean(WANTED, stay).apply()
            follow(context, signedIn(context))
        }

        /** Whether a session is kept on this device: [Account] writes it where this looks. */
        private fun signedIn(context: Context): Boolean = Account.kept(context)

        /** Starts or stops the service, to match what the user asked for and whether someone is signed in. */
        override fun follow(context: Context, signedIn: Boolean) {
            val service = Intent(context, StayConnected::class.java)
            if (signedIn && wanted(context)) {
                try {
                    ContextCompat.startForegroundService(context, service)
                } catch (e: RuntimeException) {
                    Log.w("smaltino", "not staying connected: $e")
                }
            } else {
                context.stopService(service)
            }
        }
    }
}
