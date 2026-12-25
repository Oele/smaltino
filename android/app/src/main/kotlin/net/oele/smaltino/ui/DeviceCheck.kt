package net.oele.smaltino.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import net.oele.smaltino.Client
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.SignOutRisk
import net.oele.smaltino.core.Verification
import net.oele.smaltino.t

/** How long the device may be looked into before there is a way past it, in milliseconds. */
private const val SLOW = 8_000L

/**
 * The step after signing in as a new device, before any conversation shows: confirming that it
 * is the user's, with the recovery key or from another device of theirs, so that it reads what
 * was said before and nobody is warned of it. As the web's ConfirmDevice.tsx and iOS's
 * DeviceCheckView.
 *
 * A device that needs none of it goes straight on (`onDone`): the account's first, one let in by
 * QR code. And nobody is held here: who cannot confirm now goes on without, and is told what
 * that means; the conversations then say that the device is not verified, as ever. Trust itself
 * is the core's: going on changes nothing of it.
 */
@Composable
fun DeviceCheck(client: Client, trust: Trust, onDone: () -> Unit, onSignOut: suspend () -> Unit) {
    val security by trust.security.collectAsStateWithLifecycle()
    val verification by trust.verification.collectAsStateWithLifecycle()
    val party by trust.party.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val attempt = remember(scope) { Attempt(scope) }
    val device = security?.device ?: DeviceTrust.UNKNOWN
    val verified = device == DeviceTrust.VERIFIED
    // (With another person, it waits for the conversations.)
    val comparing = verification !is Verification.Idle && party == null
    // Verified with the key typed here: said before going on. (A comparison says so itself.)
    var tried by rememberSaveable { mutableStateOf(false) }
    val through = verified && !comparing && !tried
    LaunchedEffect(through) { if (through) onDone() }

    // A server that takes long to answer, or that is out of reach, holds nobody here either.
    var slow by rememberSaveable { mutableStateOf(false) }
    // (Nor is the recovery key asked for before it is known whether there is one.)
    val unsure = device == DeviceTrust.UNKNOWN || (device == DeviceTrust.UNVERIFIED && security?.recovery == RecoveryStatus.UNKNOWN)
    LaunchedEffect(unsure) {
        if (!unsure) return@LaunchedEffect
        delay(SLOW)
        slow = true
    }
    val looking = through || (!comparing && (device == DeviceTrust.UNKNOWN || (unsure && !slow)))
    val nothing = device == DeviceTrust.UNVERIFIED && !comparing && !looking && security?.let(::nothingConfirms) == true

    // "Can't confirm?" was asked: what going on without it means.
    var helping by rememberSaveable { mutableStateOf(false) }
    val help = helping && !verified && !comparing && !nothing
    // As the account's own "Sign out" does: asked first where that would cost messages.
    var question by remember { mutableStateOf<SignOutRisk?>(null) }

    BackHandler(enabled = help || comparing) {
        if (help) helping = false else attempt { client.endVerification() }
    }
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.Center) {
        // (Each of its pages from the top.)
        key(help, comparing) {
            Column(
                Modifier.widthIn(max = 360.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(Space.xl).testTag("device-check"),
                verticalArrangement = Arrangement.spacedBy(Space.l),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                    // (Nothing is asked yet while the device is looked into, and most often nothing will be.)
                    Text(
                        if (help) t("Can't confirm?") else if (looking) "Smaltino" else t("Verify this device"),
                        Modifier.semantics { heading() },
                        style = MaterialTheme.typography.headlineMedium,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    Text(client.userId(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                attempt.problem?.let { ErrorText(it, urgent = true) }
                when {
                    help -> {
                        Text(t("Some messages may be unreadable. You can verify this device later in your account."))
                        Button(onClick = { helping = false }, modifier = Modifier.fillMaxWidth()) { Text(t("Back")) }
                        OutlinedButton(onClick = onDone, modifier = Modifier.fillMaxWidth().testTag("continue-unconfirmed")) {
                            Text(t("Continue without confirming"))
                        }
                    }
                    comparing -> {
                        Comparison(client, trust.verification, verification, verified, party = null, attempt)
                        // (On the account's own screen, going back calls the comparison off.)
                        if (verification is Verification.TheyScanned || verification is Verification.Comparing || verification is Verification.Confirmed) {
                            TextButton(onClick = { attempt { client.endVerification() } }, modifier = Modifier.fillMaxWidth()) { Text(t("Cancel")) }
                        }
                    }
                    looking -> LoadingInline(words = t("Checking this device…"))
                    verified -> {
                        Text(
                            if (security?.backingUp == true) {
                                t("This device is verified, and your message keys are backed up.")
                            } else {
                                t("This device is verified.")
                            },
                            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                        )
                        Button(onClick = onDone, modifier = Modifier.fillMaxWidth().testTag("device-check-continue")) { Text(t("Continue")) }
                    }
                    nothing -> {
                        Text(t("This account has no recovery key, and no other device that can confirm this one."), Modifier.testTag("nothing-confirms"))
                        Text(t("Messages from before cannot be read here. You can start over with a new identity later, in your account."))
                        Button(onClick = onDone, modifier = Modifier.fillMaxWidth().testTag("continue-unconfirmed")) { Text(t("Continue")) }
                    }
                    else -> Recover(client, security, attempt, onTry = { tried = true })
                }
                if (!help && !comparing && !nothing && !verified && (!looking || slow)) {
                    TextButton(onClick = { helping = true }, modifier = Modifier.fillMaxWidth().testTag("cannot-confirm")) {
                        Text(t("Can't confirm?"))
                    }
                }
                TextButton(
                    onClick = {
                        attempt {
                            val risk = client.signOutRisk()
                            if (risk == SignOutRisk.NOTHING_ENCRYPTED) onSignOut() else question = risk
                        }
                    },
                    enabled = !attempt.busy,
                    modifier = Modifier.fillMaxWidth().testTag("device-check-sign-out"),
                ) {
                    Text(t("Sign out"))
                }
            }
        }
    }
    question?.let { risk ->
        SignOutQuestion(
            client,
            risk,
            onSignOut = {
                question = null
                attempt { onSignOut() }
            },
            onSetUpRecovery = null,
            onCancel = { question = null },
        )
    }
}
