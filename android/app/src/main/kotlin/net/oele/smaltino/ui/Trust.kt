package net.oele.smaltino.ui

import net.oele.smaltino.t
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import net.oele.smaltino.Client
import net.oele.smaltino.SecurityListener
import net.oele.smaltino.VerificationListener
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.Verification
import net.oele.smaltino.onMain

/** Someone this account is verifying with: another person, as against another device of its own. */
data class Party(val userId: String, val name: String)

/**
 * What the core says about the safety of the account, kept up to date: whether this device
 * is vouched for, whether there is a recovery key, and the verification that may be under
 * way, by a code or by comparing emoji.
 */
class Trust(client: Client) {
    private val latestSecurity = MutableStateFlow<Security?>(null)
    private val latestVerification = MutableStateFlow<Verification>(Verification.Idle)
    private val latestParty = MutableStateFlow<Party?>(null)

    /** `null` until the core has reported for the first time. */
    val security: StateFlow<Security?> = latestSecurity
    val verification: StateFlow<Verification> = latestVerification

    /**
     * The person the verification under way is with, or `null` when it is with a device of
     * this account. Only the first stages name the other side, so it is remembered here
     * until the verification ends.
     */
    val party: StateFlow<Party?> = latestParty

    private val subscriptions = listOf(
        client.subscribeSecurity(
            object : SecurityListener {
                override fun onChange(security: Security) = onMain { latestSecurity.value = security }
            },
        ),
        client.subscribeVerification(
            object : VerificationListener {
                override fun onChange(verification: Verification) = onMain {
                    when (verification) {
                        is Verification.Requested -> latestParty.value = party(verification.isSelf, verification.userId, verification.userName)
                        is Verification.Waiting -> latestParty.value = party(verification.isSelf, verification.userId, verification.userName)
                        is Verification.Idle -> latestParty.value = null
                        else -> Unit
                    }
                    latestVerification.value = verification
                }
            },
        ),
    )

    private fun party(isSelf: Boolean, userId: String, name: String?): Party? =
        if (isSelf) null else Party(userId, name ?: localpart(userId))

    fun close() = subscriptions.forEach { it.cancel() }
}

/** Keeps a [Trust] for as long as the caller is on screen. */
@Composable
fun rememberTrust(client: Client): Trust {
    val context = LocalContext.current
    val trust = remember(client) {
        client.setScansCodes(QrScanning.possible(context))
        Trust(client)
    }
    DisposableEffect(trust) { onDispose { trust.close() } }
    return trust
}

/** What the user should do about the safety of the account: words, the button's, and the drawing beside them. */
data class Advice(val text: String, val action: String, val drawing: Drawing)

/** What, if anything, the user should do about the safety of the account right now. */
fun advice(security: Security): Advice? = when {
    // (Not asked for what cannot be done: the one way that is left.)
    security.device == DeviceTrust.UNVERIFIED && nothingConfirms(security) ->
        Advice(t("This account has no recovery key, and no other device that can confirm this one."), t("Start over"), Drawing.Unverified)
    security.device == DeviceTrust.UNVERIFIED ||
        (security.device == DeviceTrust.VERIFIED && security.recovery == RecoveryStatus.INCOMPLETE) ->
        Advice(t("Confirm it is you to read your message history on this device."), t("Verify"), Drawing.Unverified)
    security.device == DeviceTrust.VERIFIED && security.recovery == RecoveryStatus.DISABLED ->
        Advice(t("If you lose this device now, your message history is lost with it."), t("Set up recovery"), Drawing.Key)
    else -> null
}
