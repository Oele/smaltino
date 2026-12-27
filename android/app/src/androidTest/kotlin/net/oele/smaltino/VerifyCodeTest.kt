package net.oele.smaltino

import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.ResultMetadataType
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.Verification
import net.oele.smaltino.ui.QrScanning
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Verifying a new sign-in by a QR code, with the app as the new device: it scans what the
 * account's first device shows, or shows what that one scans. The camera is stood in for by
 * the code handed in (`QrScanning.forTests`); the code the app draws is read off the screen.
 */
@RunWith(AndroidJUnit4::class)
class VerifyCodeTest : AppTest() {
    /** What the first device listens with: let go of, it is cleaned up and hears no more. */
    private val listening = mutableListOf<Subscription>()

    @After
    fun noStandIn() {
        QrScanning.forTests = null
        listening.forEach { it.cancel() }
    }

    /** The account's first device, which vouches for itself: the core alone, with where its verification stands. */
    private fun firstDevice(name: String, scans: Boolean): Pair<Client, AtomicReference<Verification>> {
        register(name, "code-secret-1")
        val client = peer(name, "code-secret-1")
        client.setScansCodes(scans)
        val trust = AtomicReference<DeviceTrust?>(null)
        val stage = AtomicReference<Verification>(Verification.Idle)
        listening += client.subscribeSecurity(
            object : SecurityListener {
                override fun onChange(security: Security) = trust.set(security.device)
            },
        )
        listening += client.subscribeVerification(
            object : VerificationListener {
                override fun onChange(verification: Verification) = stage.set(verification)
            },
        )
        waitUntil("the first device to vouch for itself") { trust.get() == DeviceTrust.VERIFIED }
        return client to stage
    }

    /** Signs in on the app, asks the first device, which accepts; up to the choice on both. */
    private fun choice(name: String, first: Client, stage: AtomicReference<Verification>) {
        signIn(name, "code-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        ask(first, stage)
    }

    private fun ask(first: Client, stage: AtomicReference<Verification>) {
        app.onNodeWithText(t("Verify with another device")).performScrollTo().performClick()
        waitUntil("the request at the first device") { stage.get() is Verification.Requested }
        runBlocking { first.acceptVerification() }
        waitUntil("the choice at the first device") { stage.get() is Verification.Choosing }
        waitFor("the choice here", hasTestTag("verify-emoji"))
    }

    private fun done() {
        waitFor("the outcome", hasText(t("Done: the two devices have verified each other.")))
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()
        waitFor("the conversations", hasTestTag("me"))
    }

    @Test
    fun aNewDeviceScansTheCodeOfTheFirst() {
        // What the camera reads, one after another: a code that has nothing to do with this
        // first, which is passed over.
        val scans = AtomicInteger()
        val read = AtomicReference<ByteArray?>(null)
        QrScanning.forTests = { if (scans.getAndIncrement() == 0) "https://smaltino.example/menu".toByteArray() else read.get() }
        val (first, stage) = firstDevice("cor$run", scans = false)
        choice("cor$run", first, stage)
        read.set((stage.get() as Verification.Choosing).code)
        waitFor("what to do", hasText(t("Scan the code your other device shows.")))
        app.onAllNodesWithTag("qr-code").assertCountEquals(0)
        shotInEach("verify-scan")

        app.onNodeWithTag("verify-scan").performScrollTo().performClick()
        waitFor("that it worked", hasText(t("It worked.")))
        waitFor("what to do next", hasText(t("Now confirm that on your other device.")))
        assertEquals("one other code passed over", 2, scans.get())
        shotInEach("verify-worked")
        waitUntil("the question at the first device") { stage.get() is Verification.TheyScanned }
        app.onAllNodesWithTag("me").assertCountEquals(0)
        runBlocking { first.confirmCodeScanned() }
        done()
    }

    /** The bytes of the code on screen, read as another device's camera would. */
    private fun codeOnScreen(): ByteArray {
        app.onNodeWithTag("qr-code").performScrollTo()
        val picture = app.onNodeWithTag("qr-code").captureToImage().asAndroidBitmap()
        val pixels = IntArray(picture.width * picture.height)
        picture.getPixels(pixels, 0, picture.width, 0, 0, picture.width, picture.height)
        val read = QRCodeReader().decode(
            BinaryBitmap(HybridBinarizer(RGBLuminanceSource(picture.width, picture.height, pixels))),
            mapOf(DecodeHintType.CHARACTER_SET to "ISO-8859-1", DecodeHintType.TRY_HARDER to true),
        )
        @Suppress("UNCHECKED_CAST")
        return (read.resultMetadata[ResultMetadataType.BYTE_SEGMENTS] as List<ByteArray>).single()
    }

    @Test
    fun theFirstDeviceScansTheCodeOfTheApp() {
        val (first, stage) = firstDevice("dex$run", scans = true)
        signIn("dex$run", "code-secret-1")
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
        // Once in large text, for which the app starts again, and called off by the first device.
        val named = hasTestTag("qr-code") and hasContentDescription(t("QR code to verify with"))
        fontScale(1.8f)
        try {
            startAgain()
            waitFor("the step, in large text", hasTestTag("cannot-confirm"))
            ask(first, stage)
            waitFor("the code in large text", named)
            app.onNode(named).performScrollTo()
            shot("verify-code-large")
            runBlocking { first.endVerification() }
            waitFor("that it was called off", hasText(t("Close")) and hasClickAction())
            app.onNodeWithText(t("Close")).performScrollTo().performClick()
            waitFor("the step again", hasTestTag("cannot-confirm"))
        } finally {
            fontScale(1f)
        }
        startAgain()
        waitFor("the step, in text of the usual size", hasTestTag("cannot-confirm"))
        ask(first, stage)
        waitFor("the code, by its name", named)
        shotInEach("verify-code")

        // "No" to the question: it ends for both, and says why.
        val before = codeOnScreen()
        assertTrue("taken", runBlocking { first.scanVerificationCode(before) })
        waitFor("the question", hasTestTag("code-scanned"))
        app.onAllNodesWithTag("qr-code").assertCountEquals(0)
        shotInEach("verify-question")
        app.onNodeWithText(t("No")).performScrollTo().performClick()
        waitFor("why it ended", hasText(t("The other device does not say that it worked: another one may have scanned the code"), substring = true))
        waitUntil("the end at the first device") { stage.get() is Verification.Cancelled }
        runBlocking { first.endVerification() }
        app.onNodeWithText(t("Close")).performScrollTo().performClick()

        // Asked again there is another code, and "Yes" lets the app in.
        ask(first, stage)
        waitFor("another code", hasTestTag("qr-code"))
        val now = codeOnScreen()
        assertTrue("a code of its own", !now.contentEquals(before))
        assertTrue("taken", runBlocking { first.scanVerificationCode(now) })
        waitFor("the question", hasTestTag("code-scanned"))
        waitUntil("that it worked, at the first device") { stage.get() is Verification.WeScanned }
        app.onNodeWithText(t("Yes")).performScrollTo().performClick()
        done()
    }

    /** A code to sign in with is another thing: it is said so, and nobody is verified by it. */
    @Test
    fun aCodeToSignInWithDoesNotVerify() {
        QrScanning.forTests = { "IO_ELEMENT_MSC4388".toByteArray() + ByteArray(40) { it.toByte() } }
        val (first, stage) = firstDevice("eef$run", scans = false)
        choice("eef$run", first, stage)
        app.onNodeWithTag("verify-scan").performScrollTo().performClick()
        waitFor("what it was", hasText(t("That is a code to sign in with, not to verify with"), substring = true))
        waitUntil("the end at the first device") { stage.get() is Verification.Cancelled }
        shot("verify-refused")
        app.onNodeWithText(t("Close")).performScrollTo().performClick()
        waitFor("the step before the conversations", hasTestTag("cannot-confirm"))
    }
}
