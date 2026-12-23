package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.net.URL
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.random.Random
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Where the app looks for a newer version of itself, how often, and what it makes of the
 * answers (Updater.kt, UpdateSources.kt): GitHub's releases first and the project's own site
 * where those have no answer. Both are small ones here, on the device (PublishedHere.kt);
 * GitHub itself is never asked. What is offered then, and how it is installed, is
 * NewVersionTest's.
 */
@RunWith(AndroidJUnit4::class)
class UpdaterTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val gitHub = GitHubHere()
    private val apk = Random(1).nextBytes(1 shl 18)
    private val started = 1_798_000_000_000L

    @Before
    fun anInstalledVersion() {
        Updater.forget()
        Updater.installedForTests = 2_000
        Updater.unmeteredForTests = false
        Updater.clockForTests = started
        Updater.seen(false)
        Updater.places(gitHub.source())
    }

    @After
    fun noOffer() {
        Updater.forget()
        Updater.places()
        gitHub.close()
    }

    private fun kept() = File(context.noBackupFilesDir, "updates").listFiles().orEmpty().map { it.name }.sorted()

    private suspend fun settled(): Updater.Progress = withTimeout(20_000) {
        Updater.progress.first { it !is Updater.Progress.Fetching && it != Updater.Progress.Idle }
    }

    private fun later(minutes: Int) {
        Updater.clockForTests = Updater.clock() + minutes * 60_000L
    }

    /** The app started again: only what it keeps on the device is left of what it knew. */
    private fun startedAgain(vararg places: UpdateSource) {
        Updater.offer.value = null
        Updater.progress.value = Updater.Progress.Idle
        Updater.changes.value = emptyList()
        Updater.places(*places)
        Updater.remember()
    }

    /**
     * A new release: found by where GitHub says the latest is, read, and offered once its APK is
     * seen to be there, with what changed. Fetched ahead from the host GitHub keeps its files on.
     * Asked again, where the latest is says it is the same: nothing more is asked.
     */
    @Test
    fun aReleaseOnGitHubIsOfferedAndFetchedFromTheHostItsFilesAreOn() = runBlocking {
        val changes = """[{"build": 2001, "date": "2026-12-23", "en": "One."}]"""
        val offer = gitHub.release(2_001, apk, changes)
        Updater.unmeteredForTests = true
        assertTrue("GitHub was asked", Updater.look())
        assertEquals(offer, Updater.offer.value)
        assertEquals(listOf(2_001), Updater.changes.value.map { it.build })
        assertEquals(Updater.Progress.Fetched(offer, asked = false), settled())
        assertEquals(listOf("2001-${offer.sha256}.apk"), kept())
        assertEquals(
            listOf(
                "GET /latest/download/version.json",
                "GET /download/android-2001/version.json",
                "HEAD /download/android-2001/smaltino.apk",
                "GET /download/android-2001/smaltino.apk",
                "GET files:/kept/android-2001/version.json",
                "GET files:/kept/android-2001/smaltino.apk",
            ),
            gitHub.asked,
        )
        // All that GitHub is told, besides the address: the app's name for itself, as it is said
        // to every server. Its cookies are not kept.
        for (question in gitHub.site.asked + gitHub.files.asked) {
            assertEquals(Platform.userAgent, question.headers["user-agent"])
            assertEquals(question.path, emptySet<String>(), question.headers.keys - setOf("user-agent", "host", "connection", "accept-encoding"))
        }

        assertTrue("GitHub was asked again", Updater.look())
        assertEquals("one question more", 7, gitHub.asked.size)
        assertEquals("GET /latest/download/version.json", gitHub.site.asked.last().let { "${it.method} ${it.path.removePrefix("/Oele/smaltino/releases")}" })
        assertEquals("the offer as it was", offer, Updater.offer.value)
        assertEquals("what changed as it was", 1, Updater.changes.value.size)
        assertEquals("the file as it was", Updater.Progress.Fetched(offer, asked = false), Updater.progress.value)
    }

    /** The version installed, or an older one: never offered, and one question is enough to know. */
    @Test
    fun aVersionThatIsNotNewerIsNeverOffered() = runBlocking {
        for (code in listOf(2_000, 1_999)) {
            gitHub.release(code, apk)
            val before = gitHub.asked.size
            assertTrue("GitHub was asked", Updater.look())
            assertNull("$code offered to 2000", Updater.offer.value)
            assertEquals("one question", before + 1, gitHub.asked.size)
        }
        // Said by an older version.json under a newer tag, too.
        gitHub.release(1_999, apk)
        gitHub.releases["android-2001"] = gitHub.releases.getValue("android-1999")
        gitHub.latest = "android-2001"
        assertFalse("no version to be had", Updater.look())
        assertNull(Updater.offer.value)
    }

    /**
     * A release that is not whole, or is not one of Android's, is not offered: without its APK,
     * without its version.json, with a version.json that is none, or that says another version
     * than the tag. Made whole, it is.
     */
    @Test
    fun aReleaseThatIsNotWholeIsNotOffered() = runBlocking {
        val offer = Updater.Offer(2_001, "9.9.2001", sha(apk))
        val halves: Map<String, MutableMap<String, ByteArray>.() -> Unit> = mapOf(
            "no APK" to { remove("smaltino.apk") },
            "no version.json" to { remove("version.json") },
            "a page" to { put("version.json", "<html>Sign in</html>".toByteArray()) },
            "half a version.json" to { put("version.json", getValue("version.json").copyOf(40)) },
            "no sum" to { put("version.json", versionJson(offer.copy(sha256 = "00ff"), "smaltino.apk")) },
            "a file elsewhere" to { put("version.json", versionJson(offer, "//example.org/x.apk")) },
            "another version" to { put("version.json", versionJson(offer.copy(code = 2_002), "smaltino.apk")) },
        )
        for ((what, half) in halves) {
            gitHub.release(2_001, apk, files = half)
            assertFalse("$what: no version to be had", Updater.look())
            assertNull(what, Updater.offer.value)
        }
        gitHub.release(2_001, apk)
        gitHub.releases["web-3"] = GitHubHere.Release(mutableMapOf())
        gitHub.latest = "web-3"
        assertFalse("not one of Android's", Updater.look())
        assertNull(Updater.offer.value)

        gitHub.latest = "android-2001"
        assertTrue(Updater.look())
        assertEquals(offer, Updater.offer.value)
    }

    /**
     * Where GitHub has no answer (no release yet, an error, half a release, not to be reached),
     * the project's own site is asked, and what that has is offered and fetched there. Where GitHub
     * has one, the site is not asked.
     */
    @Test
    fun theSiteIsAskedOnlyWhereGitHubHasNoAnswer() = runBlocking {
        SiteHere(2_001, apk).use { site ->
            Updater.places(gitHub.source(), OwnSite(site.address))
            gitHub.release(2_000, apk)
            assertTrue(Updater.look())
            assertNull("GitHub says there is nothing newer", Updater.offer.value)
            assertEquals("the site was asked", 0, site.asked.size)

            val silences: Map<String, () -> Unit> = mapOf(
                "no release" to { gitHub.latest = null },
                "an error" to { gitHub.instead = Answered(502) },
                "no APK" to {
                    gitHub.instead = null
                    gitHub.release(2_002, apk) { remove("smaltino.apk") }
                },
                "gone" to { gitHub.close() },
            )
            for ((what, silence) in silences) {
                silence()
                Updater.offer.value = null
                val before = site.asked.size
                assertTrue("$what: the site was asked", Updater.look())
                assertEquals(what, site.offer, Updater.offer.value)
                assertEquals("$what: one question", before + 1, site.asked.size)
            }
            Updater.take(context, site.offer)
            assertEquals(Updater.Progress.Fetched(site.offer, asked = true), settled())
            assertEquals("fetched once", 1, site.fetched.get())
        }
    }

    /**
     * Asked to wait ("too many requests", with a time in seconds or a date), GitHub is left alone
     * until then, also after the app has started anew; the site is asked meanwhile.
     */
    @Test
    fun gitHubIsLeftAloneForAsLongAsItAsks() = runBlocking {
        SiteHere(2_001, apk).use { site ->
            gitHub.release(2_001, apk)
            val format = SimpleDateFormat("EEE, dd MMM yyyy HH:mm:ss 'GMT'", Locale.US).apply { timeZone = TimeZone.getTimeZone("GMT") }
            for ((status, wait) in listOf<Pair<Int, () -> String>>(429 to { "7200" }, 403 to { format.format(Date(Updater.clock() + 7_200_000)) })) {
                Updater.places(gitHub.source(), OwnSite(site.address))
                gitHub.instead = Answered(status, headers = mapOf("Retry-After" to wait()))
                val before = gitHub.asked.size
                assertTrue("the site was asked", Updater.look())
                assertEquals("asked once", before + 1, gitHub.asked.size)
                later(119)
                startedAgain(gitHub.source(), OwnSite(site.address))
                gitHub.instead = null
                assertTrue("the site was asked again", Updater.look())
                assertEquals("$status: asked within the two hours", before + 1, gitHub.asked.size)
                later(2)
                val ofTheSite = site.asked.size
                assertTrue("GitHub was asked again", Updater.look())
                assertTrue("$status: not asked after them", gitHub.asked.size > before + 1)
                assertEquals("the site was asked", ofTheSite, site.asked.size)
            }
            // Refused without a time to wait, it is asked again when it is time to.
            gitHub.instead = Answered(403)
            assertTrue(Updater.look())
            gitHub.instead = null
            val ofTheSite = site.asked.size
            assertTrue(Updater.look())
            assertEquals(ofTheSite, site.asked.size)
        }
    }

    /** GitHub sends the app on to its own hosts, over TLS: anywhere else it does not go. */
    @Test
    fun theAppIsSentOnOnlyToHostsOfGitHubs() = runBlocking {
        WebHere { Answered(200, versionJson(Updater.Offer(2_001, "9.9.2001", sha(apk)), "smaltino.apk")) }.use { other ->
            gitHub.release(2_001, apk)
            gitHub.elsewhere = other.address
            assertFalse(Updater.look())
            assertNull(Updater.offer.value)
            assertEquals("the other host was asked", 0, other.asked.size)
        }
        for (address in listOf(
            "https://github.com/Oele/smaltino/releases/latest/download/version.json",
            "https://release-assets.githubusercontent.com/x?sig=y",
            "https://objects.githubusercontent.com:443/x",
        )) {
            assertTrue(address, GitHubReleases.atGitHub(URL(address)))
        }
        for (address in listOf(
            "http://github.com/Oele/smaltino/releases/latest/download/version.json",
            "http://release-assets.githubusercontent.com/x",
            "https://github.com:8443/x",
            "https://github.com.example.org/x",
            "https://notgithub.com/x",
            "https://githubusercontent.com.example.org/x",
            "https://examplegithubusercontent.com/x",
            "https://github.com@example.org/x",
            "https://user@github.com/x",
        )) {
            assertFalse(address, GitHubReleases.atGitHub(URL(address)))
        }
    }

    /**
     * An APK that is not what version.json says, or half of one, is not kept: the site's is
     * fetched instead, the same file by its sum. Where there is no other, that is said.
     */
    @Test
    fun aFileOtherThanItsSumSaysIsFetchedFromTheSiteOrRefused() = runBlocking {
        SiteHere(2_001, apk).use { site ->
            val offer = gitHub.release(2_001, apk)
            for (spoilt in listOf<GitHubHere.() -> Unit>(
                { releases.getValue("android-2001").files["smaltino.apk"] = apk.copyOf().also { it[0]++ } },
                { cut = true },
            )) {
                Updater.forget()
                Updater.installedForTests = 2_000
                Updater.unmeteredForTests = false
                gitHub.release(2_001, apk)
                gitHub.spoilt()
                Updater.places(gitHub.source(), OwnSite(site.address))
                assertTrue(Updater.look())
                val before = site.fetched.get()
                Updater.take(context, offer)
                assertEquals(Updater.Progress.Fetched(offer, asked = true), settled())
                assertEquals("fetched from the site", before + 1, site.fetched.get())
                assertEquals(listOf("2001-${offer.sha256}.apk"), kept())
                assertEquals(offer.sha256, sha(File(context.noBackupFilesDir, "updates/2001-${offer.sha256}.apk").readBytes()))
            }
        }
        Updater.forget()
        Updater.installedForTests = 2_000
        Updater.unmeteredForTests = false
        gitHub.cut = false
        val offer = gitHub.release(2_001, apk) { put("smaltino.apk", Random(2).nextBytes(1 shl 18)) }
        Updater.places(gitHub.source())
        assertTrue(Updater.look())
        Updater.take(context, offer)
        assertEquals(Updater.Progress.Failed(2_001, t("The update could not be verified.")), settled())
        assertEquals(emptyList<String>(), kept())
    }

    /**
     * How often: once, and then no more for half an hour, however often the app comes on screen
     * or is started; every six hours off it. Not reached at all, again after ten minutes.
     */
    @Test
    fun gitHubIsAskedSeldom() = runBlocking {
        gitHub.release(2_000, apk)
        suspend fun asked(): Int {
            val before = gitHub.asked.size
            Updater.turn()
            return gitHub.asked.size - before
        }
        assertEquals("at the first start", 1, asked())
        Updater.seen(true)
        repeat(3) {
            assertEquals("just asked", 0, asked())
            startedAgain(gitHub.source())
        }
        later(29)
        assertEquals("on screen after 29 minutes", 0, asked())
        later(1)
        assertEquals("on screen after half an hour", 1, asked())
        Updater.seen(false)
        later(5 * 60 + 59)
        assertEquals("off screen after almost six hours", 0, asked())
        later(1)
        assertEquals("off screen after six hours", 1, asked())
        // The device's clock put back by a day: that does not keep it from asking.
        later(-24 * 60)
        assertEquals("after the clock was put back", 1, asked())

        // An error is an answer: not asked again and again for it.
        gitHub.instead = Answered(500)
        later(6 * 60)
        assertEquals(1, asked())
        later(11)
        assertEquals("after an error", 0, asked())

        assertTrue("not reached: after ten minutes", Updater.due(now = started + 600_000, asked = started, reached = false, onScreen = false))
        assertFalse("not reached: before", Updater.due(now = started + 599_999, asked = started, reached = false, onScreen = true))
    }

    /**
     * An offer stands again as the app starts, with nothing asked, and is fetched ahead once
     * the network costs nothing; and it is gone once that version is the one installed.
     */
    @Test
    fun anOfferStandsAgainAfterAStartWithNothingAsked() = runBlocking {
        val offer = gitHub.release(2_001, apk, """[{"build": 2001, "date": "2026-12-23", "en": "One."}]""")
        Updater.turn()
        assertEquals(offer, Updater.offer.value)
        val before = gitHub.asked.size
        startedAgain(gitHub.source())
        assertEquals("the offer", offer, Updater.offer.value)
        assertEquals("what changed", 1, Updater.changes.value.size)
        Updater.turn()
        assertEquals("nothing asked", before, gitHub.asked.size)

        Updater.unmeteredForTests = true
        later(5)
        Updater.turn()
        assertEquals(Updater.Progress.Fetched(offer, asked = false), settled())
        assertEquals("its file, over two hosts", before + 2, gitHub.asked.size)

        Updater.installedForTests = 2_001
        startedAgain(gitHub.source())
        assertNull("offered though installed", Updater.offer.value)
        assertEquals(emptyList<WhatsNew.Change>(), Updater.changes.value)
    }

    /**
     * From a version that knew the site alone to one that asks GitHub: the first gets the second
     * from the site; that one finds itself on GitHub and offers nothing; and the version after
     * it, published in both places, comes from GitHub, and is the same offer where the site has to
     * be asked, with nothing fetched twice.
     */
    @Test
    fun aVersionThatKnewTheSiteAloneMovesToGitHub() = runBlocking {
        SiteHere(2_001, apk).use { site ->
            Updater.unmeteredForTests = true
            Updater.places(OwnSite(site.address))
            assertTrue(Updater.look())
            assertEquals(Updater.Progress.Fetched(site.offer, asked = false), settled())
            assertEquals("GitHub was asked", 0, gitHub.asked.size)

            Updater.installedForTests = 2_001
            startedAgain(gitHub.source(), OwnSite(site.address))
            gitHub.release(2_001, apk)
            val ofTheSite = site.asked.size
            assertTrue(Updater.look())
            assertNull(Updater.offer.value)
            assertEquals("the older one's file is gone", emptyList<String>(), kept())

            val next = Random(3).nextBytes(1 shl 18)
            site.apk = next
            site.code = 2_002
            val offer = gitHub.release(2_002, next)
            assertTrue(Updater.look())
            assertEquals(offer, Updater.offer.value)
            assertEquals(Updater.Progress.Fetched(offer, asked = false), settled())
            assertEquals("the site was asked", ofTheSite, site.asked.size)

            gitHub.instead = Answered(503)
            assertTrue("the site was asked", Updater.look())
            assertEquals("the same offer", offer, Updater.offer.value)
            assertEquals("its file as it was", Updater.Progress.Fetched(offer, asked = false), Updater.progress.value)
            assertEquals("nothing fetched twice", 1, site.fetched.get())
        }
    }
}
