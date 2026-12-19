package net.oele.smaltino

import android.content.Intent
import android.content.pm.PackageInstaller
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.android.apps.common.testing.accessibility.framework.uielement.ViewHierarchyElement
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
import kotlin.math.abs
import kotlin.math.roundToInt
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
    // (Found in any language: What's new's tests run in Dutch too, `-e smaltinoLanguage nl`.)
    override val signedOutBy = hasTestTag("server")

    /** Where the card of a new version ends on the screen, in pixels, once a test has looked. */
    @Volatile private var cardFoot: Int? = null

    /**
     * The card floats over whatever screen is open (here the sign-in form), on purpose, and is
     * put away with "Later": at twice the size of text in Dutch it reaches over the server's
     * field, which the accessibility checks then take for a touch target only as high as what
     * shows of it under the card. What shows from the card's foot down is passed over.
     */
    override fun passedOverHere(check: String, item: ViewHierarchyElement): Boolean {
        val foot = cardFoot ?: return false
        val bounds = item.boundsInScreen ?: return false
        return check == "TouchTargetSizeCheck" && abs(bounds.top - foot) <= 1
    }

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
     * A site as `scripts/publish-android.sh` leaves one: `version.json`, with what changed
     * ([changes], a JSON list as scripts/changes.py writes it) where given, and the file it
     * names, whose fetches are counted. [slow]: the file comes in pieces, over a second or two.
     * [tagged]: version.json comes with an ETag, as the project's site sends it, and asked for
     * with the same one again, the site answers that it is unchanged (304), which is counted.
     */
    private inner class Site(
        @Volatile var code: Int,
        @Volatile var apk: ByteArray,
        private val slow: Boolean = false,
        private val tagged: Boolean = false,
    ) : AutoCloseable {
        private val server = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
        val address = "http://127.0.0.1:${server.localPort}"
        val fetched = AtomicInteger()
        val unchanged = AtomicInteger()

        @Volatile var changes: String? = null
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
            val headers = generateSequence { request.readLine()?.takeIf { it.isNotEmpty() } }.toList()
            val said = offer
            val body = when (path) {
                "/version.json" -> {
                    val more = changes?.let { ", \"changes\": $it" }.orEmpty()
                    val json = "{\"code\": ${said.code}, \"name\": \"${said.name}\", \"file\": \"${said.file}\", \"sha256\": \"${said.sha256}\"$more}"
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
            var tag = ""
            if (tagged && path == "/version.json") {
                val etag = "\"${sha(body).take(16)}\""
                val asked = headers.firstOrNull { it.startsWith("If-None-Match:", ignoreCase = true) }?.substringAfter(':')?.trim()
                if (asked == etag) {
                    unchanged.incrementAndGet()
                    out.write("HTTP/1.1 304 Not Modified\r\nETag: $etag\r\nConnection: close\r\n\r\n".toByteArray())
                    return
                }
                tag = "ETag: $etag\r\n"
            }
            out.write("HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\n${tag}Connection: close\r\n\r\n".toByteArray())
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
            waitFor("the offer", hasTestTag("new-version") and hasText(t("Smaltino {name} is available.", "name" to "99999 (9.9.99999)")))
            assertTrue("no Install now", app.onAllNodes(hasText(t("Install now"))).fetchSemanticsNodes().isEmpty())

            press(t("Install"))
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
            waitFor("the newer offer", hasText(t("Smaltino {name} is available.", "name" to "100000 (9.9.100000)")))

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
            waitFor("the offer", hasTestTag("new-version") and hasText(t("Smaltino {name} is available.", "name" to "99999 (9.9.99999)")))
            assertEquals("not fetched ahead over a network that costs", 0, site.fetched.get())
            assertEquals(Updater.Progress.Idle, Updater.progress.value)

            press(t("Install"))
            waitFor("how far the fetching is", hasTestTag("new-version-fetching"))
            shot("new-version-fetching")
            assertTrue("nothing to press while it is fetched", app.onAllNodes(hasText(t("Install"))).fetchSemanticsNodes().isEmpty())
            waitFor("word that it is fetched", hasTestTag("new-version-fetched") and hasText(t("Smaltino {name} has been downloaded.", "name" to "99999 (9.9.99999)")))
            waitFor("the way to install it", hasText(t("Install now")) and hasClickAction())
            // Android is not asked by itself, not even a while later: the user may be typing.
            Thread.sleep(2_000)
            assertEquals("no installation by itself", 0, handed.get())
            assertEquals(Updater.Progress.Fetched(site.offer, asked = true), Updater.progress.value)
            shotInEach("banner-new-version-fetched")

            press(t("Install now"))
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
            press(t("Install"))
            app.waitUntil(2_000) { handed.get() == 1 }

            // Put away with a touch beside it: Android says the installation was aborted.
            androidSays(PackageInstaller.STATUS_FAILURE_ABORTED)
            waitFor("word that it is fetched", hasTestTag("new-version-fetched"))
            press(t("Install now"))
            app.waitUntil(2_000) { handed.get() == 2 }

            // Gone without a word from Android: once the app is back in front, Android no
            // longer has it.
            Updater.thereForTests = { false }
            instrumentation.runOnMainSync {
                Updater.front(false)
                Updater.front(true)
            }
            press(t("Install now"))
            app.waitUntil(2_000) { handed.get() == 3 }
            Updater.thereForTests = null

            // Android could not install it: said shortly, and the file is still there to try
            // again with.
            androidSays(PackageInstaller.STATUS_FAILURE, "INSTALL_FAILED_TEST")
            waitFor("word that it failed", hasText(t("Android could not install the update.")))
            press(t("Install now"))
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
                app.onAllNodes(hasText(t(it)) and hasClickAction()).fetchSemanticsNodes().isEmpty()
            }
            fun asking() = Updater.progress.value as Updater.Progress.Asking
            assertTrue("the site was asked", Updater.look())
            waitUntil("the new version fetched ahead") { Updater.progress.value is Updater.Progress.Fetched }
            press(t("Install"))
            app.waitUntil(2_000) { handed.get() == 1 }
            waitFor("word that it is being installed", hasTestTag("new-version-asking") and hasText(t("Installing…")))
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
            waitFor("the way to install it", hasText(t("Install now")) and hasClickAction())

            // Put away without a word: Android no longer has it, which the app sees in front.
            press(t("Install now"))
            app.waitUntil(2_000) { handed.get() == 2 }
            waitFor("word that it is being installed", hasText(t("Installing…")))
            there.set(false)
            waitFor("the way to install it again", hasText(t("Install now")) and hasClickAction())
            assertTrue("nothing given up: Android had let it go", Updater.abandonedForTests.isEmpty())

            // Never answered, the question left behind somewhere: given up after a while in
            // front, so that Android cannot install it after another has begun.
            there.set(true)
            Updater.askingAtMost = 4_000
            press(t("Install now"))
            app.waitUntil(2_000) { handed.get() == 3 }
            val left = asking().sessionId
            waitFor("the way to install it once more", hasText(t("Install now")) and hasClickAction())
            assertEquals("the one left behind given up", listOf(left), Updater.abandonedForTests.toList())

            // No room for it: said shortly, with the way to try again.
            press(t("Install now"))
            app.waitUntil(2_000) { handed.get() == 4 }
            androidSays(PackageInstaller.STATUS_FAILURE_STORAGE, "INSTALL_FAILED_INSUFFICIENT_STORAGE")
            waitFor("word why", hasText(t("There is not enough room on this device for the new version.")))
            waitFor("the way to try again", hasText(t("Install now")) and hasClickAction())
            assertEquals("fetched once for all of it", 1, site.fetched.get())
        }
    }

    /** A change's words in the language the app speaks (English, or `-e smaltinoLanguage nl`/`es`). */
    private fun words(en: String, nl: String, es: String) = when (Language.current) {
        "nl" -> nl
        "es" -> es
        else -> en
    }

    /** A version's heading in the sheet, as the app's language writes it. */
    private fun heading(build: Int, day: String) = t("Version {number}, {date}", "number" to build, "date" to WhatsNew.dayInFull(day))

    /** What the semantics of the sheet's list say, in order: each node's words. */
    private fun readOut(): List<String> =
        app.onAllNodes(hasAnyAncestor(hasTestTag("whats-new")) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text))
            .fetchSemanticsNodes()
            .map { node -> node.config[SemanticsProperties.Text].joinToString(" ") { it.text } }

    /**
     * That no words under [within] are cut short, broken in a word, or reach past its sides: each
     * line but the last ends after a space or a dash, where they wrap at all.
     */
    private fun wholeWithin(what: String, within: SemanticsMatcher) {
        val outside = app.onAllNodes(within, useUnmergedTree = true).fetchSemanticsNodes().first().boundsInRoot
        val laid = app.onAllNodes(hasAnyAncestor(within) and SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult), useUnmergedTree = true)
            .fetchSemanticsNodes()
        assertTrue("$what: words to look at", laid.isNotEmpty())
        for (node in laid) {
            val layouts = mutableListOf<TextLayoutResult>()
            node.config[SemanticsActions.GetTextLayoutResult].action?.invoke(layouts)
            val layout = layouts.firstOrNull() ?: continue
            val text = layout.layoutInput.text.text
            // (Not hasVisualOverflow: words narrower than the room they were laid out in count
            // as overflowing there.)
            val cut = layout.multiParagraph.didExceedMaxLines || layout.size.height < layout.multiParagraph.height - 1 ||
                (0 until layout.lineCount).any { layout.isLineEllipsized(it) || layout.getLineRight(it) > layout.size.width + 1 }
            assertTrue("$what: “$text” cut short (${layout.size}, ${layout.lineCount} lines)", !cut)
            assertTrue(
                "$what: “$text” broken within a word",
                (0 until layout.lineCount - 1).all { text[layout.getLineEnd(it) - 1].let { c -> c == ' ' || c == '-' } },
            )
            val bounds = node.boundsInRoot
            assertTrue("$what: “$text” at $bounds, past $outside", bounds.left >= outside.left - 1 && bounds.right <= outside.right + 1)
        }
    }

    /**
     * "What's new": on the offer of a version some versions newer than the one installed, what
     * the site says changed in all of them, the ones skipped too, in a sheet: a heading for each
     * version, newest first, its number and day; a line for each change, in the app's language;
     * nothing of the version installed or before. A screen reader reads it in that order. At its
     * foot the banner's own Install, which works as it does there: the sheet goes, the version
     * is fetched, and "Install now" hands it to Android. Asked again, the site answers that
     * version.json is unchanged and sends nothing, and the offer stays as it was.
     */
    @Test
    fun whatsNewListsWhatChangedInTheVersionsSinceTheInstalledOne() = runBlocking {
        Site(1966, Random(6).nextBytes(1 shl 18), tagged = true).use { site ->
            site.changes = CHANGES
            on(site, unmetered = false)
            Updater.installedForTests = 1950
            assertTrue("the site was asked", Updater.look())
            val whatsNew = t("What's new")
            waitFor("the offer", hasTestTag("new-version") and hasText(t("Smaltino {name} is available.", "name" to "1966 (9.9.1966)")))
            waitFor("the way to what is new", hasText(whatsNew) and hasClickAction() and hasTestTag("new-version-whats-new"))
            shotInEach("banner-new-version-whats-new")

            // Asked again: unchanged, and nothing sent.
            assertTrue("the site was asked again", Updater.look())
            assertEquals("unchanged, said once", 1, site.unchanged.get())
            assertEquals("the offer as it was", site.offer, Updater.offer.value)
            assertEquals("what changed as it was", 6, Updater.changes.value.size)

            press(whatsNew)
            waitFor("what is new", hasTestTag("whats-new"))
            inASheet("what is new", hasTestTag("whats-new"))
            expandSheet()
            assertEquals(
                "the versions after the one installed, newest first, each with what changed in it",
                listOf(
                    heading(1966, "2026-12-19"),
                    words(FORGOTTEN, "Een kamer die je meteen na het verlaten vergeet, komt niet meer terug bij de kamers die je verlaten hebt.", "Una sala que olvidas justo después de dejarla ya no vuelve a aparecer entre las salas que dejaste."),
                    words(INVITED, "Een bericht dat je meteen na een uitnodiging stuurt, is nu ook voor de genodigde versleuteld.", "Un mensaje enviado justo después de invitar a alguien ahora también se cifra para esa persona."),
                    heading(1960, "2026-12-18"),
                    words(TABS, "Tabbladen waarvan de namen niet passen, schuiven opzij in plaats van een naam af te kappen.", "Las pestañas cuyos nombres no caben se desplazan de lado en vez de cortar un nombre."),
                    heading(1955, "2026-12-17"),
                    words(LOADING, "Vensters zoals Bron bekijken blijven niet meer op “Laden” staan.", "Ventanas como Ver código fuente ya no se quedan en “Cargando”."),
                    t("Install"),
                ),
                readOut(),
            )
            assertEquals(
                "a heading for each version",
                listOf(heading(1966, "2026-12-19"), heading(1960, "2026-12-18"), heading(1955, "2026-12-17")),
                app.onAllNodes(isHeading() and hasAnyAncestor(hasTestTag("whats-new"))).fetchSemanticsNodes()
                    .map { node -> node.config[SemanticsProperties.Text].joinToString(" ") { it.text } },
            )
            assertTrue("nothing of the version installed", app.onAllNodes(hasText(EXPORT, substring = true)).fetchSemanticsNodes().isEmpty())
            shotInEach("whats-new")
            wholeWithin("what is new", hasTestTag("whats-new"))

            // Its Install is the banner's: fetched now, then "Install now", which hands it to Android.
            app.onNodeWithTag("whats-new-take").performClick()
            waitUntil("the sheet gone") { app.onAllNodes(hasTestTag("whats-new")).fetchSemanticsNodes().isEmpty() }
            waitFor("word that it is fetched", hasTestTag("new-version-fetched"))
            press(t("Install now"))
            app.waitUntil(2_000) { handed.get() == 1 }
            waitFor("word that Android asks", hasTestTag("new-version-asking"))
            assertEquals("fetched once", 1, site.fetched.get())
        }
    }

    /**
     * No "What's new" where the site says nothing of the versions between: a version.json from
     * before, with no changes at all, or with changes of the installed version and before only.
     */
    @Test
    fun noWhatsNewWhereNothingIsSaidOfTheVersionsBetween() = runBlocking {
        Site(1970, Random(7).nextBytes(1 shl 16), tagged = true).use { site ->
            on(site, unmetered = false)
            Updater.installedForTests = 1966
            site.changes = CHANGES
            assertTrue("the site was asked", Updater.look())
            val offered = hasTestTag("new-version") and hasText(t("Smaltino {name} is available.", "name" to "1970 (9.9.1970)"))
            waitFor("the offer", offered)
            waitFor("the way to take it", hasText(t("Install")) and hasClickAction())
            assertTrue("nothing said of 1967 to 1970", app.onAllNodes(hasText(t("What's new"))).fetchSemanticsNodes().isEmpty())

            site.changes = null
            Updater.installedForTests = 1950
            assertTrue("the site was asked again", Updater.look())
            assertEquals("a version.json from before: changed, and sent again", 0, site.unchanged.get())
            assertEquals(emptyList<WhatsNew.Change>(), Updater.changes.value)
            waitFor("the offer", offered)
            assertTrue("no changes said at all", app.onAllNodes(hasText(t("What's new"))).fetchSemanticsNodes().isEmpty())
        }
    }

    /**
     * At twice the size of text the banner's three actions and the sheet's words stay whole:
     * none cut short, none broken within a word, none past the banner's or the sheet's sides.
     */
    @Test
    fun whatsNewKeepsItsWordsWholeAtLargeText() = runBlocking {
        try {
            fontScale(2f)
            startAgain()
            Site(1966, Random(8).nextBytes(1 shl 16), tagged = true).use { site ->
                site.changes = CHANGES
                on(site, unmetered = false)
                Updater.installedForTests = 1950
                assertTrue("the site was asked", Updater.look())
                waitFor("the way to what is new", hasTestTag("new-version-whats-new"))
                app.waitForIdle()
                Thread.sleep(1_000)
                val card = app.onNodeWithTag("new-version").fetchSemanticsNode()
                cardFoot = (card.positionOnScreen.y + card.size.height).roundToInt()
                shot("large-banner-new-version-whats-new")
                wholeWithin("the banner at twice the size", hasTestTag("new-version"))
                press(t("What's new"))
                waitFor("what is new", hasTestTag("whats-new"))
                expandSheet()
                shot("large-whats-new")
                wholeWithin("what is new at twice the size", hasTestTag("whats-new"))
                app.onNodeWithTag("whats-new").performScrollToNode(hasTestTag("whats-new-take"))
                app.waitForIdle()
                wholeWithin("the foot of what is new at twice the size", hasTestTag("whats-new"))
                shot("large-whats-new-foot")
            }
        } finally {
            fontScale(1f)
        }
    }

    @Test
    fun theOfferHasNothingToPressWhileAndroidIsAboutToAsk() {
        val wanted = Updater.Offer(99_999, "9.9.9", "smaltino-test.apk", "00")
        Updater.offer.value = wanted
        Updater.progress.value = Updater.Progress.Idle
        waitFor("the offer", hasTestTag("new-version"))
        waitFor("the way to take it", hasText(t("Install")))
        shotInEach("banner-new-version")

        Updater.progress.value = Updater.Progress.Asking(wanted, 21)
        waitFor("word that it is being installed", hasTestTag("new-version-asking"))
        shot("new-version-asking")
        assertTrue("nothing to press", app.onAllNodes(hasText(t("Install"))).fetchSemanticsNodes().isEmpty())
        assertTrue("not put away either", app.onAllNodes(hasText(t("Later"))).fetchSemanticsNodes().isEmpty())

        // Android said no: the offer stands again.
        Updater.progress.value = Updater.Progress.Idle
        waitFor("the way to take it again", hasText(t("Install")))

        // It could not be fetched: said, with the way to try again.
        Updater.progress.value = Updater.Progress.Failed(wanted.code, t("The new version could not be fetched."))
        waitFor("word that it failed", hasText(t("The new version could not be fetched.")))
        waitFor("the way to try again", hasText(t("Try again")))
        shotInEach("banner-new-version-failed")
        Updater.offer.value = wanted.copy(code = wanted.code + 1, name = "10.0")
        waitFor("the next update can be installed", hasText(t("Install")))
        waitFor("the next version is named", hasText(t("Smaltino {name} is available.", "name" to "100000 (10.0)")))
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

        const val FORGOTTEN = "A room you forget right after leaving it no longer comes back among the rooms you left."
        const val INVITED = "A message sent right after inviting someone is now encrypted for them too."
        const val TABS = "Tabs whose names do not fit scroll sideways instead of cutting a name short."
        const val LOADING = "Windows such as View source no longer stay on “Loading”."
        const val EXPORT = "The first and last day of a conversation's export can no longer be after today."

        /** What changed, as scripts/changes.py writes it into version.json: newest first, the installed version's (1950) and older too. */
        val CHANGES = """[
            {"build": 1966, "date": "2026-12-19", "en": "$FORGOTTEN", "nl": "Een kamer die je meteen na het verlaten vergeet, komt niet meer terug bij de kamers die je verlaten hebt.", "es": "Una sala que olvidas justo después de dejarla ya no vuelve a aparecer entre las salas que dejaste."},
            {"build": 1966, "date": "2026-12-19", "en": "$INVITED", "nl": "Een bericht dat je meteen na een uitnodiging stuurt, is nu ook voor de genodigde versleuteld.", "es": "Un mensaje enviado justo después de invitar a alguien ahora también se cifra para esa persona."},
            {"build": 1960, "date": "2026-12-18", "en": "$TABS", "nl": "Tabbladen waarvan de namen niet passen, schuiven opzij in plaats van een naam af te kappen.", "es": "Las pestañas cuyos nombres no caben se desplazan de lado en vez de cortar un nombre."},
            {"build": 1955, "date": "2026-12-17", "en": "$LOADING", "nl": "Vensters zoals Bron bekijken blijven niet meer op “Laden” staan.", "es": "Ventanas como Ver código fuente ya no se quedan en “Cargando”."},
            {"build": 1950, "date": "2026-12-16", "en": "$EXPORT", "nl": "De eerste en laatste dag van het exporteren van een gesprek kunnen niet meer na vandaag liggen.", "es": "El primer y el último día de la exportación de una conversación ya no pueden ser posteriores a hoy."},
            {"build": 1940, "date": "2026-12-15", "en": "Smaltino asks once whether pictures should always show.", "nl": "Smaltino vraagt één keer of foto's altijd moeten verschijnen.", "es": "Smaltino pregunta una vez si las fotos deben mostrarse siempre."}
        ]"""
    }
}
