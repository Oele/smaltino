package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.SignOutRisk
import net.oele.smaltino.t

/** The community rules in full, on the project's site. */
const val RULES_PAGE = "https://smaltino.org/terms/"

/** Help with the app, on the project's site. */
const val HELP_PAGE = "https://smaltino.org/help/"

/** Where to write to the project. */
const val CONTACT_ADDRESS = "hello@smaltino.org"

/**
 * Shows [content] once the account has agreed to the community rules, and the rules until it
 * has: after the first sign-in, and once after the update for an account signed in before
 * (what both app stores ask of an app where people write to each other). The agreement is
 * kept with the account (the core's rules.rs), so that its other devices do not ask again.
 * Nothing is shown while that is being asked (of this device, or of the server just after a
 * sign-in). In Google Play's build alone (`asksRules`, Distribution.kt), as on iOS; the website
 * build and the web app do not ask.
 */
@Composable
fun AgreedToRules(client: Client, onSignOut: suspend () -> Unit, content: @Composable () -> Unit) {
    var agreed by remember(client) { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(client) { agreed = client.rulesAgreed() }
    when (agreed) {
        true -> content()
        false -> CommunityRules(client, onAgreed = { agreed = true }, onSignOut = onSignOut)
        null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text(t("Starting…"), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/**
 * The rules, short: no tolerance for objectionable content or abusive users, how to report
 * and ignore, that the server's moderators get reports, and a link to them in full. "I agree"
 * goes on; the way back is signing out, asked first where that would cost encrypted messages,
 * in the words the account's own "Sign out" uses.
 */
@Composable
private fun CommunityRules(client: Client, onAgreed: () -> Unit, onSignOut: suspend () -> Unit) {
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var question by remember { mutableStateOf<SignOutRisk?>(null) }
    val scope = rememberCoroutineScope()
    val opener = LocalUriHandler.current
    fun act(what: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                what()
            } catch (e: ClientException) {
                problem = e.message
                busy = false
            }
        }
    }
    Box(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 360.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(Space.xl).testTag("community-rules"),
            verticalArrangement = Arrangement.spacedBy(Space.l),
        ) {
            Text(t("Community rules"), Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
            Text(t("Be kind"), Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.primary)
            for (point in listOf(
                t("smaltino has no tolerance for objectionable content or abusive users."),
                t("You can report messages, people and rooms, and ignore people: you then no longer see what they write."),
                t("Reports go to the moderators of your server, who decide what to do."),
            )) {
                Text("•  $point", style = MaterialTheme.typography.bodyLarge)
            }
            TextButton(onClick = { runCatching { opener.openUri(RULES_PAGE) } }, modifier = Modifier.testTag("rules-page")) {
                Text(t("Read the full community rules"))
            }
            problem?.let { ErrorText(it, urgent = true) }
            Button(
                onClick = {
                    act {
                        client.agreeToRules()
                        onAgreed()
                    }
                },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth().testTag("rules-agree"),
            ) { Text(t("I agree")) }
            TextButton(
                onClick = {
                    act {
                        val risk = client.signOutRisk()
                        if (risk == SignOutRisk.NOTHING_ENCRYPTED) {
                            onSignOut()
                        } else {
                            question = risk
                            busy = false
                        }
                    }
                },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth().testTag("rules-sign-out"),
            ) { Text(t("Sign out")) }
        }
    }
    question?.let { risk ->
        val (title, text) = when (risk) {
            SignOutRisk.LAST_DEVICE -> t("Sign out without recovery?") to
                t("This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again.")
            SignOutRisk.OTHER_DEVICES -> t("Sign out?") to
                t("There is no recovery key, so your encrypted messages stay readable on your other devices only.")
            else -> t("Do you have your recovery key?") to t("You need it to read your encrypted messages when you sign in again.")
        }
        AlertDialog(
            onDismissRequest = { question = null },
            modifier = Modifier.testTag("rules-sign-out-question"),
            title = { Text(title) },
            text = { Text(text) },
            dismissButton = { TextButton(onClick = { question = null }) { Text(t("Cancel")) } },
            confirmButton = {
                val leave = {
                    question = null
                    act { onSignOut() }
                }
                if (risk == SignOutRisk.LAST_DEVICE) {
                    DangerTextButton(onClick = leave, modifier = Modifier.testTag("rules-sign-out-confirm")) { Text(t("Sign out anyway")) }
                } else {
                    TextButton(onClick = leave, modifier = Modifier.testTag("rules-sign-out-confirm")) { Text(t("Sign out")) }
                }
            },
        )
    }
}
