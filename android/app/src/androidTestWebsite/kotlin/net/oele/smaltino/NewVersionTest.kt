package net.oele.smaltino

import android.content.Intent
import android.content.pm.PackageInstaller
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import kotlin.random.Random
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
 * is fetched and handed to Android, "Installing…" with nothing to press until Android has
 * answered. A version fetched ahead is handed over at the first press; one fetched after it
 * waits for "Install now", which stands again when Android's question is put away. The site
 * is a small one here, on the device; Android's installer is stood in for
 * ([Updater.installForTests]), and so is its word on whether it still has an installation
 * ([Updater.thereForTests]).
 */
@RunWith(AndroidJUnit4::class)
class NewVersionTest : AppTest() {
    @After
    fun noOffer() {
        Updater.forget()
        Updater.site(BuildConfig.UPDATES)
    }

    private val handed = AtomicInteger()

    /** The files kept for installing. */
    private fun kept() = File(instrumentation.targetContext.noBackupFilesDir, "updates").listFiles().orEmpty().map { it.name }.sorted()

    private fun sha(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    /**
     * A site as `scripts/publish-android.sh` leaves one: `version.json`, and the file it names,
     * whose fetches are counted. [slow]: the file comes in pieces, over a second or two.
     */
    private inner class Site(@Volatile var code: Int, @Volatile var apk: ByteArray, private val slow: Boolean = false) : AutoCloseable {
        private val server = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
        val address = "http://127.0.0.1:${server.localPort}"
        val fetched = AtomicInteger()
        val offer get() = Updater.Offer(code, "9.9.$code", "smaltino-$code.apk", sha(apk))

        init {
            thread(isDaemon = true) {
                while (true) {
                    val client = try {
                        server.accept()
                    } catch (e: SocketException) {
                        break
                    }
                    thread(isDaemon = true) { client.use { runCatching { answer(it) } } }
                }
            }
        }

        private fun answer(socket: Socket) {
            val request = socket.getInputStream().bufferedReader()
            val path = request.readLine()?.split(" ")?.getOrNull(1) ?: return
            while (!request.readLine().isNullOrEmpty()) { /* the request's headers */ }
            val said = offer
            val body = when (path) {
                "/version.json" -> {
                    val json = "{\"code\": ${said.code}, \"name\": \"${said.name}\", \"file\": \"${said.file}\", \"sha256\": \"${said.sha256}\"}"
                    json.toByteArray()
                }
                "/${said.file}" -> apk.also { fetched.incrementAndGet() }
                else -> null
            }
            val out = socket.getOutputStream()
            if (body == null) {
                out.write("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                return
            }
            out.write("HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray())
            if (!slow || path == "/version.json") {
                out.write(body)
                return
            }
            for (at in body.indices step PIECE) {
                out.write(body, at, minOf(PIECE, body.size - at))
                out.flush()
                Thread.sleep(50)
            }
        }

        override fun close() = server.close()
    }

    private fun on(site: Site, unmetered: Boolean) {
        Updater.site(site.address)
        Updater.unmeteredForTests = unmetered
        Updater.installForTests = { handed.incrementAndGet() }
    }

    private fun press(label: String) {
        waitFor("\"$label\"", hasText(label) and hasClickAction())
        app.onNode(hasText(label) and hasClickAction()).performClick()
    }

    /** Android's answer about an installation, as its installer gives it. */
    private fun androidSays(status: Int, message: String? = null) {
        val asking = Updater.progress.value as Updater.Progress.Asking
        val answer = Intent()
            .putExtra(PackageInstaller.EXTRA_STATUS, status)
            .putExtra(PackageInstaller.EXTRA_SESSION_ID, asking.sessionId)
            .putExtra(PackageInstaller.EXTRA_STATUS_MESSAGE, message)
        instrumentation.runOnMainSync { Updater.Answer().onReceive(instrumentation.targetContext, answer) }
    }

    @Test
    fun aVersionFetchedAheadIsHandedToAndroidAtTheFirstPress() = runBlocking {
        Site(99_999, Random(1).nextBytes(1 shl 20)).use { site ->
            on(site, unmetered = true)
            assertTrue("the site was asked", Updater.look())
            // Nothing pressed, over a network that costs nothing: fetched all the same.
            waitUntil("the new version fetched ahead") { Updater.progress.value == Updater.Progress.Fetched(site.offer, asked = false) }
            assertEquals("fetched once, before any press", 1, site.fetched.get())
            assertEquals(listOf("99999-${site.offer.sha256}.apk"), kept())
            // Said as any offer is: nothing about the fetching.
            waitFor("the offer", hasTestTag("new-version") and hasText("A new version of smaltino is ready (9.9.99999)."))
            assertTrue("no Install now", app.onAllNodes(hasText("Install now")).fetchSemanticsNodes().isEmpty())

            press("Install")
            // Android asks at once: nothing more to fetch.
            app.waitUntil(2_000) { handed.get() == 1 }
            waitFor("word that Android asks", hasTestTag("new-version-asking"))
            assertEquals("nothing fetched after the press", 1, site.fetched.get())

            // A newer version: the one fetched goes, and the newer one is fetched ahead.
            site.apk = Random(2).nextBytes(1 shl 18)
            site.code = 100_000
            assertTrue("the site was asked again", Updater.look())
            waitUntil("the newer version fetched ahead") { Updater.progress.value == Updater.Progress.Fetched(site.offer, asked = false) }
            assertEquals("only the newer one is kept", listOf("100000-${site.offer.sha256}.apk"), kept())
            waitFor("the newer offer", hasText("A new version of smaltino is ready (9.9.100000)."))

            // Installed: the site has nothing newer than this version, and nothing is kept.
            site.code = BuildConfig.VERSION_CODE
            assertTrue("the site was asked once more", Updater.look())
            assertEquals("nothing kept once installed", emptyList<String>(), kept())
            assertEquals(Updater.Progress.Idle, Updater.progress.value)
            assertEquals("one press, one installation", 1, handed.get())
        }
    }

    @Test
    fun aVersionFetchedAfterThePressWaitsForInstallNow() = runBlocking {
        Site(99_999, Random(3).nextBytes(1 shl 20), slow = true).use { site ->
            on(site, unmetered = false)
            assertTrue("the site was asked", Updater.look())
            waitFor("the offer", hasTestTag("new-version") and hasText("A new version of smaltino is ready (9.9.99999)."))
            assertEquals("not fetched ahead over a network that costs", 0, site.fetched.get())
            assertEquals(Updater.Progress.Idle, Updater.progress.value)

            press("Install")
            waitFor("how far the fetching is", hasTestTag("new-version-fetching"))
            shot("new-version-fetching")
            assertTrue("nothing to press while it is fetched", app.onAllNodes(hasText("Install")).fetchSemanticsNodes().isEmpty())
            waitFor("word that it is fetched", hasTestTag("new-version-fetched") and hasText("The new version of smaltino has been fetched (9.9.99999)."))
            waitFor("the way to install it", hasText("Install now") and hasClickAction())
            // Android is not asked by itself, not even a while later: the user may be typing.
            Thread.sleep(2_000)
            assertEquals("no installation by itself", 0, handed.get())
            assertEquals(Updater.Progress.Fetched(site.offer, asked = true), Updater.progress.value)
            shotInEach("banner-new-version-fetched")

            press("Install now")
            app.waitUntil(2_000) { handed.get() == 1 }
            waitFor("word that Android asks", hasTestTag("new-version-asking"))
            assertEquals("fetched once", 1, site.fetched.get())
        }
    }

    @Test
    fun androidsQuestionPutAwayLeavesInstallNow() = runBlocking {
        Site(99_999, Random(4).nextBytes(1 shl 18)).use { site ->
            on(site, unmetered = true)
            assertTrue("the site was asked", Updater.look())
            waitUntil("the new version fetched ahead") { Updater.progress.value is Updater.Progress.Fetched }
            press("Install")
            app.waitUntil(2_000) { handed.get() == 1 }

            // Put away with a touch beside it: Android says the installation was aborted.
            androidSays(PackageInstaller.STATUS_FAILURE_ABORTED)
            waitFor("word that it is fetched", hasTestTag("new-version-fetched"))
            press("Install now")
            app.waitUntil(2_000) { handed.get() == 2 }

            // Gone without a word from Android: once the app is back in front, Android no
            // longer has it.
            Updater.thereForTests = { false }
            instrumentation.runOnMainSync {
                Updater.front(false)
                Updater.front(true)
            }
            press("Install now")
            app.waitUntil(2_000) { handed.get() == 3 }
            Updater.thereForTests = null

            // Android could not install it: said shortly, and the file is still there to try
            // again with.
            androidSays(PackageInstaller.STATUS_FAILURE, "INSTALL_FAILED_TEST")
            waitFor("word that it failed", hasText("Android could not install the update."))
            press("Install now")
            app.waitUntil(2_000) { handed.get() == 4 }
            assertEquals("fetched once for all of it", 1, site.fetched.get())
            assertEquals(listOf("99999-${site.offer.sha256}.apk"), kept())
        }
    }

    /**
     * Once pressed: "Installing…", with nothing to press or put away, until Android answers.
     * Not when the app comes back in front, which it does between the installer's windows and
     * while Android installs: a second press would begin a second installation. Put away, the
     * question's answer brings "Install now" back; so does Android no longer having it (put
     * away without a word), and so does a question never seen, given up after a while. A
     * failure is said shortly.
     */
    @Test
    fun onceInstallIsPressedNothingCanBePressedUntilAndroidAnswers() = runBlocking {
        Site(99_999, Random(5).nextBytes(1 shl 18)).use { site ->
            on(site, unmetered = true)
            val there = AtomicBoolean(true)
            Updater.thereForTests = { there.get() }
            fun nothingToPress() = listOf("Install", "Install now", "Try again", "Later").all {
                app.onAllNodes(hasText(it) and hasClickAction()).fetchSemanticsNodes().isEmpty()
            }
            fun asking() = Updater.progress.value as Updater.Progress.Asking
            assertTrue("the site was asked", Updater.look())
            waitUntil("the new version fetched ahead") { Updater.progress.value is Updater.Progress.Fetched }
            press("Install")
            app.waitUntil(2_000) { handed.get() == 1 }
            waitFor("word that it is being installed", hasTestTag("new-version-asking") and hasText("Installing…"))
            shotInEach("banner-new-version-installing")
            assertTrue("nothing to press", nothingToPress())

            // Android's question over the app; the app in front for a moment between two of
            // the installer's windows, and then for longer, as while Android installs it.
            instrumentation.runOnMainSync {
                Updater.front(false)
                Updater.front(true)
                Updater.front(false)
            }
            Thread.sleep(500)
            instrumentation.runOnMainSync { Updater.front(true) }
            Thread.sleep(5_000)
            assertEquals("still waiting for Android", asking().sessionId, (Updater.progress.value as? Updater.Progress.Asking)?.sessionId)
            assertTrue("still nothing to press", nothingToPress())
            // Taken once more all the same: no second installation.
            Updater.take(instrumentation.targetContext, site.offer)
            Thread.sleep(500)
            assertEquals("one press, one installation", 1, handed.get())

            // Put away: Android says so, and "Install now" stands again.
            androidSays(PackageInstaller.STATUS_FAILURE_ABORTED)
            waitFor("the way to install it", hasText("Install now") and hasClickAction())

            // Put away without a word: Android no longer has it, which the app sees in front.
            press("Install now")
            app.waitUntil(2_000) { handed.get() == 2 }
            waitFor("word that it is being installed", hasText("Installing…"))
            there.set(false)
            waitFor("the way to install it again", hasText("Install now") and hasClickAction())
            assertTrue("nothing given up: Android had let it go", Updater.abandonedForTests.isEmpty())

            // Never answered, the question left behind somewhere: given up after a while in
            // front, so that Android cannot install it after another has begun.
            there.set(true)
            Updater.askingAtMost = 4_000
            press("Install now")
            app.waitUntil(2_000) { handed.get() == 3 }
            val left = asking().sessionId
            waitFor("the way to install it once more", hasText("Install now") and hasClickAction())
            assertEquals("the one left behind given up", listOf(left), Updater.abandonedForTests.toList())

            // No room for it: said shortly, with the way to try again.
            press("Install now")
            app.waitUntil(2_000) { handed.get() == 4 }
            androidSays(PackageInstaller.STATUS_FAILURE_STORAGE, "INSTALL_FAILED_INSUFFICIENT_STORAGE")
            waitFor("word why", hasText("There is not enough room on this device for the new version."))
            waitFor("the way to try again", hasText("Install now") and hasClickAction())
            assertEquals("fetched once for all of it", 1, site.fetched.get())
        }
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

    private companion object {
        const val PIECE = 32 * 1024
    }
}
