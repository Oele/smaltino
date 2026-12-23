package net.oele.smaltino

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.util.Log
import androidx.annotation.VisibleForTesting
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import java.io.EOFException
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.ProtocolException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.security.DigestInputStream
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLException
import javax.net.ssl.SSLHandshakeException
import javax.net.ssl.SSLPeerUnverifiedException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.ui.NewVersion

/**
 * Newer versions of the app, from where they are published (UpdateSources.kt): the releases of
 * the project's repository on GitHub ([BuildConfig.RELEASES]), and, where GitHub cannot be asked
 * or has none, the project's own site ([BuildConfig.UPDATES]) for as long as versions are put
 * there too. A build without the one or the other address goes without that place; a build
 * without both, such as a developer's or a test's, does none of this.
 *
 * The app is not in a store. It asks for `version.json`: the newest version's number, the
 * name of its file and that file's SHA-256, and what changed in the versions before it
 * ([changes], WhatsNew.kt). When the number is higher than its own, the user is offered it
 * ([offer]). GitHub is another's, sees the address of whoever asks, and is not to be asked
 * often: once every half hour at most while the app is on screen, as it comes there or stays,
 * and once every six hours while it is not ([due]). What was said last is kept, so that an
 * offer stands again at once when the app starts, with nothing asked ([Memory]).
 *
 * The file is fetched ahead, unasked, while the device's network costs nothing (Wi-Fi,
 * Ethernet), checked against the sum and kept, so that "Install" hands it to Android at
 * once; Android asks the user and accepts it only if it is signed with the key this app
 * was. Where it still has to be fetched when the user asks for it, the banner shows how far
 * it is, and Android is asked only when the user presses "Install now" after it: never by
 * itself, when the fetching ends, since by then the user may be typing and their next touch
 * would put Android's question away unseen. Once pressed, the banner waits, with nothing to
 * press, until Android answers ([waitForAnswer]): one press, one installation. A question put
 * away, or an installation that failed, leaves the file and "Install now". A kept file goes
 * once a newer version is offered or this one is installed.
 */
object Updater : Updates {
    /** A version that is published and newer than this one: the same one wherever it is found. */
    data class Offer(val code: Int, val name: String, val sha256: String)

    /** How taking an offer is going. */
    sealed interface Progress {
        data object Idle : Progress

        /**
         * Being fetched: in sight once the user [asked] for it, else quietly, ahead of being
         * asked. [done] of [size] bytes so far ([size] -1 while that is not known).
         */
        data class Fetching(val offer: Offer, val asked: Boolean = true, val done: Long = 0, val size: Long = -1) : Progress

        /**
         * Fetched, checked and kept, to be handed to Android when the user presses
         * "Install": "Install now" when they [asked] for it before (while it was still being
         * fetched, or Android's question was put away).
         */
        data class Fetched(val offer: Offer, val asked: Boolean) : Progress

        /**
         * Handed to Android, which asks the user and then installs it: "Installing…", with
         * nothing to press, until Android answers.
         */
        data class Asking(val offer: Offer, val sessionId: Int) : Progress

        /** Went wrong: with the fetched file still [kept] where it was Android that failed. */
        data class Failed(val code: Int, val why: String, val kept: Boolean = false) : Progress
    }

    val offer = MutableStateFlow<Offer?>(null)
    val progress = MutableStateFlow<Progress>(Progress.Idle)

    /** What changed in the versions published, as version.json said last (WhatsNew.kt). */
    val changes = MutableStateFlow<List<WhatsNew.Change>>(emptyList())

    /** The version installed, as far as offers and what changed since are concerned. */
    val installed: Int get() = installedForTests ?: BuildConfig.VERSION_CODE

    /** For the tests: the version that counts as installed, in place of the build's own (1). */
    @VisibleForTesting @Volatile var installedForTests: Int? = null

    /** Where this build looks, the first place first; the next is asked where that has no answer. */
    private fun ofTheBuild(): List<UpdateSource> = listOfNotNull(
        BuildConfig.RELEASES.takeIf { it.isNotEmpty() }?.let { GitHubReleases(it) },
        BuildConfig.UPDATES.takeIf { it.isNotEmpty() }?.let { OwnSite(it) },
    )

    @Volatile private var sources = ofTheBuild()

    /** What was said last, and the name of the place that said it: null where nothing newer was known. */
    @Volatile private var heard: Pair<String, Published>? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    /** How long after the places were asked they are asked again, on screen and off it. */
    @VisibleForTesting internal const val ON_SCREEN_EVERY = 30 * 60 * 1000L
    @VisibleForTesting internal const val OFF_SCREEN_EVERY = 6 * 60 * 60 * 1000L

    /** And where none of them could be reached, as without a network. */
    @VisibleForTesting internal const val UNREACHED_AGAIN_AFTER = 10 * 60 * 1000L

    /** How often the app sees whether it is time to ask, and whether the file can be fetched ahead now: asks nobody by itself. */
    private const val TURN_EVERY = 5 * 60 * 1000L

    /** How often Android is asked whether it still has an installation, while the app is in front. */
    private const val POLL = 2 * 1000L

    /** How long the app waits in front for Android's answer about an installation it still has. */
    private const val ASKING_AT_MOST = 60 * 1000L

    /** After fetching ahead failed, the same version is not fetched ahead again for this long. */
    private const val QUIET_AGAIN_AFTER = 30 * 60 * 1000L

    /** While the file is being written to Android's installer: no session yet. */
    private const val NO_SESSION = -1

    @Volatile private var onScreen = false
    @Volatile private var inFront = false
    private val nudges = MutableStateFlow(0)
    private const val TAG = "smaltino"
    private const val OFFER_CODE = "net.oele.smaltino.UPDATE_CODE"

    @Volatile private var app: Context? = null

    /** Guards the changes of [progress] and [fetching] that depend on what they were. */
    private val lock = Any()
    private var fetching: Job? = null
    private var quietFailed: Pair<Int, Long>? = null

    /** A file could not be fetched: the places are asked afresh, now, as there may be another version. */
    private val afresh = AtomicBoolean()

    /** The last installation handed to Android: given up before another is begun. */
    private var lastSession = NO_SESSION

    /** For the tests: whether the network costs nothing, instead of asking Android. */
    @VisibleForTesting @Volatile var unmeteredForTests: Boolean? = null

    /** For the tests: stands in for Android's installer, given the checked file. */
    @VisibleForTesting @Volatile var installForTests: ((File) -> Unit)? = null
    private var testSessions = 900_000

    /**
     * For the tests, with [installForTests]: whether Android still has the installation of
     * this number (its question, or its work); without it, it has.
     */
    @VisibleForTesting @Volatile var thereForTests: ((Int) -> Boolean)? = null

    /** For the tests: the installations given up, as Android would have been told. */
    @VisibleForTesting val abandonedForTests: MutableList<Int> = java.util.Collections.synchronizedList(mutableListOf())

    /** For the tests: how long the app waits in front for Android's answer ([ASKING_AT_MOST]). */
    @VisibleForTesting @Volatile var askingAtMost = ASKING_AT_MOST

    /** For the tests: what the clock says, in place of the device's. */
    @VisibleForTesting @Volatile var clockForTests: Long? = null

    internal fun clock(): Long = clockForTests ?: System.currentTimeMillis()

    /** Whether this build looks for newer versions at all. */
    val enabled: Boolean get() = sources.isNotEmpty()

    /** For the tests: the places to look at, in place of the build's (none), or without any those again. */
    @VisibleForTesting
    internal fun places(vararg these: UpdateSource) {
        sources = these.toList().ifEmpty { ofTheBuild() }
        heard = null
    }

    /**
     * Looks when it is time to, for as long as the app runs. What was offered before is offered
     * at once.
     */
    override fun start(context: Context) {
        app = context.applicationContext
        if (!enabled) return
        scope.launch {
            withContext(Dispatchers.IO) {
                tidyInstalled()
                remember()
            }
            while (true) {
                val nudged = nudges.value
                turn()
                // Coming back to the app is a moment to look; staying there, or away, is too, but seldom.
                withTimeoutOrNull(TURN_EVERY) { nudges.first { it != nudged } }
            }
        }
    }

    /** Asks the places if it is time to; else fetches ahead what is offered, where that can be done now. */
    @VisibleForTesting
    internal suspend fun turn() {
        val memory = app?.let { Memory(it) } ?: return
        if (afresh.get() || due(clock(), memory.asked, memory.reached, onScreen)) {
            look()
        } else {
            offered(offer.value?.takeIf { it.code > installed })
        }
    }

    /** Whether it is time to ask again, asked last at [asked] (0: never) and [reached] then or not. */
    @VisibleForTesting
    internal fun due(now: Long, asked: Long, reached: Boolean, onScreen: Boolean): Boolean {
        val wait = when {
            !reached -> UNREACHED_AGAIN_AFTER
            onScreen -> ON_SCREEN_EVERY
            else -> OFF_SCREEN_EVERY
        }
        // (Asked in the time to come: the device's clock was put back.)
        return asked == 0L || now < asked || now - asked >= wait
    }

    /** Offers again what was offered when the app ran last, with nothing asked. */
    @VisibleForTesting
    internal fun remember() {
        val (from, body) = app?.let { Memory(it) }?.said ?: return
        val said = try {
            Published.read(body)
        } catch (_: IOException) {
            return
        }
        if (said.offer.code <= installed) return
        heard = from to said
        changes.value = said.changes
        offered(said.offer)
    }

    /**
     * What is kept of the places between two runs of the app, which a push may start at any
     * time: when they were asked last and whether any was [reached], which of them wants to be
     * left alone until when, and what was [said] of a version newer than this one, by which of
     * them. No address.
     */
    private class Memory(context: Context) {
        private val kept = context.getSharedPreferences("updates", Context.MODE_PRIVATE)
        val asked: Long get() = kept.getLong("asked", 0)
        val reached: Boolean get() = kept.getBoolean("reached", false)
        val said: Pair<String, String>? get() = kept.getString("from", null)?.let { from -> kept.getString("said", null)?.let { from to it } }

        fun noteAsked(at: Long, reached: Boolean) = kept.edit().putLong("asked", at).putBoolean("reached", reached).apply()

        fun noteSaid(heard: Pair<String, Published>?) =
            kept.edit().putString("from", heard?.first).putString("said", heard?.second?.body).apply()

        /** Whether [source] is to be left alone at [now]: for a day at most, whatever the clock did since. */
        fun leaves(source: UpdateSource, now: Long): Boolean = kept.getLong("leave ${source.name}", 0) - now in 1..A_DAY

        fun leave(source: UpdateSource, until: Long) = kept.edit().putLong("leave ${source.name}", until).apply()

        fun forget() = kept.edit().clear().apply()

        private companion object {
            const val A_DAY = 24 * 60 * 60 * 1000L
        }
    }

    /** The app has come on screen, or has left it: said by its window. */
    override fun seen(now: Boolean) {
        onScreen = now
        if (now) nudges.update { it + 1 }
    }

    /**
     * The app's window is in front, or something stands before it (said as it resumes and
     * pauses), such as Android's question about an installation, a window of its own. Coming
     * back in front says nothing by itself about that question ([waitForAnswer]).
     */
    override fun front(now: Boolean) {
        inFront = now
    }

    @Composable
    override fun Offer(modifier: Modifier) = NewVersion(modifier)

    /**
     * Asks what the newest version is: the first place, and the next one only where that has no
     * answer (it cannot be reached, wants to be left alone, or has no version that can be
     * had). Returns whether one had.
     */
    suspend fun look(): Boolean = withContext(Dispatchers.IO) {
        val memory = app?.let { Memory(it) }
        val again = afresh.getAndSet(false)
        val before = heard.takeUnless { again }
        var reached = false
        for (source in sources) {
            if (memory?.leaves(source, clock()) == true) continue
            try {
                val said = source.newest(installed, before?.takeIf { it.first == source.name }?.second)
                heard = said?.let { source.name to it }
                memory?.noteSaid(heard?.takeIf { it.second.offer.code > installed })
                memory?.noteAsked(clock(), reached = true)
                changes.value = said?.changes.orEmpty()
                offered(said?.offer?.takeIf { it.code > installed })
                return@withContext true
            } catch (e: IOException) {
                reached = reached || e is Refused
                failed(source, "could not look for a newer version", e)
            }
        }
        if (enabled) memory?.noteAsked(clock(), reached)
        false
    }

    /** Says in the log what went wrong at [source], never its address; and leaves it alone if it asks for that. */
    private fun failed(source: UpdateSource, what: String, e: IOException) {
        Log.w(TAG, "$what at ${source.name}: ${if (e is Refused) e.message else e.javaClass.simpleName}")
        if (e is LeftAlone) app?.let { Memory(it).leave(source, e.until) }
    }

    /**
     * What is offered now. What belongs to an older offer goes; a file kept from before
     * stands ready; else the offered one is fetched ahead, if the network costs nothing.
     */
    private fun offered(newest: Offer?) {
        synchronized(lock) {
            offer.value = newest
            when (val now = progress.value) {
                is Progress.Fetching -> if (now.offer != newest) {
                    fetching?.cancel()
                    fetching = null
                    progress.value = Progress.Idle
                }
                is Progress.Fetched -> if (now.offer != newest) progress.value = Progress.Idle
                is Progress.Failed -> if (now.code != newest?.code) progress.value = Progress.Idle
                // Android may still ask about the older one; the banner offers the newer.
                is Progress.Asking -> if (now.offer != newest) progress.value = Progress.Idle
                Progress.Idle -> Unit
            }
            tidy(newest)
            if (newest == null || progress.value != Progress.Idle) return
            if (kept(newest)?.isFile == true) {
                progress.value = Progress.Fetched(newest, asked = false)
                return
            }
            val failed = quietFailed
            if (failed != null && failed.first == newest.code && clock() - failed.second in 0..<QUIET_AGAIN_AFTER) return
            val context = app ?: return
            val forTests = unmeteredForTests
            val network = if (forTests == null) costFree(context) else null
            if (forTests ?: (network != null)) fetchLocked(newest, asked = false, via = network)
        }
    }

    /** The device's network, while using it costs nothing (Wi-Fi, Ethernet); else none. */
    private fun costFree(context: Context): Network? {
        val connectivity = context.getSystemService(ConnectivityManager::class.java) ?: return null
        val network = connectivity.activeNetwork ?: return null
        val capabilities = connectivity.getNetworkCapabilities(network) ?: return null
        return network.takeIf {
            capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) &&
                capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        }
    }

    /** Where fetched versions are kept until they are installed. */
    private fun folder(): File? = app?.let { File(it.noBackupFilesDir, "updates") }

    /** Where [offer]'s file is kept, once fetched and checked. */
    private fun kept(offer: Offer): File? = folder()?.let { File(it, "${offer.code}-${offer.sha256.lowercase()}.apk") }

    /** Removes every kept file but [newest]'s, and its part while it is being fetched. */
    @VisibleForTesting
    internal fun tidy(newest: Offer?) {
        val keep = newest?.let { kept(it) }?.name
        folder()?.listFiles()?.forEach { if (it.name != keep && it.name != "$keep.part") it.delete() }
    }

    /** Removes the kept files of this version and older ones, which are installed. */
    private fun tidyInstalled() {
        folder()?.listFiles()?.forEach { file ->
            val code = file.name.substringBefore('-').toIntOrNull()
            if (code == null || code <= BuildConfig.VERSION_CODE) file.delete()
        }
    }

    /** Fetches the offered version, or hands it to Android to install if it is fetched. */
    fun take(context: Context, wanted: Offer) {
        app = app ?: context.applicationContext
        synchronized(lock) {
            if (offer.value != wanted) return
            when (val now = progress.value) {
                is Progress.Asking -> return
                // Fetched ahead and not done yet: goes on, now in sight.
                is Progress.Fetching -> if (now.offer == wanted && !now.asked) progress.value = now.copy(asked = true)
                else -> if (kept(wanted)?.isFile == true) hand(wanted) else fetchLocked(wanted, asked = true, via = null)
            }
        }
    }

    /** Starts fetching [wanted], over [via] if given (and nothing else, should it go). */
    private fun fetchLocked(wanted: Offer, asked: Boolean, via: Network?) {
        val target = kept(wanted) ?: return
        progress.value = Progress.Fetching(wanted, asked)
        fetching = scope.launch(Dispatchers.IO) {
            val mine = currentCoroutineContext().job
            val part = File(target.path + ".part")
            try {
                target.parentFile?.mkdirs()
                fetch(wanted, part, via)
                if (!part.renameTo(target)) throw IOException("could not keep the update")
            } catch (e: IOException) {
                part.delete()
                Log.w(TAG, "Update ${wanted.code} download failed: ${e.javaClass.simpleName}")
                synchronized(lock) {
                    val now = progress.value
                    if (fetching !== mine || now !is Progress.Fetching) return@launch
                    fetching = null
                    if (now.asked) {
                        val why = if (e is UnverifiedUpdate) {
                            t("The update could not be verified.")
                        } else {
                            t("The new version could not be fetched.")
                        }
                        progress.value = Progress.Failed(wanted.code, why)
                    } else {
                        // Unasked, it is tried again later, not at once.
                        quietFailed = wanted.code to clock()
                        progress.value = Progress.Idle
                    }
                }
                // Another version may have come in the place of this one meanwhile.
                afresh.set(true)
                nudges.update { it + 1 }
                return@launch
            } finally {
                if (!mine.isActive) part.delete()
            }
            synchronized(lock) {
                val now = progress.value
                if (fetching !== mine || now !is Progress.Fetching) return@launch
                fetching = null
                // Never Android's question by itself: the user is asked to press "Install now".
                progress.value = Progress.Fetched(wanted, now.asked)
            }
        }
    }

    /**
     * Fetches the file of [wanted] into [part]: from the place that said there is one, and where
     * that does not give it, from the next. It is the same file everywhere, or it is refused.
     */
    private suspend fun fetch(wanted: Offer, part: File, via: Network?) {
        val memory = app?.let { Memory(it) }
        var why: IOException? = null
        for (source in sources.sortedByDescending { it.name == heard?.first }) {
            if (memory?.leaves(source, clock()) == true) continue
            currentCoroutineContext().ensureActive()
            try {
                fetchUpdate(source.apk(wanted), part, wanted.sha256, via, source::open) { done, size -> moved(wanted, done, size) }
                return
            } catch (e: IOException) {
                failed(source, "could not fetch update ${wanted.code}", e)
                if (why !is UnverifiedUpdate) why = e
            }
        }
        throw why ?: Refused("nowhere to fetch it now")
    }

    /** How far the fetching is, said in whole percents. */
    private fun moved(wanted: Offer, done: Long, size: Long) {
        val now = progress.value
        if (now !is Progress.Fetching || now.offer != wanted) return
        if (size > 0 && now.size == size && done * 100 / size == now.done * 100 / size) return
        progress.compareAndSet(now, now.copy(done = done, size = size))
    }

    /** What stands once Android's question for [offer] is gone unanswered. */
    private fun back(offer: Offer): Progress =
        if (kept(offer)?.isFile == true) Progress.Fetched(offer, asked = true) else Progress.Idle

    /** Hands the kept file of [wanted] to Android, which asks the user; then waits for its answer. */
    private fun hand(wanted: Offer) {
        val context = app ?: return
        val file = kept(wanted) ?: return
        val preparing = Progress.Asking(wanted, NO_SESSION)
        progress.value = preparing
        scope.launch(Dispatchers.IO) {
            val asking = try {
                install(context, file, wanted, preparing)
            } catch (e: UnverifiedUpdate) {
                file.delete()
                progress.compareAndSet(preparing, Progress.Failed(wanted.code, t("The update could not be verified.")))
                return@launch
            } catch (e: IOException) {
                Log.w(TAG, "Could not hand update ${wanted.code} to Android", e)
                progress.compareAndSet(preparing, Progress.Failed(wanted.code, t("Android could not install the update."), kept = true))
                return@launch
            } catch (e: SecurityException) {
                progress.compareAndSet(preparing, Progress.Failed(wanted.code, t("Android does not let Smaltino install it."), kept = true))
                return@launch
            } ?: return@launch
            waitForAnswer(asking)
        }
    }

    /**
     * Android's answer about [asking] comes to [Answer]; until it does, "Installing…" stands,
     * with nothing to press. Android's question is a window over the app's, and so is its
     * installing once the question is answered on some devices; on others the app comes back
     * in front while Android installs it, and between two windows of the installer's it comes
     * in front for a moment. So the app's coming back in front proves nothing by itself: while
     * it is in front, Android is asked every [POLL] whether it still has the installation.
     * Gone without a word (the question put away unanswered), "Install now" stands again.
     * There all the same for [askingAtMost] in front (its question never shown, or left behind
     * in another window, where it can no longer be answered), it is given up, and "Install
     * now" stands again. An answer to an older installation changes nothing here.
     */
    private suspend fun waitForAnswer(asking: Progress.Asking) {
        var inFrontFor = 0L
        while (true) {
            delay(POLL)
            if (progress.value != asking) return
            if (!inFront) continue
            inFrontFor += POLL
            val there = stillThere(asking.sessionId)
            synchronized(lock) {
                if (progress.value != asking) return
                if (there && inFrontFor < askingAtMost) return@synchronized
                if (there) abandon(asking.sessionId)
                Log.w(TAG, "Update ${asking.offer.code}: no answer from Android (${if (there) "given up" else "gone"})")
                progress.value = back(asking.offer)
                return
            }
        }
    }

    /** Whether Android still has installation [id]: its question, or its work. */
    private fun stillThere(id: Int): Boolean {
        if (installForTests != null) return thereForTests?.invoke(id) ?: true
        val context = app ?: return false
        // (Where Android cannot be asked, the waiting goes on: its answer may still come.)
        return runCatching { context.packageManager.packageInstaller.getSessionInfo(id) != null }.getOrDefault(true)
    }

    /** Gives installation [id] up: its question, if it still stands somewhere, can no longer install. */
    private fun abandon(id: Int) {
        if (id == NO_SESSION) return
        if (installForTests != null) {
            abandonedForTests += id
            return
        }
        val context = app ?: return
        runCatching { context.packageManager.packageInstaller.abandonSession(id) }
    }

    /**
     * Writes [file] into an installation of Android's, checking it against the sum on the
     * way, and commits it: Android then asks the user. Null where the app has meanwhile left
     * the front, or the attempt was replaced: nothing is then asked.
     */
    private fun install(context: Context, file: File, wanted: Offer, preparing: Progress.Asking): Progress.Asking? {
        val forTests = installForTests
        if (forTests != null) {
            verified(file, wanted) { from ->
                val buffer = ByteArray(64 * 1024)
                while (from.read(buffer) >= 0) Unit
            }
            val asking = Progress.Asking(wanted, synchronized(lock) { testSessions++ })
            if (!progress.compareAndSet(preparing, asking)) return null
            forTests(file)
            return asking
        }
        val installer = context.packageManager.packageInstaller
        val settings = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(file.length())
        }
        // One installation at a time: one begun before, should Android still have it, goes.
        synchronized(lock) { lastSession }.takeIf { it != NO_SESSION }?.let { runCatching { installer.abandonSession(it) } }
        val id = installer.createSession(settings)
        synchronized(lock) { lastSession = id }
        val asking = Progress.Asking(wanted, id)
        try {
            installer.openSession(id).use { session ->
                session.openWrite("smaltino", 0, file.length()).use { to ->
                    verified(file, wanted) { it.copyTo(to) }
                    session.fsync(to)
                }
                // Android asks the user and reports the result through this receiver.
                val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
                val answer = PendingIntent.getBroadcast(
                    context,
                    id,
                    Intent(context, Answer::class.java).setPackage(context.packageName).putExtra(OFFER_CODE, wanted.code),
                    PendingIntent.FLAG_UPDATE_CURRENT or mutable,
                )
                if (!progress.compareAndSet(preparing, asking)) {
                    installer.abandonSession(id)
                    return null
                }
                session.commit(answer.intentSender)
            }
        } catch (e: Exception) {
            // A session which failed before handoff may still own a partial APK.
            runCatching { installer.abandonSession(id) }
            throw e
        }
        return asking
    }

    /** Reads [file] through [read], and fails if it is not what version.json said it is. */
    private fun verified(file: File, wanted: Offer, read: (java.io.InputStream) -> Unit) {
        val digest = MessageDigest.getInstance("SHA-256")
        DigestInputStream(file.inputStream(), digest).use(read)
        if (!hex(digest).equals(wanted.sha256, ignoreCase = true)) throw UnverifiedUpdate()
    }

    private fun hex(digest: MessageDigest) = digest.digest().joinToString("") { "%02x".format(it) }

    /** What Android says about an installation that was handed to it. */
    class Answer : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
            val session = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                synchronized(lock) {
                    val now = progress.value
                    // Only the question the user just asked for, and only while the app is in
                    // front: never one out of nowhere, over another app.
                    if (now is Progress.Asking && now.sessionId == session && inFront) {
                        context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        return
                    }
                    runCatching { context.packageManager.packageInstaller.abandonSession(session) }
                    if (now is Progress.Asking && now.sessionId == session) progress.value = back(now.offer)
                }
                return
            }
            synchronized(lock) {
                val before = progress.value
                val offer = when (before) {
                    is Progress.Asking -> {
                        if (session != before.sessionId) return
                        before.offer
                    }
                    // Android can return a result after the app's process was recreated, or
                    // after the app took its question for gone.
                    is Progress.Fetched -> before.offer.takeIf { it.code == intent.getIntExtra(OFFER_CODE, -1) } ?: return
                    Progress.Idle -> null
                    else -> return
                }
                val code = offer?.code ?: intent.getIntExtra(OFFER_CODE, -1).takeIf { it > 0 } ?: return
                progress.value = when (status) {
                    PackageInstaller.STATUS_SUCCESS -> Progress.Idle
                    // Put away: "Install now" stands again, the file kept.
                    PackageInstaller.STATUS_FAILURE_ABORTED -> offer?.let { back(it) } ?: Progress.Idle
                    else -> {
                        // Said shortly; Android's own words, for whoever looks into it, in the log.
                        val said = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
                        Log.w(TAG, "Update $code not installed: status $status, $said")
                        val kept = offer?.let { kept(it)?.isFile } == true
                        val why = if (status == PackageInstaller.STATUS_FAILURE_STORAGE) {
                            t("There is not enough room on this device for the new version.")
                        } else {
                            t("Android could not install the update.")
                        }
                        Progress.Failed(code, why, kept)
                    }
                }
            }
        }
    }

    /** For the tests: nothing offered, fetched or kept, and Android's installer itself again. */
    @VisibleForTesting
    internal fun forget() {
        synchronized(lock) {
            fetching?.cancel()
            fetching = null
            quietFailed = null
            offer.value = null
            progress.value = Progress.Idle
            folder()?.listFiles()?.forEach { it.delete() }
            changes.value = emptyList()
            heard = null
            afresh.set(false)
            app?.let { Memory(it).forget() }
        }
        installedForTests = null
        clockForTests = null
        unmeteredForTests = null
        installForTests = null
        thereForTests = null
        abandonedForTests.clear()
        askingAtMost = ASKING_AT_MOST
    }

    private class UnverifiedUpdate : Refused("another file than version.json says")

    /**
     * A broken transfer starts over once, using the same offer and checksum, and the same
     * network [via]. [open] opens the address, [moved] hears how many bytes of how many have come.
     */
    internal suspend fun fetchUpdate(
        address: String,
        to: File,
        sha256: String,
        via: Network? = null,
        open: (String, Network?) -> HttpURLConnection = OwnSite(address)::open,
        moved: (Long, Long) -> Unit = { _, _ -> },
    ) {
        val job = currentCoroutineContext().job
        val going: (Long, Long) -> Unit = { done, size ->
            job.ensureActive()
            moved(done, size)
        }
        try {
            download(address, to, sha256, via, open, going)
        } catch (e: IOException) {
            if (e is SSLHandshakeException || e is SSLPeerUnverifiedException) throw e
            val interrupted = generateSequence<Throwable>(e) { it.cause }.any {
                it is SocketException || it is SocketTimeoutException || it is EOFException || it is ProtocolException || it is SSLException
            }
            if (!interrupted) throw e
            delay(1000)
            download(address, to, sha256, via, open, going)
        }
    }

    private fun download(
        address: String,
        to: File,
        sha256: String,
        via: Network?,
        open: (String, Network?) -> HttpURLConnection,
        moved: (Long, Long) -> Unit,
    ) {
        val connection = open(address, via)
        try {
            if (connection.responseCode != 200) throw refused(connection)
            val digest = MessageDigest.getInstance("SHA-256")
            val length = connection.contentLengthLong
            var copied = 0L
            DigestInputStream(connection.inputStream, digest).use { from ->
                to.outputStream().use { out ->
                    val buffer = ByteArray(64 * 1024)
                    moved(0, length)
                    while (true) {
                        val read = from.read(buffer)
                        if (read < 0) break
                        out.write(buffer, 0, read)
                        copied += read
                        moved(copied, length)
                    }
                }
            }
            if (length >= 0 && copied != length) throw EOFException("incomplete update")
            if (!hex(digest).equals(sha256, ignoreCase = true)) throw UnverifiedUpdate()
        } finally {
            connection.disconnect()
        }
    }
}
