package net.oele.smaltino

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import java.net.URLEncoder
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject

/**
 * For tests of what a conversation shows of a room: the room and what is in it are made over
 * the API, as another device of its maker's would, before the app opens it.
 */
abstract class MadeRoomTest : AppTest() {
    protected fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    /** A token of the account's own, of a device without keys. */
    protected fun tokenOf(name: String, password: String): String = JSONObject(
        post(
            "/_matrix/client/v3/login",
            JSONObject().put("type", "m.login.password").put("identifier", JSONObject().put("type", "m.id.user").put("user", name)).put("password", password),
        ),
    ).getString("access_token")

    /** A room of whoever `token` belongs to, not encrypted, and what is put into it. */
    protected inner class MadeRoom(val name: String, private val token: String, invite: List<String> = emptyList()) {
        val id: String = JSONObject(
            send(
                "POST", "/_matrix/client/v3/createRoom",
                JSONObject().put("name", name).put("preset", "private_chat").put("invite", JSONArray(invite)), token,
            ),
        ).getString("room_id")
        private val base = "/_matrix/client/v3/rooms/${path(id)}"

        /** Sends `content` and returns its event ID. */
        fun send(content: JSONObject, by: String = token, type: String = "m.room.message"): String =
            JSONObject(send("PUT", "$base/send/$type/${UUID.randomUUID()}", content, by)).getString("event_id")

        fun say(words: String, by: String = token): String = send(JSONObject().put("msgtype", "m.text").put("body", words), by)

        /** Changes the room's state, and returns the event ID of the change. */
        fun change(type: String, content: JSONObject, key: String = "", by: String = token): String =
            JSONObject(send("PUT", "$base/state/$type/${path(key)}", content, by)).getString("event_id")

        fun state(type: String, content: JSONObject, key: String = "", by: String = token) {
            change(type, content, key, by)
        }

        fun pin(vararg events: String) = state("m.room.pinned_events", JSONObject().put("pinned", JSONArray(events.toList())))

        fun delete(event: String) {
            send("PUT", "$base/redact/${path(event)}/${UUID.randomUUID()}", JSONObject(), token)
        }

        fun join(by: String) {
            send("POST", "$base/join", JSONObject(), by)
        }
    }

    /** Opens a room from the list. */
    protected fun openRoom(name: String) {
        waitFor("$name in the list", hasText(name) and hasClickAction())
        app.onAllNodes(hasText(name) and hasClickAction()).onFirst().performClick()
        waitFor("the conversation $name", hasTestTag("composer"))
    }

    protected fun shown(what: SemanticsMatcher): Boolean = app.onAllNodes(what).fetchSemanticsNodes().isNotEmpty()

    /** How far down the window what [what] finds stands, once it stands still. */
    protected fun standsAt(said: String, what: SemanticsMatcher): Float =
        atRest(said) { app.onAllNodes(what).fetchSemanticsNodes().firstOrNull()?.boundsInWindow?.top ?: Float.NaN }
}
