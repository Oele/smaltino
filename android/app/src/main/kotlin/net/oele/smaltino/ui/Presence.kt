package net.oele.smaltino.ui

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.ProfileChangesListener
import net.oele.smaltino.core.Presence
import net.oele.smaltino.core.Status
import net.oele.smaltino.t

// Whether someone is online, and when they were last active: asked of the server when it is
// shown, and again every minute while it is (sliding sync does not bring it). As on the web.

/** How present someone is: null until known, or where their server will not say. */
@Composable
fun presenceOf(client: Client, userId: String?): Presence? {
    val presence by produceState<Presence?>(null, client, userId) {
        value = null
        if (userId == null || userId == client.userId()) return@produceState
        while (true) {
            value = try {
                client.presenceOf(userId)
            } catch (_: ClientException) {
                null
            }
            delay(60_000)
        }
    }
    return presence
}

/** Someone's presence in a few words; null where there is nothing to say. */
fun presenceLine(context: Context, presence: Presence?, now: Long = System.currentTimeMillis()): String? = when (presence) {
    null -> null
    is Presence.Online -> t("Online")
    is Presence.Away -> t("Away")
    is Presence.Offline -> presence.lastActiveAgo?.let { t("Last seen {when}", "when" to recency(context, now - it.toLong())) }
}

/**
 * Someone's status (their own emoji and words, MSC4426): null until known, or where they
 * have none. Asked again when sync says their profile changed (where the server says so),
 * and every minute while shown (where it does not). (The core asks the server for a status
 * that was not there once, until their profile changes, or for ten minutes where the server
 * does not say so: `status.rs`.) As on the web.
 */
@Composable
fun statusOf(client: Client, userId: String?, again: Int = 0): Status? {
    val status by produceState<Status?>(null, client, userId, again) {
        value = null
        if (userId == null) return@produceState
        val asked = MutableStateFlow(0)
        val listening = client.subscribeProfileChanges(
            object : ProfileChangesListener {
                override fun onChange(users: List<String>) {
                    if (userId in users) asked.value += 1
                }
            },
        )
        try {
            coroutineScope {
                launch {
                    while (true) {
                        delay(60_000)
                        asked.value += 1
                    }
                }
                asked.collectLatest {
                    value = try {
                        client.statusOf(userId)
                    } catch (_: ClientException) {
                        null
                    }
                }
            }
        } finally {
            listening.close()
        }
    }
    return status
}

/** A status on one line: its emoji, then its words. */
fun statusLine(status: Status?): String? =
    status?.let { listOf(it.emoji, it.text).filter(String::isNotEmpty).joinToString(" ").ifEmpty { null } }
