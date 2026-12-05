package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.android.gms.tasks.Tasks
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class FirebaseTokenTest {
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
