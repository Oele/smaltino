package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import net.oele.smaltino.Client
import net.oele.smaltino.core.Device
import net.oele.smaltino.core.IdentityReplaced
import net.oele.smaltino.t

// What is said where the account's identity was replaced on another device after this one was
// confirmed (the core's `Security.replaced`): that it was, on which device it was probably done,
// and the question whether that was the user. "Yes" leads on to confirming this device, "No" to
// what to do then: sign that device out, change the password, and start over with a new identity.
// As the web's Replaced.tsx and iOS's ReplacedView.swift.

/** The device it was probably done on, as it is named: what it calls itself, else its ID. */
private fun deviceOf(replaced: IdentityReplaced): String? = replaced.deviceName ?: replaced.deviceId

/** The question, over the list of rooms and that of the settings. */
@Composable
fun ReplacedBanner(replaced: IdentityReplaced, onYes: () -> Unit, onNo: () -> Unit, modifier: Modifier = Modifier) {
    val name = deviceOf(replaced)
    Banner(
        Tone.Warning,
        if (name != null) t("Was that you, on “{name}”?", "name" to name) else t("Was that you?"),
        modifier.testTag("identity-replaced"),
        title = t("Your account's identity was replaced"),
        icon = Drawing.Unverified,
        actions = listOf(BannerAction(t("No"), onNo), BannerAction(t("Yes"), onYes, main = true)),
    )
}

/** What happened, before the ways to verify this device again; and the way out for who did not do it. */
@Composable
internal fun ReplacedNote(replaced: IdentityReplaced, onNotMe: () -> Unit) {
    val name = deviceOf(replaced)
    Text(
        if (name != null) {
            t("Your account's identity was replaced on another device, probably “{name}”.", "name" to name)
        } else {
            t("Your account's identity was replaced on another device.")
        },
        modifier = Modifier.testTag("replaced-note"),
    )
    replaced.noticed?.let { Quiet(t("Noticed on this device: {when}", "when" to dayAndTime(LocalContext.current, it.toLong()))) }
    Text(t("If that was you, verify this device again. A recovery key from before that no longer works."))
    ListRow(
        t("That was not me"),
        Modifier.outset().testTag("not-me"),
        leading = Leading.Icon(Drawing.Unverified),
        onClick = onNotMe,
    )
}

/**
 * What to do where it was not the user, over the list of devices: sign that device out
 * ([suspect], the first of the list; none where it is not known, or signed out already), change
 * the password, and only then start over with an identity of their own: whoever made this one
 * holds its keys, but while they are signed in another would only be replaced again. Nothing of
 * it is done by itself. [onStartOver] leads to the settings' page of security, which asks first.
 */
@Composable
internal fun NotMe(client: Client, replaced: IdentityReplaced, suspect: Device?, onStartOver: () -> Unit) {
    val name = deviceOf(replaced)
    val page by produceState<String?>(null, client) { value = client.accountPage() }
    var changing by remember { mutableStateOf(false) }
    var said by remember { mutableStateOf<String?>(null) }
    val opener = LocalUriHandler.current
    Text(t("If that was not you, someone else may be signed in to your account. Do this now, in this order:"), modifier = Modifier.testTag("not-me-steps"))
    Step(
        1,
        when {
            name == null -> t("Select every device below that is not yours, and sign it out.")
            suspect != null -> t("Select “{name}” below and sign it out, with every other device that is not yours.", "name" to name)
            else -> t("“{name}” is signed out. Sign out every other device that is not yours as well.", "name" to name)
        },
    )
    Step(2, t("Then change your password."))
    Step(3, t("Then start over with a new identity."))
    val address = page
    if (address != null) {
        Button(onClick = { runCatching { opener.openUri(address) } }) { Text(t("Manage account")) }
    } else {
        ListRow(
            t("Change password"),
            Modifier.outset().testTag("not-me-password"),
            leading = Leading.Icon(Drawing.Key),
            onClick = { changing = true },
        )
    }
    said?.let { Quiet(it) }
    ListRow(
        t("Start over with a new identity"),
        Modifier.outset().testTag("not-me-start-over"),
        leading = Leading.Icon(Drawing.Again),
        danger = true,
        wrap = true,
        onClick = onStartOver,
    )
    if (changing) {
        ChangePassword(client) { changed ->
            changing = false
            if (changed) said = t("Password changed.")
        }
    }
}

/** One of a few things to do in order: its number, and what to do; one thing to a screen reader. */
@Composable
private fun Step(number: Int, text: String) {
    Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
        Text("$number.")
        Text(text)
    }
}
