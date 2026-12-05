package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Whether the core, on this device, has Android check a server's certificate: a site with a
 * good one is reached, and one with a bad one is refused for that reason.
 *
 * It needs the internet and two sites that are not ours to keep up, so it runs only when
 * asked for: `-e smaltinoTls 1`. Neither site is a homeserver, so a sign-in never gets as far
 * as sending a name or a password: finding the server is where it ends, with or without
 * TLS.
 */
@RunWith(AndroidJUnit4::class)
class TlsTest {
    private val arguments = InstrumentationRegistry.getArguments()
    private val cache = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir

    /** What a sign-in at `server` fails with. */
    private fun refusal(server: String): String = runBlocking {
        try {
            Client.login(File(cache, "tls-check").path, null, server, "nobody", "nothing", "tls check")
            error("$server took a sign-in")
        } catch (e: ClientException) {
            e.message.orEmpty()
        }
    }

    @Test
    fun aGoodCertificateIsTakenAndABadOneIsNot() {
        assumeTrue("asked for with -e smaltinoTls 1", arguments.getString("smaltinoTls") != null)
        // A site with a certificate every device trusts, and nothing of Matrix on it.
        val good = refusal(arguments.getString("smaltinoTlsGood") ?: "https://chat.cluephone.org")
        assertFalse("a good certificate was refused: $good", good.contains("certificate", ignoreCase = true))
        // A site kept for this purpose, with a certificate that ran out years ago.
        val bad = refusal(arguments.getString("smaltinoTlsBad") ?: "https://expired.badssl.com")
        assertTrue("an expired certificate was not what stopped it: $bad", bad.contains("certificate", ignoreCase = true))
    }
}
