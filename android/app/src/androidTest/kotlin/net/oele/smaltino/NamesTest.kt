package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Names (of people, rooms and files) put into the app's own sentences, `t("{name} left")`:
 * what is in a name stays inside it. Without a server: these are the app's words alone.
 * Each is held against the sentence in the language the app speaks (`t` with nothing to
 * fill in gives it with its places), filled in here by hand.
 */
@RunWith(AndroidJUnit4::class)
class NamesTest {
    /**
     * A name that turns writing around (a right-to-left override in it, or a name in Hebrew
     * or Arabic) is set apart from the sentence around it, as Unicode has it (an isolate,
     * U+2068 to U+2069): the override (U+202E) turned the rest of the sentence around, the
     * app's own words read backwards after the name, and a name in Hebrew took the
     * sentence's direction with it. A name written from left to right is left as it is
     * (nothing could change), and so is a number.
     */
    @Test
    fun aNameCannotTurnTheSentenceAround() {
        val left = t("{name} left")
        assertEquals(left.replace("{name}", "\u2068\u202Eevil\u2069"), t("{name} left", "name" to "\u202Eevil"))
        assertEquals(left.replace("{name}", "\u2068שרה\u2069"), t("{name} left", "name" to "שרה"))
        assertEquals(left.replace("{name}", "\u2068سارا\u2069"), t("{name} left", "name" to "سارا"))
        assertEquals(left.replace("{name}", "\u2068ada\u2066\u2069"), t("{name} left", "name" to "ada\u2066"))
        assertEquals(left.replace("{name}", "Ada"), t("{name} left", "name" to "Ada"))
        assertEquals(t("{n} replies").replace("{n}", "12"), t("{n} replies", "n" to 12))
    }

    /**
     * Every `{…}` of the sentence is filled in at once: a name that holds `{room}` stays as
     * it is. Filled in one after the other, the room's name went into the name as well.
     */
    @Test
    fun aNameIsNotFilledInItself() {
        val invited = t("{name} invited you to {room}")
        // (By hand in the one order that is right for these values.)
        assertEquals(invited.replace("{room}", "Kiln").replace("{name}", "{room}"), t("{name} invited you to {room}", "name" to "{room}", "room" to "Kiln"))
        assertEquals(invited.replace("{name}", "Kiln").replace("{room}", "{name}"), t("{name} invited you to {room}", "name" to "Kiln", "room" to "{name}"))
        // What is not given stays as it is written.
        assertEquals(t("{who} left"), t("{who} left", "name" to "Ada"))
    }
}
