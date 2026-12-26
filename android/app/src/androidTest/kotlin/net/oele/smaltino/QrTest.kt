package net.oele.smaltino

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Device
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
     * Whether `code` is a sign-in code of MSC4388: the version the lab offers beside MSC4108,
     * and which is then shown. (MSC4108's, where a server has only that, is tested in the
     * core: tests/qr.rs.)
     */
    private fun isMsc4388(code: ByteArray) = code.take(18).toByteArray().contentEquals("IO_ELEMENT_MSC4388".toByteArray())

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
        ).kept()
        try {
            waitUntil("the device to vouch for itself") { now.get()?.device == DeviceTrust.VERIFIED }
            runBlocking { client.newRecoveryKey() }
            waitUntil("recovery on") { now.get()?.recovery == RecoveryStatus.ENABLED }
        } finally {
            watching.cancel()
        }
    }

    private fun dismissalButtons(header: String, footer: String) {
        val button = hasAnyAncestor(isDialog()) and hasClickAction()
        app.onNode(button and hasContentDescription(header)).assertIsDisplayed()
        app.onNode(button and hasText(footer)).assertIsDisplayed()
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
        assertTrue("a code of MSC4388 to scan", isMsc4388(code))
        QrScanning.forTests = { code }

        app.onNodeWithTag("sign-in-qr").performClick()
        waitFor("the way to scan", hasTestTag("qr-scan"))
        dismissalButtons(t("Cancel QR sign-in"), t("Cancel"))
        app.onNode(hasContentDescription(t("Cancel QR sign-in")) and hasClickAction()).performClick()
        waitUntil("QR sign-in dismissed") { app.onAllNodes(hasTestTag("qr-scan")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithTag("sign-in-qr").performClick()
        waitFor("the way to scan again", hasTestTag("qr-scan"))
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

        waitFor("signed in", hasText(t("No conversations yet.")))
        runBlocking { granted.await() }
        assertTrue("told it is done", steps.told.any { it is QrStep.Done })

        // It says what it is called, which it had no way to as it signed in.
        val listed = AtomicReference<List<Device>>(emptyList())
        val watching = ann.subscribeDevices(
            object : DevicesListener {
                override fun onUpdate(devices: List<Device>) = listed.set(devices)
            },
        ).kept()
        try {
            waitUntil("the phone under its name") { listed.get().any { !it.isCurrent && it.name == account.deviceName() } }
        } finally {
            watching.cancel()
        }
    }

    @Test
    fun aPhoneSignedInScansTheCodeOfANewDevice() {
        register("bea$run", "bea-secret-1")
        signIn("bea$run", "bea-secret-1")
        waitFor("signed in", hasText(t("No conversations yet.")))
        withRecovery(account.everyone().single())

        // The new device, showing its code.
        val signingIn = QrLogin()
        val steps = Steps()
        val store = File(instrumentation.targetContext.cacheDir, "qr-new-$run").path
        val signedIn = background.async { signingIn.signInShowing(store, null, lab, BuildConfig.HOME, steps) }
        waitUntil("the code shown by the new device") { steps.told.any { it is QrStep.ShowCode } }
        val code = steps.told.filterIsInstance<QrStep.ShowCode>().first().code
        assertTrue("a code of MSC4388 to scan", isMsc4388(code))
        QrScanning.forTests = { code }
        var approveAt: String? = null
        QrScanning.approveForTests = { approveAt = it }

        app.onNode(hasContentDescription(t("Account"))).performClick()
        accountTab("devices")
        waitFor("the way to link one", hasTestTag("link-device-open"))
        app.onNodeWithTag("link-device-open").performClick()
        waitFor("the way to scan", hasTestTag("link-scan"))
        dismissalButtons(t("Cancel QR sign-in"), t("Cancel"))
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
        dismissalButtons(t("Close QR sign-in"), t("Close"))
        app.onNode(hasAnyAncestor(isDialog()) and hasText(t("Close")) and hasClickAction()).performClick()
        waitUntil("linking dismissed") { app.onAllNodes(hasTestTag("qr-done")).fetchSemanticsNodes().isEmpty() }
    }
}
