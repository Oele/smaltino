package net.oele.smaltino.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay
import net.oele.smaltino.core.SignInWays
import net.oele.smaltino.backOnMain
import net.oele.smaltino.signInWays
import net.oele.smaltino.t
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
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.TextButton
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import net.oele.smaltino.Account
import net.oele.smaltino.Again
import net.oele.smaltino.ClientException
import net.oele.smaltino.Unread

/**
 * The sign-in form: a server, a name and a password. `notice` is said above the button (with
 * `noticeServer`, only while the form is for that server). With `again`, it signs in again as
 * the device of an account whose server ended its sign-in but
 * kept the device: its server and name are given, and cannot be changed; or the account is
 * signed out of here instead. With `unread`, it is for an account whose kept session could
 * not be read ([Unread]): read again when the user says, where it may be read later; signed
 * in to again, as a new device in its place; or signed out of here instead.
 */
@Composable
fun SignInScreen(
    account: Account,
    notice: String?,
    back: String? = null,
    again: Again? = null,
    unread: Unread? = null,
    noticeServer: String? = null,
) {
    // Only an ordinary sign-in may suggest the last server. Recovery uses the session's own
    // server when it could be read, even if the device's store could not be opened.
    var server by rememberSaveable {
        mutableStateOf(again?.server ?: if (unread != null) unread.server.orEmpty() else account.lastServer)
    }
    var username by rememberSaveable { mutableStateOf(again?.userId ?: unread?.userId ?: "") }
    var password by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    // How the server that is typed signs people in, once it has said: asked when the
    // typing has stopped for a moment. Until then, and for a server that cannot be asked,
    // the form is the one for a password.
    val asked = server.trim()
    // What went wrong with a try from here is said until the form is for another server. `notice`
    // is said until a try is made, and one of a server's page only at that server: the browser
    // may come back once another is typed.
    var problem by remember(asked) { mutableStateOf<String?>(null) }
    var showNotice by remember(notice, noticeServer) { mutableStateOf(true) }
    val message = notice?.takeIf { showNotice && (noticeServer == null || noticeServer == asked) } ?: problem
    LaunchedEffect(asked, noticeServer) {
        if (noticeServer != null && noticeServer != asked) account.dismissBrowserNotice(noticeServer)
    }
    // (Asked anew when the field comes back to a server it had before.)
    var ways by remember(asked) { mutableStateOf<SignInWays?>(null) }
    LaunchedEffect(asked) {
        if (asked.isEmpty()) return@LaunchedEffect
        delay(700)
        try {
            val found = signInWays(asked)
            backOnMain { ways = found }
        } catch (_: ClientException) {
            // Asked again when the name changes; the sign-in itself will say what is wrong.
        }
    }
    val known = ways
    // Whether the server lets people make an account at its own page. (Not in place of an
    // account that is here already.)
    val canCreate = again == null && unread == null && known?.browser == true && known.create
    // At the server's own page, where the server offers nothing else.
    val throughBrowser = known != null && (known.browser || known.sso)
    // (An account that signed in at the server's page signs in again there.)
    val inBrowser = (throughBrowser && known?.password == false) || again?.oauth == true
    val complete = server.isNotBlank() && (inBrowser || (username.isNotBlank() && password.isNotEmpty()))

    /** Opens the server's own page in the browser, to sign in or (with `signup`) to make an account; it comes back to this app. */
    fun signInInBrowser(signup: Boolean = false) {
        if (busy) return
        busy = true
        problem = null
        showNotice = false
        scope.launch {
            try {
                val page = account.signInInBrowser(asked, sso = known?.browser != true, again = again, signup = signup)
                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(page)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            } catch (e: ClientException) {
                problem = e.message
            } catch (e: ActivityNotFoundException) {
                problem = t("There is no browser on this device to open the server's sign-in page with.")
            }
            // The form is there to be used again if the browser is left without signing in.
            busy = false
        }
    }

    fun submit() {
        if (inBrowser) return signInInBrowser()
        if (busy || !complete) return
        busy = true
        problem = null
        showNotice = false
        scope.launch {
            try {
                if (again != null) account.signInAgain(again, password) else account.signIn(server.trim(), username.trim(), password)
            } catch (e: ClientException) {
                problem = e.message
                busy = false
            }
        }
    }

    // Names and addresses are written as they are: no capitals, no corrections.
    val plain = KeyboardOptions(
        capitalization = KeyboardCapitalization.None,
        autoCorrectEnabled = false,
        imeAction = ImeAction.Next,
    )
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 360.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.l),
        ) {
            Text("Smaltino", style = MaterialTheme.typography.headlineMedium, color = MaterialTheme.colorScheme.primary)
            // A server that has its own sign-in page says so under its field.
            TextInput(
                server,
                { server = it },
                Modifier.fillMaxWidth().testTag("server"),
                label = t("Server"),
                placeholder = "example.org",
                supporting = if (inBrowser) {
                    t("This server has its own sign-in page. It opens in the browser; your password is typed there, not here.")
                } else {
                    null
                },
                keyboard = plain.copy(keyboardType = KeyboardType.Uri),
                readOnly = again != null || busy,
            )
            if (!inBrowser || again != null) {
                TextInput(
                    username,
                    { username = it },
                    Modifier.fillMaxWidth().testTag("username"),
                    label = t("Username"),
                    keyboard = plain,
                    readOnly = again != null,
                )
            }
            if (!inBrowser) {
                TextInput(
                    password,
                    { password = it },
                    Modifier.fillMaxWidth().testTag("password"),
                    label = t("Password"),
                    kind = FieldKind.Password,
                    keyboard = KeyboardOptions(imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = { submit() }),
                )
            }
            message?.let { ErrorText(it, urgent = true) }
            Button(onClick = ::submit, enabled = complete && !busy, modifier = Modifier.fillMaxWidth()) {
                Text(
                    when {
                        busy -> t("Signing in…")
                        inBrowser -> t("Sign in at {server}", "server" to server.trim())
                        else -> t("Sign in")
                    },
                )
            }
            // Read again, where it may be read now: the keystore failed for a while, say.
            if (unread != null && !unread.lost) {
                TextButton(
                    onClick = {
                        busy = true
                        problem = null
                        showNotice = false
                        scope.launch {
                            account.readAgain(unread.userId)
                            // (Still here: it could not be read this time either, and stays kept.)
                            showNotice = true
                            busy = false
                        }
                    },
                    enabled = !busy,
                    modifier = Modifier.fillMaxWidth().testTag("read-again"),
                ) {
                    Text(t("Try again"))
                }
            }
            if (throughBrowser && known?.password == true && again?.oauth != true) {
                TextButton(onClick = { signInInBrowser() }, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
                    Text(t("Sign in at the server's own page instead"))
                }
            }
            if (canCreate) {
                OutlinedButton(
                    onClick = { signInInBrowser(signup = true) },
                    enabled = !busy,
                    modifier = Modifier.fillMaxWidth().testTag("create-account"),
                ) {
                    Text(t("Create account"))
                }
            }
            // With a QR code shown by a device signed in already (or, where the server signs in
            // through OAuth 2.0, one shown here): as a new device, so not to sign in again.
            var byQr by remember { mutableStateOf(false) }
            if (again == null) {
                TextButton(onClick = { byQr = true }, enabled = !busy, modifier = Modifier.fillMaxWidth().testTag("sign-in-qr")) {
                    Text(t("Sign in with a QR code"))
                }
            }
            if (byQr) QrSignInDialog(server.trim().takeIf { known?.browser == true }) { byQr = false }
            // Or not again: the account let go of here, with what its device kept.
            val forgotten = again?.userId ?: unread?.userId
            if (forgotten != null) {
                TextButton(
                    onClick = {
                        busy = true
                        scope.launch { account.forgetWaiting(forgotten) }
                    },
                    enabled = !busy,
                    modifier = Modifier.fillMaxWidth().testTag("sign-out-instead"),
                ) {
                    Text(t("Sign out instead"))
                }
            }
            // Come here to add an account: the way back to the one that was on screen.
            if (back != null) {
                TextButton(onClick = { account.show(back) }, enabled = !busy, modifier = Modifier.fillMaxWidth().testTag("back-to-account")) {
                    Text(t("Back to {name}", "name" to back))
                }
            }
        }
    }
}
