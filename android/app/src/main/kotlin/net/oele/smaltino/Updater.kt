package net.oele.smaltino

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.util.Log
import java.io.EOFException
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.ProtocolException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.URL
import java.security.DigestInputStream
import java.security.MessageDigest
import java.util.UUID
import javax.net.ssl.SSLException
import javax.net.ssl.SSLHandshakeException
import javax.net.ssl.SSLPeerUnverifiedException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONException
import org.json.JSONObject

/**
 * Newer versions of the app, from where `scripts/publish-android.sh` puts them.
 *
 * The app is not in a store. A build that was told an address ([BuildConfig.UPDATES])
 * looks there for `version.json` when it starts, whenever it comes on screen, every
 * twenty seconds while it is on screen and every five minutes while it is not: the newest
 * version's number, the name of its file and that file's SHA-256. When the number is
 * higher than its own, the user is offered it ([offer]). Taking it fetches the file,
 * checks it against the sum, and hands it to Android, which asks the user and accepts it
 * only if it is signed with the key this app was. A build without an address, such as a
 * developer's or a test's, does none of this.
 */
object Updater {
    /** A version the site has that is newer than this one. */
    data class Offer(val code: Int, val name: String, val file: String, val sha256: String)

    /** How taking an offer is going. */
    sealed interface Progress {
        data object Idle : Progress

        data class Fetching(val offer: Offer) : Progress

        /** Handed to Android, which is asking the user. */
        data class Asking(val offer: Offer, val sessionId: Int) : Progress

        data class Failed(val code: Int, val why: String) : Progress
    }

    val offer = MutableStateFlow<Offer?>(null)
    val progress = MutableStateFlow<Progress>(Progress.Idle)

    private val base = BuildConfig.UPDATES.trimEnd('/')
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private const val LOOK_EVERY = 5 * 60 * 1000L
    private const val ASKING_AT_MOST = 60 * 1000L
    private const val LOOK_EVERY_ON_SCREEN = 20 * 1000L

    @Volatile private var onScreen = false
    private val nudges = MutableStateFlow(0)
    private const val TAG = "smaltino"
    private const val OFFER_CODE = "net.oele.smaltino.UPDATE_CODE"

    /** Whether this build looks for newer versions at all. */
    val enabled: Boolean get() = base.isNotEmpty()

    /** Looks now and from time to time, for as long as the app runs. */
    fun start() {
        if (!enabled) return
        scope.launch {
            while (true) {
                val asked = nudges.value
                look()
                // Often while the app is looked at, where a new version should show at
                // once and asking costs next to nothing; seldom while it is not, where
                // every request wakes the phone's radio. Coming back to the app asks at once.
                withTimeoutOrNull(if (onScreen) LOOK_EVERY_ON_SCREEN else LOOK_EVERY) { nudges.first { it != asked } }
            }
        }
    }

    /** The app has come on screen, or has left it: said by its window. */
    fun seen(now: Boolean) {
        onScreen = now
        if (now) nudges.update { it + 1 }
    }

    /** Asks the site what its newest version is. Returns whether it could be asked. */
    suspend fun look(): Boolean = withContext(Dispatchers.IO) {
        if (!enabled) return@withContext false
        try {
            val said = JSONObject(fetch("$base/version.json").decodeToString())
            val newest = Offer(said.getInt("code"), said.getString("name"), said.getString("file"), said.getString("sha256"))
            // A file's name and nothing else: the site does not get to send the app elsewhere.
            if (!Regex("[A-Za-z0-9._-]+\\.apk").matches(newest.file)) throw IOException("an odd file name")
            offer.value = newest.takeIf { it.code > BuildConfig.VERSION_CODE }
            true
        } catch (e: IOException) {
            Log.w(TAG, "could not look for a newer version: $e")
            false
        } catch (e: JSONException) {
            Log.w(TAG, "could not read what the newest version is: $e")
            false
        }
    }

    /** Fetches the offered version and hands it to Android to install. */
    fun take(context: Context, wanted: Offer) {
        val before = progress.value
        if (offer.value != wanted || before is Progress.Fetching || before is Progress.Asking) return
        if (!progress.compareAndSet(before, Progress.Fetching(wanted))) return
        val app = context.applicationContext
        scope.launch(Dispatchers.IO) {
            val file = File(app.cacheDir, "update-${UUID.randomUUID()}.apk")
            val asking = try {
                try {
                    fetchUpdate("$base/${wanted.file}", file, wanted.sha256)
                } catch (e: IOException) {
                    Log.w(TAG, "Update ${wanted.code} download failed: ${e.javaClass.simpleName}")
                    val why = if (e is UnverifiedUpdate) {
                        t("The update could not be verified.")
                    } else {
                        t("The new version could not be fetched.")
                    }
                    progress.value = Progress.Failed(wanted.code, why)
                    // The site may have replaced this version while the download was in flight.
                    nudges.update { it + 1 }
                    return@launch
                }
                install(app, file, wanted)
            } catch (e: IOException) {
                Log.w(TAG, "Could not hand update ${wanted.code} to Android", e)
                progress.value = Progress.Failed(wanted.code, t("Android could not install the update."))
                return@launch
            } catch (e: SecurityException) {
                progress.value = Progress.Failed(wanted.code, t("Android does not let smaltino install it."))
                return@launch
            } finally {
                file.delete()
            }
            // An answer to an older installation must not change a newer attempt.
            delay(ASKING_AT_MOST)
            progress.compareAndSet(asking, Progress.Idle)
        }
    }

    private fun install(context: Context, file: File, wanted: Offer): Progress.Asking {
        val installer = context.packageManager.packageInstaller
        val settings = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(file.length())
        }
        val id = installer.createSession(settings)
        val asking = Progress.Asking(wanted, id)
        try {
            installer.openSession(id).use { session ->
                session.openWrite("smaltino", 0, file.length()).use { to ->
                    file.inputStream().use { it.copyTo(to) }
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
                progress.value = asking
                session.commit(answer.intentSender)
            }
        } catch (e: Exception) {
            // A session which failed before handoff may still own a partial APK.
            runCatching { installer.abandonSession(id) }
            throw e
        }
        return asking
    }

    /** What Android says about an installation that was handed to it. */
    class Answer : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return
            }
            val before = progress.value
            val code = when (before) {
                is Progress.Asking -> {
                    if (intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != before.sessionId) return
                    before.offer.code
                }
                // Android can return a result after the app's process was recreated.
                Progress.Idle -> intent.getIntExtra(OFFER_CODE, -1).takeIf { it > 0 } ?: return
                else -> return
            }
            val next = when (status) {
                PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> Progress.Idle
                else -> {
                    val said = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
                    Progress.Failed(code, t("Android did not install it ({why}).", "why" to (said ?: status)))
                }
            }
            progress.compareAndSet(before, next)
        }
    }

    private fun open(address: String): HttpURLConnection =
        (URL(address).openConnection() as HttpURLConnection).apply {
            setRequestProperty("User-Agent", Platform.userAgent)
            connectTimeout = 20_000
            readTimeout = 60_000
            useCaches = false
        }

    private fun fetch(address: String): ByteArray {
        val connection = open(address)
        try {
            if (connection.responseCode != 200) throw IOException("the site answered ${connection.responseCode}")
            return connection.inputStream.use { it.readBytes() }
        } finally {
            connection.disconnect()
        }
    }

    private class UnverifiedUpdate : IOException()

    /** A broken transfer starts over once, using the same offer and checksum. */
    internal suspend fun fetchUpdate(address: String, to: File, sha256: String) {
        try {
            download(address, to, sha256)
        } catch (e: IOException) {
            if (e is SSLHandshakeException || e is SSLPeerUnverifiedException) throw e
            val interrupted = generateSequence<Throwable>(e) { it.cause }.any {
                it is SocketException || it is SocketTimeoutException || it is EOFException || it is ProtocolException || it is SSLException
            }
            if (!interrupted) throw e
            delay(1000)
            download(address, to, sha256)
        }
    }

    private fun download(address: String, to: File, sha256: String) {
        val connection = open(address)
        try {
            if (connection.responseCode != 200) throw IOException("the site answered ${connection.responseCode}")
            val digest = MessageDigest.getInstance("SHA-256")
            val length = connection.contentLengthLong
            val copied = DigestInputStream(connection.inputStream, digest).use { from ->
                to.outputStream().use { out -> from.copyTo(out) }
            }
            if (length >= 0 && copied != length) throw EOFException("incomplete update")
            val sum = digest.digest().joinToString("") { "%02x".format(it) }
            if (!sum.equals(sha256, ignoreCase = true)) throw UnverifiedUpdate()
        } finally {
            connection.disconnect()
        }
    }
}
