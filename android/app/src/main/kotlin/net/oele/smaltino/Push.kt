package net.oele.smaltino

import android.content.Context
import android.util.Log
import com.google.android.gms.tasks.Task
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID

/**
 * Being woken when something arrives while the app sleeps.
 *
 * Android stops an app that is not on screen, and an app that is stopped hears nothing.
 * Google's Firebase Cloud Messaging can wake it. So the app asks Firebase for a token
 * that stands for this phone, and tells the homeserver of a *pusher*: that token, and the
 * push gateway that can use it (crates/smaltino-push). For what the user's notification
 * settings find worth it, the homeserver tells the gateway, the gateway tells Firebase,
 * and Firebase wakes the app. Only which event in which room goes that way. The app then
 * fetches the message itself, as it always does, and announces it.
 *
 * A build that was not told of a Firebase project and a gateway has none of this, and a
 * phone without Google's services gets no token: there "Stay connected" is what remains.
 */
object Push {
    private const val TAG = "smaltino-push"
    const val APP_ID = "net.oele.smaltino"

    /** The token the homeserver was last told of, to take it back at sign-out. */
    private const val KEY = "push-key"

    /** Whether the homeserver has been told how to wake this phone. */
    val registered = MutableStateFlow(false)

    /** Whether Firebase was asked for a token and gave none: no Google Play services, as a rule. */
    val tokenless = MutableStateFlow(false)

    /** Whether this phone is woken when something arrives: then nothing has to stay running to hear of it. */
    val works: Boolean
        get() = built && registered.value || UnifiedPushing.registered.value

    /** Whether this build can be woken at all. */
    val built: Boolean
        get() = BuildConfig.FIREBASE_APP_ID.isNotEmpty() && BuildConfig.PUSH_GATEWAY.isNotEmpty()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private fun settings(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

    /** Tells Firebase which project this app belongs to. Once, when the app starts. */
    fun start(context: Context) {
        if (!built || FirebaseApp.getApps(context).isNotEmpty()) return
        FirebaseApp.initializeApp(
            context,
            FirebaseOptions.Builder()
                .setApplicationId(BuildConfig.FIREBASE_APP_ID)
                .setApiKey(BuildConfig.FIREBASE_API_KEY)
                .setProjectId(BuildConfig.FIREBASE_PROJECT)
                .setGcmSenderId(BuildConfig.FIREBASE_SENDER)
                .build(),
        )
        registered.value = settings(context).contains(KEY)
    }

    /** The token that stands for this phone, or null where Firebase gives none. */
    private suspend fun token(): String? = awaitToken { FirebaseMessaging.getInstance().token }
        .also { tokenless.value = it == null }

    internal suspend fun awaitToken(request: () -> Task<String>): String? = suspendCancellableCoroutine { waiting ->
        try {
            request().addOnCompleteListener { asked ->
                if (asked.isSuccessful) {
                    waiting.resume(asked.result)
                } else {
                    Log.w(TAG, "no token from Firebase: ${asked.exception?.message}")
                    waiting.resume(null)
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "no token from Firebase: ${e.message}")
            waiting.resume(null)
        }
    }

    /**
     * Tells the homeserver how to wake this phone: through the UnifiedPush distributor the
     * user chose, if they chose one, else through Google. Called at every start: it changes
     * nothing if it was known.
     */
    fun register(context: Context, client: Client, deviceName: String) {
        if (UnifiedPushing.chosen(context) != null) {
            scope.launch { UnifiedPushing.tell(context, client, deviceName) }
            return
        }
        if (!built) return
        scope.launch {
            val token = token() ?: return@launch
            tell(context, client, token, deviceName)
        }
    }

    /** The token from before the newest, while the accounts are told of the new one, one by one. */
    private var replaced: String? = null

    private suspend fun tell(context: Context, client: Client, token: String, deviceName: String) {
        try {
            val before = replaced ?: settings(context).getString(KEY, null)
            if (before != null && before != token) runCatching { client.removePusher(APP_ID, before) }
            // "Append": the phone's one token wakes it for every account that is signed in.
            client.setPusher(BuildConfig.PUSH_GATEWAY, APP_ID, token, deviceName, Language.current)
            if (before != null && before != token) replaced = before
            settings(context).edit().putString(KEY, token).apply()
            registered.value = true
        } catch (e: ClientException) {
            // Tried again at the next start.
            Log.w(TAG, "the homeserver did not take the pusher: ${e.message}")
        }
    }

    /** Has the homeserver forget how to wake this phone through Google, where a distributor does it now. */
    suspend fun forgetGoogle(context: Context, client: Client) {
        val token = settings(context).getString(KEY, null) ?: return
        runCatching { client.removePusher(APP_ID, token) }
    }

    /** Has the homeserver forget how to wake this phone: before signing out, while it still listens. */
    suspend fun forget(context: Context, client: Client, last: Boolean) {
        UnifiedPushing.forget(context, client)
        val token = settings(context).getString(KEY, null) ?: return
        runCatching { client.removePusher(APP_ID, token) }
        // The token is the phone's, not the account's: other accounts go on being woken through it.
        if (!last) return
        settings(context).edit().remove(KEY).apply()
        registered.value = false
    }

    /** What a check of push in the settings finds. */
    enum class Check {
        /** This build has no push: no Firebase project, no gateway. */
        NOT_BUILT,

        /** Firebase gave this phone no token: without Google Play services it cannot. */
        NO_TOKEN,

        /** The homeserver does not list this phone's pusher, so it would not wake it. */
        NOT_KNOWN,

        /** The homeserver could not be asked. */
        UNKNOWN,

        /** The homeserver would wake this phone through the gateway and Firebase. */
        WORKS,
    }

    /** Whether `client`'s homeserver would wake this phone; asks for a token first if there is none. */
    suspend fun check(context: Context, client: Client): Check {
        if (!built) return Check.NOT_BUILT
        val token = token() ?: return Check.NO_TOKEN
        val stored = settings(context).getString(KEY, null)
        // A token the homeserver was never told of (or an older one): tell it now.
        if (stored != token) tell(context, client, token, (context.applicationContext as SmaltinoApplication).account.deviceName())
        return try {
            if (client.hasPusher(APP_ID, token)) Check.WORKS else Check.NOT_KNOWN
        } catch (e: ClientException) {
            Log.w(TAG, "could not ask the homeserver for its pushers: ${e.message}")
            Check.UNKNOWN
        }
    }

    /** How a test notification went. */
    sealed interface Test {
        /** It came back through Firebase, after so many milliseconds. */
        data class Arrived(val millis: Long) : Test

        /** The gateway refused this phone's token: Firebase no longer knows it. */
        data object Refused : Test

        /** The gateway could not be reached, or answered with an error. */
        data class Unreachable(val why: String) : Test

        /** The gateway took it, and nothing came within half a minute. */
        data object NeverCame : Test

        /** There is no token to send it to. */
        data object NoToken : Test
    }

    /** Test notifications as they arrive, by their event ID. */
    private val tests = MutableSharedFlow<String>(extraBufferCapacity = 8)

    /** What marks a test notification: no homeserver sends an event ID like it. */
    private const val TEST = "\$smaltino-push-test-"

    /**
     * Sends this phone a notification the way the homeserver does: to the gateway, which
     * hands it to Firebase, which wakes the app. It tests all of the way but the
     * homeserver's own step, which [check] covers by asking whether it lists the pusher.
     * The app shows it as a notification, if it may.
     */
    suspend fun test(): Test {
        if (!built) return Test.NoToken
        val token = token() ?: return Test.NoToken
        val event = TEST + UUID.randomUUID()
        val notification = JSONObject()
            .put("event_id", event)
            .put("prio", "high")
            .put("counts", JSONObject().put("unread", 0))
            .put("devices", JSONArray().put(JSONObject().put("app_id", APP_ID).put("pushkey", token)))
        val started = System.currentTimeMillis()
        return coroutineScope {
            val came = async { withTimeoutOrNull(TEST_WAIT) { tests.first { it == event } } }
            val sent = withContext(Dispatchers.IO) {
                try {
                    val connection = URL(BuildConfig.PUSH_GATEWAY).openConnection() as HttpURLConnection
                    connection.setRequestProperty("User-Agent", Platform.userAgent)
                    connection.requestMethod = "POST"
                    connection.doOutput = true
                    connection.connectTimeout = 10_000
                    connection.readTimeout = 15_000
                    connection.setRequestProperty("Content-Type", "application/json")
                    connection.outputStream.use { it.write(JSONObject().put("notification", notification).toString().toByteArray()) }
                    val status = connection.responseCode
                    if (status != 200) {
                        Test.Unreachable("HTTP $status")
                    } else {
                        val answer = connection.inputStream.bufferedReader().use { it.readText() }
                        val rejected = JSONObject(answer).optJSONArray("rejected")
                        if (rejected != null && (0 until rejected.length()).any { rejected.optString(it) == token }) Test.Refused else null
                    }
                } catch (e: Exception) {
                    Test.Unreachable(e.message ?: e.javaClass.simpleName)
                }
            }
            if (sent != null) {
                came.cancel()
                if (sent == Test.Refused) renew()
                sent
            } else if (came.await() != null) {
                Test.Arrived(System.currentTimeMillis() - started)
            } else {
                Test.NeverCame
            }
        }
    }

    /** Drops the token the gateway refused; Firebase makes a new one, and [Service.onNewToken] passes it on. */
    private suspend fun renew() {
        try {
            suspendCancellableCoroutine { done ->
                FirebaseMessaging.getInstance().deleteToken().addOnCompleteListener { done.resume(Unit) }
            }
            token()
        } catch (e: Exception) {
            Log.w(TAG, "could not renew the token: ${e.message}")
        }
    }

    /** What Firebase calls: with a new token for this phone, and with every knock. */
    class Service : FirebaseMessagingService() {
        override fun onNewToken(token: String) {
            val app = application as SmaltinoApplication
            // (Not while a UnifiedPush distributor wakes the phone instead.)
            if (UnifiedPushing.chosen(app) != null) return
            // Every account that is signed in is woken through the phone's one token.
            scope.launch { for (client in app.account.everyone()) tell(app, client, token, app.account.deviceName()) }
        }

        /**
         * A knock: something arrived for this account. If the app was not running it has
         * been started for this, has signed in from what it kept and begun to sync; what
         * arrives is announced as it is when the app runs anyway (Notifier). Android lets
         * the app live for as long as this takes, within some twenty seconds, so this waits
         * until the event has been announced.
         */
        override fun onMessageReceived(message: RemoteMessage) {
            val app = application as SmaltinoApplication
            val event = message.data["event_id"]
            if (event != null && event.startsWith(TEST)) {
                Log.i(TAG, "a test notification came")
                app.notifier.showTest()
                tests.tryEmit(event)
                return
            }
            val room = message.data["room_id"]
            Log.i(TAG, "woken for an event")
            runBlocking {
                // (Syncing, which rests while the app is out of sight, until it is announced.)
                Resting.awakeFor {
                    withTimeoutOrNull(WAIT) {
                        app.notifier.announced.first { it == event || it == room }
                    }
                }
            }
        }
    }

    private const val WAIT = 18_000L

    /** How long a test notification is waited for. */
    private const val TEST_WAIT = 30_000L
}
