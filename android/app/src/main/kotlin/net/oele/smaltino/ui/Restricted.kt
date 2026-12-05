package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import net.oele.smaltino.t

/*
 * An account that the server's admin locked or suspended (the core's `restricted.rs`), as the
 * web's account.tsx and iOS's Restricted.swift show it.
 *
 * - Locked: nothing but signing out works until the lock is lifted. The app shows that in place
 *   of everything else, with the server's words where they say more, and a way to sign out.
 *   Nothing signs out by itself: the device keeps its session, and goes on where it was once
 *   the core sees the lock lifted.
 * - Suspended: reading, leaving, taking back one's own messages, verifying and signing out
 *   still work. A banner over the list says so, the composer's place says it in every
 *   conversation, and what would be refused (reacting, joining, inviting, changing the profile)
 *   is not offered, or answered with the same words.
 */

/** How wide the locked screen's words may run. */
private val LOCKED_WIDTH = 360.dp

/** Whether the account on screen is suspended: what others would see is not offered then. */
val LocalSuspended = compositionLocalOf { false }

/** What is said where something is held back because the account is suspended. */
fun suspendedWords(): String = t("Your account is suspended: you can read, but not send")

/** The banner over the room list while the account is suspended; in the composer's place with [Placement.Foot]. */
@Composable
fun SuspendedBanner(placement: Placement = Placement.Top) {
    Banner(Tone.Warning, suspendedWords(), Modifier.testTag("account-suspended"), icon = Drawing.Lock, placement = placement)
}

/**
 * Everything the app shows while the account is locked: what happened, the server's words
 * where it gave some of its own, and the one thing that works, signing out (asked once more
 * first: what this device holds of encrypted messages goes with it).
 */
@Composable
fun AccountLockedScreen(reason: String?, onSignOut: () -> Unit) {
    var asking by rememberSaveable { mutableStateOf(false) }
    var leaving by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().safeDrawingPadding().testTag("account-locked"), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = LOCKED_WIDTH).fillMaxWidth().padding(horizontal = Space.xl),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Space.l),
        ) {
            Icon(Drawing.Lock.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Space.xxxl))
            Text(
                t("Your account is locked"),
                style = MaterialTheme.typography.headlineSmall,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                t("The server's administrator has locked your account. This device keeps everything it holds, and goes on by itself once the account is unlocked."),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            reason?.let {
                Text(
                    t("The server says: {reason}", "reason" to it),
                    style = MaterialTheme.typography.bodyMedium,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.testTag("locked-reason"),
                )
            }
            Spacer(Modifier.height(Space.s))
            Button(onClick = { asking = true }, modifier = Modifier.testTag("locked-sign-out")) { Text(t("Sign out")) }
        }
    }
    if (asking) {
        AlertDialog(
            onDismissRequest = { if (!leaving) asking = false },
            title = { Text(t("Sign out?")) },
            text = { Text(t("Encrypted messages may not be readable when you sign in again, unless you have your recovery key.")) },
            confirmButton = {
                DangerTextButton(enabled = !leaving, onClick = {
                    leaving = true
                    onSignOut()
                }) { Text(if (leaving) t("Signing out…") else t("Sign out")) }
            },
            dismissButton = { TextButton(enabled = !leaving, onClick = { asking = false }) { Text(t("Cancel")) } },
        )
    }
}
