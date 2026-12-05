package net.oele.smaltino.ui

import android.content.Context
import android.content.ContextWrapper
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import net.oele.smaltino.AppLock
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.Stage
import net.oele.smaltino.t

/** The activity a composable stands in, for the fingerprint's prompt. */
private fun Context.activity(): FragmentActivity? = when (this) {
    is FragmentActivity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** Whether this phone can open the lock with a fingerprint (or a face) it knows. */
fun fingerprintReady(context: Context): Boolean =
    BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

/** Asks Android for the fingerprint; the right one opens the app. */
private fun askFingerprint(context: Context) {
    val activity = context.activity() ?: return
    val prompt = BiometricPrompt(
        activity,
        ContextCompat.getMainExecutor(activity),
        object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = AppLock.unlock()
        },
    )
    prompt.authenticate(
        BiometricPrompt.PromptInfo.Builder()
            .setTitle(t("Unlock smaltino"))
            .setNegativeButtonText(t("Use the code"))
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .build(),
    )
}

/**
 * What the app shows while it is locked, in place of everything else: the code, or the
 * fingerprint (asked at once where it is used), and a way out for a forgotten code.
 */
@Composable
fun LockScreen() {
    val context = LocalContext.current
    val account = (context.applicationContext as SmaltinoApplication).account
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var forgetting by remember { mutableStateOf(false) }
    val fingerprint = AppLock.fingerprint && fingerprintReady(context)
    LaunchedEffect(Unit) { if (fingerprint) askFingerprint(context) }
    fun tryIt(typed: String) {
        when (val tried = AppLock.tryCode(context, typed)) {
            AppLock.Tried.Right -> Unit
            is AppLock.Tried.Wrong -> problem = t("That is not the code. {n} more tries before a wait.", "n" to tried.left)
            is AppLock.Tried.Wait -> problem = t("Too many wrong codes: try again in {seconds} seconds.", "seconds" to tried.seconds)
        }
        code = ""
    }
    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(Space.xl).testTag("app-locked"),
        verticalArrangement = Arrangement.spacedBy(Space.l, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(t("smaltino is locked"), style = MaterialTheme.typography.headlineSmall)
        // The last digit tries the code at once; a wrong one is the field's error.
        TextInput(
            code,
            { typed ->
                code = typed
                if (code.length == AppLock.DIGITS) tryIt(code)
            },
            Modifier.widthIn(max = 280.dp).fillMaxWidth().focusedAtOnce().testTag("lock-code"),
            label = t("Code"),
            error = problem,
            urgent = true,
            kind = FieldKind.Code(AppLock.DIGITS, hidden = true),
        )
        if (fingerprint) {
            OutlinedButton(onClick = { askFingerprint(context) }) { Text(t("Use the fingerprint")) }
        }
        TextButton(onClick = { forgetting = true }, modifier = Modifier.testTag("lock-forgotten")) { Text(t("Forgot the code?")) }
    }
    if (forgetting) {
        AlertDialog(
            onDismissRequest = { forgetting = false },
            title = { Text(t("Sign out of every account here?")) },
            text = {
                Text(t("Without the code smaltino cannot be opened. Signing out takes the lock away with the accounts; your messages come back when you sign in again with your recovery key."))
            },
            confirmButton = {
                DangerTextButton(
                    onClick = {
                        forgetting = false
                        scope.launch {
                            while (account.stage.value is Stage.SignedIn) account.signOut()
                            AppLock.clear(context)
                        }
                    },
                    modifier = Modifier.testTag("lock-sign-out"),
                ) { Text(t("Sign out")) }
            },
            dismissButton = { TextButton(onClick = { forgetting = false }) { Text(t("Cancel")) } },
        )
    }
}

/** The lock in the settings: on with a new code, off after the code; the fingerprint beside it. */
@Composable
fun AppLockSetting() {
    val context = LocalContext.current
    var setting by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    // Rows of a card of rows, each a switch that the whole row turns (Setting, in Account.kt).
    Setting(
        t("App lock"),
        if (AppLock.on) {
            t("On: smaltino asks for its code when it is opened, and when it comes back after more than a minute away.")
        } else {
            t("Off: whoever has this device unlocked can read your conversations.")
        },
        AppLock.on,
        "app-lock",
    ) { if (it) setting = true else removing = true }
    if (AppLock.on && fingerprintReady(context)) {
        ListRow(
            t("Open it with the fingerprint too"),
            Modifier.outset().testTag("app-lock-fingerprint"),
            trailing = Trailing.Switch(AppLock.fingerprint) { AppLock.chooseFingerprint(context, it) },
            wrap = true,
        )
    }
    if (setting) {
        NewLockCode(onDone = { setting = false })
    }
    if (removing) {
        var code by remember { mutableStateOf("") }
        var wrong by remember { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = { removing = false },
            title = { Text(t("Take the lock away?")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    LockCodeField(code, "lock-remove-code", error = t("That is not the code.").takeIf { wrong }) { code = it }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = code.length == AppLock.DIGITS,
                    onClick = {
                        if (AppLock.matches(context, code)) {
                            AppLock.clear(context)
                            removing = false
                        } else {
                            wrong = true
                            code = ""
                        }
                    },
                    modifier = Modifier.testTag("lock-remove"),
                ) { Text(t("Take away")) }
            },
            dismissButton = { TextButton(onClick = { removing = false }) { Text(t("Cancel")) } },
        )
    }
}

/** A field for the lock's code: digits only, hidden as they are typed. */
@Composable
private fun LockCodeField(code: String, tag: String, error: String? = null, onChange: (String) -> Unit) {
    // A wrong code, said under the field, the field marked in error.
    TextInput(
        code,
        onChange,
        Modifier.fillMaxWidth().focusedAtOnce().testTag(tag),
        label = t("A code of {n} digits", "n" to AppLock.DIGITS),
        error = error,
        urgent = true,
        kind = FieldKind.Code(AppLock.DIGITS, hidden = true),
    )
}

/** Choosing the lock's code: typed, then typed again; two that differ lead back to the first. */
@Composable
private fun NewLockCode(onDone: () -> Unit) {
    val context = LocalContext.current
    var first by remember { mutableStateOf<String?>(null) }
    var code by remember { mutableStateOf("") }
    var differed by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text(if (first == null) t("Choose a code") else t("Type the code again")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                Text(t("{n} digits that only you know: smaltino asks for them to be opened.", "n" to AppLock.DIGITS))
                androidx.compose.runtime.key(first) {
                    LockCodeField(
                        code,
                        if (first == null) "lock-new-code" else "lock-new-code-again",
                        error = t("The two were not the same: choose it again.").takeIf { differed },
                    ) { code = it }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = code.length == AppLock.DIGITS,
                onClick = {
                    val chosen = first
                    when {
                        chosen == null -> {
                            first = code
                            differed = false
                        }
                        chosen == code -> {
                            AppLock.set(context, code)
                            onDone()
                        }
                        else -> {
                            first = null
                            differed = true
                        }
                    }
                    code = ""
                },
                modifier = Modifier.testTag("lock-next"),
            ) { Text(if (first == null) t("Next") else t("Lock")) }
        },
        dismissButton = { TextButton(onClick = onDone) { Text(t("Cancel")) } },
    )
}
