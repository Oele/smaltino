package net.oele.smaltino

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.File
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.xmlpull.v1.XmlPullParser

/**
 * What the app keeps on the phone of an account: its session sealed by a key in Android's
 * keystore, and the device's store encrypted with a key of its own, so that someone who
 * reads the app's files reads none of it.
 */
@RunWith(AndroidJUnit4::class)
class KeptTest : AppTest() {
    private val context get() = instrumentation.targetContext
    private val sessions get() = File(context.noBackupFilesDir, Account.SESSIONS)

    /** The name of the file of `userId`'s session, as the app gives it. */
    private fun named(userId: String) = userId.toByteArray().joinToString("") { "%02x".format(it) }

    @Test
    fun aSignInIsKeptSealedWithItsStoreEncrypted() {
        val me = register("vera$run", "vera-secret-1")
        register("wim$run", "wim-secret-1")
        signIn("vera$run", "vera-secret-1")
        waitFor("an empty list", hasText(t("No conversations yet.")))
        val client = account.everyone().single()

        val kept = sessions.listFiles().orEmpty().map(File::getName)
        assertEquals(listOf(named(me) + ".sealed"), kept)
        val token = JSONObject(client.session()).getString("access_token")
        for (words in listOf(token, me)) assertFalse("$words in the kept session", holds(sessions, words))
        assertNotNull(Kept.from(File(sessions, kept.single())).storeKey)

        // A device whose store has no key holds a room's name where anyone reads it; this one does not.
        val wim = peer("wim$run", "wim-secret-1")
        val name = "Lighthouse $run"
        runBlocking { wim.createRoom(name, listOf(me), false, null) }
        waitFor("the invitation", hasText(name))
        waitUntil("the name in wim's store") { holds(File(wim.storeDir()), name) }
        assertFalse("the name in vera's store", holds(File(client.storeDir()), name))
    }

    /**
     * Sessions kept before they were sealed are sealed at the next start, their stores left
     * as they were made; a sealed one comes back with its store's key.
     */
    @Test
    fun aSessionFromBeforeIsSealedAndASealedOneComesBack() {
        val stores = File(context.noBackupFilesDir, "stores").path
        val old = register("xan$run", "xan-secret-1")
        val sealed = register("yde$run", "yde-secret-1")
        sessions.mkdirs()
        val (oldSession, sealedSession, storeKey) = runBlocking {
            val before = Client.login(stores, null, lab, "xan$run", "xan-secret-1", "from before")
            val key = Vault.newStoreKey()!!
            val after = Client.login(stores, key, lab, "yde$run", "yde-secret-1", "sealed")
            Triple(before.session(), after.session(), key).also {
                before.close()
                after.close()
            }
        }
        File(sessions, named(old) + ".json").writeText(oldSession)
        Kept(sealedSession, storeKey).sealInto(File(sessions, named(sealed) + ".sealed"))

        // The app started again, as far as what it kept goes.
        val again = Account(context, (context.applicationContext as SmaltinoApplication).notifier)
        try {
            waitUntil("both back") { again.accounts.value.toSet() == setOf(old, sealed) }
            assertEquals(
                setOf(named(old) + ".sealed", named(sealed) + ".sealed"),
                sessions.listFiles().orEmpty().map(File::getName).toSet(),
            )
            val fromBefore = Kept.from(File(sessions, named(old) + ".sealed"))
            assertEquals(oldSession, fromBefore.session)
            assertNull(fromBefore.storeKey)
            assertArrayEquals(storeKey, Kept.from(File(sessions, named(sealed) + ".sealed")).storeKey)
            assertFalse("the session from before still readable", holds(sessions, old))
        } finally {
            waitUntil("on screen") { again.stage.value !is Stage.Starting }
            while (again.stage.value is Stage.SignedIn) runBlocking { again.signOut() }
        }
    }

    /**
     * A kept session that cannot be read at a start, as where the keystore fails for a while
     * (as some do), is not lost for that: its file stays as it was, the account is listed,
     * and the form says it could not be read. Nothing is brought back, and no new device made.
     * At the next start the account is back, as the same device.
     */
    @Test
    fun aSessionThatCannotBeReadOnceIsKeptForTheNextStart() {
        val me = register("zia$run", "zia-secret-1")
        val (file, device) = keptSession(me, "zia$run", "zia-secret-1")
        val sealed = file.readBytes()
        var started: Account? = null
        try {
            failReads(file, java.security.ProviderException("Keystore operation failed"))
            val first = startedApp()
            val form = first.stage.value as? Stage.SignedOut
            assertEquals("the form for the account that could not be read", Unread(me, lost = false), form?.unread)
            assertEquals(unreadNotice, form?.notice)
            assertEquals("still listed", listOf(me), first.accounts.value)
            assertTrue("nothing brought back", first.everyone().isEmpty())
            assertArrayEquals("the file, as it was", sealed, file.readBytes())
            assertTrue("still kept, as far as the rest of the app knows", Account.kept(context))

            // The next start reads it.
            Kept.readForTests = null
            started = startedApp()
            val back = started.stage.value as? Stage.SignedIn
            assertEquals("back at the next start", me, back?.client?.userId())
            assertEquals("as the same device", device, back?.client?.deviceId())
        } finally {
            Kept.readForTests = null
            signOutAll(started)
            file.delete()
        }
    }

    /**
     * "Try again" on the form reads a session that could not be read once more: while it
     * still cannot be, the form stays and says so, and the file stays; once it can, the
     * account is back, as the same device.
     */
    @Test
    fun tryAgainReadsAKeptSessionAgain() {
        val me = register("bo$run", "bo-secret-1")
        val (file, device) = keptSession(me, "bo$run", "bo-secret-1")
        val sealed = file.readBytes()
        var started: Account? = null
        try {
            failReads(file, java.security.KeyStoreException("the keystore is not there yet"), times = 2)
            started = startedApp()
            show(started)
            waitFor("the form, saying so", hasText(unreadNotice))
            val username = app.onNodeWithTag("username").fetchSemanticsNode()
            assertEquals("the account's name, given", me, username.config.getOrNull(SemanticsProperties.EditableText)?.text)
            assertUnknownServer()
            assertTrue("a way out of it too", app.onAllNodes(hasTestTag("sign-out-instead")).fetchSemanticsNodes().isNotEmpty())
            shot("kept-unreadable")

            // Not yet: the form stays, and says so again.
            app.onNodeWithTag("read-again").performClick()
            waitUntil("tried") { reads == 0 }
            waitFor("the form, saying so again", hasText(unreadNotice))
            assertTrue("still the form", started.stage.value is Stage.SignedOut)
            assertArrayEquals("the file, as it was", sealed, file.readBytes())

            // Now it can be read.
            waitFor("the way to try again, ready", hasTestTag("read-again") and isEnabled())
            app.onNodeWithTag("read-again").performClick()
            waitFor("back", hasText("Back as $me"))
            assertEquals("as the same device", device, started.everyone().single().deviceId())
            assertEquals(listOf(me), started.accounts.value)
        } finally {
            Kept.readForTests = null
            signOutAll(started)
            file.delete()
        }
    }

    /**
     * A session the keystore's key can never open again (the key was lost, and Android made
     * a new one, which opens nothing the old one sealed) asks to sign in again, with nothing
     * to try again; and even so it is only let go of when the user chooses that, not by a
     * start. One failure of that kind is not taken for a lost key: it is read once more.
     */
    @Test
    fun aSessionNoKeyOpensAsksToSignInAgainAndGoesOnlyWhenChosen() {
        val me = register("cas$run", "cas-secret-1")
        val (file, _) = keptSession(me, "cas$run", "cas-secret-1")
        val settings = context.getSharedPreferences("smaltino", android.content.Context.MODE_PRIVATE)
        val previous = settings.getString("last-server", null)
        try {
            settings.edit().putString("last-server", lab).apply()
            // How a read that fails is taken.
            failReads(file, javax.crypto.AEADBadTagException("tag mismatch"))
            assertEquals("once, and read at a second try", me, Again.of(Kept.read(file).session)?.userId)
            assertEquals("a keystore that fails for a while", false, unreadable(file, java.security.KeyStoreException("busy")).lost)
            assertEquals("a key that never opens it", true, unreadable(file, javax.crypto.AEADBadTagException("tag mismatch"), times = 2).lost)
            val garbage = File(sessions, named("@nobody$run:localhost") + ".sealed").apply { writeBytes(byteArrayOf(7, 7, 7)) }
            try {
                assertEquals("what was not sealed here", true, assertUnreadable(garbage).lost)
            } finally {
                garbage.delete()
            }

            failReads(file, javax.crypto.AEADBadTagException("tag mismatch"), times = Int.MAX_VALUE)
            val first = startedApp()
            assertEquals(Unread(me, lost = true), (first.stage.value as? Stage.SignedOut)?.unread)
            assertTrue("kept over a start", file.isFile)
            // Not deleted by another start either.
            val started = startedApp()
            assertTrue("kept over another start", file.isFile)
            assertEquals("the last server is available", lab, started.lastServer)
            show(started)
            waitFor("the form, saying so", hasText(unreadNotice))
            assertTrue("nothing to try again", app.onAllNodes(hasTestTag("read-again")).fetchSemanticsNodes().isEmpty())
            val username = app.onNodeWithTag("username").fetchSemanticsNode()
            assertEquals("to sign in again as the account", me, username.config.getOrNull(SemanticsProperties.EditableText)?.text)
            assertUnknownServer()
            shot("kept-lost")

            app.onNodeWithTag("sign-out-instead").performClick()
            waitUntil("let go of") { started.accounts.value.isEmpty() }
            waitUntil("its file gone, as chosen") { !file.exists() }
            waitUntil("the form for anyone") { (started.stage.value as? Stage.SignedOut)?.let { it.unread == null && it.notice == null } == true }
            val server = app.onNodeWithTag("server").fetchSemanticsNode()
            assertEquals("ordinary sign-in still suggests the last server", lab, server.config.getOrNull(SemanticsProperties.EditableText)?.text)
        } finally {
            settings.edit().putString("last-server", previous).apply()
            Kept.readForTests = null
            file.delete()
        }
    }

    /** A store can be gone while the sealed session still says whose server to suggest. */
    @Test
    fun aMissingStoreKeepsTheAccountsOwnServerAtStartAndOnRetry() {
        val ann = register("ann$run", "ann-secret-1")
        val ben = register("ben$run", "ben-secret-1")
        val (first, _) = keptSession(ann, "ann$run", "ann-secret-1")
        val (second, _) = keptSession(ben, "ben$run", "ben-secret-1")
        val settings = context.getSharedPreferences("smaltino", android.content.Context.MODE_PRIVATE)
        val previous = settings.getString("last-server", null)
        try {
            settings.edit().putString("last-server", "$lab/other").apply()
            // Keep each real sign-in sealed, pointing at a directory no longer there.
            fun withoutStore(file: File): String {
                val held = Kept.from(file)
                val session = JSONObject(held.session)
                val missing = File(session.getString("store"), "missing")
                assertFalse(missing.exists())
                held.copy(session = session.put("store", missing.path).toString()).sealInto(file)
                return session.getString("homeserver")
            }
            val anns = withoutStore(first)
            val bens = withoutStore(second)
            failReads(second, java.security.KeyStoreException("busy"))
            val started = startedApp()
            app.runOnUiThread { started.show(ann) }
            show(started)

            fun field(tag: String) = app.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text
            fun known(user: String, server: String) {
                waitFor("the account's own server", hasTestTag("server") and hasText(server))
                assertEquals(Unread(user, lost = true, server = server), (started.stage.value as? Stage.SignedOut)?.unread)
                assertEquals(user, field("username"))
                assertEquals(server, field("server"))
                assertEquals("", field("password"))
                assertTrue("no retry for a missing store", app.onAllNodes(hasTestTag("read-again")).fetchSemanticsNodes().isEmpty())
            }
            known(ann, anns)
            shot("kept-missing-store")

            // Switching forms must discard the previous account's saveable fields.
            app.onNodeWithTag("server").performTextReplacement("$lab/edited")
            app.onNodeWithTag("password").performTextReplacement("for ann")
            app.runOnUiThread { started.show(ben) }
            waitFor("the unreadable account", hasTestTag("read-again"))
            assertEquals(ben, field("username"))
            assertUnknownServer()
            assertEquals("", field("password"))

            // Now the keystore opens. Restore fails, but the server is known.
            app.onNodeWithTag("read-again").performClick()
            known(ben, bens)
            assertTrue(first.isFile && second.isFile)
        } finally {
            Kept.readForTests = null
            settings.edit().putString("last-server", previous).apply()
            first.delete()
            second.delete()
        }
    }

    /** A soft logout still prevents restoring the old device if its saved server is missing. */
    @Test
    fun aSoftLogoutWithoutAServerOffersANewSignIn() {
        val me = register("eve$run", "eve-secret-1")
        val (file, device) = keptSession(me, "eve$run", "eve-secret-1")
        val settings = context.getSharedPreferences("smaltino", android.content.Context.MODE_PRIVATE)
        val previous = settings.getString("last-server", null)
        val shown = settings.getString("shown-account", null)
        val pending = settings.getStringSet("sign-in-again", null)?.toSet()
        var started: Account? = null
        try {
            settings.edit().putString("last-server", "$lab/other").putStringSet("sign-in-again", setOf(me)).apply()
            val held = Kept.from(file)
            val session = JSONObject(held.session)
            val ordinary = startedApp().stage.value as Stage.SignedOut
            assertEquals(Again(me, session.getString("homeserver")), ordinary.again)
            assertNull(ordinary.unread)

            for (bad in listOf("  ", null)) {
                if (bad == null) session.remove("homeserver") else session.put("homeserver", bad)
                held.copy(session = session.toString()).sealInto(file)
                val damaged = startedApp()
                val form = damaged.stage.value as Stage.SignedOut
                assertNull(form.again)
                assertEquals(Unread(me, lost = true), form.unread)
                assertTrue(damaged.everyone().isEmpty())
                assertTrue(file.isFile)
                started = damaged
            }
            val recovery = requireNotNull(started)
            show(recovery)
            waitFor("a new sign-in", hasText(unreadNotice))
            assertUnknownServer()
            assertEquals(me, app.onNodeWithTag("username").fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text)
            shot("kept-missing-server")

            signIn("eve$run", "eve-secret-1")
            waitFor("back on a new device", hasText("Back as $me"))
            assertTrue(recovery.everyone().single().deviceId() != device)
            assertFalse(me in settings.getStringSet("sign-in-again", null).orEmpty())
        } finally {
            signOutAll(started)
            settings.edit().putString("last-server", previous).putString("shown-account", shown)
                .putStringSet("sign-in-again", pending).apply()
            file.delete()
        }
    }

    @Test
    fun aSoftLogoutWithoutItsStoreOffersANewDeviceOnTheSameServer() {
        val me = register("ira$run", "ira-secret-1")
        val (file, device) = keptSession(me, "ira$run", "ira-secret-1")
        val settings = context.getSharedPreferences("smaltino", android.content.Context.MODE_PRIVATE)
        val shown = settings.getString("shown-account", null)
        val pending = settings.getStringSet("sign-in-again", null)?.toSet()
        val previous = settings.getString("last-server", null)
        val empty = File(context.noBackupFilesDir, "stores/empty-$run")
        val other = "@other$run:example.org"
        var started: Account? = null
        try {
            settings.edit().putString("last-server", "$lab/other").putStringSet("sign-in-again", setOf(me, other)).apply()
            val held = Kept.from(file)
            val server = JSONObject(held.session).getString("homeserver")
            assertTrue(empty.mkdir())
            for (bad in listOf("device_id", "store", "empty")) {
                val session = JSONObject(held.session)
                if (bad == "empty") session.put("store", empty.path) else session.remove(bad)
                held.copy(session = session.toString()).sealInto(file)
                val damaged = startedApp()
                val form = damaged.stage.value as Stage.SignedOut
                assertNull(form.again)
                assertEquals(Unread(me, lost = true, server = server), form.unread)
                assertTrue(damaged.everyone().isEmpty())
                assertTrue(me in settings.getStringSet("sign-in-again", null).orEmpty())
                started = damaged
            }
            val recovery = requireNotNull(started)
            show(recovery)
            waitFor("the original server", hasTestTag("server") and hasText(server))
            val field = app.onNodeWithTag("server").fetchSemanticsNode()
            assertEquals(true, field.config.getOrNull(SemanticsProperties.IsEditable))
            assertTrue(app.onAllNodes(hasTestTag("read-again")).fetchSemanticsNodes().isEmpty())
            signIn("ira$run", "ira-secret-1")
            waitFor("back on a new device", hasText("Back as $me"))
            assertTrue(recovery.everyone().single().deviceId() != device)
            assertEquals(setOf(other), settings.getStringSet("sign-in-again", null))
        } finally {
            signOutAll(started)
            settings.edit().putString("shown-account", shown).putString("last-server", previous)
                .putStringSet("sign-in-again", pending).apply()
            file.delete()
            empty.delete()
        }
    }

    @Test
    fun aKeptSessionMustBelongToTheAccountNamedByItsFile() {
        val owner = "@owner$run:example.org"
        val other = register("liv$run", "liv-secret-1")
        val (original, _) = keptSession(other, "liv$run", "liv-secret-1")
        val otherStore = File(JSONObject(Kept.from(original).session).getString("store"))
        val copy = File(sessions, named(owner) + ".sealed")
        val settings = context.getSharedPreferences("smaltino", android.content.Context.MODE_PRIVATE)
        val pending = settings.getStringSet("sign-in-again", null)?.toSet()
        val shown = settings.getString("shown-account", null)
        try {
            val saved = original.readBytes()
            copy.writeBytes(saved)
            settings.edit().putString("shown-account", owner).putStringSet("sign-in-again", setOf(other)).apply()
            fun checkOwner(started: Account) {
                val form = started.stage.value as Stage.SignedOut
                assertNull(form.again)
                assertEquals(Unread(owner, lost = true), form.unread)
                assertEquals(setOf(owner, other), started.accounts.value.toSet())
                assertTrue(started.everyone().isEmpty())
                assertArrayEquals(saved, copy.readBytes())
            }
            checkOwner(startedApp())
            failReads(copy, java.security.KeyStoreException("busy"))
            val started = startedApp()
            assertEquals(Unread(owner), (started.stage.value as Stage.SignedOut).unread)
            runBlocking { started.readAgain(owner) }
            checkOwner(started)
            show(started)
            waitFor("the account named by the file", hasTestTag("username") and hasText(owner))
            assertUnknownServer()
            app.onNodeWithTag("sign-out-instead").performClick()
            waitUntil("only the original account remains") { !copy.exists() && started.accounts.value == listOf(other) }
            assertArrayEquals(saved, original.readBytes())
            assertTrue(otherStore.isDirectory)
            assertEquals(setOf(other), settings.getStringSet("sign-in-again", null))
        } finally {
            Kept.readForTests = null
            settings.edit().putString("shown-account", shown).putStringSet("sign-in-again", pending).apply()
            copy.delete()
            original.delete()
        }
    }

    private fun assertUnknownServer() {
        val server = app.onNodeWithTag("server").fetchSemanticsNode()
        assertEquals("no guessed server", "", server.config.getOrNull(SemanticsProperties.EditableText)?.text)
        assertEquals("the user can supply the server", true, server.config.getOrNull(SemanticsProperties.IsEditable))
    }

    /** What the form says of a kept session that could not be read. */
    private val unreadNotice = t("A sign-in kept on this device could not be read. Sign in again.")

    /** How many more reads of the file named in [failReads] fail. */
    @Volatile private var reads = 0

    /** Has the next `times` reads of `file` fail with `failure`, as the keystore or the file would. */
    private fun failReads(file: File, failure: Exception, times: Int = 1) {
        reads = times
        Kept.readForTests = { read ->
            if (read == file && reads > 0) {
                reads -= 1
                throw failure
            }
        }
    }

    /** What [Kept.read] makes of `file` where the next `times` reads of it fail with `failure`. */
    private fun unreadable(file: File, failure: Exception, times: Int = 1): Unreadable {
        failReads(file, failure, times)
        return assertUnreadable(file).also { Kept.readForTests = null }
    }

    private fun assertUnreadable(file: File): Unreadable {
        try {
            Kept.read(file)
        } catch (e: Unreadable) {
            return e
        }
        throw AssertionError("$file read")
    }

    /**
     * A session of `me`, signed in to by the core alone and kept as the app keeps one, sealed
     * with its store's key, as if the app had signed in and been stopped; with its device.
     */
    private fun keptSession(me: String, name: String, password: String): Pair<File, String> {
        val stores = File(context.noBackupFilesDir, "stores").path
        sessions.mkdirs()
        val file = File(sessions, named(me) + ".sealed")
        val device = runBlocking {
            val key = Vault.newStoreKey()
            val client = Client.login(stores, key, lab, name, password, "kept")
            Kept(client.session(), key).sealInto(file)
            client.deviceId().also { client.close() }
        }
        return file to device
    }

    /** The app started again, as far as what it kept goes, once it has found out what it has. */
    private fun startedApp(): Account {
        val started = Account(context, (context.applicationContext as SmaltinoApplication).notifier)
        waitUntil("the start") { started.stage.value !is Stage.Starting }
        return started
    }

    /** Signs every account of `started` out, which lets go of what it kept. */
    private fun signOutAll(started: Account?) {
        if (started == null) return
        while (started.stage.value is Stage.SignedIn) runBlocking { started.signOut() }
    }

    /**
     * Puts the screens of `started` in the window, in place of those of the app as it was
     * started: its sign-in form, or a word that the account is back.
     */
    private fun show(started: Account) {
        app.runOnUiThread {
            app.activity.setContent {
                net.oele.smaltino.ui.SmaltinoTheme {
                    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                        when (val now = started.stage.collectAsState().value) {
                            is Stage.SignedOut -> key(now.again, now.unread) {
                                net.oele.smaltino.ui.SignInScreen(started, now.notice, now.back, now.again, now.unread)
                            }
                            is Stage.SignedIn -> Text("Back as ${now.client.userId()}")
                            Stage.Starting -> Text("Starting…")
                        }
                    }
                }
            }
        }
        app.waitForIdle()
    }

    /**
     * What Android moves to another device with the app, or puts into a backup, leaves out
     * what is not for there: unsent words and the files laid ready with them (the drafts),
     * and the app lock's salt and the hash of its code, which four digits make quick to find.
     * From Android 12 on, the app's files went from device to device even with backups off
     * (only rules for that keep anything out). Sessions and stores are where nothing is
     * taken from (noBackupFilesDir); caches never are.
     */
    @Test
    fun draftsAndTheLockStayOnThisDevice() {
        val application = manifestApplication()
        val rules = application["dataExtractionRules"] ?: 0
        val full = application["fullBackupContent"] ?: 0
        assertTrue("rules for moving the app's data (dataExtractionRules)", rules != 0)
        assertTrue("rules for its backups before Android 12 (fullBackupContent)", full != 0)
        val left = setOf("sharedpref drafts.xml", "sharedpref laid-ready.xml", "sharedpref app-lock.xml", "sharedpref share-shortcuts.xml", "file drafts")
        val moving = excluded(rules)
        for (way in listOf("cloud-backup", "device-transfer")) {
            val out = moving[way].orEmpty()
            assertTrue("$way leaves out ${left - out}", out.containsAll(left))
        }
        val before12 = excluded(full)["full-backup-content"].orEmpty()
        assertTrue("backups before Android 12 leave out ${left - before12}", before12.containsAll(left))
    }

    /**
     * A message's file, decrypted for another app it was shared to (cache/shared), is not
     * kept for good: it was there for anyone who reads the app's files, long after.
     */
    @Test
    fun filesSharedOnwardAreClearedAway() {
        val shared = File(context.cacheDir, "shared").apply { mkdirs() }
        val old = File(shared, "plan-$run.pdf").apply {
            writeText("a decrypted file, shared yesterday")
            setLastModified(System.currentTimeMillis() - 25 * 3600_000L)
        }
        val fresh = File(shared, "photo-$run.jpg").apply { writeText("a decrypted file, shared just now") }
        try {
            startAgain()
            waitUntil("yesterday's copy gone") { !old.exists() }
            assertTrue("the one just shared still there, for the app it went to", fresh.exists())
        } finally {
            old.delete()
            fresh.delete()
        }
    }

    /** The attributes of the app's manifest's `application` that name a resource, by their names. */
    private fun manifestApplication(): Map<String, Int> {
        // The app's own manifest, among those its resources come from (Android's own is one).
        for (cookie in 0..8) {
            val manifest = runCatching { context.assets.openXmlResourceParser(cookie, "AndroidManifest.xml") }.getOrNull() ?: continue
            var ours = false
            val found = HashMap<String, Int>()
            while (manifest.next() != XmlPullParser.END_DOCUMENT) {
                if (manifest.eventType != XmlPullParser.START_TAG) continue
                if (manifest.name == "manifest") ours = manifest.getAttributeValue(null, "package") == context.packageName
                if (manifest.name == "application") {
                    for (n in 0 until manifest.attributeCount) found[manifest.getAttributeName(n)] = manifest.getAttributeResourceValue(n, 0)
                }
            }
            manifest.close()
            if (ours) return found
        }
        throw AssertionError("the app's own manifest not found")
    }

    /** What the rules in the XML resource `id` leave out, as "domain path", under each part. */
    private fun excluded(id: Int): Map<String, Set<String>> {
        val parts = HashMap<String, MutableSet<String>>()
        val rules = context.resources.getXml(id)
        var part = ""
        while (rules.next() != XmlPullParser.END_DOCUMENT) {
            if (rules.eventType != XmlPullParser.START_TAG) continue
            when (rules.name) {
                "cloud-backup", "device-transfer", "full-backup-content" -> part = rules.name
                "exclude" -> parts.getOrPut(part, ::HashSet) += "${rules.getAttributeValue(null, "domain")} ${rules.getAttributeValue(null, "path")}"
            }
        }
        rules.close()
        return parts
    }

    /** Whether any file below `dir` holds `words` as they are written. */
    private fun holds(dir: File, words: String): Boolean {
        // Read a byte to a letter, so that the words are found wherever their bytes are.
        return dir.walk().filter(File::isFile).any { String(it.readBytes(), Charsets.ISO_8859_1).contains(words) }
    }
}
