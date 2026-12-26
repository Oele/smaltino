package net.oele.smaltino

import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.runBlocking
import net.oele.smaltino.core.Effect
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.Effects
import net.oele.smaltino.TimelineListener
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * An effect over the conversation, as Element has them: asked for by an
 * emoji in a message or by a command, played as the message arrives, not for what was there
 * before, and not when switched off. (Element's own kind of message for one is the core's
 * test and the browser's.)
 */
@RunWith(AndroidJUnit4::class)
class EffectsTest : AppTest() {
    @Before
    fun nonePlayedYet() = Effects.played.clear()

    // (An effect keeps the screen busy while it moves, and the test waits for that to end
    // before it looks: what was played is told by Effects.played, and the screen is
    // taken a moment after it began, from another thread.)
    private fun shotSoon(name: String, after: Long) {
        Thread {
            Thread.sleep(after)
            shotNow(name)
        }.start()
    }

    @Test
    fun aMessagePlaysItsEffectAsItArrives() {
        val ivy = register("ivy$run", "ivy-secret-1")
        register("jon$run", "jon-secret-1")
        val jon = peer("jon$run", "jon-secret-1")
        signIn("ivy$run", "ivy-secret-1")
        waitFor("an empty room list", hasText(t("No conversations yet.")))
        val room = runBlocking { jon.createRoom("Party", listOf(ivy), false, null) }
        val jons = runBlocking {
            jon.openTimeline(
                room,
                object : TimelineListener {
                    override fun onUpdate(items: List<TimelineItem>) {}
                },
            )
        }.kept()
        runBlocking { jons.sendText("an old 🎉 from before") }
        waitFor("the invitation in the list", hasText(t("Invitation from {name}", "name" to "jon$run")))
        app.onNodeWithText("Party").performClick()
        waitFor("the offer to join", hasTestTag("accept"))
        app.onNodeWithTag("accept").performClick()
        waitFor("the conversation", hasTestTag("composer"))
        waitFor("what was said before", hasText("an old 🎉 from before"))
        Thread.sleep(1000)
        app.waitForIdle()
        assertEquals("nothing plays for what was there before", emptyList<Effect>(), Effects.played.toList())

        // Jon's 🎉 as it arrives: confetti over the messages.
        shotSoon("effect-confetti", 1500)
        runBlocking { jons.sendText("well done 🎉") }
        waitFor("jon's message", hasText("well done 🎉"))
        waitUntil("confetti") { Effects.played.toList() == listOf(Effect.CONFETTI) }

        // A command of one's own: its emoji after the words, and the effect here too.
        app.onNodeWithTag("composer").performTextReplacement("/balloons Happy birthday!")
        shotSoon("effect-balloons", 2500)
        send()
        waitFor("the words with their balloon", hasText("Happy birthday! 🎈"))
        waitUntil("balloons") { Effects.played.toList() == listOf(Effect.CONFETTI, Effect.BALLOONS) }

        // Switched off in the settings: nothing plays.
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        app.onNodeWithContentDescription(t("Account")).performClick()
        accountTab("settings")
        waitFor("the switch for effects", hasTestTag("effects-off"))
        app.onNodeWithTag("effects-off").performScrollTo().performClick()
        waitFor("effects, off", hasTestTag("effects-on"))
        app.onNodeWithContentDescription(t("Back to rooms")).performClick()
        app.onNodeWithText("Party").performClick()
        waitFor("the conversation again", hasTestTag("composer"))
        runBlocking { jons.sendText("more 🫧") }
        waitFor("the bubbles' message", hasText("more 🫧"))
        Thread.sleep(1000)
        app.waitForIdle()
        assertEquals("nothing plays while effects are off", listOf(Effect.CONFETTI, Effect.BALLOONS), Effects.played.toList())
    }
}
