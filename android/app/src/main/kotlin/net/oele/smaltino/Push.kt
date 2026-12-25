package net.oele.smaltino

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import com.google.android.gms.tasks.Task
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.installations.FirebaseInstallations
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID

/** What [Push] asks of Google's Firebase. The tests put a stand-in in its place ([Push.forTests]). */
internal interface FirebaseCalls {
    /** Starts Firebase for this app, unless it runs already. */
    fun start(context: Context)

    /** The token that stands for this device: made first, where there is none. */
    fun token(): Task<String>

    /** Has Google forget the token. With automatic tokens off, no new one comes until one is asked for. */
    fun deleteToken(): Task<Void>

    /**
     * Has Google forget this app's Firebase installation (its installation ID), on the device
     * and at Google. Only once the token is gone: for a token it still keeps, Firebase would
     * make a new installation at once. A new one is made when a token is next asked for.
     */
    fun deleteInstallation(): Task<Void>
}

/** Google's own Firebase, for the project this build was told of. */
private object GoogleFirebase : FirebaseCalls {
    override fun start(context: Context) {
        if (FirebaseApp.getApps(context).isNotEmpty()) return
        FirebaseApp.initializeApp(
            context,
            FirebaseOptions.Builder()
                .setApplicationId(BuildConfig.FIREBASE_APP_ID)
                .setApiKey(BuildConfig.FIREBASE_API_KEY)
                .setProjectId(BuildConfig.FIREBASE_PROJECT)
                .setGcmSenderId(BuildConfig.FIREBASE_SENDER)
                .build(),
        )
    }

    override fun token(): Task<String> = FirebaseMessaging.getInstance().token

    override fun deleteToken(): Task<Void> = FirebaseMessaging.getInstance().deleteToken()

    override fun deleteInstallation(): Task<Void> = FirebaseInstallations.getInstance().delete()
}

/**
 * Firebase, only while it is [allowed]: started and asked for a token only then. Asked again
 * after each wait for Google, as notifications can be turned off, or a distributor chosen,
 * meanwhile.
 */
internal class FirebaseAccess(
    val allowed: () -> Boolean,
    private val calls: () -> FirebaseCalls,
    private val context: Context,
) {
    /**
     * Whether a token was asked for since the app started, and not forgotten since with the
     * installation: Google may hold either.
     */
    @Volatile var asked = false
        private set

    /** Whether it is allowed now, each time that may have changed, and once to begin with; no repeats. */
    fun changes(decisions: StateFlow<Int>) = decisions.map { allowed() }.distinctUntilChanged()

    @Synchronized
    fun start(): Boolean {
        if (!allowed()) return false
        try {
            calls().start(context)
        } catch (e: RuntimeException) {
            Log.w("smaltino-push", "could not start Firebase: ${e.message}")
            return false
        }
        return allowed()
    }

    suspend fun token(): String? {
        if (!start()) return null
        asked = true
        return Push.awaitToken { calls().token() }.takeIf { allowed() }
    }

    /**
     * Has Google forget this device, starting Firebase for that alone where it does not run
     * (for a token from before notifications were off): its token, and then the app's
     * Firebase installation, so that nothing that stands for the device is left with Google.
     * The installation only once the token is gone, as Firebase would make a new one for a
     * token it still keeps. Asked for a token again, Firebase makes a new installation.
     * Whether Google was told of both.
     */
    suspend fun forget(): Boolean {
        val done = forgetToken() && told("installation") { it.deleteInstallation() }
        if (done) asked = false
        return done
    }

    /**
     * Has Google forget this device's token alone, for one the gateway found it no longer
     * knows: the installation stays, and the next token is of it. Whether Google was told.
     */
    suspend fun forgetToken(): Boolean = told("token") { it.deleteToken() }

    /** Whether Google did what it was asked, within [FORGET_WAIT]. */
    private suspend fun told(what: String, ask: (FirebaseCalls) -> Task<Void>): Boolean {
        val calls = calls()
        return withTimeoutOrNull(FORGET_WAIT) {
            suspendCancellableCoroutine { waiting ->
                try {
                    calls.start(context)
                    ask(calls).addOnCompleteListener { done ->
                        if (!done.isSuccessful) Log.w("smaltino-push", "Google did not forget the $what: ${done.exception?.message}")
                        waiting.resume(done.isSuccessful)
                    }
                } catch (e: Exception) {
                    Log.w("smaltino-push", "could not have Google forget the $what: ${e.message}")
                    waiting.resume(false)
                }
            }
        } == true
    }

    private companion object {
        /** How long Google is given to forget a token or an installation; else it is tried again at the next start. */
        const val FORGET_WAIT = 30_000L
    }
}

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
 * Only while notifications are on, and no UnifiedPush distributor wakes the device instead.
 * Until then the app neither starts Firebase nor asks it for a token, so nothing of this
 * device reaches Google: Firebase does not start with the app (the manifest takes its
 * FirebaseInitProvider out) and makes no token by itself (automatic tokens are off there
 * too). Turned on, every account is registered; turned off, every homeserver forgets the
 * token, and Google forgets the token and the app's Firebase installation (its installation
 * ID), so that nothing of the device is left with it; on again, Firebase makes a new
 * installation. (With a distributor, UnifiedPushing follows notifications, and has a token
 * left from before it withdrawn here too.) Once after an update with notifications off,
 * Firebase is started for one thing: to have Google delete an installation an earlier
 * version may have left ([forgetLeftover]).
 *
 * A build that was not told of a Firebase project and a gateway has none of this, and a
 * phone without Google's services gets no token: there "Stay connected" is what remains.
 */
object Push {
    private const val TAG = "smaltino-push"
    const val APP_ID = "net.oele.smaltino"

    /** The token the homeserver was last told of, to take it back at sign-out. */
    private const val KEY = "push-key"

    /**
     * A token the homeservers were told to forget when notifications went off, and Google
     * not yet, or not yet the installation (it could not be reached): told again at the next
     * start.
     */
    private const val LEFT = "push-key-left"

    /**
     * Noted once Google has deleted the Firebase installation an earlier version may have
     * left ([forgetLeftover]), or once there can be none: on a fresh install, or where Google
     * forgot the token and the installation as notifications went off ([withdraw]).
     */
    private const val LEFTOVER_GONE = "fid-cleanup-1"

    /** Whether the homeserver has been told how to wake this phone. */
    val registered = MutableStateFlow(false)

    /** Whether Firebase was asked for a token and gave none: no Google Play services, as a rule. */
    val tokenless = MutableStateFlow(false)

    /** Whether this phone is woken when something arrives: then nothing has to stay running to hear of it. */
    val works: Boolean
        get() = built && registered.value || UnifiedPushing.registered.value

    /** Whether this build can be woken at all. */
    val built: Boolean
        get() = forTests != null || BuildConfig.FIREBASE_APP_ID.isNotEmpty() && BuildConfig.PUSH_GATEWAY.isNotEmpty()

    /**
     * For the tests: a stand-in for Google's Firebase, and the gateway the homeserver is told
     * of, as in a build that has push. (Test builds have no Firebase project.)
     */
    @Volatile internal var forTests: Pair<FirebaseCalls, String>? = null

    private val gateway: String
        get() = forTests?.second ?: BuildConfig.PUSH_GATEWAY

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private fun settings(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

    private lateinit var firebase: FirebaseAccess

    /** One change of the pushers at a time: a registration and the withdrawal of the token do not cross. */
    private val turns = Mutex()

    /**
     * Starts Firebase where notifications are on (a process started for a knock needs it
     * too), and from then on follows the user's choice ([follow]).
     */
    fun start(app: SmaltinoApplication) {
        firebase = FirebaseAccess(
            allowed = { built && app.notifier.enabled() && UnifiedPushing.chosen(app) == null },
            calls = { forTests?.first ?: GoogleFirebase },
            context = app,
        )
        if (built) registered.value = settings(app).contains(KEY)
        firebase.start()
        // Once: an installation an earlier version may have left with Google.
        if (built) scope.launch { forgetLeftover(app) }
        // (Once the app has started: its accounts come after this. As it was at the start is
        // left out: each account registers, or takes back, as it comes back: Account.enter.)
        scope.launch(Dispatchers.Main) {
            firebase.changes(app.notifier.changes).drop(1).collectLatest { allowed -> follow(app, allowed) }
        }
    }

    /**
     * Notifications turned on, or allowed in Android's settings: every account that is signed
     * in is registered (Account.enter registers each one at sign-in). Turned off: every
     * homeserver forgets the token, and Google the token and the installation ([withdraw]).
     */
    private suspend fun follow(app: SmaltinoApplication, allowed: Boolean) {
        if (!allowed) {
            // (Not where a distributor was chosen: the homeservers forget Google's way for that
            // as they are told of the distributor's, and Google's comes back where it is let go of.)
            if (built && !app.notifier.enabled()) withdraw(app)
            return
        }
        if (app.account.everyone().isEmpty()) return
        val token = token()
        if (token != null) for (client in app.account.everyone()) tell(app, client, token, app.account.deviceName())
        // Only choose the fallback once the first registration has had a chance.
        val staying = Built.staying ?: return
        if (firebase.allowed() && !works && app.account.everyone().isNotEmpty() && !staying.wanted(app)) {
            staying.want(app, true)
            app.notifier.changes.value += 1
        }
    }

    /**
     * Where there is no registration to wait for, fall back straight away. With a distributor
     * chosen there is one, though it has let go of the app while notifications were off: it is
     * asked again as they come on, and then wakes the device.
     */
    fun needsConnection(context: Context): Boolean =
        !works && UnifiedPushing.chosen(context) == null && (!built || !firebase.allowed())

    /** The token that stands for this phone, or null where Firebase gives none, or may not be asked. */
    private suspend fun token(): String? {
        val token = firebase.token()
        // (Said of an answer from Firebase alone, not of a question that was not allowed.)
        if (firebase.allowed()) tokenless.value = token == null
        return token
    }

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
     * Tells the homeserver how to wake this phone, where notifications are on: through the
     * UnifiedPush distributor the user chose, if they chose one, else through Google. Called
     * at every start: it changes nothing if it was known. With notifications off, what is
     * still registered is taken back, the distributor's endpoint and Google's token: one
     * that a version from before this registered whatever the notifications, or one left
     * when they were refused in Android's settings, which stops the app.
     */
    fun register(context: Context, client: Client, deviceName: String) {
        val app = context.applicationContext as SmaltinoApplication
        if (UnifiedPushing.chosen(context) != null && app.notifier.enabled()) {
            scope.launch { UnifiedPushing.tell(context, client, deviceName) }
            return
        }
        if (!firebase.allowed()) {
            if (app.notifier.enabled()) return
            // Off, with a distributor chosen or not: what it was told is taken back as well.
            UnifiedPushing.withdrawLater(app)
            val kept = settings(context).run { contains(KEY) || contains(LEFT) }
            if (built && kept) withdrawLater(app)
            return
        }
        scope.launch {
            val token = token() ?: return@launch
            tell(context, client, token, deviceName)
        }
    }

    /** The token from before the newest, while the accounts are told of the new one, one by one. */
    private var replaced: String? = null

    private suspend fun tell(context: Context, client: Client, token: String, deviceName: String) {
        turns.withLock {
            if (!firebase.allowed()) return
            try {
                val before = replaced ?: settings(context).run { getString(KEY, null) ?: getString(LEFT, null) }
                if (before != null && before != token) runCatching { client.removePusher(APP_ID, before) }
                if (!firebase.allowed()) return
                // "Append": the phone's one token wakes it for every account that is signed in.
                client.setPusher(gateway, APP_ID, token, deviceName, Language.current)
                if (before != null && before != token) replaced = before
                settings(context).edit().putString(KEY, token).remove(LEFT).apply()
                registered.value = true
            } catch (e: ClientException) {
                // Tried again at the next start.
                Log.w(TAG, "the homeserver did not take the pusher: ${e.message}")
            }
        }
    }

    private var withdrawing: Job? = null

    /** [withdraw], once every account that was kept is back: each homeserver is to forget the token. */
    @Synchronized
    private fun withdrawLater(app: SmaltinoApplication) {
        if (withdrawing?.isActive == true) return
        withdrawing = scope.launch {
            app.account.stage.first { it !is Stage.Starting }
            withdraw(app)
        }
    }

    /**
     * Notifications are off: every homeserver that is signed in to forgets this device's
     * token, and then Google forgets the token and the installation, so that nothing for this
     * device goes through Google, and nothing that stands for it is left there, until they
     * are on again. Not cut short when they are turned on meanwhile: that registers
     * once this is done ([follow] waits for it). Also where a distributor wakes the device
     * now, for a token from before it (UnifiedPushing).
     */
    internal suspend fun withdraw(app: SmaltinoApplication): Unit = withContext(NonCancellable) {
        turns.withLock {
            // On again meanwhile: what is registered stays.
            if (firebase.allowed()) return@withContext
            val settings = settings(app)
            val token = settings.getString(KEY, null) ?: settings.getString(LEFT, null)
            if (token == null && !firebase.asked) return@withContext
            if (token != null) {
                for (client in backOnMain { app.account.everyone() }) runCatching { client.removePusher(APP_ID, token) }
                settings.edit().remove(KEY).putString(LEFT, token).apply()
            }
            replaced = null
            registered.value = false
            // Where Google could not be told (the token, or the installation), it is told at the
            // next start. Told, the device has no installation left: none from before either.
            if (firebase.forget()) settings.edit().remove(LEFT).putBoolean(LEFTOVER_GONE, true).apply()
        }
    }

    /**
     * Once, at a start with notifications off: has Google delete the app's Firebase
     * installation, and a token of it, that an earlier version may have left with nothing kept
     * here to say so (no token kept, none left over). Versions 2057 to 2079 had Google forget
     * only the token as notifications went off, and kept the installation; versions before
     * those started Firebase with the app, which made a token, and so an installation, on
     * every device, also on one never signed in, which kept no token. Noted as done
     * ([LEFTOVER_GONE]) once Google did it; until then tried again at every start, as [LEFT]
     * is.
     *
     * Not while notifications are on, also where a distributor wakes the device instead: the
     * installation is in use, or kept for when Google's way comes back ([follow]), and it goes
     * as they are turned off ([withdraw]). Where a token is kept, or left over, [withdraw] has
     * Google forget it and the installation as an account comes back, and notes this done.
     * Not on a fresh install either: no earlier version ran there, and Firebase stays
     * unstarted.
     *
     * What Google's Firebase does where the device has no installation, read in the bytecode
     * of the versions this build has (firebase-messaging 26.0.2, firebase-installations
     * 20.0.0): FirebaseMessaging.deleteToken returns at once where Firebase keeps no token,
     * without asking Google Play services or Google; FirebaseInstallations.delete has
     * Google's server delete the installation only where one was registered there, and
     * otherwise only notes on the device that there is none. Neither makes an installation.
     * Starting Firebase to ask them does reach Google Play services on the device, though:
     * FirebaseMessaging starts along with Firebase (its component is "always eager"), and
     * from Android 10 on tells Play services, once, whether to keep the notifications it
     * shows for the app (setRetainProxiedNotifications). Hence not on a fresh install, which
     * can have nothing left.
     */
    internal suspend fun forgetLeftover(
        app: SmaltinoApplication,
        afresh: () -> Boolean = { installedAfresh(app) },
    ): Unit = withContext(NonCancellable) {
        turns.withLock {
            val settings = settings(app)
            if (!built || settings.getBoolean(LEFTOVER_GONE, false)) return@withContext
            if (afresh()) {
                settings.edit().putBoolean(LEFTOVER_GONE, true).apply()
                return@withContext
            }
            if (app.notifier.enabled()) return@withContext
            if (settings.contains(KEY) || settings.contains(LEFT)) return@withContext
            if (firebase.forget()) settings.edit().putBoolean(LEFTOVER_GONE, true).apply()
        }
    }

    /**
     * Whether this version was installed afresh, not over an earlier one: Android notes when
     * the app was first installed and when it was last updated, the same moment until it is
     * updated.
     */
    private fun installedAfresh(context: Context): Boolean = try {
        val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.packageManager.getPackageInfo(context.packageName, PackageManager.PackageInfoFlags.of(0))
        } else {
            @Suppress("DEPRECATION")
            context.packageManager.getPackageInfo(context.packageName, 0)
        }
        info.firstInstallTime == info.lastUpdateTime
    } catch (e: PackageManager.NameNotFoundException) {
        false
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

        /** Notifications are off on this device. */
        OFF,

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
        val token = token() ?: return if (firebase.allowed()) Check.NO_TOKEN else Check.OFF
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

    /**
     * Drops the token the gateway refused; Firebase makes a new one, of the same installation,
     * and [Service.onNewToken] passes it on.
     */
    private suspend fun renew() {
        if (!firebase.allowed()) return
        firebase.forgetToken()
        token()
    }

    /** What Firebase calls: with a new token for this phone, and with every knock. */
    class Service : FirebaseMessagingService() {
        override fun onNewToken(token: String) {
            val app = application as SmaltinoApplication
            if (!firebase.allowed()) return
            // Every account that is signed in is woken through the phone's one token.
            scope.launch {
                for (client in backOnMain { app.account.everyone() }) tell(app, client, token, app.account.deviceName())
            }
        }

        /**
         * A knock: something arrived for this account. If the app was not running it has
         * been started for this, has signed in from what it kept and begun to sync; what
         * arrives is announced as it is when the app runs anyway (Notifier). Android lets
         * the app live for as long as this takes, within some twenty seconds, so this waits
         * until the event has been announced.
         */
        override fun onMessageReceived(message: RemoteMessage) {
            if (!firebase.allowed()) return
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
