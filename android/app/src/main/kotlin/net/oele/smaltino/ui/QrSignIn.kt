package net.oele.smaltino.ui

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.Canvas
import androidx.compose.ui.window.DialogProperties
import androidx.compose.material3.Surface
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.MainActivity
import net.oele.smaltino.ClientException
import net.oele.smaltino.QrLogin
import net.oele.smaltino.QrStepListener
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.core.QrStep
import net.oele.smaltino.onMain
import net.oele.smaltino.t

// Signing in with a QR code (MSC4388, or MSC4108 where the server has only that; a code
// scanned may be either): a new device and one signed in already find each other through the
// server, one showing a code and the other scanning it; two digits confirm each to the other;
// the user approves the new device at the server's page; the device that was signed in hands
// over its keys. A phone does either side, showing or scanning. As on the web, which shows
// codes and does not scan.

/** Scanning a QR code with the camera; in the tests, the code is handed in instead. */
object QrScanning {
    /** Whether there is a camera to scan with. */
    fun possible(context: Context): Boolean = forTests != null || context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)

    /** For the tests: what a scan gives, without the camera. */
    @Volatile var forTests: (() -> ByteArray?)? = null

    /** For the tests: the page to approve at, given to them instead of to a browser. */
    @Volatile var approveForTests: ((String) -> Unit)? = null
}

/**
 * The camera (zxing-android-embedded), read as the bytes the code holds (byte mode, read as
 * ISO-8859-1, which keeps every byte as it is). It fills the screen, over the app, until it
 * has read a code or the user goes back.
 */
internal class Scanner {
    var launch: (ScanOptions) -> Unit = {}
    var onScanned: (ByteArray) -> Unit = {}

    /** Whether the camera is on screen now. */
    var open = false

    /** Scans one code, with `prompt` under the picture. */
    fun scan(prompt: String = t("Scan the code the other device shows")) {
        val forTests = QrScanning.forTests
        if (forTests != null) {
            forTests()?.let(onScanned)
            return
        }
        open = true
        launch(
            ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setPrompt(prompt)
                .setBeepEnabled(false)
                .setOrientationLocked(false)
                .addExtra("CHARACTER_SET", "ISO-8859-1"),
        )
    }

    /** Takes the camera off the screen, when what it was to scan for is over. */
    fun close(context: Context) {
        if (!open) return
        open = false
        // (The app's own activity is under it; this ends what is over that.)
        context.startActivity(
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
    }
}

/** A [Scanner] whose codes go to `onScanned`. */
@Composable
internal fun rememberScanner(onScanned: (ByteArray) -> Unit): Scanner {
    val scanner = remember { Scanner() }
    val launcher = rememberLauncherForActivityResult(ScanContract()) { result ->
        scanner.open = false
        val segment = result.originalIntent?.getByteArrayExtra("SCAN_RESULT_BYTE_SEGMENTS_0")
        val bytes = segment ?: result.contents?.toByteArray(Charsets.ISO_8859_1)
        if (bytes != null) scanner.onScanned(bytes)
    }
    SideEffect {
        scanner.launch = launcher::launch
        scanner.onScanned = onScanned
    }
    return scanner
}

/** A QR code of `code`'s bytes, drawn black on white in every theme; `label` says what it is for. */
@Composable
internal fun QrCode(code: ByteArray, label: String) {
    val matrix = remember(code) {
        QRCodeWriter().encode(
            String(code, Charsets.ISO_8859_1),
            BarcodeFormat.QR_CODE,
            0,
            0,
            mapOf(EncodeHintType.CHARACTER_SET to "ISO-8859-1", EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 2),
        )
    }
    Canvas(
        Modifier
            .size(240.dp)
            .background(Color.White)
            .testTag("qr-code")
            .semantics { contentDescription = label },
    ) {
        val cell = size.width / matrix.width
        for (y in 0 until matrix.height) {
            for (x in 0 until matrix.width) {
                if (matrix[x, y]) drawRect(Color.Black, Offset(x * cell, y * cell), Size(cell + 0.5f, cell + 0.5f))
            }
        }
    }
}

/** What one step of a QR sign-in asks of the user, on this device. */
@Composable
private fun StepShown(step: QrStep, login: QrLogin, newDevice: Boolean) {
    val opener = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    var digits by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun act(what: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                what()
            } catch (e: ClientException) {
                problem = e.message
            }
            busy = false
        }
    }
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.m)) {
        when (step) {
            is QrStep.ShowCode -> {
                QrCode(step.code, t("QR code to sign in with"))
                Text(
                    if (newDevice) {
                        t("On a device where you are signed in, open Smaltino (or Element): Account, Devices, “Link a new device”, and scan this code.")
                    } else {
                        t("On the new device, choose “Sign in with a QR code” in Smaltino (or Element), and scan this code.")
                    },
                    textAlign = TextAlign.Center,
                )
            }
            is QrStep.TypeCheckCode -> {
                TextInput(
                    digits,
                    { digits = it },
                    Modifier.fillMaxWidth().testTag("check-code").focusedAtOnce(),
                    label = t("The two digits the other device shows"),
                    kind = FieldKind.Code(digits = 2, hidden = false),
                )
                Button(enabled = !busy && digits.length == 2, onClick = { act { login.enterCheckCode(digits) } }, modifier = Modifier.testTag("check-code-continue")) {
                    Text(t("Continue"))
                }
            }
            is QrStep.TellCheckCode -> {
                Text(t("Type these two digits on the other device:"), textAlign = TextAlign.Center)
                Text(
                    step.digits,
                    fontSize = 40.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = 8.sp,
                    modifier = Modifier.testTag("told-check-code").semantics { contentDescription = t("Check code {digits}", "digits" to step.digits) },
                )
            }
            is QrStep.Approve -> {
                Text(
                    t("Approve the new device at your server: its page opens in the browser. Check that it shows the code the new device shows, and allow it there."),
                    textAlign = TextAlign.Center,
                )
                Button(
                    enabled = !busy,
                    onClick = {
                        val forTests = QrScanning.approveForTests
                        if (forTests != null) forTests(step.url) else runCatching { opener.openUri(step.url) }
                        act { login.approvalOpened() }
                    },
                    modifier = Modifier.testTag("approve"),
                ) { Text(t("Open the page to approve")) }
            }
            // The server's page there shows the same code: that is how the user knows it is
            // this device they let in.
            is QrStep.AwaitingApproval -> {
                Text(t("Approve the sign-in on your other device. Check that the page there shows this code:"), textAlign = TextAlign.Center)
                Text(
                    step.code,
                    fontSize = 28.sp,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace,
                    letterSpacing = 4.sp,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.testTag("approval-code").semantics {
                        contentDescription = t("Code {code}", "code" to step.code.toList().joinToString(" "))
                    },
                )
            }
            is QrStep.HandingOver -> Text(t("Handing over your keys…"), textAlign = TextAlign.Center)
            is QrStep.Done -> Text(
                if (newDevice) t("Signed in.") else t("The new device is signed in, and verified."),
                textAlign = TextAlign.Center,
                modifier = Modifier.testTag("qr-done"),
            )
        }
        problem?.let { ErrorText(it, textAlign = TextAlign.Center) }
    }
}

/** How far a QR sign-in has come, of [STAGES]: the code, the check, the approval, the keys. */
private fun stageOf(step: QrStep?): Int = when (step) {
    null, is QrStep.ShowCode -> 1
    is QrStep.TypeCheckCode, is QrStep.TellCheckCode -> 2
    is QrStep.Approve, is QrStep.AwaitingApproval -> 3
    is QrStep.HandingOver, is QrStep.Done -> 4
}

private const val STAGES = 4

/**
 * A QR sign-in as a screen of its own that fills the window, step by step: what it is at the top with the way out, how far it has come, and what this
 * step asks in the middle. A touch beside it cannot close it, as one beside a small window
 * did; only Cancel (Close once it is done) or Back does.
 */
@Composable
private fun QrScreen(title: String, tag: String, step: QrStep?, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val done = step is QrStep.Done
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false, dismissOnClickOutside = false)) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
                // (The cross by a name of its own: a button at the foot says "Cancel", or "Close".)
                FullScreenDialogHeader(title, if (done) t("Close QR sign-in") else t("Cancel QR sign-in"), onDismiss)
                val stage = stageOf(step)
                LinearProgressIndicator(
                    progress = { stage / STAGES.toFloat() },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.s),
                )
                Text(
                    t("Step {n} of {all}", "n" to stage, "all" to STAGES),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = Space.l).testTag("qr-stage"),
                )
                Column(
                    Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()).padding(Space.xl).testTag(tag),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(Space.l, Alignment.CenterVertically),
                    content = content,
                )
                Row(Modifier.fillMaxWidth().padding(Space.l), horizontalArrangement = Arrangement.End) {
                    if (done) {
                        Button(onClick = onDismiss) { Text(t("Close")) }
                    } else {
                        TextButton(onClick = onDismiss) { Text(t("Cancel")) }
                    }
                }
            }
        }
    }
}

/** A listener that puts each step on screen. */
private class Steps(private val shown: (QrStep) -> Unit) : QrStepListener {
    override fun onStep(step: QrStep) = onMain { shown(step) }
}

/**
 * As a new device: signs in by a QR code, scanned from a device signed in already, or shown
 * here for one to scan (at `server`, where one is typed).
 */
@Composable
fun QrSignInDialog(server: String?, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val account = (context.applicationContext as SmaltinoApplication).account
    val scope = rememberCoroutineScope()
    var login by remember { mutableStateOf<QrLogin?>(null) }
    var step by remember { mutableStateOf<QrStep?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun begin(code: ByteArray?) {
        val now = QrLogin()
        login = now
        step = null
        problem = null
        scope.launch {
            try {
                account.signInByQr(now, code, server, Steps { if (login === now) step = it })
            } catch (e: ClientException) {
                if (login === now) problem = e.message
            }
        }
    }
    val scanner = rememberScanner { begin(it) }
    DisposableEffect(Unit) { onDispose { login?.let { scope.launch { it.cancel() } } } }
    QrScreen(t("Sign in with a QR code"), "qr-sign-in", step, onDismiss) {
        val now = step
        val running = login
        when {
            problem != null -> ErrorText(problem.orEmpty(), urgent = true, textAlign = TextAlign.Center)
            running != null && now != null -> StepShown(now, running, newDevice = true)
            running != null -> LoadingView(words = t("Getting a code…"))
            else -> {
                Text(t("Scan the code shown by a device where you are signed in (Smaltino or Element: Account, Devices, “Link a new device”)."), textAlign = TextAlign.Center)
                Button(onClick = { scanner.scan() }, modifier = Modifier.testTag("qr-scan")) { Text(t("Scan a code")) }
                if (!server.isNullOrBlank()) {
                    OutlinedButton(onClick = { begin(null) }, modifier = Modifier.testTag("qr-show")) { Text(t("Show a code instead")) }
                }
            }
        }
    }
}

/** As the device signed in: lets a new device in by a code shown here, or scanned from it. */
@Composable
fun LinkDeviceDialog(client: Client, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var login by remember { mutableStateOf<QrLogin?>(null) }
    var step by remember { mutableStateOf<QrStep?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun begin(code: ByteArray?) {
        val now = QrLogin()
        login = now
        step = null
        problem = null
        scope.launch {
            try {
                val shown = Steps { if (login === now) step = it }
                if (code != null) client.grantScanned(now, code, shown) else client.grantShowing(now, shown)
            } catch (e: ClientException) {
                if (login === now) problem = e.message
            }
        }
    }
    val scanner = rememberScanner { begin(it) }
    DisposableEffect(Unit) { onDispose { login?.let { scope.launch { it.cancel() } } } }
    QrScreen(t("Link a new device"), "link-device", step, onDismiss) {
        val now = step
        val running = login
        when {
            problem != null -> ErrorText(problem.orEmpty(), urgent = true, textAlign = TextAlign.Center)
            running != null && now != null -> StepShown(now, running, newDevice = false)
            running != null -> LoadingView(words = t("Getting a code…"))
            else -> {
                Text(t("Sign in on another device by a QR code, verified at once. Your server must allow signing in with a QR code."), textAlign = TextAlign.Center)
                Button(onClick = { scanner.scan() }, modifier = Modifier.testTag("link-scan")) { Text(t("Scan its code")) }
                OutlinedButton(onClick = { begin(null) }, modifier = Modifier.testTag("link-show")) { Text(t("Show a code")) }
            }
        }
    }
}
