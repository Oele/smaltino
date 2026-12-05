package net.oele.smaltino

import android.content.Context
import android.os.SystemClock
import android.util.Base64
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.security.SecureRandom
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.PBEKeySpec
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * A lock over the whole app, with a code of its own and, where the phone has one, the
 * fingerprint, as Element X and FluffyChat have it: asked when the app is started, and when
 * it comes back after more than a minute away. It is the phone's, not an account's: kept
 * here, the code itself never, only what it makes when stretched with a salt (PBKDF2), so
 * that it cannot be read back. Too many wrong codes make the next one wait, longer each
 * time. A forgotten code is got out of by signing out of every account here.
 */
object AppLock {
    /** How many digits the code has. */
    const val DIGITS = 4

    /** How long the app may be away before it is locked again: a moment in another app is not leaving it. */
    private const val AWAY = 60_000L

    /** Wrong codes allowed before the next one has to wait. */
    private const val FREE_TRIES = 5

    private fun kept(context: Context) = context.getSharedPreferences("app-lock", Context.MODE_PRIVATE)

    /** Whether there is a lock. */
    var on by mutableStateOf(false)
        private set

    /** Whether the fingerprint opens it too. */
    var fingerprint by mutableStateOf(false)
        private set

    /** Whether the app is locked now. */
    val locked = MutableStateFlow(false)

    /** When the app was last left, by the clock that counts sleep too; nothing while it is in front. */
    private var leftAt = 0L

    /** The clocks the lock goes by: Android's own, or a test's (one that starts the device again). */
    interface Clocks {
        /** Since the device started, sleep counted. */
        fun sinceStart(): Long

        /** The time of day, as milliseconds since 1970. */
        fun wall(): Long

        /** Which start of the device this is: one more after every restart. */
        fun start(context: Context): Int
    }

    private object DeviceClocks : Clocks {
        override fun sinceStart() = SystemClock.elapsedRealtime()
        override fun wall() = System.currentTimeMillis()
        override fun start(context: Context) =
            android.provider.Settings.Global.getInt(context.contentResolver, android.provider.Settings.Global.BOOT_COUNT, -1)
    }

    internal var clocks: Clocks = DeviceClocks

    /** Reads what was chosen; called once, when the app starts: then, if there is a lock, it is locked. */
    fun load(context: Context) {
        on = kept(context).contains("hash")
        fingerprint = on && kept(context).getBoolean("fingerprint", false)
        locked.value = on
    }

    /** Locks the app with `code` from now on (it is open now). */
    fun set(context: Context, code: String) {
        val salt = ByteArray(16).also(SecureRandom()::nextBytes)
        kept(context).edit()
            .putString("salt", Base64.encodeToString(salt, Base64.NO_WRAP))
            .putString("hash", Base64.encodeToString(stretched(code, salt), Base64.NO_WRAP))
            .remove("failures").apply { WAIT.forEach { remove(it) } }
            .apply()
        on = true
        locked.value = false
    }

    /** Takes the lock away. */
    fun clear(context: Context) {
        kept(context).edit().clear().apply()
        on = false
        fingerprint = false
        locked.value = false
    }

    fun chooseFingerprint(context: Context, use: Boolean) {
        kept(context).edit().putBoolean("fingerprint", use).apply()
        fingerprint = use
    }

    /** How a code that was tried went. */
    sealed interface Tried {
        data object Right : Tried

        /** Wrong; so many more may be tried before one has to wait. */
        data class Wrong(val left: Int) : Tried

        /** Too many wrong ones: the next may be tried after so many seconds. */
        data class Wait(val seconds: Long) : Tried
    }

    /** Tries a code; the right one opens the app. */
    fun tryCode(context: Context, code: String): Tried {
        val settings = kept(context)
        waiting(context)?.let { left -> return Tried.Wait((left + 999) / 1000) }
        if (matches(context, code)) {
            settings.edit().remove("failures").apply { WAIT.forEach { remove(it) } }.apply()
            unlock()
            return Tried.Right
        }
        val failures = settings.getInt("failures", 0) + 1
        val edit = settings.edit().putInt("failures", failures)
        if (failures < FREE_TRIES) {
            edit.apply()
            return Tried.Wrong(FREE_TRIES - failures)
        }
        // Thirty seconds after the fifth, and twice as long after each one more. Written at
        // once, not later: a restart right after must find it.
        val seconds = 30L shl minOf(failures - FREE_TRIES, 10)
        edit.putLong("waitUntil", clocks.sinceStart() + seconds * 1000)
            .putLong("waitFrom", clocks.wall())
            .putLong("waitLength", seconds * 1000)
            .putInt("waitStart", clocks.start(context))
            .commit()
        return Tried.Wait(seconds)
    }

    /** What is kept of a wait after too many wrong codes. */
    private val WAIT = listOf("waitUntil", "waitFrom", "waitLength", "waitStart")

    /**
     * How long the wait after too many wrong codes still lasts, in milliseconds; null when
     * there is none. Counted on the clock since the device started, which sleep does not
     * stop and the user does not set. A restart sets that clock back to nothing, and
     * ended the wait (one more try for each restart): after one (the device counts its
     * starts) it is counted on the clock of the wall from when it began. Never longer than
     * the wait was, whatever either clock says; a clock set back makes it the whole wait.
     */
    private fun waiting(context: Context): Long? {
        val settings = kept(context)
        val length = settings.getLong("waitLength", 0)
        if (length <= 0) return null
        val start = clocks.start(context)
        val left = if (start != -1 && start == settings.getInt("waitStart", -1)) {
            settings.getLong("waitUntil", 0) - clocks.sinceStart()
        } else {
            val passed = clocks.wall() - settings.getLong("waitFrom", 0)
            if (passed < 0) length else length - passed
        }
        return left.coerceAtMost(length).takeIf { it > 0 }
    }

    /** Whether `code` is the code, without opening anything: to take the lock away, say. */
    fun matches(context: Context, code: String): Boolean {
        val settings = kept(context)
        val salt = settings.getString("salt", null)?.let { Base64.decode(it, Base64.NO_WRAP) } ?: return false
        val hash = settings.getString("hash", null)?.let { Base64.decode(it, Base64.NO_WRAP) } ?: return false
        return java.security.MessageDigest.isEqual(stretched(code, salt), hash)
    }

    /** Opens the app: the right code was given, or the fingerprint. */
    fun unlock() {
        locked.value = false
    }

    /** Locks it at once, as when it comes back after long enough away. */
    fun lockNow() {
        if (on) locked.value = true
    }

    /** The app was left (its screen stopped). */
    fun left() {
        leftAt = clocks.sinceStart()
    }

    /** The app is in front again: locked if it was away long enough. */
    fun came() {
        if (on && leftAt != 0L && clocks.sinceStart() - leftAt > AWAY) locked.value = true
        leftAt = 0L
    }

    /** How the app's window is kept out of the pictures of the recent apps while there is a lock. */
    enum class Hidden {
        /** Not at all: there is no lock. */
        NOT,

        /** Android is asked to take no picture of it for the recent apps (from Android 13 on). */
        NO_PICTURE,

        /** The window is secure: no picture of it at all, a screenshot neither. */
        SECURE,
    }

    /** How the window is to be kept from the recent apps on a device of Android's version `sdk`. */
    fun hiding(sdk: Int): Hidden = when {
        !on -> Hidden.NOT
        sdk >= android.os.Build.VERSION_CODES.TIRAMISU -> Hidden.NO_PICTURE
        else -> Hidden.SECURE
    }

    private fun stretched(code: String, salt: ByteArray): ByteArray =
        SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256")
            .generateSecret(PBEKeySpec(code.toCharArray(), salt, 120_000, 256))
            .encoded
}
