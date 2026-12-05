package net.oele.smaltino

import android.net.Uri
import kotlinx.coroutines.flow.MutableStateFlow

/** What another app handed over to be sent on: words, a file, or both. */
data class Shared(val text: String?, val file: Uri?)

/**
 * What was shared to the app from another one ("Share" there, smaltino chosen), while it
 * waits for the user to say which conversation it is for. The room list says that it
 * waits; the conversation that is opened next takes it into its box, where it can still
 * be changed or left unsent.
 */
object Sharing {
    val waiting = MutableStateFlow<Shared?>(null)
}
