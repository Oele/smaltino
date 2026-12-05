package net.oele.smaltino

import android.content.Intent
import android.content.pm.PackageInstaller
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketException
import java.security.MessageDigest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The card that offers a newer version: "Install" while it is offered; once the new version
 * is fetched and handed to Android, nothing to press until Android has asked. The
 * states are set here; fetching and installing are Android's and the site's.
 */
@RunWith(AndroidJUnit4::class)
class NewVersionTest : AppTest() {
    @After
    fun noOffer() {
        Updater.offer.value = null
        Updater.progress.value = Updater.Progress.Idle
    }

    @Test
    fun theOfferHasNothingToPressWhileAndroidIsAboutToAsk() {
        val wanted = Updater.Offer(99_999, "9.9.9", "smaltino-test.apk", "00")
        Updater.offer.value = wanted
        Updater.progress.value = Updater.Progress.Idle
        waitFor("the offer", hasTestTag("new-version"))
        waitFor("the way to take it", hasText("Install"))
        shotInEach("banner-new-version")

        Updater.progress.value = Updater.Progress.Asking(wanted, 21)
        waitFor("word that it is being installed", hasTestTag("new-version-asking"))
        shot("new-version-asking")
        assertTrue("nothing to press", app.onAllNodes(hasText("Install")).fetchSemanticsNodes().isEmpty())
        assertTrue("not put away either", app.onAllNodes(hasText("Later")).fetchSemanticsNodes().isEmpty())

        // Android said no: the offer stands again.
        Updater.progress.value = Updater.Progress.Idle
        waitFor("the way to take it again", hasText("Install"))

        // It could not be fetched: said, with the way to try again.
        Updater.progress.value = Updater.Progress.Failed(wanted.code, "The new version could not be fetched.")
        waitFor("word that it failed", hasText("The new version could not be fetched."))
        waitFor("the way to try again", hasText("Try again"))
        shotInEach("banner-new-version-failed")
        Updater.offer.value = wanted.copy(code = wanted.code + 1, name = "10.0")
        waitFor("the next update can be installed", hasText("Install"))
        waitFor("the next version is named", hasText("A new version of smaltino is ready (10.0)."))
    }

    @Test
    fun onlyTheCurrentInstallationCanDismissItsConfirmation() {
        val wanted = Updater.Offer(99_999, "9.9.9", "smaltino-test.apk", "00")
        val asking = Updater.Progress.Asking(wanted, 21)
        Updater.progress.value = asking
        val answer = Intent().putExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE_ABORTED)
        val receiver = Updater.Answer()
        receiver.onReceive(instrumentation.targetContext, answer.putExtra(PackageInstaller.EXTRA_SESSION_ID, 20))
        assertTrue("the older answer leaves this attempt alone", Updater.progress.value == asking)
        receiver.onReceive(instrumentation.targetContext, answer.putExtra(PackageInstaller.EXTRA_SESSION_ID, 21))
        assertTrue("Android dismissed this attempt", Updater.progress.value == Updater.Progress.Idle)
    }

    /** Serve a fixed-length payload, closing the socket early for a shortened reply. */
    private suspend fun withReplies(vararg replies: String, test: suspend (String) -> Unit) = coroutineScope {
        ServerSocket(0, 2, InetAddress.getByName("127.0.0.1")).use { server ->
            val url = "http://127.0.0.1:${server.localPort}/update.apk"
            server.soTimeout = 10_000
            val count = async(Dispatchers.IO) {
                var sent = 0
                while (true) {
                    val client = try {
                        server.accept()
                    } catch (e: SocketException) {
                        if (server.isClosed) break else throw e
                    }
                    client.use { socket ->
                        val headers = socket.getInputStream().bufferedReader()
                        while (!headers.readLine().isNullOrEmpty()) { /* consume the request headers */ }
                        // An unintended extra attempt gets a valid file and is counted below.
                        val body = replies.getOrElse(sent++) { "abcdef" }
                        val response = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\n$body"
                        socket.getOutputStream().write(response.toByteArray())
                    }
                }
                sent
            }
            try {
                test(url)
            } finally {
                server.close()
            }
            assertEquals("number of APK requests", replies.size, count.await())
        }
    }

    @Test
    fun interruptedUpdateStartsOverOnceAndStillChecksTheChecksum() = runBlocking {
        val file = File.createTempFile("update-test-", ".apk", instrumentation.targetContext.cacheDir)
        val sha = MessageDigest.getInstance("SHA-256").digest("abcdef".toByteArray()).joinToString("") { "%02x".format(it) }
        try {
            withReplies("ab", "abcdef") { url ->
                Updater.fetchUpdate(url, file, sha)
                assertTrue("only the complete second reply is kept", file.readText() == "abcdef")
            }
            withReplies("ab", "abc") { url ->
                assertTrue("a second interrupted transfer fails", runCatching { Updater.fetchUpdate(url, file, sha) }.exceptionOrNull() is IOException)
            }
            withReplies("abcxyz") { url ->
                assertTrue("a complete file with the wrong checksum fails", runCatching { Updater.fetchUpdate(url, file, sha) }.exceptionOrNull() is IOException)
            }
        } finally {
            file.delete()
        }
    }
}
