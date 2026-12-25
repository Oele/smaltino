package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import net.oele.smaltino.core.Attachment
import net.oele.smaltino.core.PackImage
import net.oele.smaltino.ui.attachmentLabels
import net.oele.smaltino.ui.withoutPick
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PickedTest {
    /** Use the very same image twice. Reopening the picker can give us a fresh copy. */
    @Test
    fun theSameStickerPickedTwiceCanBeTakenOutOnce() {
        fun image(name: String) = PackImage(name, "mxc://example.org/$name", name, "image/png", 64u, 48u, 1uL)
        val wave = image("wave")
        val sun = image("sun")
        val picked = listOf(wave, sun, wave)
        assertEquals(listOf(wave, sun), picked.withoutPick(2, wave))
        assertEquals(listOf(sun, wave), picked.withoutPick(0, wave))
        // A button from a previous row must not take away the new occupant of its place.
        assertEquals(picked, picked.withoutPick(1, wave))
        assertEquals(picked, picked.withoutPick(0, image("wave")))

        // Different picks can read alike. Only their labels lose invisible breaks.
        for (mark in listOf('\u200B', '\u00AD', '\uFEFF')) {
            val original = "$mark wa${mark}ve $mark"
            val file = Attachment(original, "image/png", byteArrayOf(1), 64u, 48u, null, null, null, null)
            val sticker = sun.copy(body = original)
            val labels = attachmentLabels(listOf(file), listOf(wave))
            assertEquals(listOf("wave", "wave"), labels.map { it.name })
            assertEquals((1..2).map { t("Remove {name}", "name" to "wave ($it)") }, labels.map { it.remove })
            assertEquals(labels, attachmentLabels(emptyList(), listOf(wave, sticker)))
            assertEquals(original, file.filename)
            assertEquals(original, sticker.body)
        }
        val joined = "👩‍🔧"
        assertEquals(joined, attachmentLabels(emptyList(), listOf(wave.copy(body = joined))).single().name)
    }
}
