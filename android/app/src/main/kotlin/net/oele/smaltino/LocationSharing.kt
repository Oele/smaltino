package net.oele.smaltino

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.IBinder
import android.os.Looper
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.text.DateFormat
import java.util.Date
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import net.oele.smaltino.core.LocationShare
import net.oele.smaltino.ui.Here
import net.oele.smaltino.ui.Whereabouts

/**
 * Sharing one's place as it changes (live location): the rooms it is shared in come from the
 * core, per account (what the account's state says, so after a restart too); while there are
 * any, [LocationService] follows the place, in the foreground as Android wants of anything
 * that follows a place with the app off screen, and each new place goes to each of those
 * rooms, at most every ten seconds. As in the browser (liveLocation.ts), which can do so only
 * while its page is open.
 */
object LocationSharing {
    /** The least time between two places sent to one room, so that a walk is not a flood. */
    @Volatile var atMostEvery: Long = 10_000

    /** Durations a share may be started for, in minutes: as Element offers them. */
    val shareFor = listOf(15, 60, 480)

    private val going = MutableStateFlow<Map<String, List<LocationShare>>>(emptyMap())

    /** The shares going on, by the user ID of the account that shares. */
    val shares: StateFlow<Map<String, List<LocationShare>>> = going

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val sentAt = ConcurrentHashMap<Pair<String, String>, Long>()
    private val held = ConcurrentHashMap<Pair<String, String>, Job>()
    private var ending: Job? = null

    @Volatile private var latest: Here? = null

    private fun clients(context: Context): List<Client> =
        (context.applicationContext as SmaltinoApplication).account.everyone()

    /** Starts sharing in a room for `minutes`, and sends the place at once where it is known. */
    suspend fun start(context: Context, client: Client, roomId: String, minutes: Int, here: Here?) {
        client.startSharingLocation(roomId, minutes.toUInt())
        val key = client.userId() to roomId
        sentAt.remove(key)
        if (here != null) {
            latest = here
            send(context, client, roomId, here)
        }
        refresh(context)
    }

    suspend fun stop(context: Context, client: Client, roomId: String) {
        client.stopSharingLocation(roomId)
        refresh(context)
    }

    /** Stops every share of every account: from the notification. */
    suspend fun stopAll(context: Context) {
        for (client in clients(context)) {
            for (share in going.value[client.userId()].orEmpty()) {
                runCatching { client.stopSharingLocation(share.roomId) }
            }
        }
        refresh(context)
    }

    /** Asks the core where the place is shared, and follows it while it is anywhere. */
    suspend fun refresh(context: Context) {
        val now = System.currentTimeMillis()
        val found = clients(context).associate { client ->
            client.userId() to runCatching { client.sharingLocation() }.getOrDefault(emptyList()).filter { it.until.toLong() > now }
        }.filterValues { it.isNotEmpty() }
        going.value = found
        LocationService.want(context.applicationContext, found.isNotEmpty())
        // When the first one ends by itself, it is let go.
        ending?.cancel()
        val next = found.values.flatten().minOfOrNull { it.until.toLong() } ?: return
        ending = scope.launch {
            delay(maxOf(next - now, 0) + 1_000)
            refresh(context)
        }
    }

    /** The device is somewhere new: told to every room the place is shared in. */
    fun moved(context: Context, here: Here) {
        latest = here
        for (client in clients(context)) {
            for (share in going.value[client.userId()].orEmpty()) offer(context, client, share.roomId)
        }
    }

    /** Sends the latest place to a room now, or once enough time has gone by since the last. */
    private fun offer(context: Context, client: Client, roomId: String) {
        val key = client.userId() to roomId
        val wait = atMostEvery - (System.currentTimeMillis() - (sentAt[key] ?: 0))
        val here = latest ?: return
        if (wait <= 0) {
            scope.launch { send(context, client, roomId, here) }
            return
        }
        // Held back, not dropped: the device may not move again for a while.
        if (held[key]?.isActive == true) return
        held[key] = scope.launch {
            delay(wait)
            val now = latest
            if (now != null && going.value[client.userId()].orEmpty().any { it.roomId == roomId }) send(context, client, roomId, now)
        }
    }

    private suspend fun send(context: Context, client: Client, roomId: String, here: Here) {
        sentAt[client.userId() to roomId] = System.currentTimeMillis()
        try {
            client.shareLocationNow(roomId, here.latitude, here.longitude, here.accuracy)
        } catch (e: ClientException) {
            // Ended elsewhere (another device, or its time): the core knows.
            Log.i("smaltino-place", "a place was not sent: ${e.message}")
            refresh(context)
        }
    }
}

/**
 * Follows the device's place while it is shared ([LocationSharing]): a service in the
 * foreground, with a notification that says so and stops every share. Android's own
 * location, no Google services, as for a place sent once (Whereabouts).
 */
class LocationService : Service(), LocationListener {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            CoroutineScope(Dispatchers.IO).launch { LocationSharing.stopAll(applicationContext) }
            return START_NOT_STICKY
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, t("Live location"), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) },
            )
        }
        val until = LocationSharing.shares.value.values.flatten().maxOfOrNull { it.until.toLong() }
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(this, 1, Intent(this, LocationService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        val notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setColor(0xFFC98A12.toInt())
            .setContentTitle(t("smaltino shares your location"))
            .setContentText(
                until?.let { t("Until {time}", "time" to DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(it))) }
                    ?: t("Live location"),
            )
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setOngoing(true)
            .setShowWhen(false)
            .setContentIntent(open)
            .addAction(0, t("Stop sharing"), stop)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
        try {
            ServiceCompat.startForeground(
                this,
                NOTIFICATION,
                notification,
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0,
            )
        } catch (e: Exception) {
            // Refused (no permission to know the place, or the app was not on screen): the
            // share goes on in the room, without new places.
            Log.w("smaltino-place", "no foreground service for the place: $e")
            stopSelf()
            return START_NOT_STICKY
        }
        follow()
        return START_NOT_STICKY
    }

    @SuppressLint("MissingPermission") // asked for before a share starts, and checked here
    private fun follow() {
        if (following || Whereabouts.forTests != null) return
        val fine = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val coarse = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        if (!fine && !coarse) return
        val manager = getSystemService(LocationManager::class.java) ?: return
        val providers = buildList {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) add(LocationManager.FUSED_PROVIDER)
            add(LocationManager.GPS_PROVIDER)
            add(LocationManager.NETWORK_PROVIDER)
        }.filter { runCatching { manager.isProviderEnabled(it) }.getOrDefault(false) }
        // The fused one where there is one; else satellites and the network both.
        val using = if (LocationManager.FUSED_PROVIDER in providers) listOf(LocationManager.FUSED_PROVIDER) else providers
        for (provider in using) {
            manager.requestLocationUpdates(provider, LocationSharing.atMostEvery, 5f, this, Looper.getMainLooper())
        }
        following = using.isNotEmpty()
    }

    override fun onLocationChanged(location: Location) {
        LocationSharing.moved(
            applicationContext,
            Here(location.latitude, location.longitude, if (location.hasAccuracy()) location.accuracy.toDouble() else null),
        )
    }

    override fun onDestroy() {
        if (following) getSystemService(LocationManager::class.java)?.removeUpdates(this)
        following = false
        super.onDestroy()
    }

    private var following = false

    companion object {
        private const val CHANNEL = "live-location"
        private const val NOTIFICATION = 5
        private const val STOP = "net.oele.smaltino.STOP_SHARING_LOCATION"

        private var running = false

        /** Has the service run while a place is shared, and not after. */
        fun want(context: Context, sharing: Boolean) {
            if (!sharing) {
                if (running) context.stopService(Intent(context, LocationService::class.java))
                running = false
                return
            }
            try {
                // Again too, so that its notification says the latest end.
                ContextCompat.startForegroundService(context, Intent(context, LocationService::class.java))
                running = true
            } catch (e: Exception) {
                Log.w("smaltino-place", "the place's service could not be started: $e")
            }
        }
    }
}
