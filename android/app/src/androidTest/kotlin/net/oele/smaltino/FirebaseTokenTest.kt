package net.oele.smaltino

import android.content.Context
import android.content.pm.PackageManager
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.TaskCompletionSource
import com.google.android.gms.tasks.Tasks
import java.io.IOException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Firebase as Push.kt asks it: only while that is allowed, which is while notifications are on. */
@RunWith(AndroidJUnit4::class)
class FirebaseTokenTest {
    /**
     * Firebase as asked, with what it was asked counted: a token is of the installation that
     * stands for the device, made with the first token asked for where there is none.
     */
    private class Counted(private val answer: (installation: Int) -> Task<String> = { Tasks.forResult("device-token-$it") }) : FirebaseCalls {
        var started = 0
        var asked = 0
        var forgotten = 0
        var deleted = 0

        /** The installation there is, by number, if any; and how many were made. */
        var installation: Int? = null
        var installations = 0

        /** What was forgotten, in turn. */
        val order = mutableListOf<String>()

        override fun start(context: Context) {
            started++
        }

        override fun token(): Task<String> {
            asked++
            return answer(installation ?: (++installations).also { installation = it })
        }

        override fun deleteToken(): Task<Void> {
            forgotten++
            order += "token"
            return Tasks.forResult<Void>(null)
        }

        override fun deleteInstallation(): Task<Void> {
            deleted++
            order += "installation"
            installation = null
            return Tasks.forResult<Void>(null)
        }
    }

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    /**
     * Firebase does not start with the app, as it does by itself (its FirebaseInitProvider),
     * and makes no token by itself: in both builds' manifests.
     */
    @Test
    fun firebaseDoesNotStartWithTheApp() {
        val info = context.packageManager.getPackageInfo(
            context.packageName,
            PackageManager.GET_PROVIDERS or PackageManager.GET_META_DATA,
        )
        val providers = info.providers.orEmpty().map { it.name }
        assertFalse("Firebase's own start in $providers", "com.google.firebase.provider.FirebaseInitProvider" in providers)
        val metadata = requireNotNull(info.applicationInfo?.metaData)
        assertFalse("tokens made by themselves", metadata.getBoolean("firebase_messaging_auto_init_enabled", true))
        assertFalse("analytics", metadata.getBoolean("firebase_analytics_collection_enabled", true))
    }

    @Test
    fun notAllowedFirebaseIsNeitherStartedNorAsked() = runBlocking {
        val firebase = Counted()
        val access = FirebaseAccess({ false }, { firebase }, context)
        assertFalse(access.start())
        assertNull(access.token())
        assertEquals(0, firebase.started)
        assertEquals(0, firebase.asked)
        assertFalse("nothing to forget", access.asked)
    }

    @Test
    fun allowedFirebaseIsStartedAskedAndToldToForget() = runBlocking {
        var allowed = false
        val firebase = Counted()
        val access = FirebaseAccess({ allowed }, { firebase }, context)
        assertNull(access.token())
        allowed = true
        assertEquals("device-token-1", access.token())
        assertTrue(firebase.started > 0)
        assertEquals(1, firebase.asked)
        assertTrue("something to forget", access.asked)
        // Turned off: Google forgets the token, and then the installation; nothing is asked
        // of it again.
        allowed = false
        assertTrue(access.forget())
        assertEquals(1, firebase.forgotten)
        assertEquals("installations deleted", 1, firebase.deleted)
        assertEquals("forgotten in turn", listOf("token", "installation"), firebase.order)
        assertNull("an installation left", firebase.installation)
        assertFalse(access.asked)
        assertNull(access.token())
        assertEquals(1, firebase.asked)
        // On again: a token of a new installation.
        allowed = true
        assertEquals("device-token-2", access.token())
        assertEquals("installations made", 2, firebase.installations)
    }

    /**
     * A token the gateway found Google no longer knows is forgotten alone, with notifications
     * on: the next one is of the same installation.
     */
    @Test
    fun aRefusedTokenIsForgottenAloneAndTheInstallationStays() = runBlocking {
        val firebase = Counted()
        val access = FirebaseAccess({ true }, { firebase }, context)
        assertEquals("device-token-1", access.token())
        assertTrue(access.forgetToken())
        assertEquals(1, firebase.forgotten)
        assertEquals("installations deleted", 0, firebase.deleted)
        assertEquals("device-token-1", access.token())
        assertEquals("installations made", 1, firebase.installations)
    }

    @Test
    fun aTokenArrivingAfterNotificationsWereTurnedOffIsNotUsed() = runBlocking {
        var allowed = true
        val pending = TaskCompletionSource<String>()
        val access = FirebaseAccess({ allowed }, { Counted { pending.task } }, context)
        val waiting = async(start = CoroutineStart.UNDISPATCHED) { access.token() }
        allowed = false
        pending.setResult("device-token")
        assertNull(waiting.await())
    }

    /**
     * A token Google could not be told to forget keeps its installation: deleted under a
     * token that is kept, Firebase would make a new one at once. Both are tried again.
     */
    @Test
    fun aFirebaseThatCannotForgetTheTokenSaysSoAndKeepsTheInstallation() = runBlocking {
        val failing = object : FirebaseCalls {
            var deleted = 0
            override fun start(context: Context) = Unit
            override fun token(): Task<String> = Tasks.forResult("device-token")
            override fun deleteToken(): Task<Void> = Tasks.forException(IOException("SERVICE_NOT_AVAILABLE"))
            override fun deleteInstallation(): Task<Void> {
                deleted++
                return Tasks.forResult<Void>(null)
            }
        }
        assertFalse(FirebaseAccess({ false }, { failing }, context).forget())
        assertEquals("installations deleted", 0, failing.deleted)
    }

    @Test
    fun aFirebaseThatCannotForgetTheInstallationSaysSo() = runBlocking {
        var allowed = true
        val failing = object : FirebaseCalls {
            override fun start(context: Context) = Unit
            override fun token(): Task<String> = Tasks.forResult("device-token")
            override fun deleteToken(): Task<Void> = Tasks.forResult<Void>(null)
            override fun deleteInstallation(): Task<Void> = Tasks.forException(IOException("SERVICE_NOT_AVAILABLE"))
        }
        val access = FirebaseAccess({ allowed }, { failing }, context)
        assertEquals("device-token", access.token())
        allowed = false
        assertFalse(access.forget())
        assertTrue("still something to forget", access.asked)
    }

    @Test
    fun aSuccessfulRegistrationReturnsTheDeviceToken() = runBlocking {
        assertEquals("device-token", Push.awaitToken { Tasks.forResult("device-token") })
    }

    @Test
    fun aRefusedRegistrationLeavesTheAppWithoutAToken() = runBlocking {
        assertNull(Push.awaitToken { Tasks.forException(IOException("AUTHENTICATION_FAILED")) })
    }

    @Test
    fun aCancelledRegistrationLeavesTheAppWithoutAToken() = runBlocking {
        assertNull(Push.awaitToken { Tasks.forCanceled() })
    }
}
