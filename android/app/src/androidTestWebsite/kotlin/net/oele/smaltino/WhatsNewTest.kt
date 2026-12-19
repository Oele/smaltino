package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What changed, as version.json says it (WhatsNew.kt): read from the site's file, with its
 * changes and without them (as a version.json from before has it), and picked for a device
 * that is some versions behind: the versions it skipped too, newest first, in its language
 * or in English. The banner and its sheet are NewVersionTest's.
 */
@RunWith(AndroidJUnit4::class)
class WhatsNewTest {
    private val said = JSONObject(
        """
        {"code": 1966, "name": "ca2b606f", "file": "smaltino-ca2b606f.apk", "sha256": "00", "changes": [
          {"build": 1966, "date": "2026-12-19", "en": "Sixty-six.", "nl": "Zesenzestig.", "es": "Sesenta y seis."},
          {"build": 1966, "date": "2026-12-19", "en": "Also sixty-six.", "nl": "Ook zesenzestig."},
          {"build": 1960, "date": "2026-12-18", "en": "Sixty.", "nl": "Zestig.", "es": "Sesenta."},
          {"date": "2026-12-18", "en": "No version."},
          {"build": 1955, "date": "2026-12-17", "nl": "Geen Engels."},
          "not a change",
          {"build": 1950, "date": "2026-12-16", "en": "Fifty.", "nl": "Vijftig.", "es": "Cincuenta."},
          {"build": 1940, "date": "2026-12-15", "en": "Forty.", "nl": "Veertig.", "es": "Cuarenta."}
        ]}
        """,
    )

    @Test
    fun aVersionJsonFromBeforeHasNoChanges() {
        val before = JSONObject("""{"code": 1966, "name": "ca2b606f", "file": "smaltino-ca2b606f.apk", "sha256": "00"}""")
        assertEquals(emptyList<WhatsNew.Change>(), WhatsNew.read(before))
        assertEquals(emptyList<WhatsNew.Version>(), WhatsNew.since(WhatsNew.read(before), 1950, 1966, "en"))
    }

    @Test
    fun changesAreReadAndWhatCannotBeReadIsPassedOver() {
        val changes = WhatsNew.read(said)
        assertEquals("without a version, without English, or not a change at all: passed over", listOf(1966, 1966, 1960, 1950, 1940), changes.map { it.build })
        assertEquals(mapOf("en" to "Sixty-six.", "nl" to "Zesenzestig.", "es" to "Sesenta y seis."), changes[0].words)
        assertEquals("2026-12-19", changes[0].day)
    }

    @Test
    fun aDeviceSomeVersionsBehindGetsAllItSkippedNewestFirst() {
        val versions = WhatsNew.since(WhatsNew.read(said), 1950, 1966, "en")
        assertEquals(
            listOf(
                WhatsNew.Version(1966, "2026-12-19", listOf("Sixty-six.", "Also sixty-six.")),
                WhatsNew.Version(1960, "2026-12-18", listOf("Sixty.")),
            ),
            versions,
        )
        // Offered an older version than the site's newest (the one Android is asked about):
        // up to that one only.
        assertEquals(listOf(1960), WhatsNew.since(WhatsNew.read(said), 1950, 1965, "en").map { it.build })
        // Up to date, or newer than all that is said: nothing.
        assertEquals(emptyList<WhatsNew.Version>(), WhatsNew.since(WhatsNew.read(said), 1966, 1966, "en"))
        assertEquals(listOf(1966, 1960, 1950, 1940), WhatsNew.since(WhatsNew.read(said), 1, 1966, "en").map { it.build })
    }

    @Test
    fun inTheAppsLanguageOrInEnglish() {
        val dutch = WhatsNew.since(WhatsNew.read(said), 1950, 1966, "nl")
        assertEquals(listOf("Zesenzestig.", "Ook zesenzestig."), dutch[0].changes)
        // In Spanish the second change has no words: in English.
        val spanish = WhatsNew.since(WhatsNew.read(said), 1950, 1966, "es")
        assertEquals(listOf("Sesenta y seis.", "Also sixty-six."), spanish[0].changes)
        // A language the app does not know: English.
        assertEquals(listOf("Sixty-six.", "Also sixty-six."), WhatsNew.since(WhatsNew.read(said), 1950, 1966, "fr")[0].changes)
    }

    @Test
    fun aVersionsDayIsWrittenInFull() {
        val day = WhatsNew.dayInFull("2026-12-19")
        assertTrue("the day in full: $day", "2026" in day && "19" in day && day != "2026-12-19")
        assertEquals("not a day: as it is", "someday", WhatsNew.dayInFull("someday"))
    }
}
