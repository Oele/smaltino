package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.net.Socket
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.QrStep
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.Security
import net.oele.smaltino.ui.QrScanning
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Signing in with a QR code, against the lab asaroton with OAuth 2.0 switched on
 * (scripts/lab-oauth.sh start; scripts/test-android.sh names it in `smaltinoOauthLab`, else these
 * are skipped). The phone both ways: as a new device scanning the code a device signed in
 * shows, and as the device signed in, scanning the code a new device shows. The camera is
 * stood in for by the code handed in (`QrScanning.forTests`); the user's approval at the
 * server's page is given over HTTP, as a browser would.
 */
@RunWith(AndroidJUnit4::class)
class QrTest : AppTest() {
    private val oauthLab = InstrumentationRegistry.getArguments().getString("smaltinoOauthLab")

    // Everything of these tests is on the OAuth lab.
    override val lab: String get() = oauthLab ?: super.lab

    @Before
    fun needsTheLab() {
        assumeTrue("run beside the OAuth lab: scripts/lab-oauth.sh start", oauthLab != null)
    }

    @After
    fun noStandIns() {
        QrScanning.forTests = null
        QrScanning.approveForTests = null
    }

    /** The steps one side was told of, as they came. */
    private class Steps : QrStepListener {
        val told = CopyOnWriteArrayList<QrStep>()
        override fun onStep(step: QrStep) {
            told += step
        }
    }

    private val background = CoroutineScope(Dispatchers.IO)

    /**
     * Gives `client`'s account a recovery key, once its device vouches for itself: a device
     * lets another in only with its keys backed up, as that is what it hands over.
     */
    private fun withRecovery(client: Client) {
        val now = AtomicReference<Security?>(null)
        val watching = client.subscribeSecurity(
            object : SecurityListener {
                override fun onChange(security: Security) = now.set(security)
            },
        )
        try {
            waitUntil("the device to vouch for itself") { now.get()?.device == DeviceTrust.VERIFIED }
            runBlocking { client.newRecoveryKey() }
            waitUntil("recovery on") { now.get()?.recovery == RecoveryStatus.ENABLED }
        } finally {
            watching.cancel()
        }
    }

    @Test
    fun aPhoneScansTheCodeOfADeviceSignedIn() {
        register("ann$run", "ann-secret-1")
        val ann = peer("ann$run", "ann-secret-1")
        withRecovery(ann)
        val granting = QrLogin()
        val steps = Steps()
        val granted = background.async { ann.grantShowing(granting, steps) }
        waitUntil("the code shown by the device signed in") { steps.told.any { it is QrStep.ShowCode } }
        val code = steps.told.filterIsInstance<QrStep.ShowCode>().first().code
        QrScanning.forTests = { code }

        app.onNodeWithTag("sign-in-qr").performClick()
        waitFor("the way to scan", hasTestTag("qr-scan"))
        shot("qr-sign-in")
        app.onNodeWithTag("qr-scan").performClick()
        waitFor("the digits to type on the other device", hasTestTag("told-check-code"))
        val digits = app.onNodeWithTag("told-check-code").fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("") { it.text }
        runBlocking { granting.enterCheckCode(digits) }
        waitUntil("the page to approve at") { steps.told.any { it is QrStep.Approve } }
        val url = steps.told.filterIsInstance<QrStep.Approve>().first().url
        runBlocking { granting.approvalOpened() }
        // The phone shows the code the page shows: that is how the user knows it is this one.
        waitFor("the code to check on the page", hasTestTag("approval-code"))
        val shown = app.onNodeWithTag("approval-code").fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("") { it.text }
        shot("qr-approval-code")
        val page = approveInBrowser(url, "ann$run", "ann-secret-1")
        assertTrue("$shown on the page", shown.length >= 4 && page.filter { it.isLetterOrDigit() }.contains(shown.filter { it.isLetterOrDigit() }))

        waitFor("signed in", hasText("No conversations yet."))
        runBlocking { granted.await() }
        assertTrue("told it is done", steps.told.any { it is QrStep.Done })
    }

    @Test
    fun aPhoneSignedInScansTheCodeOfANewDevice() {
        register("bea$run", "bea-secret-1")
        signIn("bea$run", "bea-secret-1")
        waitFor("signed in", hasText("No conversations yet."))
        withRecovery(account.everyone().single())

        // The new device, showing its code.
        val signingIn = QrLogin()
        val steps = Steps()
        val store = File(instrumentation.targetContext.cacheDir, "qr-new-$run").path
        val signedIn = background.async { signingIn.signInShowing(store, null, lab, BuildConfig.HOME, steps) }
        waitUntil("the code shown by the new device") { steps.told.any { it is QrStep.ShowCode } }
        val code = steps.told.filterIsInstance<QrStep.ShowCode>().first().code
        QrScanning.forTests = { code }
        var approveAt: String? = null
        QrScanning.approveForTests = { approveAt = it }

        app.onNode(hasContentDescription("Account")).performClick()
        accountTab("devices")
        waitFor("the way to link one", hasTestTag("link-device-open"))
        app.onNodeWithTag("link-device-open").performClick()
        waitFor("the way to scan", hasTestTag("link-scan"))
        app.onNodeWithTag("link-scan").performClick()
        waitFor("the digits to type on the new device", hasTestTag("told-check-code"))
        val digits = app.onNodeWithTag("told-check-code").fetchSemanticsNode().config[SemanticsProperties.Text].joinToString("") { it.text }
        waitUntil("the new device asking for them") { steps.told.any { it is QrStep.TypeCheckCode } }
        runBlocking { signingIn.enterCheckCode(digits) }
        waitFor("the way to approve", hasTestTag("approve"))
        shot("qr-approve")
        app.onNodeWithTag("approve").performClick()
        waitUntil("the page handed over") { approveAt != null }
        approveInBrowser(approveAt!!, "bea$run", "bea-secret-1")

        waitFor("done", hasTestTag("qr-done"))
        val newDevice = runBlocking { signedIn.await() }
        assertTrue("the same account", newDevice.userId() == account.everyone().single().userId())
    }

    /**
     * The user approves the new device's sign-in at `url`, as a browser would: the server's
     * sign-in page first, then allowing it. Gives the page where it was allowed. Over a plain socket (Android's HTTP refuses the
     * lab, which has no TLS), keeping cookies and following redirects.
     */
    private fun approveInBrowser(url: String, name: String, password: String): String {
        val cookies = mutableMapOf<String, String>()
        var (at, page) = fetch(url, null, cookies)
        if (page.contains("name=\"password\"")) {
            val (action, fields) = form(page, at, null)
            val answer = fetch(action, fields + listOf("username" to name, "password" to password), cookies)
            at = answer.first
            page = answer.second
        }
        val (action, fields) = form(page, at, "action" to "allow")
        fetch(action, fields, cookies)
        return page
    }

    /** GETs `url`, or POSTs `form`; follows redirects; gives where it ended and what it said. */
    private fun fetch(url: String, form: List<Pair<String, String>>?, cookies: MutableMap<String, String>): Pair<String, String> {
        var at = URL(url)
        var post = form
        repeat(8) {
            val body = post?.joinToString("&") { (k, v) -> URLEncoder.encode(k, "UTF-8") + "=" + URLEncoder.encode(v, "UTF-8") }?.toByteArray()
            val answer = Socket(at.host, at.port).use { socket ->
                val head = "${if (body != null) "POST" else "GET"} ${at.file} HTTP/1.0\r\n" +
                    "Host: ${at.host}:${at.port}\r\n" +
                    (if (cookies.isNotEmpty()) "Cookie: ${cookies.entries.joinToString("; ") { "${it.key}=${it.value}" }}\r\n" else "") +
                    (if (body != null) "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: ${body.size}\r\n" else "") +
                    "\r\n"
                socket.getOutputStream().apply {
                    write(head.toByteArray())
                    if (body != null) write(body)
                    flush()
                }
                socket.getInputStream().readBytes().decodeToString()
            }
            val headers = answer.substringBefore("\r\n\r\n").split("\r\n")
            for (line in headers.filter { it.startsWith("set-cookie:", ignoreCase = true) }) {
                val pair = line.substringAfter(":").trim().substringBefore(";")
                cookies[pair.substringBefore("=")] = pair.substringAfter("=")
            }
            val status = headers.first().split(" ")[1].toInt()
            val location = headers.firstOrNull { it.startsWith("location:", ignoreCase = true) }?.substringAfter(":")?.trim()
            if (status in 300..399 && location != null) {
                at = URL(at, location)
                post = null
            } else {
                check(status in 200..299) { "$at: ${headers.first()}" }
                return at.toString() to answer.substringAfter("\r\n\r\n")
            }
        }
        error("too many redirects from $url")
    }

    /** The first form on `page` (or the one that sends `want`): where it goes, and its fields. */
    private fun form(page: String, base: String, want: Pair<String, String>?): Pair<String, List<Pair<String, String>>> {
        fun attribute(tag: String, name: String): String? =
            Regex("$name=\"([^\"]*)\"").find(tag)?.groupValues?.get(1)?.replace("&amp;", "&")
        for (form in page.split("<form").drop(1)) {
            val inside = form.substringBefore("</form>")
            val head = inside.substringBefore(">")
            val fields = mutableListOf<Pair<String, String>>()
            var hasWant = want == null
            for (tag in inside.split("<").filter { it.startsWith("input") || it.startsWith("button") }) {
                val name = attribute(tag, "name") ?: continue
                val value = attribute(tag, "value").orEmpty()
                val wanted = want == (name to value)
                hasWant = hasWant || wanted
                if (wanted || tag.contains("type=\"hidden\"")) fields += name to value
            }
            if (hasWant) return URL(URL(base), attribute(head, "action").orEmpty()).toString() to fields
        }
        error("no such form on the page: $page")
    }
}
