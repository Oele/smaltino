package net.oele.smaltino

import android.content.Context
import android.os.Build
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.flow.first
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.SyncState

/** Where the app is: finding out, waiting for a sign-in, or signed in. */
sealed interface Stage {
    data object Starting : Stage

    /**
     * The sign-in form. `notice` is something to tell the user on it; `back` is the account
     * that was on screen, when this is for adding one to it.
     */
    data class SignedOut(val notice: String? = null, val back: String? = null) : Stage

    data class SignedIn(val client: Client) : Stage
}

/**
 * The accounts this app is signed in to, kept across restarts. All of them are signed in
 * and hear from their servers at the same time; one of them is on screen.
 *
 * The core hands out a string that brings a session back ([Client.session]); it holds the
 * access token. Each is kept sealed ([Vault]), with the key that encrypts its device's
 * store, in a file among the app's own, in the part that Android leaves out of backups,
 * next to the folder in which the core keeps the devices' keys and
 * caches.
 */
class Account(context: Context, private val notifier: Notifier) {
    private val context = context.applicationContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val home: File = context.noBackupFilesDir
    private val sessions = File(home, SESSIONS)
    private val stores = File(home, "stores")
    private val settings = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

    private val current = MutableStateFlow<Stage>(Stage.Starting)
    val stage: StateFlow<Stage> = current

    /** Everyone who is signed in, by Matrix ID, in the order they signed in on this device. */
    private val clients = LinkedHashMap<String, Client>()
    private val watching = HashMap<String, Subscription>()
    private val renewing = HashMap<String, Subscription>()
    private val states = HashMap<String, SyncState>()

    /**
     * One account let go of at a time: a sign-out here and the account's own sync, which hears
     * the server refuse the token, both let go of it ([leave]).
     */
    private val leaving = Mutex()

    private val signedIn = MutableStateFlow<List<String>>(emptyList())

    /** The accounts that are signed in here, by Matrix ID. */
    val accounts: StateFlow<List<String>> = signedIn

    private val connection = MutableStateFlow<SyncState>(SyncState.Idle)

    /** How the connection to the server is doing, for the account that is on screen. */
    val sync: StateFlow<SyncState> = connection

    private val restrictionsWatched = HashMap<String, Subscription>()
    private val restrictions = HashMap<String, AccountState>()
    private val restriction = MutableStateFlow<AccountState>(AccountState.Usable)

    /**
     * Whether the server's admin locked or suspended the account on screen (the core's
     * `subscribeAccountState`; ui/Restricted.kt shows it).
     */
    val accountState: StateFlow<AccountState> = restriction

    private val catchingUpWatched = HashMap<String, Subscription>()
    /** Whether each account is catching up with its server, as [catchingUp] says it. */
    private val catching = HashMap<String, Boolean>()
    /** What the core said last for each account, by a number that grows with every word of it. */
    private val catchingHeard = HashMap<String, Int>()
    private var catchingHeardSoFar = 0
    private val catchingUpShown = MutableStateFlow(false)

    /**
     * Whether the account on screen is catching up with its server, once that has gone on
     * for a second: what the device kept is on screen meanwhile, and a quick catch-up is not
     * worth a flash. Caught up is said at once. (As iOS's `Session.catchingUp`; the core's
     * `subscribeCatchingUp` says when.)
     */
    val catchingUp: StateFlow<Boolean> = catchingUpShown

    /** The server that was signed in to last, to fill in on the form. */
    val lastServer: String
        get() = settings.getString(LAST_SERVER, null).orEmpty()

    /** The account on screen, if one is. */
    private val shown: String?
        get() = (current.value as? Stage.SignedIn)?.client?.userId()

    /**
     * The conversation that is on screen, if one is: where the app comes back to when it is
     * started again, kept for each account. Signing out forgets it.
     */
    var openRoom: String?
        get() = shown?.let { settings.getString("$OPEN_ROOM:$it", null) }
        set(room) {
            val key = "$OPEN_ROOM:${shown ?: return}"
            settings.edit().apply { if (room == null) remove(key) else putString(key, room) }.apply()
        }

    init {
        scope.launch { resume() }
    }

    /** The file that keeps the session of an account, sealed: named by the ID, in letters a file may have. */
    private fun kept(userId: String) = File(sessions, named(userId) + ".sealed")

    /** Where it was kept before it was sealed, and still is on a phone whose keystore fails. */
    private fun keptPlain(userId: String) = File(sessions, named(userId) + ".json")

    private fun named(userId: String) = userId.toByteArray().joinToString("") { "%02x".format(it) }

    /**
     * Keeps the session of an account, sealed, and lets go of any copy that was not. A
     * store without a key is kept unsealed where sealing fails; one with a key cannot be.
     */
    private fun keep(userId: String, session: String, storeKey: ByteArray?) {
        try {
            Kept(session, storeKey).sealInto(kept(userId))
        } catch (e: java.security.GeneralSecurityException) {
            if (storeKey != null) throw e
            android.util.Log.w("smaltino", "the session is kept unsealed: the keystore fails", e)
            keptPlain(userId).writeText(session)
            return
        }
        keptPlain(userId).delete()
    }

    private suspend fun resume() {
        val found = withContext(Dispatchers.IO) {
            sessions.mkdirs()
            // From before there could be several: the one session, in a file of its own.
            val old = File(home, SESSION)
            // Halves of files that were being written when the app was stopped.
            sessions.listFiles { file -> file.name.endsWith(".new") }?.forEach(File::delete)
            val files = sessions.listFiles { file -> file.name.endsWith(".sealed") || file.name.endsWith(".json") }
                .orEmpty().sortedBy(File::lastModified)
            // An unsealed copy left beside a sealed one by an app stopped in between: the sealed one holds.
            val sealed = files.filter { it.name.endsWith(".sealed") }.map(File::nameWithoutExtension).toSet()
            val (stale, current) = files.partition { it.name.endsWith(".json") && it.nameWithoutExtension in sealed }
            stale.forEach(File::delete)
            listOfNotNull(old.takeIf(File::isFile)) + current
        }
        var notice: String? = null
        for (file in found) {
            val held = try {
                withContext(Dispatchers.IO) { Kept.from(file) }
            } catch (e: Exception) {
                if (e !is java.io.IOException && e !is java.security.GeneralSecurityException &&
                    e !is org.json.JSONException && e !is IllegalArgumentException
                ) {
                    throw e
                }
                // A session that cannot be read is no use to keep: the keystore lost its key, say.
                android.util.Log.w("smaltino", "a kept session could not be read", e)
                withContext(Dispatchers.IO) { file.delete() }
                notice = t("A sign-in kept on this device could not be read. Sign in again.")
                continue
            }
            val client = try {
                Client.restore(held.session, held.storeKey)
            } catch (e: ClientException) {
                // Nor is one that cannot be brought back.
                withContext(Dispatchers.IO) { file.delete() }
                notice = e.message
                continue
            }
            if (file != kept(client.userId())) {
                // From before sessions were sealed: sealed now. The store stays as it was
                // made, without a key, until the account signs in here again.
                try {
                    withContext(Dispatchers.IO) {
                        keep(client.userId(), held.session, held.storeKey)
                        if (file != keptPlain(client.userId())) file.delete()
                    }
                } catch (e: java.io.IOException) {
                    android.util.Log.w("smaltino", "a session from before is left as it was", e)
                }
                if (file.parentFile != sessions) {
                    settings.getString(OPEN_ROOM, null)?.let {
                        settings.edit().putString("$OPEN_ROOM:${client.userId()}", it).remove(OPEN_ROOM).apply()
                    }
                }
            }
            enter(client, held.storeKey)
        }
        onScreen {
            val first = settings.getString(SHOWN, null)?.let(clients::get) ?: clients.values.firstOrNull()
            current.value = if (first != null) Stage.SignedIn(first) else Stage.SignedOut(notice)
            // What its core said before it was on screen.
            if (first != null) {
                connection.value = states[first.userId()] ?: SyncState.Idle
                catchingUpShown.value = catching[first.userId()] == true
                restriction.value = restrictions[first.userId()] ?: AccountState.Usable
            }
            follow()
        }
    }

    /** Signs in as a new device. Throws [ClientException] with what the server or the core said. */
    suspend fun signIn(server: String, username: String, password: String) {
        val storeKey = withContext(Dispatchers.IO) { Vault.newStoreKey() }
        val client = Client.login(stores.path, storeKey, server, username, password, deviceName())
        settings.edit().putString(LAST_SERVER, server).apply()
        take(client, storeKey)
    }

    /**
     * Signs in as a new device by a QR code: `code` scanned from a device signed in already,
     * or, without it, a code shown here for one to scan, at `server`. `listener` is told each
     * step. Throws [ClientException] with what the server or the core said.
     */
    suspend fun signInByQr(login: QrLogin, code: ByteArray?, server: String?, listener: QrStepListener) {
        val storeKey = withContext(Dispatchers.IO) { Vault.newStoreKey() }
        val client = if (code != null) {
            login.signInScanned(stores.path, storeKey, code, BuildConfig.HOME, listener)
        } else {
            login.signInShowing(stores.path, storeKey, server.orEmpty(), BuildConfig.HOME, listener)
        }
        server?.let { settings.edit().putString(LAST_SERVER, it).apply() }
        take(client, storeKey)
    }

    /** Keeps a client that has just signed in, with the key of its store, and puts it on screen. */
    private suspend fun take(client: Client, storeKey: ByteArray?) {
        // Signed in again to an account that is here already: the new device takes its place.
        clients[client.userId()]?.let { before ->
            leaving.withLock {
                runCatching { before.logout() }
                forget(before)
            }
        }
        try {
            withContext(Dispatchers.IO) {
                sessions.mkdirs()
                keep(client.userId(), client.session(), storeKey)
            }
        } catch (e: Exception) {
            if (e !is java.io.IOException && e !is java.security.GeneralSecurityException) throw e
            // Not kept, it would be lost at the next start: no device is left behind for it.
            android.util.Log.w("smaltino", "a sign-in could not be kept", e)
            runCatching { client.logout() }
            withContext(Dispatchers.IO) { File(client.storeDir()).deleteRecursively() }
            throw ClientException.Failed(t("This device could not keep the sign-in. Try again."))
        }
        enter(client, storeKey)
        onScreen { show(client.userId()) }
    }

    /** Keep the chosen redirect with the attempt, even if Android's link settings change meanwhile. */
    private data class BrowserAttempt(val signIn: OAuthSignIn, val storeKey: ByteArray?, val callback: BrowserCallback)

    private var inBrowser: BrowserAttempt? = null

    /**
     * Begins signing in at the server's own page, as a new device, and gives the page's
     * address, for a browser. The browser comes back to an address that only this app
     * opens ([cameBack]). Throws [ClientException] with what the server or the core said.
     */
    internal suspend fun signInInBrowser(
        server: String,
        sso: Boolean = false,
        callback: BrowserCallback = BrowserCallback.forDevice(context),
    ): String {
        val storeKey = withContext(Dispatchers.IO) { Vault.newStoreKey() }
        // The newer way where the server has it; the older one ("single sign-on") where that is all there is.
        val begun = if (sso) {
            beginSso(stores.path, storeKey, server, callback.redirect, deviceName())
        } else {
            beginOauth(stores.path, storeKey, server, callback.redirect, callback.clientUri)
        }
        inBrowser = BrowserAttempt(begun, storeKey, callback)
        settings.edit().putString(LAST_SERVER, server).apply()
        return begun.url()
    }

    /**
     * The browser has come back from the server's page: the sign-in is finished with what it
     * brought, if that is its answer. Any app or page can open the address it comes back to,
     * with whatever it likes: a token of an account of its own (which signed the user in to
     * that), or an answer to no sign-in (which ended the one going on). Those are let be.
     */
    fun cameBack(with: String) {
        val (begun, storeKey, callback) = inBrowser ?: return
        if (!callback.matches(with) || !begun.answers(with)) return
        inBrowser = null
        val back = (current.value as? Stage.SignedOut)?.back
        scope.launch {
            try {
                take(begun.finish(with), storeKey)
            } catch (e: ClientException) {
                onScreen { current.value = Stage.SignedOut(e.message, back) }
            }
        }
    }

    /** Takes a client among those that are signed in: it syncs, announces and can be woken. */
    private suspend fun enter(client: Client, storeKey: ByteArray?) {
        val user = client.userId()
        onScreen {
            clients[user] = client
            signedIn.value = clients.keys.toList()
        }
        val watch = client.subscribeSyncState(
            object : SyncStateListener {
                override fun onChange(state: SyncState) = onMain {
                    states[user] = state
                    if (shown == user) connection.value = state
                    // Ended from somewhere else: there is nothing left to tell the server.
                    if (state is SyncState.SignedOut) {
                        scope.launch { leave(client, t("This device was signed out. Sign in again to go on.")) }
                    }
                }
            },
        )
        val catchingUp = client.subscribeCatchingUp(
            object : CatchingUpListener {
                override fun onChange(catchingUp: Boolean) = onMain { heardCatchingUp(user, catchingUp) }
            },
        )
        // Locked or suspended by the server's admin. Nothing is signed out for it: a lock
        // keeps the session, and everything goes on once it is lifted.
        val restricted = client.subscribeAccountState(
            object : AccountStateListener {
                override fun onChange(state: AccountState) = onMain {
                    restrictions[user] = state
                    if (shown == user) restriction.value = state
                }
            },
        )
        // A session from a server's own sign-in page has tokens that are renewed as they
        // are used: each renewal is what has to be kept from then on.
        val renewals = client.subscribeSession(
            object : SessionListener {
                override fun onChange(session: String) {
                    scope.launch(Dispatchers.IO) {
                        if (clients[user] !== client) return@launch
                        try {
                            keep(user, session, storeKey)
                        } catch (e: Exception) {
                            if (e !is java.io.IOException && e !is java.security.GeneralSecurityException) throw e
                            android.util.Log.w("smaltino", "a renewed session could not be kept", e)
                        }
                    }
                }
            },
        )
        onScreen {
            watching[user] = watch
            catchingUpWatched[user] = catchingUp
            restrictionsWatched[user] = restricted
            renewing[user] = renewals
            notifier.watch(client)
            Ringing.watch(context, client)
        }
        client.startSync()
        onScreen { follow() }
        Push.register(context, client, deviceName())
    }

    /** Catching up is said once it has gone on for a second ([catchingUp]); caught up, at once. */
    private fun heardCatchingUp(user: String, now: Boolean) {
        val heard = ++catchingHeardSoFar
        catchingHeard[user] = heard
        if (!now) return catching(user, false)
        scope.launch {
            delay(CATCHING_UP_SAID_AFTER)
            onScreen { if (catchingHeard[user] == heard) catching(user, true) }
        }
    }

    private fun catching(user: String, now: Boolean) {
        catching[user] = now
        if (shown == user) catchingUpShown.value = now
    }

    /** The clients of all accounts that are signed in. */
    fun everyone(): List<Client> = clients.values.toList()

    /**
     * The client of an account, once it is back: after a start of the app (for a touch on a
     * notification, say) the accounts are brought back a moment later. Nothing if it does not
     * come within a few seconds, as for an account that was signed out meanwhile.
     */
    suspend fun clientOf(userId: String): Client? = withTimeoutOrNull(8_000) {
        signedIn.first { userId in it }
        onScreen { clients[userId] }
    }

    /** Puts another of the accounts that are signed in on screen. */
    fun show(userId: String) {
        val client = clients[userId] ?: return
        settings.edit().putString(SHOWN, userId).apply()
        connection.value = states[userId] ?: SyncState.Idle
        catchingUpShown.value = catching[userId] == true
        restriction.value = restrictions[userId] ?: AccountState.Usable
        current.value = Stage.SignedIn(client)
    }

    /** Shows the sign-in form for a further account, with a way back to the one on screen. */
    fun add() {
        val back = shown ?: return
        current.value = Stage.SignedOut(back = back)
    }

    /**
     * Signs the account on screen out at the server and removes what it kept here. Once this
     * returns, the account is off the screen: another is on it, or the sign-in form.
     */
    suspend fun signOut() {
        val client = (current.value as? Stage.SignedIn)?.client ?: return
        Push.forget(context, client, last = clients.size == 1)
        // Out of a call first, while the homeserver still listens to this device.
        onScreen { Calls.forget(context, client.userId()) }
        // Signed out and let go of in one go. The server refuses the token from the moment
        // it has the sign-out, and the core says the account is signed out as soon as any
        // request of its is refused (`subscribeSyncState`): on Synapse that came now and then
        // before the answer did, and the account was let go of from there, as signed out
        // elsewhere, while this went on. This then came back with the account still on screen
        // (its store was being deleted), and the next sign-out signed the same account out
        // again, which the server refused (401, M_UNKNOWN_TOKEN: KeptTest, and so the lock's
        // "Sign out of every account here"). Now that waits for this, and finds it gone.
        leaving.withLock {
            // (Gone meanwhile: signed out elsewhere, and let go of for that.)
            if (onScreen { clients[client.userId()] !== client }) return
            client.logout()
            letGo(client, null)
        }
    }

    /** Lets go of a client that is signed out; another account, if there is one, comes on screen. */
    private suspend fun leave(client: Client, notice: String?) = leaving.withLock { letGo(client, notice) }

    /** [leave], with [leaving] held. */
    private suspend fun letGo(client: Client, notice: String?) {
        if (onScreen { clients[client.userId()] !== client }) return
        val was = shown == client.userId()
        forget(client)
        onScreen {
            if (clients.isEmpty()) {
                net.oele.smaltino.ui.Drafts.forget(context)
                net.oele.smaltino.ui.Reading.forget(context)
            }
            if (was || current.value !is Stage.SignedIn) {
                val next = clients.keys.firstOrNull()
                if (next != null) show(next) else current.value = Stage.SignedOut(notice)
                if (next == null) {
                    connection.value = SyncState.Idle
                    catchingUpShown.value = false
                    restriction.value = AccountState.Usable
                }
            }
            follow()
        }
    }

    private suspend fun forget(client: Client) {
        val user = client.userId()
        onScreen {
            clients.remove(user)
            signedIn.value = clients.keys.toList()
            states.remove(user)
            watching.remove(user)?.cancel()
            catchingUpWatched.remove(user)?.cancel()
            catching.remove(user)
            restrictionsWatched.remove(user)?.cancel()
            restrictions.remove(user)
            catchingHeard.remove(user)
            renewing.remove(user)?.cancel()
            notifier.stop(client)
            Ringing.stop(client)
            Calls.forget(context, user)
            settings.edit().remove("$OPEN_ROOM:$user").apply()
            net.oele.smaltino.ui.Emojis.forget(context, user)
        }
        withContext(Dispatchers.IO) {
            kept(user).delete()
            keptPlain(user).delete()
            File(client.storeDir()).deleteRecursively()
        }
    }

    private fun follow() = StayConnected.follow(context, signedIn = clients.isNotEmpty())

    /**
     * Who is signed in and who is on screen is only ever changed on the main thread, where
     * the screens read it: sign-ins and sign-outs end on whatever thread the core answers.
     */
    private suspend fun <T> onScreen(change: () -> T): T = withContext(Dispatchers.Main.immediate) { change() }

    /** What other devices of the account show this one as. */
    fun deviceName(): String = "smaltino on ${Build.MODEL}"

    companion object {
        /** The folder among the app's own, outside backups, that holds the sessions. */
        const val SESSIONS = "sessions"

        /** Where the one session was kept before there could be several. */
        const val SESSION = "session.json"

        private const val SHOWN = "shown-account"

        /** Whether a session is kept on this device, for what has to know without starting the core. */
        fun kept(context: Context): Boolean =
            File(context.noBackupFilesDir, SESSION).isFile ||
                File(context.noBackupFilesDir, SESSIONS).list()?.any { it.endsWith(".sealed") || it.endsWith(".json") } == true

        private const val LAST_SERVER = "last-server"
        private const val OPEN_ROOM = "open-room"

        /** How long catching up goes on before it is said ([catchingUp]), in milliseconds. */
        const val CATCHING_UP_SAID_AFTER = 1_000L
    }
}
