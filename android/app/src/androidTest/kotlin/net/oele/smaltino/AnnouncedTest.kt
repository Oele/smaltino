package net.oele.smaltino

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Test

/** What a push that woke the app waits for before the app goes to rest again. */
class AnnouncedTest {
    private var clock = 100_000L
    private val announced = Announced { clock }

    /** Whether the wait for a push about `event` in `room` is over at once. */
    private fun over(event: String?, room: String?): Boolean = runBlocking {
        withTimeoutOrNull(200) { announced.wait(event, room) } != null
    }

    @Test
    fun anInvitationFromBeforeIsNoAnswerToWhatComesInItsRoom() {
        announced.add("!kiln")
        assertEquals("the invitation's own push, right after it", true, over("\$invite", "!kiln"))
        clock += 5_000
        assertEquals("a push for a message in the room, joined since", false, over("\$message", "!kiln"))
        announced.add("\$message")
        clock += 60_000
        assertEquals("the message announced, however long before", true, over("\$message", "!kiln"))
        assertEquals("another room's", false, over("\$other", "!glaze"))
        assertEquals("a push that says no event", false, over(null, "!kiln"))
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun whatIsAnnouncedWhileItIsWaitedForEndsTheWait() = runBlocking {
        for (said in listOf("\$ring", "!wheel")) {
            clock += 60_000
            val waiting = async(start = CoroutineStart.UNDISPATCHED) { withTimeoutOrNull(5_000) { announced.wait("\$ring", "!wheel") } != null }
            announced.add("\$other")
            announced.add(said)
            assertEquals(said, true, waiting.await())
        }
    }
}
