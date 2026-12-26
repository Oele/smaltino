package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.IdentityChangesListener
import net.oele.smaltino.core.IdentityChange
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.Shield
import net.oele.smaltino.onMain
import net.oele.smaltino.t

/** What a message's shield says, in a line: why it carries one. */
fun shieldText(shield: Shield): String = when (shield) {
    Shield.UNVERIFIED_DEVICE -> t("Sent from a device its owner has not verified.")
    Shield.UNKNOWN_DEVICE -> t("Sent from a device this one does not know, or one that was removed.")
    Shield.IDENTITY_CHANGED -> t("You had verified the sender, and that no longer holds.")
    Shield.WRONG_SENDER -> t("The device it came from belongs to someone other than its sender.")
    Shield.NOT_ENCRYPTED -> t("Not encrypted.")
    Shield.NOT_PROVEN -> t("Where its key came from cannot be proven on this device.")
}

/** What it means for whoever reads the message. */
fun shieldMeaning(shield: Shield): String = when (shield) {
    Shield.NOT_PROVEN -> t("That happens to keys from an older backup or passed on by another device, and is rarely a cause for worry.")
    Shield.NOT_ENCRYPTED -> t("Anyone who can see what passes through the server could read it, or have changed it.")
    else -> t("It may not be from who it says. If it matters, ask them some other way.")
}

/** The colour of a shield: red as a warning, grey as a doubt. */
@Composable
fun shieldColour(shield: Shield, doubt: Color = MaterialTheme.colorScheme.onSurfaceVariant): Color =
    if (shield == Shield.NOT_PROVEN) doubt else MaterialTheme.colorScheme.error

/** A message's shield beside its time, as Element X has it; what it means is in the message's sheet. */
@Composable
fun ShieldMark(shield: Shield, doubt: Color) {
    Icon(
        Drawing.Unverified.image,
        contentDescription = shieldText(shield),
        tint = shieldColour(shield, doubt),
        modifier = Modifier.size(14.dp).testTag("shield"),
    )
}

/** Why a message carries a shield, at the top of what can be done with it. */
@Composable
fun ShieldWhy(shield: Shield) {
    // (As the rows under it in the sheet: its drawing 16 from the edge, its words 16 after it.)
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.m).testTag("shield-why"),
        horizontalArrangement = Arrangement.spacedBy(Space.l),
    ) {
        Icon(Drawing.Unverified.image, contentDescription = null, tint = shieldColour(shield), modifier = Modifier.size(24.dp))
        Column(verticalArrangement = Arrangement.spacedBy(Space.xs)) {
            Text(shieldText(shield), style = MaterialTheme.typography.bodyLarge)
            Text(shieldMeaning(shield), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/**
 * Why a message the user could read was sent before they were in the room: who shared it with
 * them, by their name and Matrix ID, as Element X says it (MSC4268).
 */
fun sharedText(by: Person): String {
    val who = by.displayName?.let { "$it (${by.userId})" } ?: by.userId
    return t("{who} shared this message since you were not in the room when it was sent.", "who" to who)
}

/** A message shared with the user as they were invited, beside its time, in the time's colour; who shared it is in the message's sheet. */
@Composable
fun SharedMark(by: Person, colour: Color) {
    Icon(
        Drawing.History.image,
        contentDescription = sharedText(by),
        tint = colour,
        modifier = Modifier.size(14.dp).testTag("shared-history"),
    )
}

/** A message the room keeps pinned, beside its time, in the time's colour. */
@Composable
fun PinMark(colour: Color) {
    Icon(Drawing.Pin.image, contentDescription = t("Pinned"), tint = colour, modifier = Modifier.size(14.dp).testTag("pin-mark"))
}

/** Who shared a message with the user, at the top of what can be done with it, as [ShieldWhy]. */
@Composable
fun SharedWhy(by: Person) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Space.l, vertical = Space.m).testTag("shared-why"),
        horizontalArrangement = Arrangement.spacedBy(Space.l),
    ) {
        Icon(Drawing.History.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
        Text(sharedText(by), style = MaterialTheme.typography.bodyLarge)
    }
}

/** The people in a room whose identity changed, kept up to date while this is shown. */
@Composable
private fun identityChanges(client: Client, roomId: String): List<IdentityChange> {
    val changes = remember(client, roomId) { MutableStateFlow<List<IdentityChange>>(emptyList()) }
    DisposableEffect(client, roomId) {
        val subscription = try {
            client.subscribeIdentityChanges(
                roomId,
                object : IdentityChangesListener {
                    override fun onUpdate(changed: List<IdentityChange>) = onMain { changes.value = changed }
                },
            )
        } catch (_: ClientException) {
            null
        }
        onDispose { subscription?.cancel() }
    }
    val changed by changes.collectAsStateWithLifecycle()
    return changed
}

/**
 * Someone whom the user had verified and whose verification no longer holds, as their identity
 * changed since, or the user's own; null where there is nothing to say. What is said of them on
 * the page about them and in the info of the conversation with them.
 */
@Composable
internal fun lostVerification(client: Client, roomId: String, userId: String): IdentityChange? =
    identityChanges(client, roomId).find { it.wasVerified && it.person.userId == userId }

/**
 * Someone in the room whose identity changed, as Element X tells it above the box: the
 * first of them, and what to do about it. For someone the user had verified it is a
 * verification that no longer holds, which is withdrawn; anyone else is taken note of.
 * While it holds back what is sent (`holdsBack`, in the core), it stands in the box's place.
 */
@Composable
fun IdentityNotice(client: Client, roomId: String) {
    val changed = identityChanges(client, roomId)
    // (A band: it opens out as an identity changes, and folds away once that is settled.)
    BandOf(changed.firstOrNull()) { first -> IdentityChanged(client, first) }
}

/** The settling of one person's changed identity: whether it is on its way, and what went wrong with it. */
@Stable
internal class Settling(private val scope: CoroutineScope) {
    var busy by mutableStateOf(false)
        private set
    var problem by mutableStateOf<String?>(null)
        private set

    /** Settles it, by the way it was chosen to be: [how]. */
    fun by(how: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                how()
            } catch (e: ClientException) {
                problem = e.message
            }
            busy = false
        }
    }
}

/** The settling of what is said of [whose], begun anew when that is somebody else. */
@Composable
internal fun rememberSettling(whose: Any): Settling {
    val scope = rememberCoroutineScope()
    return remember(whose) { Settling(scope) }
}

/** The notice of one person's changed identity, and the way to settle it. */
@Composable
private fun IdentityChanged(client: Client, first: IdentityChange) {
    val name = first.person.displayName ?: first.person.userId
    val settling = rememberSettling(first)
    // (Not where it is the user's own identity that is new: nobody else did anything.)
    val serious = first.wasVerified && !first.ownIsNew
    val onVerifying = LocalPersonWays.current?.onVerifying
    // Wrong now where they had been verified; else something to know.
    Banner(
        if (serious) Tone.Error else Tone.Info,
        when {
            first.holdsBack -> t("Until you verify them again or withdraw the verification, nothing is sent here.")
            serious -> t("Their messages carry a warning until you withdraw the verification or verify them again.")
            first.ownIsNew -> t("Verify them again to be sure that it is them.")
            else -> t("If you are not sure it was them, ask them some other way.")
        },
        Modifier.testTag("identity-notice"),
        title = when {
            serious -> t("{name}'s identity has changed since you verified them.", "name" to name)
            first.ownIsNew -> t("You have a new identity, so {name} is no longer verified.", "name" to name)
            else -> t("{name}'s identity has changed.", "name" to name)
        },
        icon = Drawing.Unverified,
        placement = if (first.holdsBack) Placement.Foot else Placement.Top,
        actions = listOfNotNull(
            BannerAction(
                if (serious) t("Withdraw verification") else t("OK"),
                { settling.by { if (first.wasVerified) client.withdrawVerification(first.person.userId) else client.acceptIdentity(first.person.userId) } },
                main = !first.wasVerified,
                enabled = !settling.busy,
                tag = "identity-settle",
            ),
            // (What follows is in the settings, under Security, as from their page; verified, the notice goes.)
            BannerAction(
                t("Verify again"),
                {
                    settling.by {
                        client.requestVerificationOfPerson(first.person.userId)
                        onVerifying?.invoke()
                    }
                },
                main = true,
                enabled = !settling.busy,
                tag = "identity-verify",
            ).takeIf { first.wasVerified },
        ),
        problem = settling.problem,
    )
}
