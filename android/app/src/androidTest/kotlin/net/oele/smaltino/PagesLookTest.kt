package net.oele.smaltino

import android.graphics.Bitmap
import android.graphics.Color
import android.util.Log
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.espresso.Espresso.closeSoftKeyboard
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import java.net.URLEncoder
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The lists, pages and dialogs keep the measures the three apps share (design step 10, the
 * sweep's section 0 and its Q1): one's own picture 8 from one's name in the list's bar, and
 * the pill they are in 8 past the name; on the account's page the picture 16 from the name;
 * a dialog's parts 16 apart (the status, deleting the account, reporting a room, a room's name
 * and topic); the new room's page 24 in, its parts 16 apart. Measured from where things
 * stand, each against what holds it; all of them told at the end, after the pictures. With
 * `-e smaltinoShots 1` each surface is kept as a picture in light, dark and black (`pages-…`),
 * the room list with a count of unread messages and a room's page with the mark that it is
 * end-to-end encrypted among them.
 */
@RunWith(AndroidJUnit4::class)
class PagesLookTest : AppTest() {
    @After
    fun asItWas() {
        app.runOnUiThread { Appearance.choose(app.activity, Brightness.SYSTEM) }
    }

    private val dp get() = instrumentation.targetContext.resources.displayMetrics.density

    /** What was measured and is not as wanted: told at the end. */
    private val wrong = mutableListOf<String>()

    /** A distance in px, measured as `what`, against the dp it is to be. */
    private fun measure(what: String, px: Float, wanted: Float) {
        val found = px / dp
        Log.i("smaltino-look", "$what: $found dp, wanted $wanted")
        if (abs(found - wanted) >= 1f) wrong += "$what: $found dp, not $wanted"
    }

    /** Measures something; where it cannot be (not found, not in sight), that is told at the end too. */
    private fun measuring(what: String, how: () -> Unit) {
        runCatching(how).onFailure { wrong += "$what: not measured ($it)" }
    }

    /**
     * Where the first node `matcher` finds stands, in the tree as it is laid out (or as merged:
     * a row that is one thing to touch, with its words in it).
     */
    private fun at(matcher: SemanticsMatcher, merged: Boolean = false): Rect =
        app.onAllNodes(matcher, useUnmergedTree = !merged).fetchSemanticsNodes().first().boundsInWindow

    /** The gap from the bottom of what `over` finds to the top of what `under` finds, against `wanted` dp. */
    private fun apart(what: String, over: SemanticsMatcher, under: SemanticsMatcher, wanted: Float) =
        measuring(what) { measure(what, at(under).top - at(over).bottom, wanted) }

    /** Pictures of the screen once it has come to rest, in light, dark and black. */
    private fun still(name: String) {
        app.waitForIdle()
        Thread.sleep(800)
        shotInEach("pages-$name")
    }

    private fun token(client: Client): String = JSONObject(client.session()).getString("access_token")

    private fun path(part: String): String = URLEncoder.encode(part, "UTF-8").replace("+", "%20")

    private var said = 0

    /** A message in `room`, as whoever `token` is. */
    private fun say(token: String, room: String, text: String) {
        val body = JSONObject().put("msgtype", "m.text").put("body", text)
        send("PUT", "/_matrix/client/v3/rooms/${path(room)}/send/m.room.message/pages-$run-${said++}", body, token)
    }

    /** A small picture for someone: a square of one colour. */
    private fun square(red: Int, green: Int, blue: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(red, green, blue)) }
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    private val inDialog = hasAnyAncestor(isDialog())

    /** Words as the unmerged tree has them, in a dialog. */
    private fun words(text: String) = hasText(text, substring = true) and inDialog

    @Test
    fun listsPagesAndDialogsKeepTheMeasuresTheAppsShare() {
        val pia = register("pia$run", "pia-secret-1")
        val ada = register("ada$run", "ada-secret-1")
        val adas = peer("ada$run", "ada-secret-1")
        runBlocking { adas.setDisplayName("Ada Vermeer") }
        // Her name before she signs in: the list's bar asks for it once, as it comes. (Over
        // plain HTTP, not as a device of hers that would vouch for itself and ask the app's
        // to be verified.)
        val login = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject().put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "pia$run"))
                    .put("password", "pia-secret-1"),
            ),
        ).getString("access_token")
        send("PUT", "/_matrix/client/v3/profile/${path(pia)}/displayname", JSONObject().put("displayname", "Pia Vermeer"), login)
        signIn("pia$run", "pia-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val mine = account.everyone().single()
        // (Her picture for the account's page, which asks when it opens.)
        runBlocking { mine.setAvatar("image/png", square(190, 80, 30)) }
        // A room of her own, end-to-end encrypted, with ada in it; and one of ada's with two
        // messages for pia to read.
        val kiln = runBlocking { mine.createRoom("Kiln club", listOf(ada), true, null) }
        val wheel = runBlocking { adas.createRoom("Wheel room", listOf(pia), false, null) }
        runBlocking { mine.joinRoom(wheel) }
        val adaToken = token(adas)
        say(adaToken, wheel, "The wheel is free")
        say(adaToken, wheel, "Until four")
        check(kiln.isNotEmpty())
        // An address it goes by, under its name in its info.
        val address = "#kiln$run:${pia.substringAfter(':')}"
        runBlocking { mine.setAddress(kiln, address) }

        // The list: a count of what waits, and one's own picture and name in its bar.
        waitFor("what waits in ada's room", hasText("Wheel room") and hasContentDescription(t("{unread} unread", "unread" to 2)))
        waitFor("her own room", hasText("Kiln club"))
        val me = hasTestTag("me")
        val myName = hasAnyAncestor(me) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Text)
        measuring("her name in the bar") {
            waitUntil("her name in the bar") {
                app.onAllNodes(myName, useUnmergedTree = true).fetchSemanticsNodes().any { node ->
                    node.config[SemanticsProperties.Text].any { it.text == "Pia Vermeer" }
                }
            }
        }
        still("rooms")
        // (Her name is the last of the words in the pill: a picture still to come shows her
        // initial in its place.)
        fun name() = app.onAllNodes(myName, useUnmergedTree = true).fetchSemanticsNodes().map { it.boundsInWindow }.maxBy { it.left }
        measuring("the list's bar: one's picture to one's name") {
            // (The picture is 32, at the pill's start.)
            measure("the list's bar: one's picture to one's name", name().left - at(me).left - 32f * dp, 8f)
        }
        measuring("the list's bar: the pill past one's name") {
            measure("the list's bar: the pill past one's name", at(me).right - name().right, 8f)
        }

        // A room's page, with the mark that it is end-to-end encrypted.
        app.onAllNodes(hasText("Kiln club") and hasClickAction()).onFirst().performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the way to the room's info", hasTestTag("room-title"))
        app.onNodeWithTag("room-title").performClick()
        waitFor("the room's info", hasText(t("Room info")))
        waitFor("the mark that it is encrypted", hasText(t("End-to-end encrypted")))
        waitFor("its address under its name", hasTestTag("info-address") and hasText(address))
        still("room-info")

        // Its name and topic, in a dialog (from the pencil in the bar): the fields 16 apart.
        app.onNodeWithTag("edit-room").performClick()
        waitFor("the field for the topic", hasTestTag("room-topic"))
        keyboardSettled()
        still("name-and-topic")
        apart("name and topic: the name's field to the topic's", hasTestTag("room-name"), hasTestTag("room-topic"), 16f)
        app.onAllNodes(hasText(t("Cancel")) and inDialog).onFirst().performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("room-topic")).fetchSemanticsNodes().isEmpty() }

        // Reporting it: the words 16 over the field.
        app.onNodeWithTag("report-room").performScrollTo().performClick()
        waitFor("the question", hasTestTag("report-room-reason"))
        keyboardSettled()
        still("report-room")
        apart("reporting a room: the words to the field", words(t("It is reported to those who run your server. Nobody in it is told.")), hasTestTag("report-room-reason"), 16f)
        app.onAllNodes(hasText(t("Cancel")) and inDialog).onFirst().performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("report-room-reason")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back")).performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // The account: one's own picture 16 from one's name.
        waitFor("the room list", me)
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("profile")
        val picture = hasContentDescription(t("Picture of {name}", "name" to "").trim(), substring = true)
        waitFor("her picture", picture)
        waitFor("the way to a status", hasTestTag("set-status"))
        still("account")
        measuring("the account: one's picture to one's name") {
            val drawn = at(picture)
            // (Her name beside the picture, not elsewhere on the page.)
            val name = app.onAllNodes(hasText("Pia Vermeer"), useUnmergedTree = true).fetchSemanticsNodes()
                .map { it.boundsInWindow }.first { it.left >= drawn.right && it.top < drawn.bottom && it.bottom > drawn.top }
            measure("the account: one's picture to one's name", name.left - drawn.right, 16f)
        }

        // A status, in a dialog: the field 16 over the words under it.
        app.onNodeWithTag("set-status").performScrollTo().performClick()
        waitFor("the field for a status", hasTestTag("status-text"))
        keyboardSettled()
        still("status")
        apart("the status: the field to the words under it", hasTestTag("status-text"), words(t("Everyone who shares a room with you can see your status. It is not encrypted.")), 16f)
        app.onAllNodes(hasText(t("Cancel")) and inDialog).onFirst().performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("status-text")).fetchSemanticsNodes().isEmpty() }

        // Deleting the account, asked once more: the words 16 over the password.
        app.onNodeWithTag("delete-account").performScrollTo().performClick()
        waitFor("the question", hasTestTag("delete-password"))
        keyboardSettled()
        still("delete-account")
        apart("deleting the account: the words to the password", words(t("This cannot be undone: nobody can sign in to it again, and its name cannot be used again. What you sent stays with those who received it.")), hasTestTag("delete-password"), 16f)
        app.onAllNodes(hasText(t("Cancel")) and inDialog).onFirst().performClick()
        waitUntil("the dialog gone") { app.onAllNodes(hasTestTag("delete-password")).fetchSemanticsNodes().isEmpty() }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()

        // A new room's page: 24 in, its parts 16 apart.
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        app.onNodeWithContentDescription(t("New chat, room or space")).performClick()
        waitFor("what the + starts", hasTestTag("start-room"))
        app.onNodeWithTag("start-room").performClick()
        waitFor("the room's name", hasTestTag("room-name"))
        closeSoftKeyboard()
        keyboardSettled()
        still("new-room")
        measuring("the new room: its field from the window's edge") {
            measure("the new room: its field from the window's edge", at(hasTestTag("room-name")).left, 24f)
        }
        measuring("the new room: the name's field to whether it is public") {
            val row = at(hasTestTag("public-room"), merged = true)
            measure("the new room: the name's field to whether it is public", row.top - at(hasTestTag("room-name")).bottom, 16f)
        }
        measuring("the new room: whether it is public to whether it is encrypted") {
            val row = at(hasText(t("End-to-end encrypted")) and hasClickAction(), merged = true)
            measure("the new room: whether it is public to whether it is encrypted", row.top - at(hasTestTag("public-room"), merged = true).bottom, 16f)
        }
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", me)

        assertTrue("${wrong.size} not as wanted:\n" + wrong.joinToString("\n"), wrong.isEmpty())
    }
}
