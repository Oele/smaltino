package net.oele.smaltino

import android.content.Context
import android.content.pm.PackageManager
import android.util.Log
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/**
 * Being woken without Google: through a UnifiedPush *distributor* the user has installed
 * (ntfy, Sunup, NextPush, …), for phones without Google Play services such as GrapheneOS
 * ones (as FluffyChat and SchildiChat do it). The distributor gives this app an *endpoint*,
 * an address at its server that reaches this phone. The homeserver is told of a pusher with
 * that endpoint for a key, and for a gateway the distributor's server where it is a Matrix
 * push gateway itself (ntfy's is), else UnifiedPush's public one; the gateway posts to the
 * endpoint, the distributor wakes the app, and the app fetches the message itself, as it
 * does when Google's push wakes it ([Push]). Only which event in which room goes that way.
 *
 * The user chooses a distributor in the settings; then Google's push is not used. Without
 * one, Google's is, where the phone has it.
 */
object UnifiedPushing {
    private const val TAG = "smaltino-push"

    /** What the homeserver knows the app by when it is woken this way. */
    const val APP_ID = "net.oele.smaltino.up"

    /** The one registration of this app with its distributor. */
    private const val INSTANCE = "default"

    /** UnifiedPush's public Matrix gateway, for a distributor whose server is none itself. */
    private const val PUBLIC_GATEWAY = "https://matrix.gateway.unifiedpush.org/_matrix/push/v1/notify"

    /** Where a Matrix push gateway listens, on any server. */
    private const val GATEWAY_PATH = "/_matrix/push/v1/notify"

    private const val ENDPOINT = "up-endpoint"
    private const val GATEWAY = "up-gateway"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private fun settings(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

    /** Whether the homeserver has been told how to wake this phone through the distributor. */
    val registered = MutableStateFlow(false)

    /** The distributors installed on this phone, by package name. */
    fun distributors(context: Context): List<String> = UnifiedPush.getDistributors(context).filter { it != context.packageName }

    /** The distributor chosen in the settings, if one is. */
    fun chosen(context: Context): String? = UnifiedPush.getSavedDistributor(context)

    /** What a distributor is called on this phone. */
    fun name(context: Context, distributor: String): String = try {
        val info = context.packageManager.getApplicationInfo(distributor, 0)
        context.packageManager.getApplicationLabel(info).toString()
    } catch (_: PackageManager.NameNotFoundException) {
        distributor
    }

    /** Reads what was kept; at every start, asks the chosen distributor again, as UnifiedPush asks of apps. */
    fun start(context: Context) {
        registered.value = settings(context).contains(ENDPOINT)
        if (chosen(context) != null) UnifiedPush.register(context, INSTANCE, "smaltino", null)
    }

    /** Has the phone woken through `distributor` from now on, instead of through Google. */
    fun use(context: Context, distributor: String) {
        UnifiedPush.saveDistributor(context, distributor)
        UnifiedPush.register(context, INSTANCE, "smaltino", null)
    }

    /** Lets go of the distributor; Google's push wakes the phone again, where it has it. */
    fun stop(context: Context) {
        val app = context.applicationContext as SmaltinoApplication
        val endpoint = settings(context).getString(ENDPOINT, null)
        runCatching { UnifiedPush.unregister(context, INSTANCE) }
        UnifiedPush.removeDistributor(context)
        settings(context).edit().remove(ENDPOINT).remove(GATEWAY).apply()
        registered.value = false
        scope.launch {
            for (client in app.account.everyone()) {
                if (endpoint != null) runCatching { client.removePusher(APP_ID, endpoint) }
                Push.register(context, client, app.account.deviceName())
            }
        }
    }

    /**
     * The gateway for an endpoint: the endpoint's own server where it says it is a Matrix
     * push gateway (as UnifiedPush asks it to answer), else the public one.
     */
    suspend fun gatewayFor(endpoint: String): String = withContext(Dispatchers.IO) {
        val own = try {
            val url = URL(endpoint)
            URL(url.protocol, url.host, url.port, GATEWAY_PATH).toString()
        } catch (_: Exception) {
            return@withContext PUBLIC_GATEWAY
        }
        try {
            val connection = URL(own).openConnection() as HttpURLConnection
            connection.setRequestProperty("User-Agent", Platform.userAgent)
            connection.connectTimeout = 10_000
            connection.readTimeout = 10_000
            val answer = connection.inputStream.bufferedReader().use { it.readText() }
            val said = JSONObject(answer).optJSONObject("unifiedpush")?.optString("gateway")
            if (connection.responseCode == 200 && said == "matrix") own else PUBLIC_GATEWAY
        } catch (_: Exception) {
            PUBLIC_GATEWAY
        }
    }

    /** The distributor gave a (new) endpoint: every account's homeserver is told of it. */
    suspend fun endpointArrived(context: Context, endpoint: String) {
        val app = context.applicationContext as SmaltinoApplication
        val before = settings(context).getString(ENDPOINT, null)
        val gateway = gatewayFor(endpoint)
        settings(context).edit().putString(ENDPOINT, endpoint).putString(GATEWAY, gateway).apply()
        for (client in app.account.everyone()) {
            if (before != null && before != endpoint) runCatching { client.removePusher(APP_ID, before) }
            tell(context, client, app.account.deviceName())
        }
    }

    /**
     * Tells one account's homeserver how to wake this phone, if a distributor gave an
     * endpoint; and has it forget Google's way, which would announce everything twice.
     * Returns whether it could.
     */
    suspend fun tell(context: Context, client: Client, deviceName: String): Boolean {
        val endpoint = settings(context).getString(ENDPOINT, null) ?: return false
        val gateway = settings(context).getString(GATEWAY, null) ?: gatewayFor(endpoint)
        return try {
            client.setPusher(gateway, APP_ID, endpoint, deviceName, Language.current)
            Push.forgetGoogle(context, client)
            registered.value = true
            true
        } catch (e: ClientException) {
            Log.w(TAG, "the homeserver did not take the pusher: ${e.message}")
            false
        }
    }

    /** Has one account's homeserver forget how to wake this phone through the distributor. */
    suspend fun forget(context: Context, client: Client) {
        val endpoint = settings(context).getString(ENDPOINT, null) ?: return
        runCatching { client.removePusher(APP_ID, endpoint) }
    }

    /** Whether `client`'s homeserver would wake this phone through the distributor. */
    suspend fun known(context: Context, client: Client): Boolean? {
        val endpoint = settings(context).getString(ENDPOINT, null) ?: return false
        return try {
            client.hasPusher(APP_ID, endpoint)
        } catch (_: ClientException) {
            null
        }
    }

    /**
     * What the gateway sent on, through the distributor: the homeserver's notification,
     * `{"notification": {"event_id": …, "room_id": …}}`. The app has been started for it,
     * if it was not running, and waits a while for the event to be announced.
     */
    fun messageArrived(context: Context, content: ByteArray) {
        val app = context.applicationContext as SmaltinoApplication
        val notification = runCatching { JSONObject(String(content)).optJSONObject("notification") }.getOrNull()
        val event = notification?.optString("event_id")?.takeIf(String::isNotEmpty)
        val room = notification?.optString("room_id")?.takeIf(String::isNotEmpty)
        Log.i(TAG, "woken through UnifiedPush")
        scope.launch {
            // (Syncing, which rests while the app is out of sight, until it is announced.)
            Resting.awakeFor { withTimeoutOrNull(WAIT) { app.notifier.announced.first { it == event || it == room } } }
        }
    }

    private const val WAIT = 18_000L

    /** What the distributor calls, through the UnifiedPush connector. */
    class Service : PushService() {
        override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
            scope.launch { endpointArrived(this@Service, endpoint.url) }
        }

        override fun onMessage(message: PushMessage, instance: String) = messageArrived(this, message.content)

        override fun onRegistrationFailed(reason: FailedReason, instance: String) {
            Log.w(TAG, "the distributor refused to register smaltino: $reason")
        }

        override fun onUnregistered(instance: String) {
            Log.i(TAG, "the distributor let go of smaltino")
            val app = applicationContext as SmaltinoApplication
            val endpoint = settings(this).getString(ENDPOINT, null)
            settings(this).edit().remove(ENDPOINT).remove(GATEWAY).apply()
            registered.value = false
            scope.launch {
                for (client in app.account.everyone()) {
                    if (endpoint != null) runCatching { client.removePusher(APP_ID, endpoint) }
                }
            }
        }
    }
}
