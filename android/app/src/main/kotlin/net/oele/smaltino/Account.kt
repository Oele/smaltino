package net.oele.smaltino

import android.content.Context
import android.os.Build
import androidx.compose.runtime.mutableStateMapOf
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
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
     * The sign-in form. `notice` is something to tell the user on it; `back` is an account to
     * go back to: the one that was on screen, when this is for adding one to it. With
     * `noticeServer`, the notice is what a sign-in at that server's page ended with, and not
     * for a form that has moved on to another server ([Account.dismissBrowserNotice]). With
     * `again`, the form is for signing in again as that account's device ([Again]); with
     * `unread`, it is for an account whose kept session could not be read ([Unread]).
     */
    data class SignedOut(
        val notice: String? = null,
        val back: String? = null,
        val again: Again? = null,
        val unread: Unread? = null,
        val noticeServer: String? = null,
    ) : Stage

    /** Signed in; with `confirming`, this device is to be confirmed before the conversations show (ui/DeviceCheck.kt). */
    data class SignedIn(val client: Client, val confirming: Boolean = false) : Stage
}

/**
 * An account whose server ended its sign-in but kept its device (a "soft logout": the core's
 * `SyncState.SignInAgain`). Its session and store are kept until the user signs in again as
 * that device, at `server`, which keeps its keys and what it holds; or signs out of it here.
 * `oauth`: it signed in at the server's own page (OAuth 2.0), and signs in again there.
 */
data class Again(val userId: String, val server: String, val oauth: Boolean = false) {
    companion object {
        /** The account a kept session (as the core writes it) is of, as one to sign in again. */
        fun of(session: String): Again? {
            val said = runCatching { org.json.JSONObject(session) }.getOrNull() ?: return null
            val userId = (said.opt("user_id") as? String)?.takeIf(String::isNotBlank) ?: return null
            // Keep the ID even if the server is missing. A soft logout must still prevent
            // restoring refused tokens. Only a usable server can be fixed on the form.
            val server = (said.opt("homeserver") as? String).orEmpty()
            return Again(userId, server, !said.isNull("oauth_client") && said.has("oauth_client"))
        }
    }
}

/**
 * An account whose kept session could not be read: the keystore failing for a while, say. It
 * is kept as it was, never let go of for that, and read again at the next start of the app,
 * or when the user asks ([Account.readAgain]). `lost`: it never can be read ([Unreadable]):
 * the user signs in again, which takes its place, or lets it go ([Account.forgetWaiting]).
 * `notSecure`: its server is on plain HTTP elsewhere than on the device, which a release build
 * does not take (the core's transport.rs); kept as it is all the same. `server`: what the
 * session itself says of its server, which it may still tell where its store is gone.
 */
data class Unread(val userId: String, val lost: Boolean = false, val notSecure: Boolean = false, val server: String? = null)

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

    /**
     * Those that have just signed in as a new device, which is to be confirmed before their
     * conversations show, or gone on without ([confirmed]). Not kept over a start of the app:
     * an account brought back shows its conversations, which say what is left to confirm.
     */
    private val unconfirmed = mutableSetOf<Client>()

    /**
     * The accounts that are to sign in again ([Again]), by Matrix ID, with their servers. Their
     * clients are let go of: nothing is asked of the server with the tokens it refused, also
     * after a start of the app, which brings them back as this (kept in [settings]).
     */
    private val waiting = LinkedHashMap<String, Again>()

    /**
     * The clients of accounts that are to sign in again, being put away ([setAside]), by
     * Matrix ID: their stores closed for good (the core's `Client.putAway`), so that nothing
     * of them writes there once the device opens its store anew to sign in again, in this
     * process (one client on a store at a time: docs/ARCHITECTURE.md). Waited for by
     * [putAwayFirst]. Read and written on the main thread.
     */
    private val puttingAway = HashMap<String, Deferred<Unit>>()

    /** The accounts whose kept sessions could not be read ([Unread]), by Matrix ID. */
    private val unread = LinkedHashMap<String, Unread>()
    private val watching = HashMap<String, Subscription>()
    private val renewing = HashMap<String, Subscription>()
    private val states = HashMap<String, SyncState>()

    /**
     * One account let go of at a time: a sign-out here and the account's own sync, which hears
     * the server refuse the token, both let go of it ([leave]).
     */
    private val leaving = Mutex()

    private val signedIn = MutableStateFlow<List<String>>(emptyList())

    /**
     * The accounts that are signed in here, by Matrix ID: those that are to sign in again
     * among them, and those whose kept sessions could not be read.
     */
    val accounts: StateFlow<List<String>> = signedIn

    /** What [accounts] says: the signed-in ones, then those that are to sign in again, then those not read. */
    private fun listed() = clients.keys.toList() + (waiting.keys + unread.keys).filter { it !in clients }

    /** A file we can't read yet can also have a refused token. Leave the other markers alone. */
    private fun noteWaiting(userId: String, needed: Boolean) {
        val before = settings.getStringSet(SIGN_IN_AGAIN, null).orEmpty()
        if ((userId in before) == needed) return
        settings.edit().putStringSet(SIGN_IN_AGAIN, if (needed) before + userId else before - userId).apply()
    }

    /** The form for signing in again as `userId`'s device, with `back` as the way to another account. */
    private fun againForm(userId: String, back: String?): Stage.SignedOut {
        val again = waiting[userId]?.takeIf { it.server.isNotBlank() } ?: return unreadForm(userId, back)
        return Stage.SignedOut(t("Sign in again to go on. This device keeps its messages and keys."), back, again)
    }

    /** The form for an account whose kept session could not be read ([Unread]), with `back` as the way to another account. */
    private fun unreadForm(userId: String, back: String?) = Stage.SignedOut(
        if (unread[userId]?.notSecure == true) {
            t("This server doesn't use a secure connection")
        } else {
            t("A sign-in kept on this device could not be read. Sign in again.")
        },
        back,
        // A soft logout without a server needs a new sign-in, with an editable server.
        unread = unread[userId] ?: Unread(userId, lost = true),
    )

    /**
     * What comes on screen when the account on it is gone: another that is signed in, the form
     * to sign in again as one that is to, the form for one that could not be read, or the
     * sign-in form for anyone.
     */
    private fun showNext() {
        val next = clients.keys.firstOrNull()
        current.value = when {
            next != null -> return show(next)
            waiting.isNotEmpty() -> againForm(waiting.keys.first(), null)
            unread.isNotEmpty() -> unreadForm(unread.keys.first(), null)
            else -> Stage.SignedOut()
        }
    }

    private val connection = MutableStateFlow<SyncState>(SyncState.Idle)

    /** How the connection to the server is doing, for the account that is on screen. */
    val sync: StateFlow<SyncState> = connection

    private val restrictionsWatched = HashMap<String, Subscription>()
    private val restrictions = mutableStateMapOf<String, AccountState>()
    private val restriction = MutableStateFlow<AccountState>(AccountState.Usable)

    /**
     * Whether the server's admin locked or suspended the account on screen (the core's
     * `subscribeAccountState`; ui/Restricted.kt shows it).
     */
    val accountState: StateFlow<AccountState> = restriction

    /** Whether this account's calls can be answered now: a ring may be for another one than is on screen. */
    internal fun mayAnswer(user: String) = (restrictions[user] ?: AccountState.Usable) == AccountState.Usable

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

    /** The account's conversations in Android's share sheet. */
    val shortcuts = ShareShortcuts(this.context, this, notifier)

    init {
        shortcuts.start(scope)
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
        val toSignInAgain = settings.getStringSet(SIGN_IN_AGAIN, null).orEmpty()
        for (file in found) {
            val notBack = bringBack(file, toSignInAgain) ?: continue
            val user = notBack.userId
            if (user != null) {
                onScreen { unread[user] = notBack.unreadFor(user) }
            } else {
                // (The one session from before there could be several says whose it is only once it is read.)
                notice = t("A sign-in kept on this device could not be read. Sign in again.")
            }
        }
        onScreen {
            signedIn.value = listed()
            val wasShown = settings.getString(SHOWN, null)
            val first = wasShown?.let(clients::get) ?: clients.values.firstOrNull()
            val shownUnread = wasShown != null && wasShown in unread
            // The account that was on screen is to sign in again, or the only ones left are.
            val again = wasShown?.takeIf { it in waiting } ?: waiting.keys.firstOrNull().takeIf { first == null && !shownUnread }
            // Or could not be read, and no other account can be shown.
            val notRead = (if (shownUnread) wasShown else unread.keys.firstOrNull()).takeIf { first == null && again == null }
            current.value = when {
                again != null -> againForm(again, clients.keys.firstOrNull())
                first != null -> Stage.SignedIn(first)
                notRead != null -> unreadForm(notRead, null)
                else -> Stage.SignedOut(notice)
            }
            // What its core said before it was on screen.
            if (first != null && again == null) {
                connection.value = states[first.userId()] ?: SyncState.Idle
                catchingUpShown.value = catching[first.userId()] == true
                restriction.value = restrictions[first.userId()] ?: AccountState.Usable
            }
            follow()
        }
    }

    /** A kept session that was not brought back ([bringBack]): whose it is, where that is known, and whether it never can be. */
    private class NotBack(val userId: String?, val lost: Boolean, val notSecure: Boolean = false, val server: String? = null) {
        // On a retry the file may have changed. Only use the server of the account on the form.
        fun unreadFor(user: String) = Unread(user, lost, notSecure, server.takeIf { user == userId })
    }

    /**
     * Brings back the account whose session `file` keeps: among those signed in, or among
     * those that are to sign in again (`toSignInAgain`, which are not signed in, as their
     * servers refuse their tokens). Where it cannot be read or brought back, the file is
     * left as it is, never deleted for that: read again at the next start, or when the user
     * asks ([readAgain]). A keystore that fails for a while would otherwise lose the account
     * for good, and a sign-in in its place make a new device, without the keys of the one
     * before. Gives what is known of one that is not back.
     */
    private suspend fun bringBack(file: File, toSignInAgain: Set<String>): NotBack? {
        val held = try {
            withContext(Dispatchers.IO) { Kept.read(file) }
        } catch (e: Unreadable) {
            android.util.Log.w("smaltino", "a kept session could not be read" + if (e.lost) ", and never will be" else "", e.cause)
            return NotBack(userOf(file), e.lost)
        }
        // Only the original single session has no owner in its filename. Do not
        // migrate another user's session over their own file or offer their server.
        val owner = userOf(file)
        val again = Again.of(held.session)
        if (again == null || file.parentFile == sessions && again.userId != owner) {
            return NotBack(owner, lost = true)
        }
        val server = again.server.takeIf(String::isNotBlank)
        if (server == null || withContext(Dispatchers.IO) { held.deviceStore() == null }) {
            return NotBack(again.userId, lost = true, server = server)
        }
        // To sign in again: not brought back, for the server refuses its tokens.
        if (again.userId in toSignInAgain) {
            onScreen { waiting[again.userId] = again }
            return null
        }
        val client = try {
            Client.restore(held.session, held.storeKey)
        } catch (e: ClientException) {
            // Nor is one that cannot be brought back: it never can be where its store is gone.
            android.util.Log.w("smaltino", "a kept session could not be brought back: ${e.message}")
            // (A server on plain HTTP elsewhere, which a release build does not take: said as
            // such, and kept as it is.)
            val notSecure = e.message == t("This server doesn't use a secure connection")
            return NotBack(again.userId, withContext(Dispatchers.IO) { held.deviceStore() == null }, notSecure, server)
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
        return null
    }

    /** Whose session `file` keeps, by its name ([named]); nothing for the one from before there could be several. */
    private fun userOf(file: File): String? {
        val name = file.nameWithoutExtension
        if (name.isEmpty() || name.length % 2 != 0 || name.any { it !in "0123456789abcdef" }) return null
        return String(name.chunked(2).map { it.toInt(16).toByte() }.toByteArray()).takeIf { it.startsWith("@") }
    }

    /** As in the core's client_again, a directory without its state database isn't a store. */
    private fun Kept.deviceStore(): File? {
        val said = org.json.JSONObject(session)
        if ((said.opt("device_id") as? String).isNullOrBlank()) return null
        val path = (said.opt("store") as? String)?.takeIf(String::isNotBlank) ?: return null
        val store = File(path)
        return store.takeIf { File(it, "matrix-sdk-state.sqlite3").isFile }
    }

    /**
     * Reads the kept session of an account that could not be read ([Unread]) again, as the
     * user asks on its form. Brought back, it comes on screen (or the form to sign in again,
     * where it is to); otherwise it stays as it was, kept, and its form says so again.
     */
    suspend fun readAgain(userId: String) = leaving.withLock {
        if (onScreen { userId !in unread }) return@withLock
        val file = withContext(Dispatchers.IO) { kept(userId).takeIf(File::isFile) ?: keptPlain(userId).takeIf(File::isFile) }
        val notBack = file?.let { bringBack(it, settings.getStringSet(SIGN_IN_AGAIN, null).orEmpty()) }
        onScreen {
            val form = (current.value as? Stage.SignedOut)?.takeIf { it.unread?.userId == userId }
            if (file != null && notBack != null) {
                unread[userId] = notBack.unreadFor(userId)
                if (form != null) current.value = unreadForm(userId, form.back)
                return@onScreen
            }
            // Back, or gone meanwhile.
            unread.remove(userId)
            signedIn.value = listed()
            if (form != null) {
                when (userId) {
                    in clients -> show(userId)
                    in waiting -> current.value = againForm(userId, form.back)
                    else -> showNext()
                }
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

    /**
     * What is kept of an account that is to sign in again: its session and its store's key.
     * Throws [ClientException] where it cannot be read.
     */
    private suspend fun keptOf(userId: String, expected: Again? = null): Kept = withContext(Dispatchers.IO) {
        val file = kept(userId).takeIf(File::isFile) ?: keptPlain(userId)
        val held = try {
            Kept.read(file)
        } catch (e: Unreadable) {
            android.util.Log.w("smaltino", "a kept session could not be read", e.cause)
            throw ClientException.Failed(t("A sign-in kept on this device could not be read. Sign in again."))
        }
        val again = Again.of(held.session)
        if (again?.userId != userId || expected != null && (again != expected || held.deviceStore() == null)) {
            throw ClientException.Failed(t("A sign-in kept on this device could not be read. Sign in again."))
        }
        held
    }

    /** A damaged session is no authority to remove a directory outside stores or another device's store. */
    private suspend fun storeToForget(userId: String): File? = withContext(Dispatchers.IO) {
        runCatching {
            val store = keptOf(userId).deviceStore() ?: return@runCatching null
            if (store.parentFile != stores || store.canonicalFile != File(stores.canonicalFile, store.name)) {
                return@runCatching null
            }
            val files = sessions.listFiles() ?: return@runCatching null
            for (file in files + File(home, SESSION)) {
                if (!file.isFile || file.extension !in setOf("sealed", "json") || userOf(file) == userId) continue
                val other = Kept.read(file).deviceStore() ?: return@runCatching null
                if (other.canonicalFile == store.canonicalFile) return@runCatching null
            }
            store
        }.getOrNull()
    }

    /**
     * Signs in again with a password as the device of an account whose server ended its
     * sign-in but kept the device ([Again]): its keys and what its store holds go on. Throws
     * [ClientException] with what the server or the core said.
     */
    suspend fun signInAgain(again: Again, password: String) {
        val held = keptOf(again.userId, again)
        putAwayFirst(again.userId)
        take(Client.loginAgain(held.session, held.storeKey, null, password), held.storeKey, fresh = false)
    }

    /**
     * Lets go of an account that is to sign in again, here only (its device stays at the
     * server, which refuses its tokens): what was kept of it, its store with it. Another
     * account comes on screen, if one is signed in. The same for one whose kept session
     * could not be read ([Unread]), as the user chooses: only then is that let go of (its
     * device stays at the server, which this cannot tell; its store, if what was kept says
     * where, goes).
     */
    suspend fun forgetWaiting(userId: String) = leaving.withLock {
        val store = storeToForget(userId)
        // (Its client put away first: its store goes.)
        putAwayFirst(userId)
        onScreen {
            waiting.remove(userId)
            puttingAway.remove(userId)
            unread.remove(userId)
            signedIn.value = listed()
            settings.edit().remove("$OPEN_ROOM:$userId").apply()
            net.oele.smaltino.ui.Emojis.forget(context, userId)
            if (clients.isEmpty() && waiting.isEmpty() && unread.isEmpty()) {
                net.oele.smaltino.ui.Drafts.forget(context)
            }
        }
        val gone = withContext(Dispatchers.IO) {
            kept(userId).delete()
            keptPlain(userId).delete()
            store?.deleteRecursively()
            !kept(userId).exists() && !keptPlain(userId).exists()
        }
        onScreen {
            if (gone) noteWaiting(userId, false)
            showNext()
            follow()
        }
    }

    /**
     * Keeps a client that has just signed in, with the key of its store, and puts it on screen;
     * as a new device (`fresh`), to be confirmed first.
     */
    private suspend fun take(client: Client, storeKey: ByteArray?, fresh: Boolean = true) {
        // Signed in again to an account that is here already: the new device takes its place.
        clients[client.userId()]?.let { before ->
            leaving.withLock {
                runCatching { before.logout() }
                forget(before)
            }
        }
        // One that was to sign in again: signed in now. As a new device, the store of the one
        // before is of no more use (signed in again as that device, it is this one's).
        val previous = if (client.userId() in settings.getStringSet(SIGN_IN_AGAIN, null).orEmpty()) {
            storeToForget(client.userId())
        } else null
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
        // One whose kept session could not be read: what was kept of it has just been written over.
        onScreen {
            waiting.remove(client.userId())
            unread.remove(client.userId())
            noteWaiting(client.userId(), false)
        }
        if (previous != null && previous.path != client.storeDir()) {
            // (Its client put away first: its store goes.)
            putAwayFirst(client.userId())
            withContext(Dispatchers.IO) { previous.deleteRecursively() }
        }
        onScreen { puttingAway.remove(client.userId()) }
        enter(client, storeKey, fresh)
        onScreen { show(client.userId()) }
    }

    /** Keep the chosen redirect with the attempt, even if Android's link settings change meanwhile. */
    private data class BrowserAttempt(
        val signIn: OAuthSignIn,
        val storeKey: ByteArray?,
        val callback: BrowserCallback,
        /** The server it is at, as typed. */
        val server: String,
        /** As a new device, not again as the one from before ([Again]). */
        val fresh: Boolean,
    )

    private var inBrowser: BrowserAttempt? = null

    /**
     * What a sign-in at `server`'s page ended with is said no more: the form is for another
     * server now, or another try begins (which may end with the same words, to be said anew).
     */
    internal fun dismissBrowserNotice(server: String) {
        val form = current.value as? Stage.SignedOut ?: return
        if (form.noticeServer == server) current.compareAndSet(form, form.copy(notice = null, noticeServer = null))
    }

    /**
     * Begins signing in at the server's own page, as a new device, and gives the page's
     * address, for a browser. The browser comes back to an address that only this app
     * opens ([cameBack]). With `signup` it is the page for making an account, where the server
     * has one (`SignInWays.create`): what comes back is signed in to it. Throws
     * [ClientException] with what the server or the core said.
     */
    internal suspend fun signInInBrowser(
        server: String,
        sso: Boolean = false,
        callback: BrowserCallback = BrowserCallback.forDevice(context),
        again: Again? = null,
        signup: Boolean = false,
    ): String {
        // (A new account goes with neither a device from before nor the older way.)
        require(!signup || (again == null && !sso))
        dismissBrowserNotice(server.trim())
        // Again as the device of an account whose server ended its sign-in ([Again]): with its store.
        val held = again?.let { keptOf(it.userId, it) }
        // (Its store is opened anew for it: see [putAwayFirst].)
        if (again != null && held != null) putAwayFirst(again.userId)
        val storeKey = if (held != null) held.storeKey else withContext(Dispatchers.IO) { Vault.newStoreKey() }
        // The newer way where the server has it; the older one ("single sign-on") where that is all there is.
        val begun = when {
            held != null && again?.oauth == true -> beginOauthAgain(held.session, storeKey, null, callback.redirect, callback.clientUri)
            held != null -> beginSsoAgain(held.session, storeKey, null, callback.redirect)
            sso -> beginSso(stores.path, storeKey, server, callback.redirect, deviceName())
            signup -> beginSignup(stores.path, storeKey, server, callback.redirect, callback.clientUri)
            else -> beginOauth(stores.path, storeKey, server, callback.redirect, callback.clientUri)
        }
        inBrowser = BrowserAttempt(begun, storeKey, callback, server.trim(), fresh = held == null)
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
        val (begun, storeKey, callback, server, fresh) = inBrowser ?: return
        if (!callback.matches(with) || !begun.answers(with)) return
        inBrowser = null
        val form = current.value as? Stage.SignedOut
        scope.launch {
            try {
                take(begun.finish(with), storeKey, fresh)
            } catch (e: ClientException) {
                onScreen { current.value = Stage.SignedOut(e.message, form?.back, form?.again, form?.unread, noticeServer = server) }
            }
        }
    }

    /** Takes a client among those that are signed in: it syncs, announces and can be woken. */
    private suspend fun enter(client: Client, storeKey: ByteArray?, fresh: Boolean = false) {
        val user = client.userId()
        onScreen {
            if (fresh) unconfirmed.add(client)
            clients[user] = client
            signedIn.value = listed()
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
                    // Ended, the device kept: to sign in again as it (the core asks nothing more).
                    if (state is SyncState.SignInAgain) scope.launch { setAside(client) }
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
                    if (state != AccountState.Usable) Ringing.cancelAnswer(client)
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
        // (Not waited for: a server that does not answer keeps nobody from their account.)
        scope.launch { client.nameDevice(deviceName(), fresh) }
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

    /**
     * Puts another of the accounts that are signed in on screen; for one that is to sign in
     * again, the form for that, with the way back to the one on screen.
     */
    fun show(userId: String) {
        if (userId !in clients && userId in waiting) {
            current.value = againForm(userId, shown ?: (current.value as? Stage.SignedOut)?.back)
            return
        }
        // One that could not be read: its form, with the way back.
        if (userId !in clients && userId in unread) {
            current.value = unreadForm(userId, shown ?: (current.value as? Stage.SignedOut)?.back)
            return
        }
        val client = clients[userId] ?: return
        settings.edit().putString(SHOWN, userId).apply()
        connection.value = states[userId] ?: SyncState.Idle
        catchingUpShown.value = catching[userId] == true
        restriction.value = restrictions[userId] ?: AccountState.Usable
        current.value = Stage.SignedIn(client, confirming = client in unconfirmed)
    }

    /**
     * The step after signing in is done with ([Stage.SignedIn.confirming]): the device was
     * confirmed, or the user goes on without. Changes nothing of its trust, which is the core's.
     */
    internal fun confirmed(client: Client) {
        unconfirmed.remove(client)
        if ((current.value as? Stage.SignedIn)?.client === client) current.value = Stage.SignedIn(client)
    }

    /** Shows the sign-in form for a further account, with a way back to the one on screen. */
    fun add() {
        val back = shown ?: return
        current.value = Stage.SignedOut(back = back)
    }

    /**
     * Signs the account on screen out at the server, where that can be asked, and removes what
     * it kept here. Once this returns, the account is off the screen: another is on it, or the
     * sign-in form.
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
            // Let go of here whatever the server says, as on the web and iOS: an account that was
            // closed there, or whose server is gone, could otherwise never leave this device.
            try {
                client.logout()
            } catch (e: ClientException) {
                android.util.Log.w("smaltino", "the server was not told of a sign-out", e)
            }
            letGo(client, null)
        }
    }

    /** Lets go of a client that is signed out; another account, if there is one, comes on screen. */
    private suspend fun leave(client: Client, notice: String?) = leaving.withLock { letGo(client, notice) }

    /**
     * [leave], with [leaving] held. Signed out by the server (with a `notice`), the account on
     * screen leaves the sign-in form there, which says so, with the way back to another
     * account; signed out here, another account comes on screen at once.
     */
    private suspend fun letGo(client: Client, notice: String?) {
        if (onScreen { clients[client.userId()] !== client }) return
        val was = shown == client.userId()
        forget(client)
        onScreen {
            if (clients.isEmpty() && waiting.isEmpty() && unread.isEmpty()) {
                net.oele.smaltino.ui.Drafts.forget(context)
            }
            if (was || current.value !is Stage.SignedIn) {
                val next = clients.keys.firstOrNull()
                if (notice == null) showNext() else current.value = Stage.SignedOut(notice, back = next)
                if (next == null || notice != null) quiet()
            }
            follow()
        }
    }

    /**
     * Lets go of a client whose server ended its sign-in but kept its device: kept, with its
     * store, for signing in again ([signInAgain]), also over a start of the app. The account
     * on screen leaves the form for that there, with the way back to another account.
     */
    private suspend fun setAside(client: Client) = leaving.withLock {
        val user = client.userId()
        if (onScreen { clients[user] !== client }) return@withLock
        val again = runCatching { Again.of(client.session()) }.getOrNull() ?: Again(user, "")
        val was = onScreen { shown == user }
        onScreen {
            waiting[user] = again
            noteWaiting(user, true)
        }
        drop(client)
        putAway(client)
        onScreen {
            if (was || current.value !is Stage.SignedIn) {
                current.value = againForm(user, clients.keys.firstOrNull())
                quiet()
            }
            follow()
        }
    }

    /**
     * Puts away the client of an account that is to sign in again ([puttingAway]): begun now,
     * done in the background, in half a second as a rule. The client is let go of already,
     * and nothing asks anything of it any more; it could still write to its store (a page of
     * a room's events on its way), as the device does again once it signs in again.
     */
    private suspend fun putAway(client: Client) {
        val user = client.userId()
        val putting = scope.async<Unit> {
            val began = System.nanoTime()
            try {
                client.putAway()
                android.util.Log.i("smaltino", "an account to sign in again was put away, in ${(System.nanoTime() - began) / 1_000_000} ms")
            } catch (e: ClientException) {
                // (Not seen to happen: the core closes the stores without ever being refused.)
                android.util.Log.w("smaltino", "an account to sign in again could not be put away: ${e.message}")
            }
        }
        onScreen { puttingAway[user] = putting }
    }

    /**
     * Waits until the client of `userId`, set aside to sign in again, is put away
     * ([puttingAway]), before its store is opened anew or deleted: done long before, as a
     * rule; else within the core's own limits for it (`App::put_away`). At once where there
     * is none, as after a start of the app.
     */
    private suspend fun putAwayFirst(userId: String) {
        val putting = onScreen { puttingAway[userId] } ?: return
        val began = System.nanoTime()
        putting.await()
        android.util.Log.i("smaltino", "the client of an account to sign in again is put away, its store free (waited ${(System.nanoTime() - began) / 1_000_000} ms)")
    }

    /** Nothing said of a connection while no account is on screen. */
    private fun quiet() {
        connection.value = SyncState.Idle
        catchingUpShown.value = false
        restriction.value = AccountState.Usable
    }

    /** Lets go of a client and forgets what it kept here, its store with it. */
    private suspend fun forget(client: Client) {
        val user = client.userId()
        drop(client)
        onScreen {
            settings.edit().remove("$OPEN_ROOM:$user").apply()
            net.oele.smaltino.ui.Emojis.forget(context, user)
        }
        withContext(Dispatchers.IO) {
            kept(user).delete()
            keptPlain(user).delete()
            File(client.storeDir()).deleteRecursively()
        }
    }

    /** Lets go of a client: it is no longer among those signed in, and nothing here listens to it. */
    private suspend fun drop(client: Client) {
        val user = client.userId()
        onScreen {
            unconfirmed.remove(client)
            clients.remove(user)
            signedIn.value = listed()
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
        }
    }

    private fun follow() {
        Built.staying?.follow(context, signedIn = clients.isNotEmpty())
    }

    /**
     * Who is signed in and who is on screen is only ever changed on the main thread, where
     * the screens read it: sign-ins and sign-outs end on whatever thread the core answers.
     */
    private suspend fun <T> onScreen(change: () -> T): T = withContext(Dispatchers.Main.immediate) { change() }

    /** What other devices of the account show this one as. */
    fun deviceName(): String = "Smaltino on ${Build.MODEL}"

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

        /** The accounts that are to sign in again ([Again]), by Matrix ID. */
        private const val SIGN_IN_AGAIN = "sign-in-again"

        /** How long catching up goes on before it is said ([catchingUp]), in milliseconds. */
        const val CATCHING_UP_SAID_AFTER = 1_000L
    }
}
