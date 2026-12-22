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
import java.io.IOException
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Google's push only while notifications are on (Push.kt). Before Android allows them, as
 * after a fresh install, Firebase is not started and no token is asked for, so nothing of
 * the device reaches Google; allowed, the device is registered with the homeserver; turned
 * off, the homeserver forgets its token, and Google forgets the token and the app's Firebase
 * installation; on again, it is registered anew, with a token of a new installation.
 * Firebase is a stand-in that counts what it is asked (Push.forTests): a test build
 * has no Firebase project, and the tests never reach Google. Android is said to allow
 * notifications or not (Notifier.allowedForTests): a permission taken back stops the app.
 */
@RunWith(AndroidJUnit4::class)
class GooglePushTest : AppTest() {
    private val context get() = instrumentation.targetContext
    private val smaltino get() = context.applicationContext as SmaltinoApplication
    private val notifier get() = smaltino.notifier
    private val settings get() = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)
    private val firebase = StandIn()

    /**
     * Firebase as the app asks it: a token of its own until it is told to forget it, of the
     * installation that stands for the device with Google, made with the first token asked
     * for where there is none. As Firebase does, an installation deleted while a token is
     * kept is made anew at once, for that token.
     */
    private inner class StandIn : FirebaseCalls {
        val started = AtomicInteger()
        val asked = AtomicInteger()
        val forgotten = AtomicInteger()
        val installations = AtomicInteger()
        val deleted = AtomicInteger()

        @Volatile var token: String? = null
        @Volatile var installation: String? = null

        /** How many of the next deletions of the installation fail, as when Google is out of reach. */
        @Volatile var unreachable = 0

        override fun start(context: Context) {
            started.incrementAndGet()
        }

        private fun installation() = installation ?: "fid-$run-${installations.incrementAndGet()}".also { installation = it }

        override fun token(): Task<String> {
            val made = asked.incrementAndGet()
            return Tasks.forResult(token ?: "fcm-${installation()}-$made".also { token = it })
        }

        override fun deleteToken(): Task<Void> {
            forgotten.incrementAndGet()
            token = null
            return Tasks.forResult<Void>(null)
        }

        override fun deleteInstallation(): Task<Void> {
            deleted.incrementAndGet()
            if (unreachable > 0) {
                unreachable--
                return Tasks.forException(IOException("SERVICE_NOT_AVAILABLE"))
            }
            installation = null
            if (token != null) installation()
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
        settings.edit().remove("notify").remove(KEY).remove(LEFT).remove(LEFTOVER_GONE).commit()
        Push.forTests = firebase to GATEWAY
    }

    @After
    fun asItComes() {
        Push.forTests = null
        notifier.allowedForTests = null
        settings.edit().remove("notify").remove(KEY).remove(LEFT).remove(LEFTOVER_GONE).commit()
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

    /**
     * Waits until what the homeserver holds for `client` is as wanted: asked four times a
     * second. (The app keeps the token, and says it is registered, a moment after the
     * homeserver lists it: wait for that too.)
     */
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
        // (firebase-installations 20 keeps it among the files kept out of backups; earlier
        // versions among the others.)
        val kept = listOf(context.noBackupFilesDir, context.filesDir).flatMap { it.list().orEmpty().filter { name -> name.startsWith("PersistedInstallation") } } +
            File(context.applicationInfo.dataDir, "shared_prefs").list().orEmpty().filter { it.startsWith("com.google.android.gms.appid") }
        assertEquals("a Firebase installation kept", emptyList<String>(), kept)

        // Allowed, as when Android's question is answered: the device is registered.
        notifier.allowedForTests = true
        notifier.want(true)
        waitForPushkeys("the device registered with the homeserver", client) { it.isNotEmpty() && it == listOfNotNull(firebase.token) }
        waitUntil("registered") { Push.registered.value }
        assertEquals("forgotten", 0, firebase.forgotten.get())

        // Turned off in the settings: the homeserver forgets the token, and Google forgets
        // the token and then the installation, so that nothing of the device is left with it.
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        app.onNodeWithTag("notify-off").performScrollTo().performClick()
        waitFor("notifications, off", hasTestTag("notify-on"))
        waitForPushkeys("the pusher gone", client) { it.isEmpty() }
        waitUntil("Google told to forget the token") { firebase.forgotten.get() == 1 }
        waitUntil("Google told to forget the installation") { firebase.deleted.get() == 1 }
        assertEquals("an installation left with Google", null, firebase.installation)
        assertFalse("registered", Push.registered.value)
        assertFalse("a token kept", settings.contains(KEY) || settings.contains(LEFT))

        // Off, nothing is asked of Google: not at an account's next start either.
        val asked = firebase.asked.get()
        Push.register(context, client, account.deviceName())
        settled()
        assertEquals("tokens asked for while off", asked, firebase.asked.get())
        assertEquals("pushers while off", emptyList<String>(), pushkeys(client))
        assertEquals("installations deleted", 1, firebase.deleted.get())

        // On again: registered anew, with a token of a new installation.
        app.onNodeWithTag("notify-on").performScrollTo().performClick()
        waitFor("notifications, on", hasTestTag("notify-off"))
        waitForPushkeys("the device registered again", client) { it.isNotEmpty() && it == listOfNotNull(firebase.token) }
        waitUntil("registered") { Push.registered.value }
        assertEquals("installations made", 2, firebase.installations.get())
        assertTrue("a token of the new installation: ${firebase.token}", firebase.token.orEmpty().startsWith("fcm-fid-$run-2-"))
    }

    /**
     * Notifications refused in Android's settings, which stops the app: as an account comes
     * back at the next start with them off, the homeserver forgets the device's token, and
     * Google the token and the installation.
     */
    @Test
    fun refusedInAndroidsSettingsGoogleForgetsTheDeviceAtTheNextStart() {
        register("ria$run", "ria-secret-1")
        signIn("ria$run", "ria-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        notifier.allowedForTests = true
        notifier.want(true)
        waitForPushkeys("the device registered with the homeserver", client) { it.isNotEmpty() && it == listOfNotNull(firebase.token) }
        waitUntil("registered") { Push.registered.value }

        // Refused in Android's settings: the app is stopped, and hears of no change. At the
        // next start the account comes back with notifications off.
        val asked = firebase.asked.get()
        notifier.allowedForTests = false
        Push.register(context, client, account.deviceName())
        waitForPushkeys("the pusher gone", client) { it.isEmpty() }
        waitUntil("Google told to forget the token") { firebase.forgotten.get() == 1 }
        waitUntil("Google told to forget the installation") { firebase.deleted.get() == 1 }
        assertEquals("an installation left with Google", null, firebase.installation)
        waitUntil("no token kept") { !settings.contains(KEY) && !settings.contains(LEFT) }
        assertEquals("tokens asked for while off", asked, firebase.asked.get())
        assertFalse("registered", Push.registered.value)
    }

    /**
     * Where Android allows notifications from the start, as up to Android 12, which has
     * nothing to ask: no token is asked for, and so no installation made, before an account
     * is signed in; the device is registered as it signs in. (Such a build starts Firebase
     * itself with the app, Push.start: before this test, which is not a build with push.)
     */
    @Test
    fun allowedFromTheStartGoogleIsAskedOnlyOnceAnAccountIsSignedIn() {
        notifier.allowedForTests = true
        notifier.changes.value += 1
        settled()
        assertEquals("tokens asked for before signing in", 0, firebase.asked.get())
        assertEquals("installations made before signing in", 0, firebase.installations.get())

        register("ola$run", "ola-secret-1")
        signIn("ola$run", "ola-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        waitForPushkeys("the device registered as it signed in", client) { it.isNotEmpty() && it == listOfNotNull(firebase.token) }
        assertEquals("installations made", 1, firebase.installations.get())
    }

    /**
     * An earlier version registered the device whatever the notifications: with them off, the
     * homeserver and Google forget that token at the account's next start, Google the
     * installation as well, and no new one is asked for.
     */
    @Test
    fun aTokenFromBeforeIsTakenBackWhileNotificationsAreOff() {
        register("ude$run", "ude-secret-1")
        signIn("ude$run", "ude-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()
        val before = "fcm-$run-before"
        firebase.token = before
        firebase.installation = "fid-$run-before"
        runBlocking { client.setPusher(GATEWAY, Push.APP_ID, before, account.deviceName(), "en", null) }
        settings.edit().putString(KEY, before).commit()
        assertEquals(listOf(before), pushkeys(client))

        Push.register(context, client, account.deviceName())
        waitForPushkeys("the pusher from before gone", client) { it.isEmpty() }
        waitUntil("Google told to forget the token") { firebase.forgotten.get() == 1 }
        waitUntil("Google told to forget the installation") { firebase.deleted.get() == 1 }
        assertEquals("an installation left with Google", null, firebase.installation)
        waitUntil("no token kept") { !settings.contains(KEY) && !settings.contains(LEFT) }
        assertEquals("tokens asked for", 0, firebase.asked.get())
        assertFalse("registered", Push.registered.value)
        // Google forgot the device's one installation: what the start would clean up is gone
        // with it, and the next start asks nothing more of Google.
        assertTrue("the installation from before noted as gone", settings.getBoolean(LEFTOVER_GONE, false))
        startedAfterAnUpdate()
        assertEquals("tokens forgotten", 1, firebase.forgotten.get())
        assertEquals("installations deleted", 1, firebase.deleted.get())
    }

    /**
     * Where a token is kept, the start leaves it to the account's start, which has the
     * homeserver forget the token first ([Push.withdraw]): Google is not asked twice.
     */
    @Test
    fun aKeptTokenIsLeftToTheAccountsStart() {
        firebase.token = "fcm-$run-before"
        firebase.installation = "fid-$run-before"
        settings.edit().putString(KEY, "fcm-$run-before").commit()
        startedAfterAnUpdate()
        assertEquals("tokens forgotten", 0, firebase.forgotten.get())
        assertEquals("installations deleted", 0, firebase.deleted.get())
        assertFalse("noted as done", settings.getBoolean(LEFTOVER_GONE, false))
    }

    /**
     * Versions 2057 to 2079 had Google forget only the token as notifications went off, and
     * kept the app's Firebase installation, with nothing kept here to say so. At the first
     * start with them off after the update, Google deletes it, once: the next start neither
     * starts Firebase nor asks anything of it.
     */
    @Test
    fun anInstallationAnEarlierVersionLeftGoesOnceAtAStart() {
        firebase.installation = "fid-$run-before"
        startedAfterAnUpdate()
        assertEquals("installations deleted", 1, firebase.deleted.get())
        assertNull("an installation left with Google", firebase.installation)
        assertEquals("tokens asked for", 0, firebase.asked.get())
        assertTrue("noted as done", settings.getBoolean(LEFTOVER_GONE, false))

        val started = firebase.started.get()
        val forgotten = firebase.forgotten.get()
        startedAfterAnUpdate()
        assertEquals("Firebase started at the next start", started, firebase.started.get())
        assertEquals("tokens forgotten at the next start", forgotten, firebase.forgotten.get())
        assertEquals("installations deleted at the next start", 1, firebase.deleted.get())
    }

    /**
     * Before version 2057 Firebase started with the app and made a token, and so an
     * installation, on every device: also on one never signed in, which kept no token here.
     * At the first start with notifications off, Google forgets the token and then the
     * installation, and none is made anew for the token.
     */
    @Test
    fun aTokenFromBeforeAnySignInGoesWithItsInstallationAtAStart() {
        firebase.token = "fcm-$run-before"
        firebase.installation = "fid-$run-before"
        startedAfterAnUpdate()
        assertEquals("tokens forgotten", 1, firebase.forgotten.get())
        assertNull("a token left", firebase.token)
        assertEquals("installations deleted", 1, firebase.deleted.get())
        assertNull("an installation left with Google", firebase.installation)
        assertEquals("installations made", 0, firebase.installations.get())
        assertTrue("noted as done", settings.getBoolean(LEFTOVER_GONE, false))
    }

    /**
     * With notifications on, the installation is in use, and goes when they are turned off
     * ([Push.withdraw]): nothing is deleted at a start, nor noted as done. Off by a later
     * start, it goes then.
     */
    @Test
    fun withNotificationsOnNothingIsDeletedAtAStart() {
        firebase.installation = "fid-$run-before"
        notifier.allowedForTests = true
        startedAfterAnUpdate()
        assertEquals("tokens forgotten", 0, firebase.forgotten.get())
        assertEquals("installations deleted", 0, firebase.deleted.get())
        assertEquals("the installation", "fid-$run-before", firebase.installation)
        assertFalse("noted as done", settings.getBoolean(LEFTOVER_GONE, false))

        notifier.allowedForTests = false
        startedAfterAnUpdate()
        assertEquals("installations deleted", 1, firebase.deleted.get())
        assertNull("an installation left with Google", firebase.installation)
    }

    /**
     * Where Google could not delete it, as when it is out of reach, the installation stays
     * and nothing is noted: the next start tries again.
     */
    @Test
    fun anInstallationGoogleCouldNotDeleteIsTriedAgainAtTheNextStart() {
        firebase.installation = "fid-$run-before"
        firebase.unreachable = 1
        startedAfterAnUpdate()
        assertEquals("deletions asked for", 1, firebase.deleted.get())
        assertEquals("the installation", "fid-$run-before", firebase.installation)
        assertFalse("noted as done", settings.getBoolean(LEFTOVER_GONE, false))

        startedAfterAnUpdate()
        assertEquals("deletions asked for", 2, firebase.deleted.get())
        assertNull("an installation left with Google", firebase.installation)
        assertTrue("noted as done", settings.getBoolean(LEFTOVER_GONE, false))
    }

    /**
     * Installed afresh, the app ran no earlier version, which could have left an
     * installation: at its first start with notifications off Firebase is neither started
     * (which reaches Google Play services) nor asked anything, and that is noted, so that a
     * later update does not ask either.
     */
    @Test
    fun aFreshInstallNeitherStartsNorAsksFirebaseAtAStart() {
        runBlocking { Push.forgetLeftover(smaltino, afresh = { true }) }
        assertTrue("noted as done", settings.getBoolean(LEFTOVER_GONE, false))
        startedAfterAnUpdate()
        assertEquals("Firebase started", 0, firebase.started.get())
        assertEquals("tokens forgotten", 0, firebase.forgotten.get())
        assertEquals("installations deleted", 0, firebase.deleted.get())
        assertTrue("Firebase apps", FirebaseApp.getApps(context).isEmpty())
    }

    /**
     * What the app's start has done once ([Push.forgetLeftover]), where the app was put on
     * the device over an earlier version.
     */
    private fun startedAfterAnUpdate() = runBlocking { Push.forgetLeftover(smaltino, afresh = { false }) }

    private companion object {
        /** Where the homeserver is told the gateway is: nothing listens there, and nothing is pushed. */
        const val GATEWAY = "http://127.0.0.1:9/_matrix/push/v1/notify"

        /** What Push.kt keeps the token under, and one the homeservers forgot and Google not yet. */
        const val KEY = "push-key"
        const val LEFT = "push-key-left"

        /** Noted once Google has deleted an installation an earlier version may have left, or there can be none. */
        const val LEFTOVER_GONE = "fid-cleanup-1"
    }
}
