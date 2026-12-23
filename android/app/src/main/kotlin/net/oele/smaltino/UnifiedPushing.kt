package net.oele.smaltino

import android.content.Context
import android.content.pm.PackageManager
import android.util.Log
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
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
 *
 * Only while notifications are on, as with Google's push. Turned off, in the app or in
 * Android's settings (which stops the app: then at its next start), every homeserver forgets
 * the endpoint, and the distributor lets go of the app. Which one was chosen is kept, and
 * once they are on again it is asked for an endpoint anew.
 */
object UnifiedPushing {
    private const val TAG = "smaltino-push"

    /**
     * For the tests: a stand-in for the UnifiedPush connector, and through it for a
     * distributor, which a test device does not have.
     */
    @Volatile internal var forTests: DistributorCalls? = null

    private val calls: DistributorCalls
        get() = forTests ?: Connector

    /** The UnifiedPush connector, which talks to the distributor installed on this device. */
    private object Connector : DistributorCalls {
        override fun installed(context: Context): List<String> = UnifiedPush.getDistributors(context)

        override fun saved(context: Context): String? = UnifiedPush.getSavedDistributor(context)

        override fun save(context: Context, distributor: String) = UnifiedPush.saveDistributor(context, distributor)

        override fun register(context: Context) = UnifiedPush.register(context, INSTANCE, "Smaltino", null)

        override fun unregister(context: Context) = UnifiedPush.unregister(context, INSTANCE)

        override fun remove(context: Context) = UnifiedPush.removeDistributor(context)
    }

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

    /**
     * The distributor chosen in the settings, kept here as well: the connector forgets it
     * when the app lets go of it (notifications off), and it is the one asked again when
     * they are on again.
     */
    private const val DISTRIBUTOR = "up-distributor"

    /**
     * An endpoint the homeservers were told to forget when notifications went off, and not
     * every one could be: told again at the next start.
     */
    private const val LEFT = "up-endpoint-left"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private fun settings(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

    /** Whether the homeserver has been told how to wake this phone through the distributor. */
    val registered = MutableStateFlow(false)

    /** One change of the pushers at a time: an endpoint told and its withdrawal do not cross. */
    private val turns = Mutex()

    /** How often the distributor has passed on a push since the app started: for the tests. */
    internal val pushes = AtomicInteger()

    /** The distributors installed on this phone, by package name. */
    fun distributors(context: Context): List<String> = calls.installed(context).filter { it != context.packageName }

    /**
     * The distributor chosen in the settings, if one is and it is still installed; also while
     * notifications are off, and the app is registered with it no longer.
     */
    fun chosen(context: Context): String? {
        // (A version before this one kept it with the connector alone.)
        val kept = settings(context).getString(DISTRIBUTOR, null) ?: return calls.saved(context)
        return kept.takeIf { it in calls.installed(context) }
    }

    /** What a distributor is called on this phone. */
    fun name(context: Context, distributor: String): String = try {
        val info = context.packageManager.getApplicationInfo(distributor, 0)
        context.packageManager.getApplicationLabel(info).toString()
    } catch (_: PackageManager.NameNotFoundException) {
        distributor
    }

    /**
     * Reads what was kept, and from then on follows notifications as they are turned off and
     * on ([follow]). At every start where they are on, asks the chosen distributor again, as
     * UnifiedPush asks of apps; where they are off, and the app was registered with it, has
     * it let go, and every homeserver forget the endpoint, once the accounts are back.
     */
    fun start(context: Context) {
        val app = context.applicationContext as SmaltinoApplication
        registered.value = settings(context).contains(ENDPOINT)
        if (!settings(context).contains(DISTRIBUTOR)) {
            calls.saved(context)?.let { settings(context).edit().putString(DISTRIBUTOR, it).apply() }
        }
        val distributor = chosen(context)
        if (distributor != null && app.notifier.enabled()) ask(context, distributor) else withdrawLater(app)
        scope.launch(Dispatchers.Main) {
            app.notifier.changes.map { app.notifier.enabled() }.distinctUntilChanged().drop(1)
                .collectLatest { on -> follow(app, on) }
        }
    }

    /**
     * Notifications turned on, or allowed in Android's settings: the chosen distributor is
     * asked for an endpoint, which every account's homeserver is then told of. Turned off:
     * every homeserver forgets it, the distributor lets go of the app ([withdraw]), and Google
     * forgets a token left from before the distributor.
     */
    private suspend fun follow(app: SmaltinoApplication, on: Boolean) {
        val distributor = chosen(app) ?: return
        if (on) {
            ask(app, distributor)
        } else {
            withdraw(app)
            Push.withdraw(app)
        }
    }

    /**
     * Has `distributor` give the app an endpoint ([Service.onNewEndpoint]). Saved with the
     * connector each time: it forgets it when the app lets go.
     */
    private fun ask(context: Context, distributor: String) {
        calls.save(context, distributor)
        calls.register(context)
    }

    /**
     * Has the phone woken through `distributor` from now on, instead of through Google: at
     * once where notifications are on, else once they are.
     */
    fun use(context: Context, distributor: String) {
        val app = context.applicationContext as SmaltinoApplication
        settings(context).edit().putString(DISTRIBUTOR, distributor).apply()
        if (app.notifier.enabled()) ask(context, distributor)
    }

    /** Lets go of the distributor; Google's push wakes the phone again, where it has it. */
    fun stop(context: Context) {
        val app = context.applicationContext as SmaltinoApplication
        val endpoints = endpoints(context)
        runCatching { calls.unregister(context) }
        calls.remove(context)
        settings(context).edit().remove(ENDPOINT).remove(GATEWAY).remove(LEFT).remove(DISTRIBUTOR).apply()
        registered.value = false
        scope.launch {
            for (client in app.account.everyone()) {
                for (endpoint in endpoints) runCatching { client.removePusher(APP_ID, endpoint) }
                Push.register(context, client, app.account.deviceName())
            }
        }
    }

    /** The endpoints the homeservers may know of this device: the one given last, and one left when notifications went off. */
    private fun endpoints(context: Context): Set<String> =
        settings(context).run { setOfNotNull(getString(ENDPOINT, null), getString(LEFT, null)) }

    private var withdrawing: Job? = null

    /**
     * [withdraw], once every account that was kept is back: at a start with notifications
     * off, where the app was registered with the distributor, or a homeserver may still know
     * an endpoint. (Before the accounts are back, they would not all be told.)
     */
    @Synchronized
    fun withdrawLater(app: SmaltinoApplication) {
        if (withdrawing?.isActive == true) return
        if (app.notifier.enabled() || endpoints(app).isEmpty() && calls.saved(app) == null) return
        withdrawing = scope.launch {
            app.account.stage.first { it !is Stage.Starting }
            withdraw(app)
        }
    }

    /**
     * Notifications are off: every homeserver that is signed in to forgets the endpoint, and
     * the distributor lets go of the app, so that nothing for this device goes through it
     * until they are on again. Which distributor was chosen is kept. Not cut short when they
     * are turned on meanwhile: that asks the distributor once this is done ([follow] waits
     * for it).
     */
    private suspend fun withdraw(app: SmaltinoApplication): Unit = withContext(NonCancellable) {
        turns.withLock {
            // On again meanwhile: what is registered stays.
            if (app.notifier.enabled()) return@withContext
            val settings = settings(app)
            val endpoints = endpoints(app)
            if (endpoints.isNotEmpty()) {
                // (Kept as left until every homeserver has been told: else told again at the next start.)
                settings.edit().remove(ENDPOINT).remove(GATEWAY).putString(LEFT, endpoints.first()).apply()
                registered.value = false
                var told = true
                for (client in backOnMain { app.account.everyone() }) {
                    for (endpoint in endpoints) told = runCatching { client.removePusher(APP_ID, endpoint) }.isSuccess && told
                }
                if (told) settings.edit().remove(LEFT).apply()
            }
            // (The connector forgets which distributor it was, and the app keeps it: DISTRIBUTOR.)
            if (calls.saved(app) != null) runCatching { calls.unregister(app) }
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

    /**
     * The distributor gave a (new) endpoint: every account's homeserver is told of it, while
     * notifications are on. (Not one that answers a registration from before they went off.)
     */
    suspend fun endpointArrived(context: Context, endpoint: String) {
        val app = context.applicationContext as SmaltinoApplication
        turns.withLock {
            if (!app.notifier.enabled()) return
            val before = endpoints(context) - endpoint
            val gateway = gatewayFor(endpoint)
            settings(context).edit().putString(ENDPOINT, endpoint).putString(GATEWAY, gateway).remove(LEFT).apply()
            for (client in backOnMain { app.account.everyone() }) {
                for (old in before) runCatching { client.removePusher(APP_ID, old) }
                told(context, client, app.account.deviceName())
            }
        }
    }

    /**
     * Tells one account's homeserver how to wake this phone, if a distributor gave an
     * endpoint and notifications are on; and has it forget Google's way, which would
     * announce everything twice. Returns whether it could.
     */
    suspend fun tell(context: Context, client: Client, deviceName: String): Boolean =
        turns.withLock { told(context, client, deviceName) }

    private suspend fun told(context: Context, client: Client, deviceName: String): Boolean {
        if (!(context.applicationContext as SmaltinoApplication).notifier.enabled()) return false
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
        for (endpoint in endpoints(context)) runCatching { client.removePusher(APP_ID, endpoint) }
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

        override fun onMessage(message: PushMessage, instance: String) {
            pushes.incrementAndGet()
            messageArrived(this, message.content)
        }

        override fun onRegistrationFailed(reason: FailedReason, instance: String) {
            Log.w(TAG, "the distributor refused to register smaltino: $reason")
        }

        override fun onUnregistered(instance: String) {
            Log.i(TAG, "the distributor let go of smaltino")
            val app = applicationContext as SmaltinoApplication
            val endpoints = endpoints(this)
            settings(this).edit().remove(ENDPOINT).remove(GATEWAY).remove(LEFT).apply()
            // (The app's own letting go is not heard here: the connector no longer knows of
            // that registration. This is the distributor's, or its removal: chosen is then
            // what the connector still says, as before the app kept it as well.)
            if (calls.saved(this) == null) settings(this).edit().remove(DISTRIBUTOR).apply()
            registered.value = false
            scope.launch {
                for (client in app.account.everyone()) {
                    for (endpoint in endpoints) runCatching { client.removePusher(APP_ID, endpoint) }
                }
            }
        }
    }
}

/** What [UnifiedPushing] asks of the UnifiedPush connector. The tests put a stand-in in its place ([UnifiedPushing.forTests]). */
internal interface DistributorCalls {
    /** The distributors installed on this device, by package name. */
    fun installed(context: Context): List<String>

    /** The distributor that is saved for this app, if one is and it is still installed. */
    fun saved(context: Context): String?

    /** Saves the distributor to register with. */
    fun save(context: Context, distributor: String)

    /** Asks the saved distributor for an endpoint, which comes through [UnifiedPushing.Service.onNewEndpoint]. */
    fun register(context: Context)

    /**
     * Has the distributor let go of this app. The connector then forgets which distributor
     * that was too, as it was the app's one registration with it.
     */
    fun unregister(context: Context)

    /** Forgets the saved distributor. */
    fun remove(context: Context)
}
