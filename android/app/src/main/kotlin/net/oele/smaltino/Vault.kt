package net.oele.smaltino

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

/**
 * Seals what no one but this app is to read from the phone's files: the sessions, with
 * their access tokens, and the keys the core encrypts each device's store with. The key
 * that seals them lives in Android's keystore, which does not let it out (on most phones
 * it is held by hardware of its own), and goes with the app's data when that is cleared.
 * It needs no unlocking by the user: notifications are read while the phone is locked.
 */
object Vault {
    private const val ALIAS = "smaltino-vault"
    private const val KEYSTORE = "AndroidKeyStore"
    private const val CIPHER = "AES/GCM/NoPadding"

    /** What a sealed file begins with, should its form ever change. */
    private const val FORM: Byte = 1

    @Synchronized
    private fun key(): SecretKey {
        val keys = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keys.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
            init(
                KeyGenParameterSpec.Builder(ALIAS, purposes)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
    }

    /** `plain`, sealed. Throws a [java.security.GeneralSecurityException] where the keystore fails. */
    fun seal(plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key()) }
        val iv = cipher.iv
        return byteArrayOf(FORM, iv.size.toByte()) + iv + cipher.doFinal(plain)
    }

    /** What [seal] sealed. Throws a [java.security.GeneralSecurityException] for anything else. */
    fun open(sealed: ByteArray): ByteArray {
        if (sealed.size < 2 || sealed[0] != FORM) throw NotSealedHere()
        val ivSize = sealed[1].toInt()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 2, ivSize))
        return cipher.doFinal(sealed, 2 + ivSize, sealed.size - 2 - ivSize)
    }

    /**
     * A key for a new device's store: 32 random bytes. None where the keystore does not
     * work on this phone, as on a few: the device is then kept as it was before there
     * was a vault, and works all the same.
     */
    fun newStoreKey(): ByteArray? = runCatching {
        open(seal(ByteArray(1)))
        ByteArray(32).also(SecureRandom()::nextBytes)
    }.onFailure { android.util.Log.w("smaltino", "no store key: the keystore fails", it) }.getOrNull()
}

/** What [Vault.open] throws for what is not in the form it seals in: nothing it sealed. */
class NotSealedHere : java.security.GeneralSecurityException("not sealed here")

/**
 * A kept session that could not be read ([Kept.read]). `lost`: it never can be. The key in
 * the keystore that sealed it is gone (Android has made a new one in its place, which opens
 * nothing the old one sealed: AEADBadTagException, at a second try too) or invalidated for
 * good, or what the file holds is not what was sealed. Otherwise it may be read later: some
 * keystores fail for a while, and a file may not be readable just then.
 */
class Unreadable(val lost: Boolean, cause: Exception) : Exception(cause)

/**
 * A session as the app keeps it: the string the core brings it back from, and the key of
 * its store. Kept sealed by the [Vault] in a file ending in `.sealed`; from before there
 * was one, or on a phone whose keystore fails, the session alone in a file ending in
 * `.json`, with a store that has no key.
 */
data class Kept(val session: String, val storeKey: ByteArray?) {
    /** Writes it to `file`, sealed, in a way that leaves the file whole if the app is stopped halfway. */
    fun sealInto(file: File) {
        val json = JSONObject().put("session", session)
        storeKey?.let { json.put("storeKey", Base64.encodeToString(it, Base64.NO_WRAP)) }
        val sealed = Vault.seal(json.toString().toByteArray())
        val next = File.createTempFile(file.nameWithoutExtension, ".new", file.parentFile)
        next.writeBytes(sealed)
        if (!next.renameTo(file)) throw java.io.IOException("$file could not be written")
    }

    override fun equals(other: Any?): Boolean =
        other is Kept && other.session == session && other.storeKey.contentEquals(storeKey)

    override fun hashCode(): Int = 31 * session.hashCode() + storeKey.contentHashCode()

    companion object {
        /**
         * For the tests, in a build for testing: called before each file is read ([from]); what
         * it throws, the read throws, as the keystore or the file would.
         */
        @Volatile var readForTests: ((File) -> Unit)? = null

        /**
         * What `file` keeps. Throws an [java.io.IOException], a [java.security.GeneralSecurityException]
         * or an [org.json.JSONException] where it cannot be read.
         */
        fun from(file: File): Kept {
            if (BuildConfig.TESTED) readForTests?.invoke(file)
            if (!file.name.endsWith(".sealed")) return Kept(file.readText(), null)
            val json = JSONObject(String(Vault.open(file.readBytes())))
            val storeKey = json.optString("storeKey").takeIf(String::isNotEmpty)?.let {
                Base64.decode(it, Base64.NO_WRAP)
            }
            return Kept(json.getString("session"), storeKey)
        }

        /**
         * What `file` keeps, as [from] reads it. Where it cannot be read, throws [Unreadable],
         * which says whether it ever can be. A key that opens nothing is tried once more before
         * it counts as lost: only a key that fails the same way twice is taken to be gone.
         */
        fun read(file: File): Kept = try {
            from(file)
        } catch (e: javax.crypto.AEADBadTagException) {
            try {
                from(file)
            } catch (again: Exception) {
                throw unreadable(again)
            }
        } catch (e: Exception) {
            throw unreadable(e)
        }

        /** What a failed read throws: [Unreadable] where it says something of the file, else `e` itself. */
        private fun unreadable(e: Exception): Exception = when (e) {
            is android.security.keystore.KeyPermanentlyInvalidatedException, is javax.crypto.AEADBadTagException,
            is NotSealedHere, is org.json.JSONException, is IllegalArgumentException,
            -> Unreadable(lost = true, e)
            // (The keystore's own failures come as a ProviderException too, which is not checked.)
            is java.io.IOException, is java.security.GeneralSecurityException, is java.security.ProviderException,
            -> Unreadable(lost = false, e)
            else -> e
        }
    }
}
