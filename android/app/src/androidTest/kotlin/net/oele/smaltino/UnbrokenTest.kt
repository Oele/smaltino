package net.oele.smaltino

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** What the build changes in LiveKit (UnbrokenOffers in app/build.gradle.kts). */
class UnbrokenTest {
    /**
     * An offer to the SFU that is being made is also sent, whatever is asked meanwhile. Broken
     * off between the two, the call has nothing of us for as long as it lasts.
     */
    @Test
    fun anOfferThatIsBeingMadeIsSentWhateverIsAskedMeanwhile() {
        val scope = CoroutineScope(Dispatchers.Default)
        try {
            val made = CountDownLatch(1)
            val sent = AtomicInteger()
            val work: suspend (Int) -> Unit = {
                made.countDown()
                delay(200)
                sent.incrementAndGet()
            }
            // (LiveKit's own, by its compiled name: to Kotlin it is internal there. Kept under it
            // in the small build that is tested: KeptForTests in app/build.gradle.kts.)
            @Suppress("UNCHECKED_CAST")
            val offer = Class.forName("io.livekit.android.util.CoroutineUtilKt")
                .getMethod("debounce", Long::class.javaPrimitiveType, CoroutineScope::class.java, Function2::class.java)
                .invoke(null, 20L, scope, work) as (Int) -> Unit
            offer(1)
            assertTrue("the first is being made", made.await(10, TimeUnit.SECONDS))
            offer(2)
            Thread.sleep(2_000)
            assertEquals("both sent", 2, sent.get())
            // Of those that come while one still waits only the last is done, as before.
            repeat(5) { offer(it) }
            Thread.sleep(2_000)
            assertEquals("one for five at once", 3, sent.get())
        } finally {
            scope.cancel()
        }
    }
}
