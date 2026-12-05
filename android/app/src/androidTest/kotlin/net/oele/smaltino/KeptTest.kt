package net.oele.smaltino

import androidx.compose.ui.test.hasText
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
        waitFor("an empty list", hasText("No conversations yet."))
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
        val left = setOf("sharedpref drafts.xml", "sharedpref laid-ready.xml", "sharedpref app-lock.xml", "file drafts")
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
