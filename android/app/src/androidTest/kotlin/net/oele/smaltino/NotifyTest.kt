package net.oele.smaltino

import android.Manifest
import android.app.Activity
import android.app.Instrumentation
import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import org.xmlpull.v1.XmlPullParser
import org.json.JSONArray
import org.json.JSONObject
import java.net.URLEncoder
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.Role as Kind
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.onRoot
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.Brightness
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.lifecycle.Lifecycle
import androidx.test.espresso.intent.Intents
import androidx.test.espresso.intent.matcher.IntentMatchers.hasAction
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.core.EventBody
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import android.os.Bundle
import net.oele.smaltino.core.Notifying
import net.oele.smaltino.core.Role
import net.oele.smaltino.core.SyncState
import org.junit.After
import org.junit.Assume.assumeTrue
import androidx.compose.ui.semantics.getOrNull
import net.oele.smaltino.ui.SettingsPage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.IdentityReset
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.Verification

/**
 * What is said while the app is in the background is announced, and leads to its room; while
 * it is in front too, but for the conversation on screen, as in Element X.
 */
@RunWith(AndroidJUnit4::class)
class NotifyTest : AppTest() {
    private val context get() = instrumentation.targetContext
    private val manager get() = context.getSystemService(NotificationManager::class.java)

    /** What Android shows for the app right now: title and text of each notification. */
    private fun shown(): List<Pair<String?, String?>> = manager.activeNotifications.map {
        val said = it.notification.extras
        said.getCharSequence(Notification.EXTRA_TITLE)?.toString() to said.getCharSequence(Notification.EXTRA_TEXT)?.toString()
    }

    /**
     * Whether a notification shows the conversation of `room` with `text` from `sender` last:
     * a message's notification is a conversation (MessagingStyle), whose title Android makes
     * itself from the room and the sender.
     */
    private fun holds(room: String, sender: String, text: String): Boolean = manager.activeNotifications.any { shown ->
        val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(shown.notification) ?: return@any false
        val last = style.messages.lastOrNull() ?: return@any false
        style.conversationTitle?.toString() == room && last.person?.name?.toString() == sender && last.text.toString() == text
    }

    @Before
    fun allowed() {
        // What the user would be asked, from Android 13 on.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        manager.cancelAll()
    }

    @After
    fun notStaying() {
        // Not left on for the tests that follow.
        Built.staying?.want(context, false)
        Resting.after = 30_000
    }

    @Test
    fun aMessageWhileTheAppIsInTheBackgroundIsAnnounced() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pam = peer("pam$run", "pam-secret-1")
        val proxy = InstrumentationRegistry.getArguments().getString("smaltinoProxy")
        signIn("ole$run", "ole-secret-1", proxy ?: lab)
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { pam.createRoom("Wheel", listOf(ole), true, null) }
        waitFor("the invitation in the list", hasText("Wheel"))
        // In front, with the list on screen, the invitation is announced; opened, it is gone.
        waitUntil("the invitation announced") { (t("{who} invited you", "who" to "pam$run") to t("to {room}", "room" to "Wheel")) in shown() }
        app.onNodeWithText("Wheel").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        waitUntil("the invitation's announcement gone, opened") { shown().isEmpty() }
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        val pams = runBlocking {
            pam.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = Unit
                },
            )
        }.kept()

        // In front with the list on screen, a message is announced as well: who and where,
        // and what. (No conversation is on screen to show it.)
        runBlocking { pams.sendText("is anyone there?") }
        waitFor("the message in the list", hasText("is anyone there?", substring = true))
        waitUntil("the announcement, in front") { holds("Wheel", "pam$run", "is anyone there?") }

        // Behind something else, it announces what comes as well.
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        runBlocking { pams.sendText("the wheel is free") }
        waitUntil("the announcement") { holds("Wheel", "pam$run", "the wheel is free") }

        // A touch on it brings the app back, at that room; and it is gone.
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        app.activityRule.scenario.onActivity {
            it.startActivity(
                Notifier.opening(it)
                    .putExtra(Notifier.ROOM, room)
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            )
        }
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("the announced message in it", hasText("the wheel is free"))
        waitUntil("the announcement gone") { shown().isEmpty() }

        // Away again with the room still open, and back without a touch on what was
        // announced, as by the app's icon: the message is on screen, the announcement gone.
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        runBlocking { pams.sendText("still free") }
        waitUntil("the second announcement") { holds("Wheel", "pam$run", "still free") }
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("the second message on screen", hasText("still free"))
        waitUntil("the second announcement gone") { shown().isEmpty() }

        // Read on another device while this one is away, from the room list: gone as well.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        waitFor("the room list", hasContentDescription(t("New chat, room or space")))
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        runBlocking { pams.sendText("last call") }
        waitUntil("the third announcement") { holds("Wheel", "pam$run", "last call") }
        val elsewhere = peer("ole$run", "ole-secret-1")
        // Asked again until that device has the room and the message in it.
        waitUntil("the third announcement gone, read elsewhere") {
            runBlocking { runCatching { elsewhere.markRoomUnread(room, false) } }
            shown().isEmpty()
        }

        // Answered from the notification, the app still away: the words reach the room, and
        // the notification goes. As Android's own field would, the words are put into the
        // intent of the action "Reply".
        val atPam = AtomicReference<List<TimelineItem>>(emptyList())
        val pamsView = runBlocking {
            pam.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) = atPam.set(items)
                },
            )
        }.kept()
        fun action(title: String): Notification.Action =
            manager.activeNotifications.first { it.id == room.hashCode() }.notification.actions.first { it.title.toString() == title }
        runBlocking { pams.sendText("tea?") }
        waitUntil("the fourth announcement") { holds("Wheel", "pam$run", "tea?") }
        // A conversation, as Android Auto reads it out in the car: what is still unread of
        // the room, each message with who sent it, under the room's name.
        runBlocking { pams.sendText("with honey?") }
        waitUntil("the next one with it") { holds("Wheel", "pam$run", "with honey?") }
        val held = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(
            manager.activeNotifications.first { it.id == room.hashCode() }.notification,
        )!!
        assertEquals(listOf("tea?", "with honey?"), held.messages.map { it.text.toString() })
        assertEquals(listOf("pam$run", "pam$run"), held.messages.map { it.person?.name.toString() })
        assertEquals("Wheel", held.conversationTitle.toString())
        assertTrue("a room of more than two", held.isGroupConversation)
        // Answered (with words) and marked as read in the background, as a car asks for it.
        val actions = manager.activeNotifications.first { it.id == room.hashCode() }.notification.let { shownNow ->
            (0 until NotificationCompat.getActionCount(shownNow)).map { NotificationCompat.getAction(shownNow, it)!! }
        }
        assertEquals(
            listOf(NotificationCompat.Action.SEMANTIC_ACTION_REPLY, NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ),
            actions.map { it.semanticAction },
        )
        assertTrue("a field for the answer", actions[0].remoteInputs?.isNotEmpty() == true)
        assertFalse("nothing opened", actions.any { it.showsUserInterface })
        val reply = action(t("Reply"))
        val filled = Intent()
        android.app.RemoteInput.addResultsToIntent(reply.remoteInputs, filled, Bundle().apply { putCharSequence("words", "yes, please") })
        val previousRead = action(t("Mark as read")).actionIntent
        val client = account.everyone().single()
        // The server accepts the reply, and sync delivers it, while the HTTP response is
        // still on its way back to Android. A new message can arrive in that interval.
        val hold = proxy?.let {
            val rule = JSONObject().put("action", "hold").put("method", "PUT").put("path", "/send/m[.]room[.](encrypted|message)/")
                .put("token", JSONObject(client.session()).getString("access_token"))
            JSONObject(send("POST", "/_proxy/rules", rule, null, it)).getInt("id")
        }
        val replied = CountDownLatch(1)
        try {
            reply.actionIntent.send(context, 0, filled, { _, _, _, _, _ -> replied.countDown() }, null)
            waitUntil("the answer at pam") {
                atPam.get().any { (it as? TimelineItem.Event)?.let { event -> (event.body as? EventBody.Text)?.text } == "yes, please" }
            }
            if (proxy != null && hold != null) {
                waitUntil("the reply accepted and its HTTP response held") {
                    val rules = JSONArray(send("GET", "/_proxy/rules", "", null, proxy))
                    (0 until rules.length()).map(rules::getJSONObject).any { it.getInt("id") == hold && it.getInt("holding") > 0 }
                }
            }
            waitUntil("the fourth announcement gone") { shown().isEmpty() }
            runBlocking { pams.sendText("milk?") }
            waitUntil("the fifth announcement") { holds("Wheel", "pam$run", "milk?") }
        } finally {
            if (proxy != null && hold != null) send("DELETE", "/_proxy/rules/$hold", "", null, proxy)
        }
        // The next message must join the one that arrived while the reply was completing.
        fun checkConversation(vararg expected: String) {
            val messages = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(of(room)!!)!!.messages
            assertEquals(expected.toList(), messages.map { it.text.toString() })
            assertEquals(expected.toList(), runBlocking { client.unreadMessages(room, 10u).map { it.text } })
        }
        assertTrue("the reply action finished", replied.await(10, TimeUnit.SECONDS))
        checkConversation("milk?")
        // Reading the same room as a different account must leave Ole's notification alone.
        instrumentation.runOnMainSync { (context.applicationContext as SmaltinoApplication).notifier.seen(room, pam.userId()) }
        runBlocking { pams.sendText("and sugar?") }
        waitUntil("the next announcement") { holds("Wheel", "pam$run", "and sugar?") }
        checkConversation("milk?", "and sugar?")

        // An action kept from a preceding notification (for example by a watch) marks only
        // what was shown then. The new messages stay unread and in the conversation.
        val read = CountDownLatch(1)
        previousRead.send(context, 0, null, { _, _, _, _, _ -> read.countDown() }, null)
        assertTrue("the preceding read action finished", read.await(10, TimeUnit.SECONDS))
        runBlocking { pams.sendText("two lumps?") }
        waitUntil("the last announcement") { holds("Wheel", "pam$run", "two lumps?") }
        checkConversation("milk?", "and sugar?", "two lumps?")
        action(t("Mark as read")).actionIntent.send()
        waitUntil("the last announcement gone, read") { shown().isEmpty() && runBlocking { client.unreadMessages(room, 10u).isEmpty() } }
        pamsView.close()
        pams.close()
    }

    /**
     * An answer from a notification that the server refuses (a room where only moderators
     * write) is said in the room's notification, as a message of the app's own after what
     * that showed, under the room's name and with its actions: Android Auto pops that up and
     * reads it out in the car as a message (scripts/auto-test.py, case i). In words of the
     * app's, with the server's after them; never the refusal as the core passes it on
     * ("[403 / M_FORBIDDEN] …"). A touch on "Mark as read" there takes it away.
     */
    @Test
    fun anAnswerTheServerRefusesIsSaidInTheConversation() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pam = peer("pam$run", "pam-secret-1")
        val room = runBlocking { pam.createRoom("Notices", listOf(ole), false, null) }
        joinedBefore("ole$run", "ole-secret-1", room)
        runBlocking { pam.roomSettings(room).levels.let { pam.setLevels(room, it, it.copy(say = Role.MODERATOR)) } }
        signIn("ole$run", "ole-secret-1")
        waitFor("the room in the list", hasText("Notices"))
        // Staying connected, where the build has it, as a person who wants notifications
        // without push does: its notification beside a message's.
        Built.staying?.let { staying ->
            staying.want(context, true)
            waitUntil("staying connected") { shown().any { it.first == t("Smaltino stays connected") } && staying.running.value }
        }
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        val notices = timeline(pam, room)
        runBlocking { notices.sendText("the kiln is closed on Monday") }
        waitUntil("the announcement") { holds("Notices", "pam$run", "the kiln is closed on Monday") }
        // Android bundles two ungrouped notifications of an app under a summary of its own
        // making, without actions, which Android Auto complains of: staying connected is in
        // a group of its own, and the message is not bundled with it.
        if (Built.staying != null) {
            Thread.sleep(2_000)
            val summaries = manager.activeNotifications.filter { it.notification.flags and Notification.FLAG_GROUP_SUMMARY != 0 }
            val listed = instrumentation.uiAutomation.executeShellCommand("dumpsys notification --noredact").let { out ->
                android.os.ParcelFileDescriptor.AutoCloseInputStream(out).bufferedReader().readText()
            }.split(Regex("\n(?=\\s*NotificationRecord\\()")).filter { "pkg=${context.packageName}" in it }
            val bundled = listed.filter { "ranker_group" in it || "g:Aggregate" in it }
            assertTrue(
                "Android's own summary of the app's notifications: ${summaries.map { it.tag to it.groupKey }}; ${bundled.map { it.lineSequence().first() }}",
                summaries.isEmpty() && bundled.isEmpty(),
            )
        }

        fun action(title: String): Notification.Action =
            of(room)!!.actions.first { it.title.toString() == title }
        val filled = Intent()
        val reply = action(t("Reply"))
        android.app.RemoteInput.addResultsToIntent(reply.remoteInputs, filled, Bundle().apply { putCharSequence("words", "and Tuesday?") })
        val replied = CountDownLatch(1)
        reply.actionIntent.send(context, 0, filled, { _, _, _, _, _ -> replied.countDown() }, null)
        assertTrue("the reply action finished", replied.await(10, TimeUnit.SECONDS))
        val refused = t("Your answer was not sent: you may not write in this conversation.")
        fun last() = of(room)?.let { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it) }?.messages?.lastOrNull()
        waitUntil("the refusal said in the conversation: ${allSaid()}") { last()?.text?.toString()?.startsWith(refused) == true }
        val said = last()!!
        val held = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(of(room)!!)!!
        assertEquals("said by the app", "Smaltino", said.person?.name?.toString())
        assertEquals("what was shown before it, then the refusal", listOf("the kiln is closed on Monday", said.text.toString()), held.messages.map { it.text.toString() })
        assertEquals("under the room's name", "Notices", held.conversationTitle?.toString())
        val words = said.text.toString().removePrefix(refused).trim()
        assertTrue("the server's words after the app's: $words", words.startsWith(t("The server said: {words}", "words" to "").trim()) && words.length > 20)
        assertFalse("the refusal as the core passes it on: ${allSaid()}", allSaid().contains("M_FORBIDDEN") || allSaid().contains("[403"))
        assertEquals("one notification for the room", 1, manager.activeNotifications.count { it.notification.extras.getString(Notifier.ROOM) == room })
        // With the actions of a message, as Android Auto needs to take it as one.
        val actions = of(room)!!.let { shownNow -> (0 until NotificationCompat.getActionCount(shownNow)).map { NotificationCompat.getAction(shownNow, it)!! } }
        assertEquals(
            listOf(NotificationCompat.Action.SEMANTIC_ACTION_REPLY, NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ),
            actions.map { it.semanticAction },
        )
        val token = JSONObject(pam.session()).getString("access_token")
        val inRoom = send("GET", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/messages?dir=b&limit=20", "", token)
        assertFalse("the answer in the room: $inRoom", inRoom.contains("and Tuesday?"))
        action(t("Mark as read")).actionIntent.send()
        waitUntil("the refusal gone, read") { of(room) == null }
        notices.close()
    }

    /**
     * In front, as in Element X: what comes in the conversation on screen is not announced,
     * the user sees it there; what comes for another room is, and a touch on it leads there.
     */
    @Test
    fun inFrontAnotherRoomIsAnnouncedNotTheConversationOnScreen() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pam = peer("pam$run", "pam-secret-1")
        val kiln = runBlocking { pam.createRoom("Kiln", listOf(ole), true, null) }
        val glaze = runBlocking { pam.createRoom("Glaze", listOf(ole), true, null) }
        joinedBefore("ole$run", "ole-secret-1", kiln, glaze)
        signIn("ole$run", "ole-secret-1")
        waitFor("the Kiln in the list", hasText("Kiln"))
        waitFor("the Glaze in the list", hasText("Glaze"))
        val inKiln = timeline(pam, kiln)
        val inGlaze = timeline(pam, glaze)
        fun shownFor(room: String) = manager.activeNotifications.any { it.id == room.hashCode() }

        // The Kiln on screen: what Pam writes there shows, and is not announced. What she
        // writes in the Glaze is: who and where, and what.
        app.onNodeWithText("Kiln").performClick()
        waitFor("the Kiln's conversation", hasTestTag("composer"))
        runBlocking { inKiln.sendText("the kiln is hot") }
        waitFor("the Kiln's message on screen", hasText("the kiln is hot"))
        runBlocking { inGlaze.sendText("the glaze is mixed") }
        waitUntil("the Glaze's message announced") { holds("Glaze", "pam$run", "the glaze is mixed") }
        assertFalse("the conversation on screen announced: ${shown()}", shownFor(kiln))

        // Touched, the announcement leads to the Glaze, and goes.
        manager.activeNotifications.first { it.id == glaze.hashCode() }.notification.contentIntent.send()
        waitFor("the Glaze's message on screen", hasText("the glaze is mixed"))
        waitUntil("the Glaze's announcement gone") { !shownFor(glaze) }

        // Now the Kiln is the other room: what comes there is announced, and the Glaze's is not.
        runBlocking { inGlaze.sendText("three coats") }
        waitFor("the Glaze's second message on screen", hasText("three coats"))
        runBlocking { inKiln.sendText("cone six") }
        waitUntil("the Kiln's message announced") { holds("Kiln", "pam$run", "cone six") }
        assertFalse("the conversation on screen announced: ${shown()}", shownFor(glaze))
        inKiln.close()
        inGlaze.close()
    }

    /**
     * An answer from the notification of somebody the user had verified, whose identity changed
     * since, is not sent: the notification says so, and why, and the conversation has it nowhere.
     */
    @Test
    fun anAnswerToSomeoneVerifiedWithANewIdentityIsRefusedInTheNotification() {
        val ida = register("ida$run", "ida-secret-1")
        register("jan$run", "jan-secret-1")
        val jan = peer("jan$run", "jan-secret-1")
        val hisSecurity = AtomicReference<Security?>(null)
        val hisVerification = AtomicReference<Verification>(Verification.Idle)
        listOf(
            jan.subscribeSecurity(object : SecurityListener {
                override fun onChange(security: Security) = hisSecurity.set(security)
            }),
            jan.subscribeVerification(object : VerificationListener {
                override fun onChange(verification: Verification) = hisVerification.set(verification)
            }),
        ).kept()
        waitUntil("jan's device to vouch for itself") { hisSecurity.get()?.device == DeviceTrust.VERIFIED }
        val talk = runBlocking { jan.startDirectChat(ida) }
        val atJan = AtomicReference<List<TimelineItem>>(emptyList())
        val jans = runBlocking {
            jan.openTimeline(talk, object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = atJan.set(items)
            })
        }.kept()
        signIn("ida$run", "ida-secret-1")
        waitFor("this device vouching for itself", hasText(t("If you lose this device now, your message history is lost with it.")))
        val invitation = hasText(t("Invitation from {name}", "name" to "jan$run"), substring = true)
        waitFor("the invitation", invitation)
        app.onNode(invitation).performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))

        // The two verify each other, from the conversation's info.
        app.onNodeWithTag("room-title").performClick()
        waitFor("the way to verify jan", hasTestTag("verify-direct"))
        app.onNodeWithTag("verify-direct").performClick()
        waitUntil("the request at jan") { hisVerification.get() is Verification.Requested }
        runBlocking { jan.acceptVerification() }
        toTheEmoji()
        waitUntil("the emoji at jan") { hisVerification.get() is Verification.Comparing }
        app.onNodeWithText(t("They match")).performScrollTo().performClick()
        runBlocking { jan.confirmVerification() }
        waitFor("the outcome", hasText(t("Done: you and {name} have verified each other.", "name" to "jan$run")))
        app.onNodeWithText(t("Continue")).performScrollTo().performClick()
        waitFor("the conversation again", hasTestTag("composer"))

        // He starts over with a new identity, and writes while the app is behind something else.
        runBlocking { if (jan.resetIdentity() == IdentityReset.Password) jan.confirmIdentityReset("jan-secret-1") }
        waitFor("the notice in the box's place", hasTestTag("identity-verify"))
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        runBlocking { jans.sendText("are you coming?") }
        waitUntil("his message announced") { of(talk)?.let { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it) }?.messages?.any { it.text.toString() == "are you coming?" } == true }
        val reply = of(talk)!!.actions.first { it.title.toString() == t("Reply") }
        val filled = Intent()
        android.app.RemoteInput.addResultsToIntent(reply.remoteInputs, filled, Bundle().apply { putCharSequence("words", "on my way") })
        reply.actionIntent.send(context, 0, filled)
        val refused = t("Your answer was not sent: someone's identity has changed since you verified them. Open the conversation to settle that.")
        waitUntil("the refusal said in the notification: ${allSaid()}") {
            of(talk)?.let { NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(it) }?.messages?.lastOrNull()?.text?.toString()?.startsWith(refused) == true
        }
        Thread.sleep(3_000)
        assertTrue("it went to him all the same", atJan.get().none { ((it as? TimelineItem.Event)?.body as? EventBody.Text)?.text == "on my way" })
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("the notice still there", hasTestTag("identity-verify"))
        assertTrue("it is in the conversation", app.onAllNodes(hasText("on my way")).fetchSemanticsNodes().isEmpty())
    }

    /** A timeline of `room` for `someone` to write in. */
    private fun timeline(someone: Client, room: String) = runBlocking {
        someone.openTimeline(
            room,
            object : TimelineListener {
                override fun onUpdate(items: List<TimelineItem>) = Unit
            },
        )
    }

    /**
     * Joins `rooms` as `name` through the lab server's API, from a device of no app, before
     * the app signs in: they are there when it starts, and nothing of them is news there.
     */
    private fun joinedBefore(name: String, password: String, vararg rooms: String) {
        val token = tokenOf(name, password)
        for (room in rooms) send("POST", "/_matrix/client/v3/join/${URLEncoder.encode(room, "UTF-8")}", JSONObject(), token)
    }

    /** Signs a device of no app in as `name`, through the lab server's API: its token. */
    private fun tokenOf(name: String, password: String): String {
        val login = JSONObject()
            .put("type", "m.login.password")
            .put("identifier", JSONObject().put("type", "m.id.user").put("user", name))
            .put("password", password)
        return JSONObject(post("/_matrix/client/v3/login", login)).getString("access_token")
    }

    /**
     * An invitation joined or declined on another device, or taken back by who sent it, asks
     * for nothing any more: its notification goes, the app out of sight or not. One that still
     * waits for an answer stays announced.
     */
    @Test
    fun anInvitationAnsweredElsewhereIsNoLongerAnnounced() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        signIn("ole$run", "ole-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val pams = tokenOf("pam$run", "pam-secret-1")
        val oles = tokenOf("ole$run", "ole-secret-1")
        fun invited(name: String) = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", name).put("invite", JSONArray().put(ole)), pams),
        ).getString("room_id")
        fun ask(room: String, what: String, body: JSONObject, token: String) =
            send("POST", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/$what", body, token)
        fun announced() = shown().mapNotNull { it.second }.filter { it.startsWith("to ") }.toSet()
        val rooms = listOf("Kiln", "Glaze", "Wheel", "Shelf").associateWith(::invited)
        waitUntil("the four invitations announced") { announced() == setOf("to Kiln", "to Glaze", "to Wheel", "to Shelf") }

        ask(rooms.getValue("Kiln"), "join", JSONObject(), oles)
        waitUntil("the joined one gone") { announced() == setOf("to Glaze", "to Wheel", "to Shelf") }
        ask(rooms.getValue("Glaze"), "leave", JSONObject(), oles)
        waitUntil("the declined one gone") { announced() == setOf("to Wheel", "to Shelf") }
        ask(rooms.getValue("Wheel"), "kick", JSONObject().put("user_id", ole), pams)
        waitUntil("the withdrawn one gone") { announced() == setOf("to Shelf") }
        goOnFor(2_000)
        assertEquals("the one that waits", setOf("to Shelf"), announced())
    }

    /**
     * Read on another device while the app is out of sight and at rest: the homeserver's push
     * for that names no event, only how much is unread. The notification goes, and the app goes
     * to rest again at once: it does not stay awake as long as it may for an event that will
     * never be announced.
     */
    @Test
    fun aPushOfOnlyHowMuchIsUnreadTakesAwayWhatWasReadElsewhere() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pams = tokenOf("pam$run", "pam-secret-1")
        val oles = tokenOf("ole$run", "ole-secret-1")
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Kiln").put("invite", JSONArray().put(ole)), pams),
        ).getString("room_id")
        val inRoom = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"
        send("POST", "$inRoom/join", JSONObject(), oles)
        fun push(notification: JSONObject) =
            UnifiedPushing.messageArrived(context, JSONObject().put("notification", notification).toString().toByteArray())
        signIn("ole$run", "ole-secret-1")
        waitFor("the Kiln in the list", hasText("Kiln"))
        Resting.after = 1_000
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        waitUntil("syncing at rest") { resting() }

        val said = JSONObject().put("msgtype", "m.text").put("body", "the kiln is hot")
        val event = JSONObject(send("PUT", "$inRoom/send/m.room.message/hot$run", said, pams)).getString("event_id")
        push(JSONObject().put("event_id", event).put("room_id", room).put("counts", JSONObject().put("unread", 1)))
        waitUntil("the message announced") { holds("Kiln", "pam$run", "the kiln is hot") }
        waitUntil("at rest once more") { resting() }

        // Read on another device, of which the app at rest hears nothing by itself.
        send("POST", "$inRoom/receipt/m.read/${URLEncoder.encode(event, "UTF-8")}", JSONObject(), oles)
        goOnFor(2_000)
        assertTrue("still announced, at rest", holds("Kiln", "pam$run", "the kiln is hot"))
        val pushed = android.os.SystemClock.elapsedRealtime()
        push(JSONObject().put("counts", JSONObject().put("unread", 0)))
        waitUntil("syncing for it") { !resting() }
        waitUntil("its notification gone") { of(room) == null }
        waitUntil("at rest after it") { resting() }
        val awake = android.os.SystemClock.elapsedRealtime() - pushed
        assertTrue("awake for $awake ms, as long as for an event that never comes", awake < 18_000)
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
    }

    /**
     * What a launcher that shows a number puts on the app's icon: the numbers of the app's
     * notifications added up, each counting at least one, without the summary of a group,
     * what goes on a channel without a badge, or a notification that says nothing (as
     * Android's own launcher, Launcher3, counts them). No launcher is asked: the emulator's
     * draws a dot.
     */
    private fun onTheIcon(): Int = manager.activeNotifications.filter { shown ->
        val notification = shown.notification
        val said = notification.extras
        notification.flags and Notification.FLAG_GROUP_SUMMARY == 0 &&
            manager.getNotificationChannel(notification.channelId)?.canShowBadge() != false &&
            (!said.getCharSequence(Notification.EXTRA_TITLE).isNullOrEmpty() || !said.getCharSequence(Notification.EXTRA_TEXT).isNullOrEmpty())
    }.sumOf { maxOf(1, it.notification.number) }

    /** The numbers on the notifications of rooms, the smallest first. */
    private fun numbers(): List<Int> = manager.activeNotifications
        .filter { it.notification.extras.getString(Notifier.ROOM) != null }
        .map { it.notification.number }
        .sorted()

    /**
     * The number on the icon, where the launcher shows one, is the conversations with
     * something new, as on iOS: those with a notification, and those without one too, while
     * one shows. Each room's notification counts one, and one of them carries the rest.
     */
    @Test
    fun theNumberOnTheIconIsTheConversationsWithSomethingNew() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pam = peer("pam$run", "pam-secret-1")
        val kiln = runBlocking { pam.createRoom("Kiln", listOf(ole), true, null) }
        val glaze = runBlocking { pam.createRoom("Glaze", listOf(ole), true, null) }
        joinedBefore("ole$run", "ole-secret-1", kiln, glaze)
        val inKiln = timeline(pam, kiln)
        val inGlaze = timeline(pam, glaze)

        // Something new in one room from before the app started: not announced, and so
        // nothing on the icon.
        runBlocking { inKiln.sendText("the kiln is hot") }
        signIn("ole$run", "ole-secret-1")
        waitFor("the Glaze in the list", hasText("Glaze"))
        waitFor("the Kiln in the list", hasText("Kiln"))
        val olesHere = account.everyone().single()
        check(shown().isEmpty()) { "announced from before the start: ${shown()}" }

        // Away: a message in a second room and an invitation to a third are announced. Three
        // conversations have something new, two of them a notification: the icon says three.
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        runBlocking { inGlaze.sendText("the glaze is mixed") }
        waitUntil("the message announced") { holds("Glaze", "pam$run", "the glaze is mixed") }
        runBlocking { pam.createRoom("Clay", listOf(ole), true, null) }
        waitUntil("the invitation announced too, and three on the icon") { numbers().size == 2 && onTheIcon() == 3 }
        assertEquals("one room's notification carries the room without one", listOf(1, 2), numbers())

        // The first room read (on another device as well as here): two left, each with its own.
        runBlocking { olesHere.markRoomUnread(kiln, false) }
        waitUntil("two on the icon") { onTheIcon() == 2 }
        assertEquals(listOf(1, 1), numbers())

        // The second read: its notification goes, and the invitation is what is left.
        runBlocking { olesHere.markRoomUnread(glaze, false) }
        waitUntil("one on the icon") { numbers() == listOf(1) && onTheIcon() == 1 }
        inKiln.close()
        inGlaze.close()
    }

    /** The notifications of missed calls that stand: title and text of each. */
    private fun missed(): List<Pair<String?, String?>> = manager.activeNotifications
        .filter { it.notification.category == NotificationCompat.CATEGORY_MISSED_CALL }
        .map {
            val said = it.notification.extras
            said.getCharSequence(Notification.EXTRA_TITLE)?.toString() to said.getCharSequence(Notification.EXTRA_TEXT)?.toString()
        }

    /**
     * Calls missed in one room are said in one notification that counts them, as on the web
     * and iOS, and as Android's own Phone app counts its
     * missed calls: quietly when it counts on. It goes when the user answers for them, by
     * opening the room or answering a call there; swiped away, the count starts again. A call
     * that only rings leaves it as it is. Rung as a call app does, without joining a call: so
     * no SFU is needed, and it is given up after some seconds.
     */
    @Test
    fun callsMissedInARoomAreCountedInOneNotification() {
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("ann$run", "ann-secret-1")
        register("bob$run", "bob-secret-1")
        val bob = peer("bob$run", "bob-secret-1")
        val token = JSONObject(bob.session()).getString("access_token")
        signIn("ann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val annsHere = account.everyone().single()
        val room = runBlocking { bob.createRoom("Wheel", listOf(ann), false, null) }
        waitUntil("ann in Wheel") { runBlocking { runCatching { annsHere.joinRoom(room) }.isSuccess } }
        waitFor("the room in the list", hasText("Wheel"))
        var rung = 0
        fun ring(goingOnFrom: String? = null): String {
            rung += 1
            val word = JSONObject()
                .put("net.oele.smaltino.goes_on_from", goingOnFrom)
                .put("m.mentions", JSONObject().put("user_ids", JSONArray().put(ann)))
                .put("notification_type", "ring")
                .put("m.call.intent", "audio")
                .put("sender_ts", System.currentTimeMillis())
                .put("lifetime", 60_000)
            val sent = send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/send/org.matrix.msc4075.rtc.notification/ring$run-$rung", word, token)
            waitFor("ring $rung", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "bob$run", "room" to "Wheel")))
            return JSONObject(sent).getString("event_id")
        }
        fun ringGone() = app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().isEmpty()
        val one = listOf(t("Missed call") to t("{name} in {room}", "name" to "bob$run", "room" to "Wheel"))

        // Bob calls and gives up: a missed call, said so. The ring was its notice, and nothing
        // else stands of it: it was announced as a message too ("bob in Wheel", "Call"), which
        // stood beside the missed call, until 4 December 2026.
        val first = ring()
        waitUntil("the first ring given up") { ringGone() }
        waitUntil("the missed call said") { missed() == one }
        val saidAsMessages = manager.activeNotifications.map { it.notification }
            .filter { shown ->
                shown.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString() == t("Call") ||
                    NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(shown)
                        ?.messages.orEmpty().any { it.text?.toString() == t("Call") }
            }
            .map { it.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString() }
        assertEquals("the ring, said as a message too", emptyList<String?>(), saidAsMessages)
        // It goes on, as he was gone for a moment only: not missed after all. Given up, that is
        // one call missed.
        ring(goingOnFrom = first)
        waitUntil("the missed call taken back") { missed().isEmpty() }
        waitUntil("the ring that went on given up") { ringGone() }
        waitUntil("the call that went on, missed once") { missed() == one }
        // He calls again: while it rings, the missed call stands as it was. Given up, the one
        // notification counts both, without a sound this time.
        ring()
        assertEquals(one, missed())
        waitUntil("the second ring given up") { ringGone() }
        waitUntil("two missed calls said") { missed() == listOf(t("{n} missed calls", "n" to 2) to t("{name} in {room}", "name" to "bob$run", "room" to "Wheel")) }
        val counted = manager.activeNotifications.single { it.notification.category == NotificationCompat.CATEGORY_MISSED_CALL }
        assertTrue("quiet when it counts on", counted.notification.flags and Notification.FLAG_ONLY_ALERT_ONCE != 0)

        // Ann opens the room: it goes.
        app.onNodeWithText("Wheel").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitUntil("the missed calls gone, the room opened") { missed().isEmpty() }

        // With the room still open, a call missed now is one again; swiped away, and the next
        // one is one as well.
        ring()
        waitUntil("the third ring given up") { ringGone() }
        waitUntil("one missed call said again") { missed() == one }
        manager.cancel(manager.activeNotifications.single { it.notification.category == NotificationCompat.CATEGORY_MISSED_CALL }.id)
        waitUntil("swiped away") { missed().isEmpty() }
        ring()
        waitUntil("the fourth ring given up") { ringGone() }
        waitUntil("one missed call said, not two") { missed() == one }

        // Bob calls once more, and Ann answers: the missed call, which stands while it rings
        // (that the room is read as it comes answers no call), is answered for too.
        ring()
        Thread.sleep(2_000)
        assertEquals("while it rings, in the open room", one, missed())
        app.onNodeWithTag("ring-answer").performClick()
        waitUntil("the missed call gone, a call answered") { missed().isEmpty() }
        waitUntil("the ring gone, answered") { ringGone() }
    }

    /**
     * MSC4075's invitation to a call in the form the MSC has now (`m.rtc.invite`, a sticky
     * event that does not say whether it rings) is understood as the first form's word is: in
     * a conversation of two it rings, and given up it is a missed call; in a room of more it
     * tells of the call without ringing, and leaves no missed call. Where the homeserver keeps
     * no sticky events (the lab's Synapse), it is an ordinary event, never active (MSC4075):
     * nothing is made of it, while a ring of the first form after it rings. Sent as a call app
     * does, without joining a call: so no SFU is needed, and it is given up after some seconds.
     */
    @Test
    fun aCallInvitationInTheFormMsc4075HasNowRingsInAConversationOfTwo() {
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("invann$run", "ann-secret-1")
        register("invbob$run", "bob-secret-1")
        val cai = register("invcai$run", "cai-secret-1")
        val bob = peer("invbob$run", "bob-secret-1")
        val token = JSONObject(bob.session()).getString("access_token")
        val sticky = JSONObject(send("GET", "/_matrix/client/versions", "", null))
            .optJSONObject("unstable_features")?.optBoolean("org.matrix.msc4354") == true
        signIn("invann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val annsHere = account.everyone().single()
        val wheel = runBlocking { bob.createRoom("Wheel", listOf(ann), false, null) }
        waitUntil("ann in Wheel") { runBlocking { runCatching { annsHere.joinRoom(wheel) }.isSuccess } }
        waitFor("Wheel in the list", hasText("Wheel"))
        var sent = 0
        fun invite(room: String, mentions: JSONObject): String {
            sent += 1
            openCallSlot(room, token)
            val word = JSONObject()
                .put("slot_id", "m.call#ROOM")
                .put("sticky_key", "m.call#ROOM")
                .put("m.mentions", mentions)
                .put("sender_ts", System.currentTimeMillis())
                .put("lifetime", 60_000)
            val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/send/m.rtc.invite/inv$run-$sent" +
                "?org.matrix.msc4354.sticky_duration_ms=120000"
            return JSONObject(send("PUT", path, word, token)).getString("event_id")
        }
        fun rings() = app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().size
        val forAnn = JSONObject().put("user_ids", JSONArray().put(ann))
        val one = listOf(t("Missed call") to t("{name} in {room}", "name" to "invbob$run", "room" to "Wheel"))

        if (!sticky) {
            // An ordinary event: no ring. The first form's ring after it rings, alone, and is
            // the one missed call.
            invite(wheel, forAnn)
            val word = JSONObject()
                .put("m.mentions", forAnn)
                .put("notification_type", "ring")
                .put("m.call.intent", "audio")
                .put("sender_ts", System.currentTimeMillis())
                .put("lifetime", 60_000)
            send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(wheel, "UTF-8")}/send/org.matrix.msc4075.rtc.notification/ring$run", word, token)
            waitFor("the first form's ring", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "invbob$run", "room" to "Wheel")))
            assertEquals("rings at once", 1, rings())
            waitUntil("the ring given up") { rings() == 0 }
            waitUntil("the missed call said") { missed() == one }
            Thread.sleep(2_000)
            assertEquals("missed calls", one, missed())
            return
        }

        // Bob invites her, and gives up: it rang, and it is a missed call.
        invite(wheel, forAnn)
        waitFor("the invitation ringing", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "invbob$run", "room" to "Wheel")))
        // (It says nothing of voice or video, and so neither does the ring.)
        waitFor("a call, and no more", hasTestTag("ring-kind") and hasText(t("Incoming call")))
        waitFor("rung, to answer", hasContentDescription(t("Answer")))
        waitUntil("the ring given up") { rings() == 0 }
        waitUntil("the missed call said") { missed() == one }

        // In a room of three, an invitation of the whole room tells of the call, and does not
        // ring; once it is over, it is no missed call.
        val kiln = runBlocking { bob.createRoom("Kiln", listOf(ann, cai), false, null) }
        val caisDevice = peer("invcai$run", "cai-secret-1")
        waitUntil("cai in Kiln") { runBlocking { runCatching { caisDevice.joinRoom(kiln) }.isSuccess } }
        waitUntil("ann in Kiln") { runBlocking { runCatching { annsHere.joinRoom(kiln) }.isSuccess } }
        waitFor("Kiln in the list", hasText("Kiln"))
        invite(kiln, JSONObject().put("room", true))
        waitFor("the call told of", hasTestTag("ring-told") and hasText(t("{name} started a call in {room}", "name" to "invbob$run", "room" to "Kiln")))
        waitFor("to join, not to answer", hasContentDescription(t("Join the call")))
        assertTrue("no ringing for a call told of", app.onAllNodes(hasContentDescription(t("Answer"))).fetchSemanticsNodes().isEmpty())
        waitUntil("the call over") { rings() == 0 }
        Thread.sleep(2_000)
        assertEquals("missed calls", one, missed())
    }

    /**
     * Opens the room's call slot (MSC4143, under its unstable name) as the account of `token`,
     * as a call app that invites in the form MSC4075 has now does: such an invitation is active
     * only while its slot is open.
     */
    private fun openCallSlot(room: String, token: String) {
        val slot = JSONObject()
            .put("status", "open")
            .put("application", JSONObject().put("type", "m.call"))
        val path = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}/state/org.matrix.msc4143.rtc.slot/" +
            URLEncoder.encode("m.call#ROOM", "UTF-8")
        send("PUT", path, slot, token)
    }

    /**
     * MSC4075's invitation in the shape it has now under the older name, its unstable one
     * (`org.matrix.msc4075.rtc.notification`, sticky, keyed on its slot, without
     * `notification_type`), is the same invitation as under the stable name: in a conversation
     * of two it rings, the room list shows it as the room's latest ("Call"), and given up it is
     * a missed call. Where the homeserver keeps no sticky events (the lab's Synapse), it is an
     * ordinary event that rings nowhere, while a ring of the first form after it rings.
     */
    @Test
    fun aCallInvitationOfTheNewerShapeUnderTheOlderNameRingsInAConversationOfTwo() {
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        val ann = register("oldann$run", "ann-secret-1")
        register("oldbob$run", "bob-secret-1")
        val bob = peer("oldbob$run", "bob-secret-1")
        val token = JSONObject(bob.session()).getString("access_token")
        val sticky = JSONObject(send("GET", "/_matrix/client/versions", "", null))
            .optJSONObject("unstable_features")?.optBoolean("org.matrix.msc4354") == true
        signIn("oldann$run", "ann-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val annsHere = account.everyone().single()
        val treadle = runBlocking { bob.createRoom("Treadle", listOf(ann), false, null) }
        waitUntil("ann in Treadle") { runBlocking { runCatching { annsHere.joinRoom(treadle) }.isSuccess } }
        waitFor("Treadle in the list", hasText("Treadle"))
        val room = URLEncoder.encode(treadle, "UTF-8")
        val forAnn = JSONObject().put("user_ids", JSONArray().put(ann))
        openCallSlot(treadle, token)
        val invitation = JSONObject()
            .put("slot_id", "m.call#ROOM")
            .put("msc4354_sticky_key", "m.call#ROOM")
            .put("m.mentions", forAnn)
            .put("sender_ts", System.currentTimeMillis())
            .put("lifetime", 60_000)
        send(
            "PUT",
            "/_matrix/client/v3/rooms/$room/send/org.matrix.msc4075.rtc.notification/old$run?org.matrix.msc4354.sticky_duration_ms=120000",
            invitation,
            token,
        )
        fun rings() = app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().size
        val one = listOf(t("Missed call") to t("{name} in {room}", "name" to "oldbob$run", "room" to "Treadle"))
        if (!sticky) {
            Thread.sleep(5_000)
            assertEquals("an ordinary invitation, ringing", 0, rings())
            val word = JSONObject()
                .put("m.mentions", forAnn)
                .put("notification_type", "ring")
                .put("m.call.intent", "audio")
                .put("sender_ts", System.currentTimeMillis())
                .put("lifetime", 60_000)
            send("PUT", "/_matrix/client/v3/rooms/$room/send/org.matrix.msc4075.rtc.notification/ring$run", word, token)
        }
        waitFor("the ring", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "oldbob$run", "room" to "Treadle")))
        waitFor("rung, to answer", hasContentDescription(t("Answer")))
        waitFor("the room's latest: a call", hasText("oldbob$run: ${t("Call")}", substring = true))
        waitUntil("the ring given up") { rings() == 0 }
        waitUntil("the missed call said") { missed() == one }
        Thread.sleep(2_000)
        assertEquals("missed calls", one, missed())
    }

    /** With the ringtone silenced a push still shows the ring, and nothing is heard. */
    @Test
    fun aPushStillShowsAnIncomingCallWithTheRingtoneSilenced() {
        val notifier = (context.applicationContext as SmaltinoApplication).notifier
        val before = notifier.silentRingtone()
        try {
            instrumentation.runOnMainSync { notifier.silenceRingtone(true) }
            wokenByARing { rung ->
                assertFalse("a push played the silenced ringtone", Ringing.heard)
                rung.giveUp()
                waitUntil("the notification gone with the ring") { !rung.shown() }
            }
        } finally {
            instrumentation.runOnMainSync { notifier.silenceRingtone(before) }
        }
    }

    /**
     * A ring heard out of sight, through a push that woke the syncing for it, goes as soon as
     * the one who called gives up, however late, and "Missed call" takes its place. The
     * syncing rested half a minute after the push, ringing or not: given up after that, the
     * ring rang on until it was over by itself, up to a minute later. (An iPhone out of sight
     * showed the same on 3 December 2026, for a reason of its own.) Here it rests a second
     * after the push's work instead of half a minute; the push is the distributor's, given
     * to the app as UnifiedPush would give it.
     */
    @Test
    fun aRingOutOfSightGoesAtOnceWhenItsCallerGivesUpLate() = wokenByARing { rung ->
        // Long after the push (whose work keeps the syncing awake for 18 seconds at most, and
        // it rested a second after), he gives up.
        Thread.sleep(21_000)
        assertTrue("still ringing before he gave up", rung.shown())
        rung.giveUp()
        val gaveUp = System.currentTimeMillis()
        while (rung.shown() && System.currentTimeMillis() - gaveUp < 10_000) Thread.sleep(100)
        val after = System.currentTimeMillis() - gaveUp
        assertFalse("the ring still shown ${after / 1000} s after he gave up (syncing at rest: ${resting()})", rung.shown())
        waitUntil("the missed call said") { missed() == listOf(t("Missed call") to t("{name} in {room}", "name" to "bob$run", "room" to "Kiln")) }
        android.util.Log.i("smaltino-test", "the ring went $after ms after he gave up")
    }

    /**
     * The window that a ring opens over the lock screen, after a push: who calls, and nothing
     * else of the account; where notifications are to show nothing, not who either. It goes when
     * the one who called gives up. (Android itself leaves a device in use on its current screen,
     * so the window is opened here as the notification would.)
     */
    @Test
    fun aRingsWindowSaysWhoCallsAndNothingElseAndGoesWithTheRing() = wokenByARing { rung ->
        val alert = manager.activeNotifications.single { it.id == rung.event.hashCode() }.notification
        assertEquals(NotificationCompat.CATEGORY_CALL, alert.category)
        assertEquals(listOf(t("Answer"), t("Decline")), alert.actions.orEmpty().map { it.title.toString() })
        assertEquals(
            "where Android hides what notifications say", t("Incoming call"),
            alert.publicVersion?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
        )
        val requested = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS).requestedPermissions
        assertTrue("declared for calls", Manifest.permission.USE_FULL_SCREEN_INTENT in requested.orEmpty())
        // (Android takes it out of the notification where full-screen access was taken away.)
        if (Build.VERSION.SDK_INT < 34 || manager.canUseFullScreenIntent()) {
            assertTrue("the window has an intent of its own", alert.fullScreenIntent != null && alert.fullScreenIntent != alert.contentIntent)
        }
        val screen = Ringing.screen(context, rung.live())
        val name = ComponentName(context, IncomingCallActivity::class.java)
        assertEquals(name, screen.component)
        assertFalse("another app cannot show it", context.packageManager.getActivityInfo(name, 0).exported)
        val notifier = (context.applicationContext as SmaltinoApplication).notifier
        try {
            ActivityScenario.launch<IncomingCallActivity>(screen).use {
                waitFor("the call's window", hasTestTag("incoming-call"))
                waitFor("who calls", hasText("bob$run"))
                waitFor("that it is a call, by voice", hasText(t("Incoming voice call")))
                app.onNodeWithContentDescription(t("Answer")).assertExists()
                app.onNodeWithContentDescription(t("Decline")).assertExists()
                assertTrue("not where", app.onAllNodes(hasText("Kiln", substring = true)).fetchSemanticsNodes().isEmpty())
                assertTrue("the window did not cancel its own notification", rung.shown())
                assertEquals(null, Calls.state.value)
                shotInEach("incoming-call")
            }
            notifier.show(NotificationShows.NOTHING)
            ActivityScenario.launch<IncomingCallActivity>(screen).use { window ->
                waitFor("the call's window, with nothing", hasTestTag("incoming-call"))
                waitFor("that it is a call, with nothing", hasText(t("Incoming call")))
                assertTrue("nor how, with nothing", app.onAllNodes(hasText(t("Incoming voice call"))).fetchSemanticsNodes().isEmpty())
                assertTrue("not who, with nothing", app.onAllNodes(hasText("bob$run", substring = true)).fetchSemanticsNodes().isEmpty())
                rung.giveUp()
                waitUntil("the window gone with the ring") { window.state == Lifecycle.State.DESTROYED }
                waitUntil("the notification gone with the ring") { !rung.shown() }
                assertEquals("nothing joined", null, Calls.state.value)
            }
        } finally {
            notifier.show(NotificationShows.ALL)
        }
    }

    /**
     * The device dark, and locked where it has a lock: a push lights it with the call's window,
     * without a touch, and the window goes when the one who called gives up.
     */
    @Test
    fun aRingLightsADarkScreenWithItsWindow() {
        assumeTrue("Android lets the app cover the lock screen", Build.VERSION.SDK_INT < 34 || manager.canUseFullScreenIntent())
        val device = UiDevice.getInstance(instrumentation)
        try {
            wokenByARing(before = { device.sleep(); waitUntil("the screen dark") { !device.isScreenOn } }) { rung ->
                waitFor("the call's window", hasTestTag("incoming-call"))
                waitFor("who calls", hasText("bob$run"))
                waitUntil("the screen lit") { device.isScreenOn }
                rung.giveUp()
                waitUntil("the window gone with the ring") {
                    app.onAllNodes(hasTestTag("incoming-call")).fetchSemanticsNodes(atLeastOneRootRequired = false).isEmpty()
                }
                assertEquals("nothing joined", null, Calls.state.value)
            }
        } finally {
            device.wakeUp()
            shell("wm dismiss-keyguard")
        }
    }

    /**
     * Full-screen access taken away, by the user or by Google Play (from Android 14 on): the
     * ring is an ordinary notification, with its two answers, and goes with the ring.
     */
    @Test
    fun aRingWithoutFullScreenAccessIsAnOrdinaryNotification() {
        assumeTrue("Android 14 on", Build.VERSION.SDK_INT >= 34)
        shell("cmd appops set ${context.packageName} USE_FULL_SCREEN_INTENT deny")
        try {
            waitUntil("full-screen access taken away") { !manager.canUseFullScreenIntent() }
            wokenByARing { rung ->
                val alert = manager.activeNotifications.single { it.id == rung.event.hashCode() }.notification
                assertEquals(null, alert.fullScreenIntent)
                assertEquals(t("{name} is calling, in {room}", "name" to "bob$run", "room" to "Kiln"), alert.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
                assertEquals(t("Incoming voice call"), alert.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString())
                assertEquals(listOf(t("Answer"), t("Decline")), alert.actions.orEmpty().map { it.title.toString() })
                rung.giveUp()
                waitUntil("the notification gone with the ring") { !rung.shown() }
            }
        } finally {
            shell("cmd appops set ${context.packageName} USE_FULL_SCREEN_INTENT default")
        }
    }

    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command)).use { it.readBytes() }.decodeToString()

    /**
     * Its notification swiped away, a ring is silent out of sight and not put up again; it is
     * not declined: with the app on screen the bar still offers it, for as long as it is on.
     */
    @Test
    fun aRingWhoseNotificationIsSwipedAwayFallsSilentAndIsNotDeclined() = wokenByARing { rung ->
        assertTrue("heard", Ringing.heard)
        // (As Android does when it is swiped away: the notification taken down, and this sent.)
        val away = manager.activeNotifications.single { it.id == rung.event.hashCode() }.notification.deleteIntent
        manager.cancel(rung.event.hashCode())
        away.send()
        waitUntil("silent") { !Ringing.heard }
        goOnFor(2_000)
        assertFalse("not put up again", rung.shown())
        assertEquals("still on", rung.event, rung.live().ring.eventId)
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("the bar", hasTestTag("ring-told"))
        waitFor("what kind of call", hasTestTag("ring-kind") and hasText(t("Incoming voice call")))
        rung.giveUp()
        waitUntil("given up") { Ringing.rings.value.none { it.ring.eventId == rung.event } }
        waitUntil("silent once given up") { !Ringing.heard }
    }

    /**
     * From Android 14 on, a ring out of sight has a service in the foreground, without which
     * Android freezes the app under it: with the ring's own notification, not a second one, and
     * gone with the ring. (That the app is not frozen then cannot be seen from here: Android
     * never freezes an app that is being tested.)
     */
    @Test
    fun aRingOutOfSightHasAServiceInTheForegroundUntilItIsOver() {
        assumeTrue("Android 14 on", Build.VERSION.SDK_INT >= 34)
        wokenByARing { rung ->
            waitUntil("the ring's service in the foreground") { ringsService()?.foreground == true }
            // (Android heads the notifications that stand loose with one of its own, in the app's
            // name and on the channel of one of them, once there are two: Kiln's invitation stands too.)
            fun ofRings() = manager.activeNotifications.filter {
                it.notification.channelId == "rings" && it.notification.flags and Notification.FLAG_GROUP_SUMMARY == 0
            }
            waitUntil("the ring's notification as the service's own") {
                ofRings().singleOrNull()?.let { it.id == rung.event.hashCode() && it.notification.flags and Notification.FLAG_FOREGROUND_SERVICE != 0 } == true
            }
            rung.giveUp()
            waitUntil("the notification gone with the ring") { ofRings().isEmpty() }
            waitUntil("the service gone with the ring") { ringsService() == null }

            // Over before the service was there, and asked for again while one is leaving:
            // Android stops the whole app, and this test with it, where one never got to the
            // foreground.
            val another = 77 to Ringing.over(context)
            instrumentation.runOnMainSync {
                for (rings in listOf(mapOf(another), emptyMap(), mapOf(another), emptyMap())) RingingService.want(context, rings)
            }
            waitUntil("the service gone again") { ringsService() == null }
            instrumentation.runOnMainSync { RingingService.want(context, mapOf(another)) }
            waitUntil("the service there for another") { ringsService()?.foreground == true }
            instrumentation.runOnMainSync {
                for (rings in listOf(emptyMap(), mapOf(another), emptyMap())) RingingService.want(context, rings)
            }
            goOnFor(3_000)
            assertEquals("no service left", null, ringsService())
            assertTrue("no notification left", ofRings().isEmpty())
        }
    }

    /** The ring's service as Android has it, while it runs. */
    @Suppress("DEPRECATION") // (Still told of the app's own services.)
    private fun ringsService() = context.getSystemService(android.app.ActivityManager::class.java).getRunningServices(Int.MAX_VALUE)
        .firstOrNull { it.service.className == RingingService::class.java.name }

    /** Declined from the window: the ring is over, here and in what Android still holds of it. */
    @Test
    fun aRingDeclinedInItsWindowIsOver() = wokenByARing { rung ->
        val live = rung.live()
        val screen = Ringing.screen(context, live)
        val answer = Ringing.opening(context, live, true)
        assertEquals(live, Ringing.live(screen))
        assertEquals(live, Ringing.live(answer))
        ActivityScenario.launch<IncomingCallActivity>(screen).use { window ->
            waitFor("the call's window", hasTestTag("incoming-call"))
            app.onNodeWithTag("incoming-decline").performClick()
            waitUntil("declined and closed") { Ringing.live(screen) == null && !rung.shown() && window.state == Lifecycle.State.DESTROYED }
        }
        // A tap on what is left of it does nothing any more.
        assertEquals(null, Ringing.live(answer))
        instrumentation.runOnMainSync { Ringing.answer(live) }
        assertEquals(null, Ringing.answered.value)
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        goOnFor(2_000)
        assertEquals(null, Calls.state.value)
        rung.giveUp()
    }

    /**
     * An answer is for the ring that was touched, for as long as it is on: not for an older or
     * a later call in the same conversation, nor another account's. Given up while the
     * microphone is asked for, nothing is joined: a call would have been started instead, with
     * the microphone on, and rung the one who had just hung up.
     */
    @Test
    fun anAnswerIsForTheRingThatWasTouchedAndOnlyWhileItIsOn() = wokenByARing { rung ->
        val live = rung.live()
        val stale = live.copy(ring = live.ring.copy(eventId = "\$older"))
        assertEquals(null, Ringing.live(Ringing.opening(context, stale, true)))
        assertEquals(null, Ringing.live(Ringing.screen(context, stale)))
        val active = listOf(live)
        assertTrue(live.stillOn(active, live.ring.until - 1uL))
        assertFalse(live.stillOn(active, live.ring.until))
        assertFalse(live.stillOn(emptyList()))
        assertFalse(live.stillOn(listOf(live.copy(account = "@other:example.org"))))
        assertFalse(live.belongsTo("@other:example.org", rung.room))
        assertFalse(stale.stillOn(active))
        instrumentation.runOnMainSync {
            Ringing.answer(stale)
            Ringing.decline(stale)
        }
        instrumentation.waitForIdleSync()
        assertEquals(null, Ringing.answered.value)
        assertEquals("the ring is untouched", live, rung.live())

        // Touched, and the microphone asked for (the app is out of sight here, so that its
        // conversation does not take the answer at once): silent meanwhile, and still on.
        instrumentation.runOnMainSync { Ringing.answer(live) }
        assertEquals(live, Ringing.answered.value)
        waitUntil("no longer ringing while it is answered") { !rung.shown() }
        assertEquals(live, rung.live())
        rung.giveUp()
        waitUntil("given up") { Ringing.rings.value.none { it.ring.eventId == rung.event } }
        var taken = true
        instrumentation.runOnMainSync { taken = Ringing.takeAnswer(account.everyone().single(), rung.room, live) }
        assertFalse("an answer to a call that was given up", taken)
        assertEquals(null, Ringing.answered.value)
        // Nor once its conversation is on screen, which is where an answer joins the call.
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        waitFor("the conversation", hasTestTag("composer"))
        goOnFor(2_000)
        assertEquals(null, Calls.state.value)
    }

    /**
     * With the app's own lock on, "Answer" opens the app at its code, and the call is joined
     * once that is given, not before: joining opens the microphone.
     */
    @Test
    fun anAnswerWaitsForTheAppsOwnLock() = wokenByARing { rung -> answerBehindTheLock(rung) }

    /**
     * The same on a device that has just signed in and is still to be confirmed
     * (ui/DeviceCheck.kt): the answer goes past that step, but not before the app's own lock is
     * open. What a hand on the lock screen touches does not take the step away.
     */
    @Test
    fun anAnswerGoesPastTheStepAfterSigningInOnlyOnceTheAppIsUnlocked() = wokenByARing(confirming = true) { rung ->
        answerBehindTheLock(rung) { assertTrue("the step after signing in still open behind the lock", confirming()) }
        assertFalse("past the step after signing in", confirming())
        waitUntil("the step gone") { app.onAllNodes(hasTestTag("device-check")).fetchSemanticsNodes().isEmpty() }
    }

    /** Declined on the lock screen, or answered too late, the step after signing in is there as it was. */
    @Test
    fun aRingThatIsNotAnsweredLeavesTheStepAfterSigningInOpen() = wokenByARing(confirming = true) { rung ->
        val live = rung.live()
        val answer = Ringing.opening(context, live, true)
        ActivityScenario.launch<IncomingCallActivity>(Ringing.screen(context, live)).use {
            waitFor("the call's window", hasTestTag("incoming-call"))
            app.onNodeWithTag("incoming-decline").performClick()
            waitUntil("declined") { Ringing.live(answer) == null }
        }
        assertTrue("the step after signing in, once declined", confirming())
        rung.giveUp()
        context.startActivity(answer)
        waitFor("the step after signing in", hasTestTag("device-check"))
        goOnFor(2_000)
        assertTrue("the step after signing in, answered too late", confirming())
        assertEquals(null, Calls.state.value)
    }

    private fun confirming() = (account.stage.value as Stage.SignedIn).confirming

    /** "Answer" from outside the app while its own lock is on: joined once the code is given, not before; [behind] looks meanwhile. */
    private fun answerBehindTheLock(rung: ByPush, behind: () -> Unit = {}) {
        instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        try {
            instrumentation.runOnMainSync {
                AppLock.set(context, "4711")
                AppLock.lockNow()
            }
            context.startActivity(Ringing.opening(context, rung.live(), true))
            waitFor("the app's lock", hasTestTag("lock-code"))
            goOnFor(2_000)
            assertEquals("not joined behind the lock", null, Calls.state.value)
            behind()
            assertEquals("still on behind the lock", rung.event, rung.live().ring.eventId)
            instrumentation.runOnMainSync { AppLock.tryCode(context, "4711") }
            waitUntil("answered once the code was given") { Calls.state.value?.roomId == rung.room }
            waitUntil("the ring over") { Ringing.rings.value.none { it.ring.eventId == rung.event } }
        } finally {
            instrumentation.runOnMainSync {
                Calls.leave()
                AppLock.clear(context)
            }
            rung.giveUp()
        }
    }

    /** A ring that a push woke the app for ([wokenByARing]). */
    private inner class ByPush(val room: String, val event: String, val giveUp: () -> Unit) {
        /** Whether its notification is up. */
        fun shown() = manager.activeNotifications.any { it.id == event.hashCode() }

        fun live() = Ringing.rings.value.single { it.ring.eventId == event }
    }

    private fun resting() = account.sync.value.let { it is SyncState.Stopped || it is SyncState.Idle }

    /**
     * Ann's app out of sight, its syncing at rest ([before] then); bob calls her, and a push wakes
     * it for the ring: [then]. With [confirming], her app has just signed in beside a device that
     * is verified, and still shows the step that asks to confirm it.
     */
    private fun wokenByARing(before: () -> Unit = {}, confirming: Boolean = false, then: (ByPush) -> Unit) {
        val ann = register("ann$run", "ann-secret-1")
        val bob = register("bob$run", "bob-secret-1")
        val signedIn = JSONObject(
            post(
                "/_matrix/client/v3/login",
                JSONObject()
                    .put("type", "m.login.password")
                    .put("identifier", JSONObject().put("type", "m.id.user").put("user", "bob$run"))
                    .put("password", "bob-secret-1"),
            ),
        )
        val token = signedIn.getString("access_token")
        val device = signedIn.getString("device_id")
        val room = JSONObject(
            send("POST", "/_matrix/client/v3/createRoom", JSONObject().put("name", "Kiln").put("invite", JSONArray().put(ann)), token),
        ).getString("room_id")
        val inRoom = "/_matrix/client/v3/rooms/${URLEncoder.encode(room, "UTF-8")}"
        if (confirming) {
            val first = peer("ann$run", "ann-secret-1")
            waitUntil("a recovery key, by her first device") { runBlocking { runCatching { first.newRecoveryKey() }.isSuccess } }
            waitUntil("ann in Kiln") { runBlocking { runCatching { first.joinRoom(room) }.isSuccess } }
            signIn("ann$run", "ann-secret-1")
            waitFor("the step after signing in", hasTestTag("cannot-confirm"))
        } else {
            signIn("ann$run", "ann-secret-1")
            waitFor("the invitation", hasText("Kiln"))
            val annsHere = account.everyone().single()
            waitUntil("ann in Kiln") { runBlocking { runCatching { annsHere.joinRoom(room) }.isSuccess } }
        }

        // Bob in the room's call, as a call app puts him there; then ann's app out of sight,
        // and its syncing at rest.
        val his = "$inRoom/state/org.matrix.msc3401.call.member/" + URLEncoder.encode("_${bob}_$device", "UTF-8")
        send(
            "PUT",
            his,
            JSONObject()
                .put("application", "m.call").put("call_id", "").put("scope", "m.room").put("device_id", device)
                .put("expires", 3_600_000)
                .put("focus_active", JSONObject().put("type", "livekit").put("focus_selection", "oldest_membership"))
                .put(
                    "foci_preferred",
                    JSONArray().put(JSONObject().put("type", "livekit").put("livekit_service_url", "https://sfu.example").put("livekit_alias", room)),
                ),
            token,
        )
        Resting.after = 1_000
        app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        waitUntil("syncing at rest") { resting() }
        before()

        // He rings, for a minute and a half; the push for it wakes the syncing, and the ring
        // is heard and shown.
        val word = JSONObject()
            .put("m.mentions", JSONObject().put("user_ids", JSONArray().put(ann)))
            .put("notification_type", "ring")
            .put("m.call.intent", "audio")
            .put("sender_ts", System.currentTimeMillis())
            .put("lifetime", 90_000)
        val ring = JSONObject(send("PUT", "$inRoom/send/org.matrix.msc4075.rtc.notification/late$run", word, token)).getString("event_id")
        val pushed = JSONObject().put("notification", JSONObject().put("event_id", ring).put("room_id", room))
        UnifiedPushing.messageArrived(context, pushed.toString().toByteArray())
        val rung = ByPush(room, ring) { send("PUT", his, JSONObject(), token) }
        waitUntil("the ring shown, out of sight") { rung.shown() }
        then(rung)
        // (The screen can have gone dark again as the ring ended: nothing comes to the front then.)
        UiDevice.getInstance(instrumentation).wakeUp()
        shell("wm dismiss-keyguard")
        app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
    }

    /**
     * Everything the app's notifications say: titles, texts, and each message of a
     * conversation with who said it. What is not to be shown is looked for in all of it.
     */
    private fun allSaid(): String = manager.activeNotifications.joinToString("\n") { shown ->
        val said = shown.notification.extras
        val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(shown.notification)
        (
            listOf(Notification.EXTRA_TITLE, Notification.EXTRA_TEXT, Notification.EXTRA_BIG_TEXT, Notification.EXTRA_SUB_TEXT, Notification.EXTRA_CONVERSATION_TITLE)
                .mapNotNull { said.getCharSequence(it)?.toString() } +
                style?.messages.orEmpty().map { "${it.person?.name}: ${it.text}" } +
                listOfNotNull(style?.conversationTitle?.toString())
            ).joinToString("\n")
    }

    /** The notification Android shows for `room`, by the ID the app gives it. */
    private fun of(room: String): Notification? = manager.activeNotifications.firstOrNull { it.id == room.hashCode() }?.notification

    @Test
    fun messageSoundOpensItsChannelAndTheCallRingtoneIsKeptOnThisDevice() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pam = peer("pam$run", "pam-secret-1")
        val token = JSONObject(pam.session()).getString("access_token")
        val wheel = runBlocking { pam.createRoom("Wheel", listOf(ole), false, null) }
        joinedBefore("ole$run", "ole-secret-1", wheel)
        signIn("ole$run", "ole-secret-1")
        fun settings() {
            waitFor("the Wheel in the list", hasText("Wheel"))
            openSettings(SettingsPage.NOTIFICATIONS)
            waitFor("the sounds", hasTestTag("call-ringtone"))
        }
        settings()
        val notifier = (context.applicationContext as SmaltinoApplication).notifier
        val prefs = context.getSharedPreferences("smaltino", 0)
        val wanted = notifier.wanted()
        val before = notifier.silentRingtone()
        try {
            assertFalse("the device's ringtone by default", before)
            app.onNodeWithTag("call-ringtone-default").performScrollTo().assertIsSelected()
            shotInEach("sounds-default")
            // Intercept the request. Never change the emulator's channel settings.
            Intents.init()
            try {
                val destination = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS
                } else {
                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS
                }
                val actions = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    listOf(destination, Settings.ACTION_APP_NOTIFICATION_SETTINGS, Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
                } else {
                    listOf(destination)
                }
                for (action in actions) {
                    Intents.intending(hasAction(action)).respondWith(Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null))
                }
                app.onNodeWithTag("message-sound").performScrollTo().performClick()
                app.waitForIdle()
                val opened = Intents.getIntents().single { it.action.orEmpty() in actions }
                assertEquals(destination, opened.action)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    assertEquals(context.packageName, opened.getStringExtra(Settings.EXTRA_APP_PACKAGE))
                    assertEquals("messages", opened.getStringExtra(Settings.EXTRA_CHANNEL_ID))
                    assertTrue("the Messages channel exists", manager.getNotificationChannel("messages") != null)
                } else {
                    assertEquals("package:${context.packageName}", opened.dataString)
                }
            } finally {
                Intents.release()
            }
            app.onNodeWithTag("call-ringtone-silent").performScrollTo().performClick()
            app.onNodeWithTag("call-ringtone-silent").assertIsSelected()
            assertTrue("kept on device", prefs.getBoolean("silent-ringtone", false))
            assertEquals(wanted, notifier.wanted())
            startAgain()
            settings()
            app.onNodeWithTag("call-ringtone-silent").performScrollTo().assertIsSelected()
            shot("sounds-silent")

            val word = JSONObject()
                .put("m.mentions", JSONObject().put("user_ids", JSONArray().put(ole)))
                .put("notification_type", "ring")
                .put("m.call.intent", "audio")
                .put("sender_ts", System.currentTimeMillis())
                .put("lifetime", 60_000)
            send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(wheel, "UTF-8")}/send/org.matrix.msc4075.rtc.notification/ring$run", word, token)
            waitFor("an incoming call in front", hasTestTag("ring-told") and hasText(t("{name} is calling, in {room}", "name" to "pam$run", "room" to "Wheel")))
            app.runOnIdle { assertFalse("played while silent", Ringing.heard) }
            app.onNodeWithTag("ring-answer").assertExists()
            app.onNodeWithTag("ring-decline").performClick()
            waitUntil("declined") { app.onAllNodes(hasTestTag("ring")).fetchSemanticsNodes().isEmpty() }
            app.onNodeWithTag("call-ringtone-default").performScrollTo().performClick()
            app.onNodeWithTag("call-ringtone-default").assertIsSelected()
            assertFalse("restored", notifier.silentRingtone())
        } finally {
            instrumentation.runOnMainSync { notifier.silenceRingtone(before) }
        }
    }

    /**
     * What a notification shows is chosen on the device, in the settings, as in Signal and
     * WhatsApp. With names only: who and where, and "New message" in the words' place, also
     * in the conversation Android Auto reads out. With nothing: "New message", for a message
     * and an invitation alike, without who, where or the answers (an answer would go to
     * someone unseen); "Incoming call" for a ring, and a missed call without who called.
     */
    @Test
    fun whatANotificationShowsIsChosenOnTheDevice() {
        val ole = register("ole$run", "ole-secret-1")
        register("pam$run", "pam-secret-1")
        val pam = peer("pam$run", "pam-secret-1")
        val token = JSONObject(pam.session()).getString("access_token")
        val wheel = runBlocking { pam.createRoom("Wheel", listOf(ole), false, null) }
        joinedBefore("ole$run", "ole-secret-1", wheel)
        signIn("ole$run", "ole-secret-1")
        waitFor("the Wheel in the list", hasText("Wheel"))
        val notifier = (context.applicationContext as SmaltinoApplication).notifier
        val inWheel = timeline(pam, wheel)
        try {
            // As it comes, until chosen otherwise: who, where and what.
            assertEquals(NotificationShows.ALL, notifier.shows())
            openSettings(SettingsPage.NOTIFICATIONS)
            waitFor("the choice", hasTestTag("notification-shows"))
            waitFor("what it means as it comes", hasText(t("Notifications on this device say who wrote, where, and what.")))
            app.onNodeWithTag("notification-shows-all").performScrollTo().assertIsSelected()
            // Said there, for the names stand outside the app then: from Android 10 on, the share sheet has them too.
            val shared = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) 1 else 0
            app.onAllNodesWithTag("notification-shows-sharing").assertCountEquals(shared)

            // Names only.
            app.onNodeWithTag("notification-shows-names").performScrollTo().performClick()
            waitFor("what names only means", hasText(t("Notifications on this device say who wrote and where, but not what.")))
            app.onNodeWithTag("notification-shows-names").assertIsSelected()
            assertEquals("kept on the device", "names", context.getSharedPreferences("smaltino", 0).getString("notification-shows", null))
            shot("notification-shows")
            app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
            runBlocking { inWheel.sendText("the wheel is free") }
            waitUntil("announced with names only") { holds("Wheel", "pam$run", t("New message")) }
            assertFalse("the words, with names only: ${allSaid()}", "the wheel is free" in allSaid())
            val withNames = of(wheel)!!
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) assertEquals("messages", withNames.channelId)
            assertEquals("still answered from there", 2, NotificationCompat.getActionCount(withNames))

            // Nothing: one more message in the Wheel takes the place of its notification.
            app.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
            app.onNodeWithTag("notification-shows-nothing").performScrollTo().performClick()
            waitFor("what nothing means", hasText(t("Notifications on this device say only “New message” or “Incoming call”.")))
            app.onAllNodesWithTag("notification-shows-sharing").assertCountEquals(0)
            app.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
            runBlocking { inWheel.sendText("cone six") }
            waitUntil("announced with nothing") {
                of(wheel)?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString() == t("New message") &&
                    NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(of(wheel)!!) == null
            }
            for (hidden in listOf("cone six", "pam$run", "Wheel")) assertFalse("$hidden, with nothing: ${allSaid()}", hidden in allSaid())
            assertEquals("no answers", 0, NotificationCompat.getActionCount(of(wheel)!!))
            // An invitation says nothing of who or where either.
            val kiln = runBlocking { pam.createRoom("Kiln", listOf(ole), false, null) }
            waitUntil("the invitation announced") { of(kiln) != null }
            assertEquals(t("New message"), of(kiln)!!.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
            for (hidden in listOf("Kiln", "pam$run", "invited")) assertFalse("$hidden, with nothing: ${allSaid()}", hidden in allSaid())

            // A ring: "Incoming call". Given up, a missed call, without who.
            val word = JSONObject()
                .put("m.mentions", JSONObject().put("user_ids", JSONArray().put(ole)))
                .put("notification_type", "ring")
                .put("m.call.intent", "audio")
                .put("sender_ts", System.currentTimeMillis())
                .put("lifetime", 60_000)
            send("PUT", "/_matrix/client/v3/rooms/${URLEncoder.encode(wheel, "UTF-8")}/send/org.matrix.msc4075.rtc.notification/ring$run", word, token)
            fun ringing() = manager.activeNotifications.filter { it.notification.category == NotificationCompat.CATEGORY_CALL }
            waitUntil("the ring's notification") { ringing().isNotEmpty() }
            assertEquals(t("Incoming call"), ringing().single().notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
            assertFalse("who calls, with nothing: ${allSaid()}", "pam$run" in allSaid())
            waitUntil("the missed call said") { missed().isNotEmpty() }
            assertEquals(listOf(t("Missed call") to null), missed())
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val call = manager.activeNotifications.single { it.notification.category == NotificationCompat.CATEGORY_MISSED_CALL }
                assertEquals("missed calls use the message sound", "messages", call.notification.channelId)
            }
            for (hidden in listOf("pam$run", "Wheel")) assertFalse("$hidden, with nothing: ${allSaid()}", hidden in allSaid())
        } finally {
            // As it comes again, for the tests that follow.
            notifier.show(NotificationShows.ALL)
            inWheel.close()
        }
    }

    /** Android Auto finds smaltino as an app whose notifications of messages it may read out. */
    @Test
    fun androidAutoFindsTheAppForMessages() {
        val info = context.packageManager.getApplicationInfo(context.packageName, PackageManager.GET_META_DATA)
        val described = info.metaData.getInt("com.google.android.gms.car.application")
        assertTrue("described to Android Auto", described != 0)
        val parser = context.resources.getXml(described)
        val uses = mutableListOf<String>()
        while (parser.next() != XmlPullParser.END_DOCUMENT) {
            if (parser.eventType == XmlPullParser.START_TAG && parser.name == "uses") uses += parser.getAttributeValue(null, "name")
        }
        assertEquals(listOf("notification"), uses)
    }

    /** The two sets of radio buttons show the same choices. Each button also names its own group. */
    private fun hearingChoices(oneToOne: Notifying, groups: Notifying) {
        fun check(tag: String, scope: String, chosen: Notifying) {
            for ((value, words) in listOf(Notifying.ALL to t("All messages"), Notifying.MENTIONS to t("Mentions and keywords"))) {
                val chip = hasText(words) and hasAnyAncestor(hasTestTag(tag))
                waitFor("$words in $scope", chip and isEnabled() and SemanticsMatcher.expectValue(SemanticsProperties.Selected, chosen == value))
                val config = app.onNode(chip).fetchSemanticsNode().config
                assertEquals(Kind.RadioButton, config[SemanticsProperties.Role])
                assertEquals(listOf(t("{choice}, {scope}", "choice" to words, "scope" to scope)), config[SemanticsProperties.ContentDescription])
            }
        }
        check("hearing-one-to-one", t("Conversations of two"), oneToOne)
        check("hearing-groups", t("Groups"), groups)
    }

    /**
     * "Stay connected" is a service that Android leaves running, with a notification that
     * says so, for as long as the user wants it and is signed in. Google Play's build has
     * none (Distribution.kt): no choice of it, and notifications switched on bring none.
     */
    @Test
    fun stayingConnectedLastsWhileWantedAndSignedIn() {
        val staying = Built.staying
        fun running() = staying?.running?.value == true
        fun saysSo() = shown().any { it.first == t("Smaltino stays connected") }
        register("quin$run", "quin-secret-1")
        signIn("quin$run", "quin-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        assertFalse("not asked for, not there", running() || saysSo())

        openSettings(SettingsPage.NOTIFICATIONS)
        // Whether push works, said plainly: a test build has none, and so no test of it.
        waitFor("what push does here", hasTestTag("push"))
        if (staying != null) {
            waitFor("the choice", hasTestTag("stay-on"))
            waitFor("no push in this build", hasText(t("This version of Smaltino has no push: staying connected is what brings notifications.")))
        } else {
            waitFor("no push in this build", hasText(t("This version of Smaltino has no push: nothing is announced while it is not on screen.")))
            assertTrue("no choice to stay connected", app.onAllNodes(hasTestTag("stay-on") or hasTestTag("stay-off")).fetchSemanticsNodes().isEmpty())
        }
        assertTrue("no test without push", app.onAllNodes(hasTestTag("push-test")).fetchSemanticsNodes().isEmpty())
        // What is heard of across the account: groups only for mentions and keywords, and a
        // keyword of one's own; kept on the server, where another device of the account
        // finds them.
        hearingChoices(Notifying.ALL, Notifying.ALL)
        app.onNode(hasText(t("Mentions and keywords")) and hasAnyAncestor(hasTestTag("hearing-groups"))).performScrollTo().performClick()
        hearingChoices(Notifying.ALL, Notifying.MENTIONS)
        app.onNodeWithTag("keyword-entry").performScrollTo().performTextReplacement("kiln")
        // A touch on "Add" can be lost while the screen settles after the choice above: the
        // word then still stood in the box, unlisted, and the test waited a minute for
        // nothing (three times in a day, on either emulator, beside other work). Touched
        // again until it is listed; a word added twice is one word.
        val listed = hasText("kiln") and hasAnyAncestor(hasTestTag("keywords"))
        for (attempt in 1..3) {
            app.onNodeWithTag("keyword-add").performScrollTo().performClick()
            try {
                app.waitUntil(15_000) { app.onAllNodes(listed).fetchSemanticsNodes().isNotEmpty() }
                break
            } catch (_: ComposeTimeoutException) {
                // Once more.
            }
        }
        waitFor("the keyword listed", listed)
        // (A chip that a touch takes out: a button, named by that.)
        val chip = app.onNode(listed).fetchSemanticsNode().config
        assertEquals(androidx.compose.ui.semantics.Role.Button, chip.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Role))
        assertEquals(listOf(t("Remove {name}", "name" to "kiln")), chip.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.ContentDescription))
        val other = peer("quin$run", "quin-secret-1")
        fun heardOnOther(oneToOne: Notifying): Boolean {
            val heard = runBlocking { other.hearing() }
            return heard.oneToOne == oneToOne && heard.groups == Notifying.MENTIONS && heard.keywords == listOf("kiln")
        }
        waitUntil("the same on another device") { heardOnOther(Notifying.ALL) }
        // Change just the other group, then restore it. Both choices can be the same.
        val direct = hasAnyAncestor(hasTestTag("hearing-one-to-one"))
        for ((words, choice) in listOf(t("Mentions and keywords") to Notifying.MENTIONS, t("All messages") to Notifying.ALL)) {
            app.onNode(hasText(words) and direct).performScrollTo().performClick()
            hearingChoices(choice, Notifying.MENTIONS)
            waitUntil("$words for conversations of two on the other device") { heardOnOther(choice) }
        }
        // A typeface of one's choice for conversations, from the list that drops down: put
        // to use at once and kept; then Roboto, and back to Inter, which they come in.
        openSettings(SettingsPage.APPEARANCE)
        fun canExpand() = app.onNodeWithTag("font-chat").fetchSemanticsNode().config.contains(androidx.compose.ui.semantics.SemanticsActions.Expand)
        assertTrue("closed, to a screen reader", canExpand())
        app.onNodeWithTag("font-chat").performScrollTo().performClick()
        waitFor("the typefaces to choose from", hasTestTag("font-chat-fixedsys"))
        assertFalse("open, to a screen reader", canExpand())
        app.onNodeWithTag("font-chat-fixedsys").performClick()
        waitUntil("the choice taken") { net.oele.smaltino.ui.Fonts.ofChat == net.oele.smaltino.ui.Typeface.FIXEDSYS }
        waitFor("the choice shown", hasTestTag("font-chat") and hasText("Fixedsys Excelsior"))
        assertTrue("the interface keeps its own", net.oele.smaltino.ui.Fonts.ofInterface == net.oele.smaltino.ui.Typeface.ROBOTO)
        app.onNodeWithTag("font-chat").performClick()
        waitFor("the typefaces again", hasTestTag("font-chat-roboto"))
        app.onNodeWithTag("font-chat-roboto").performClick()
        waitUntil("roboto taken") { net.oele.smaltino.ui.Fonts.ofChat == net.oele.smaltino.ui.Typeface.ROBOTO }
        app.onNodeWithTag("font-chat").performClick()
        waitFor("the typefaces once more", hasTestTag("font-chat-inter"))
        app.onNodeWithTag("font-chat-inter").performClick()
        waitUntil("back to what they come in") { net.oele.smaltino.ui.Fonts.ofChat == net.oele.smaltino.ui.Typeface.INTER }
        // Light or dark as chosen, whatever the phone is set to: at once, and kept; and then
        // as the phone has it again (light, on the emulator the tests run on).
        fun darkNow(): Boolean {
            val corner = app.onRoot().captureToImage().asAndroidBitmap().getPixel(4, 4)
            return android.graphics.Color.luminance(corner) < 0.5f
        }
        assertFalse("light, as the phone is", darkNow())
        app.onNodeWithTag("appearance-dark").performScrollTo().performClick()
        waitUntil("dark taken") { Appearance.chosen == Brightness.DARK }
        waitUntil("drawn dark") { darkNow() }
        app.onNodeWithTag("appearance-dark").assertIsSelected()
        shot("appearance")
        assertEquals("kept", "dark", context.getSharedPreferences("appearance", 0).getString("brightness", null))
        app.onNodeWithTag("appearance-light").performClick()
        waitUntil("drawn light") { !darkNow() }
        app.onNodeWithTag("appearance-system").performClick()
        waitUntil("as the phone has it") { Appearance.chosen == Brightness.SYSTEM }
        assertFalse("light again", darkNow())
        // Black: dark, its surfaces pure black (dark's are a dark brown).
        fun corner() = app.onRoot().captureToImage().asAndroidBitmap().getPixel(4, 4)
        app.onNodeWithTag("appearance-black").performScrollTo().performClick()
        waitUntil("black taken") { Appearance.chosen == Brightness.BLACK }
        waitUntil("drawn black") { corner() == android.graphics.Color.BLACK }
        shot("appearance-black")
        app.onNodeWithTag("appearance-system").performClick()
        waitUntil("as the phone has it again") { Appearance.chosen == Brightness.SYSTEM && !darkNow() }
        // Larger text, everywhere, kept; and as it comes again.
        // (Its own size: what is seen of it is nothing once it has scrolled out of view. The
        // words' own, not their header's, which has room around them that does not grow.)
        fun titleHeight() = app.onNode(hasText(t("Text size")), useUnmergedTree = true).fetchSemanticsNode().size.height.toFloat()
        val asItComes = titleHeight()
        app.onNodeWithTag("text-size-largest").performScrollTo().performClick()
        waitUntil("larger") { titleHeight() > asItComes * 1.2f }
        assertEquals("kept", "largest", context.getSharedPreferences("appearance", 0).getString("text-size", null))
        app.onNodeWithTag("text-size-normal").performScrollTo().performClick()
        waitUntil("as it comes") { kotlin.math.abs(titleHeight() - asItComes) < 1f }
        // Notifications switched on bring staying connected with them, which they need;
        // that can then be switched off by itself.
        openSettings(SettingsPage.NOTIFICATIONS)
        app.onNodeWithTag("notify-off").performScrollTo().performClick()
        waitFor("notifications, off", hasTestTag("notify-on"))
        assertFalse("still not staying connected", running())
        if (staying == null) {
            // Google Play's build: off is off, and on brings nothing else with it.
            waitFor("what off means", hasText(t("Off: nothing is announced.")))
            app.onNodeWithTag("notify-on").performScrollTo().performClick()
            waitFor("notifications, on", hasTestTag("notify-off"))
            assertTrue("still no choice to stay connected", app.onAllNodes(hasTestTag("stay-on") or hasTestTag("stay-off")).fetchSemanticsNodes().isEmpty())
            assertFalse("not staying connected", saysSo())
            return
        }
        app.onNodeWithTag("notify-on").performScrollTo().performClick()
        waitFor("staying connected, switched on with them", hasTestTag("stay-off"))
        waitUntil("the service, with the notifications") { running() }
        app.onNodeWithTag("stay-off").performScrollTo().performClick()
        waitUntil("the service gone again") { !running() }
        waitFor("the choice again", hasTestTag("stay-on"))
        app.onNodeWithTag("stay-on").performScrollTo().performClick()
        waitUntil("the service") { running() }
        waitUntil("the notification that says so") { saysSo() }

        app.onNodeWithTag("stay-off").performScrollTo().performClick()
        waitUntil("the service gone") { !running() }
        waitUntil("its notification gone") { !saysSo() }

        // Signing out ends it too: there is nobody left to stay connected for.
        app.onNodeWithTag("stay-on").performScrollTo().performClick()
        waitUntil("the service again") { running() }
        signOutHere()
        waitFor("the sign-in form", hasText(t("Sign in")))
        waitUntil("the service gone with the account") { !running() }
        waitUntil("its notification gone with the account") { !saysSo() }
    }
}
