package net.oele.smaltino

import android.Manifest
import android.content.Context
import android.os.Build
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import java.io.File
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Google's push only while notifications are on (Push.kt). Before Android allows them, as
 * after a fresh install, Firebase is not started and no token is asked for, so nothing of
 * the device reaches Google; allowed, the device is registered with the homeserver; turned
 * off, the homeserver forgets its token, and Google does too; on again, it is registered
 * anew. Firebase is a stand-in that counts what it is asked (Push.forTests): a test build
 * has no Firebase project, and the tests never reach Google. Android is said to allow
 * notifications or not (Notifier.allowedForTests): a permission taken back stops the app.
 */
@RunWith(AndroidJUnit4::class)
class GooglePushTest : AppTest() {
    private val context get() = instrumentation.targetContext
    private val notifier get() = (context.applicationContext as SmaltinoApplication).notifier
    private val settings get() = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)
    private val firebase = StandIn()

    /** Firebase as the app asks it: a token of its own until it is told to forget it. */
    private inner class StandIn : FirebaseCalls {
        val started = AtomicInteger()
        val asked = AtomicInteger()
        val forgotten = AtomicInteger()

        @Volatile var token: String? = null

        override fun start(context: Context) {
            started.incrementAndGet()
        }

        override fun token(): Task<String> {
            val made = asked.incrementAndGet()
            return Tasks.forResult(token ?: "fcm-$run-$made".also { token = it })
        }

        override fun deleteToken(): Task<Void> {
            forgotten.incrementAndGet()
            token = null
            return Tasks.forResult<Void>(null)
        }
    }

    @Before
    fun asAfterAFreshInstall() {
        // (Granted all the same, so that "allowed" below is what Android says as well.)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            instrumentation.uiAutomation.grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
        // Not allowed by Android, and nothing chosen in the app; then a build with push.
        notifier.allowedForTests = false
        settings.edit().remove("notify").remove(KEY).remove(LEFT).commit()
        Push.forTests = firebase to GATEWAY
    }

    @After
    fun asItComes() {
        Push.forTests = null
        notifier.allowedForTests = null
        settings.edit().remove("notify").remove(KEY).remove(LEFT).commit()
        Push.registered.value = false
        Built.staying?.want(context, false)
        notifier.changes.value += 1
    }

    /** The pushkeys of Google's push that the homeserver holds for the account of `client`. */
    private fun pushkeys(client: Client): List<String> {
        val token = JSONObject(client.session()).getString("access_token")
        val all = JSONObject(send("GET", "/_matrix/client/v3/pushers", JSONObject(), token)).getJSONArray("pushers")
        return (0 until all.length()).map(all::getJSONObject).filter { it.getString("app_id") == Push.APP_ID }.map { it.getString("pushkey") }
    }

    /** Waits until what the homeserver holds for `client` is as wanted: asked four times a second. */
    private fun waitForPushkeys(what: String, client: Client, wanted: (List<String>) -> Boolean) =
        waitUntil(what) { wanted(pushkeys(client)).also { if (!it) Thread.sleep(250) } }

    /** Time for what an account's start sets going, which asks Firebase at once where it may. */
    private fun settled() {
        app.waitForIdle()
        Thread.sleep(3_000)
    }

    @Test
    fun googleHearsOfTheDeviceOnlyWhileNotificationsAreOn() {
        register("una$run", "una-secret-1")
        signIn("una$run", "una-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()

        // Signed in, notifications not yet allowed: Firebase neither started nor asked, and
        // the homeserver told of nothing.
        settled()
        assertEquals("Firebase started", 0, firebase.started.get())
        assertEquals("tokens asked for", 0, firebase.asked.get())
        assertEquals("pushers", emptyList<String>(), pushkeys(client))
        assertFalse("registered", Push.registered.value)
        // Nor Google's own Firebase: no app of it, and no installation kept on the device.
        assertTrue("Firebase apps", FirebaseApp.getApps(context).isEmpty())
        val kept = context.filesDir.list().orEmpty().filter { it.startsWith("PersistedInstallation") } +
            File(context.applicationInfo.dataDir, "shared_prefs").list().orEmpty().filter { it.startsWith("com.google.android.gms.appid") }
        assertEquals("a Firebase installation kept", emptyList<String>(), kept)

        // Allowed, as when Android's question is answered: the device is registered.
        notifier.allowedForTests = true
        notifier.want(true)
        waitForPushkeys("the device registered with the homeserver", client) { it.isNotEmpty() && it == listOfNotNull(firebase.token) }
        assertTrue("registered", Push.registered.value)
        assertEquals("forgotten", 0, firebase.forgotten.get())

        // Turned off in the settings: the homeserver forgets the token, and Google does.
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        app.onNodeWithTag("notify-off").performScrollTo().performClick()
        waitFor("notifications, off", hasTestTag("notify-on"))
        waitForPushkeys("the pusher gone", client) { it.isEmpty() }
        waitUntil("Google told to forget the token") { firebase.forgotten.get() == 1 }
        assertFalse("registered", Push.registered.value)
        assertFalse("a token kept", settings.contains(KEY) || settings.contains(LEFT))

        // Off, nothing is asked of Google: not at an account's next start either.
        val asked = firebase.asked.get()
        Push.register(context, client, account.deviceName())
        settled()
        assertEquals("tokens asked for while off", asked, firebase.asked.get())
        assertEquals("pushers while off", emptyList<String>(), pushkeys(client))

        // On again: registered anew, with a new token.
        app.onNodeWithTag("notify-on").performScrollTo().performClick()
        waitFor("notifications, on", hasTestTag("notify-off"))
        waitForPushkeys("the device registered again", client) { it.isNotEmpty() && it == listOfNotNull(firebase.token) }
        assertTrue("registered", Push.registered.value)
    }

    /**
     * An earlier version registered the device whatever the notifications: with them off, the
     * homeserver and Google forget that token at the account's next start, and no new one is
     * asked for.
     */
    @Test
    fun aTokenFromBeforeIsTakenBackWhileNotificationsAreOff() {
        register("ude$run", "ude-secret-1")
        signIn("ude$run", "ude-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val before = "fcm-$run-before"
        firebase.token = before
        runBlocking { client.setPusher(GATEWAY, Push.APP_ID, before, account.deviceName(), "en", null) }
        settings.edit().putString(KEY, before).commit()
        assertEquals(listOf(before), pushkeys(client))

        Push.register(context, client, account.deviceName())
        waitForPushkeys("the pusher from before gone", client) { it.isEmpty() }
        waitUntil("Google told to forget the token") { firebase.forgotten.get() == 1 }
        waitUntil("no token kept") { !settings.contains(KEY) && !settings.contains(LEFT) }
        assertEquals("tokens asked for", 0, firebase.asked.get())
        assertFalse("registered", Push.registered.value)
    }

    private companion object {
        /** Where the homeserver is told the gateway is: nothing listens there, and nothing is pushed. */
        const val GATEWAY = "http://127.0.0.1:9/_matrix/push/v1/notify"

        /** What Push.kt keeps the token under, and one the homeservers forgot and Google not yet. */
        const val KEY = "push-key"
        const val LEFT = "push-key-left"
    }
}
