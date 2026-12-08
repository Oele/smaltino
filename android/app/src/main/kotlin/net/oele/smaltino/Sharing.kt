package net.oele.smaltino

import android.net.Uri
import kotlinx.coroutines.flow.MutableStateFlow

/** What another app handed over to be sent on: words, a file, or both. */
data class Shared(val text: String?, val file: Uri?)

/** What was shared, laid ready in the box of the one conversation chosen for it, by its room ID. */
data class Laid(val roomId: String, val shared: Shared)

/**
 * What was shared to the app from another one ("Share" there, smaltino chosen), while it
 * waits for the user to say which conversations it is for ([waiting], ui/SendTo.kt). To
 * several, it is sent at once; to one, that conversation opens with it laid ready ([laid]):
 * the conversation takes it into its box, where it can still be changed or left unsent.
 */
object Sharing {
    val waiting = MutableStateFlow<Shared?>(null)
    val laid = MutableStateFlow<Laid?>(null)
}
