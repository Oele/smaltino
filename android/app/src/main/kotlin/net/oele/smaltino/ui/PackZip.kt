package net.oele.smaltino.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import net.oele.smaltino.AppLock
import net.oele.smaltino.Client
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.Stage
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.ClientException
import net.oele.smaltino.t

internal class PackZip(val pending: String?, val choose: (String) -> Unit) {
    @Composable
    fun Personal(enabled: Boolean = true) {
        DrawnButton(
            Drawing.Download,
            if (pending == null) t("Save as ZIP") else t("Preparing ZIP…"),
            onClick = { choose("") },
            modifier = Modifier.testTag("personal-pack-save").semantics { liveRegion = LiveRegionMode.Polite },
            enabled = enabled && pending == null,
        )
    }
}

/**
 * One document picker per page, outside its lazy rows. Only the chosen pack's key
 * waits for the system's answer. Cancelling never starts a download, and a result
 * from another account or a page we have left cannot start one here.
 */
@Composable
internal fun rememberPackZip(client: Client, roomId: String, personal: Boolean): PackZip? {
    if (LocalParentalLock.current || appLocked()) return null
    return key(client, roomId, personal) {
        val context = LocalContext.current
        val account = (context.applicationContext as SmaltinoApplication).account
        val scope = rememberCoroutineScope()
        var pending by remember { mutableStateOf<String?>(null) }
        var writing by remember { mutableStateOf(false) }
        var failed by remember { mutableStateOf<String?>(null) }
        val again = t("Could not save this pack. Try again.")
        fun current() = scope.isActive && !AppLock.locked.value &&
            (account.stage.value as? Stage.SignedIn)?.client === client &&
            account.accountState.value !is AccountState.Locked && !client.parental().locked

        val picker = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/zip")) { uri ->
            val selected = pending ?: return@rememberLauncherForActivityResult
            if (writing) return@rememberLauncherForActivityResult
            if (uri == null || !current()) {
                pending = null
                return@rememberLauncherForActivityResult
            }
            writing = true
            scope.launch {
                try {
                    val bytes = client.exportEmojiZip(if (personal) null else roomId, selected)
                    if (!current()) return@launch
                    withContext(Dispatchers.IO) {
                        ensureActive()
                        if (!current()) return@withContext
                        checkNotNull(context.contentResolver.openOutputStream(uri, "wt")).use { stream ->
                            ensureActive()
                            if (current()) stream.write(bytes)
                        }
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    // (Trying again would end the same way where it is too large: the core says so.)
                    val problem = if (e is ClientException.PackTooLarge) errorWords(e) else again
                    backOnMain { if (current()) failed = problem }
                } finally {
                    backOnMain {
                        pending = null
                        writing = false
                    }
                }
            }
        }
        failed?.let { problem ->
            AlertDialog(
                onDismissRequest = { failed = null },
                text = { ErrorText(problem, urgent = true) },
                confirmButton = { TextButton(onClick = { failed = null }) { Text(t("Close")) } },
            )
        }
        PackZip(pending) { selected ->
            if (pending == null && current()) {
                pending = selected
                try {
                    picker.launch("emoji.zip")
                } catch (_: RuntimeException) {
                    pending = null
                    failed = again
                }
            }
        }
    }
}
