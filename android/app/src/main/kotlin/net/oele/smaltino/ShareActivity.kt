package net.oele.smaltino

import android.app.Activity
import android.content.ClipData
import android.content.Intent
import android.os.Bundle
import android.util.Log

/**
 * Where "Share" in another app arrives, and is handed on at once to smaltino's own window.
 *
 * Android starts what is chosen in its share sheet in the task of the app that shares:
 * its window, as the overview of recent apps shows it. When that was smaltino itself, a
 * second smaltino was left in the other app's window after the sharing was done, beside
 * smaltino's own. WhatsApp, seen from outside,
 * chooses the chat in the other app's window and then opens it in its own, closing the
 * first. This hands over before anything is chosen: smaltino's own window comes to the front
 * with the list to choose from, and this one is gone before it was ever shown. The other
 * app's window shows that app again, and there is one smaltino.
 *
 * Android lets an app read a shared file for as long as the activity that received it
 * lives; this one lives for an instant. So the permission is passed on with the rest
 * (FLAG_GRANT_READ_URI_PERMISSION, for the file and the ClipData that carries it), to
 * [MainActivity], which keeps it for as long as it lives.
 */
class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        try {
            val incoming = intent ?: return
            if (!incoming.isShare || !incoming.extrasReadable()) return
            val what = incoming.readShare(this) ?: return
            val onward = Intent(incoming.action)
                .setClass(this, MainActivity::class.java)
                .setType(incoming.type)
                .addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP or
                        Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            what.text?.let { onward.putExtra(Intent.EXTRA_TEXT, it) }
            what.shortcut?.let { onward.putExtra(Intent.EXTRA_SHORTCUT_ID, it) }
            // The words and the files alone go on, and the leave to read them with the clip:
            // nothing else that the other app put in.
            for (uri in what.files) {
                val clip = onward.clipData
                if (clip == null) onward.clipData = ClipData.newRawUri(null, uri)
                else clip.addItem(ClipData.Item(uri))
            }
            startActivity(onward)
        } catch (_: RuntimeException) {
            // (Android lets nobody pass on what was taken back meanwhile.)
            Log.w("smaltino", "a share could not be handed on")
        } finally {
            // Before it is shown at all (Theme.NoDisplay asks this of it).
            finish()
        }
    }
}

/**
 * Whether what came with an intent (its extras) can be read; where not, it is taken away,
 * and the intent comes with nothing. Another app can put in what this app cannot unpack, a
 * Parcelable of a class of its own, and reading it stopped the app: on Android 12 and older
 * reading any extra unpacks them all, and from 13 on the one that is read. Every one is
 * unpacked here once, by itself, where that can be caught.
 */
internal fun Intent.extrasReadable(): Boolean = try {
    extras?.let { all ->
        @Suppress("DEPRECATION")
        for (key in all.keySet()) all.get(key)
    }
    true
} catch (e: RuntimeException) {
    // (BadParcelableException mostly; whatever else unpacking a stranger's parcel throws.)
    android.util.Log.w("smaltino", "an intent's extras could not be read, and were let go", e)
    replaceExtras(null as Bundle?)
    false
}
