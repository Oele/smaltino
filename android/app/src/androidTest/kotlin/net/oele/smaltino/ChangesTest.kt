package net.oele.smaltino

import androidx.test.ext.junit.runners.AndroidJUnit4
import net.oele.smaltino.core.TimelineChange
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.ui.withChanges
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What the core says changed in a conversation, made to the list the app has (Changes.kt):
 * in order, each change counted in the list as the one before left it; the items no change
 * names stay the same objects; and a change that does not fit leaves the list as it was. The
 * conversation itself is looked at by the tests that open one (ChatTest and the others), on
 * a core that checks every change it sends.
 */
@RunWith(AndroidJUnit4::class)
class ChangesTest {
    private fun day(id: String, at: Long = 1) = TimelineItem.DateDivider(id, at.toULong())

    private fun ids(items: List<TimelineItem>) = items.map {
        when (it) {
            is TimelineItem.DateDivider -> it.id
            is TimelineItem.Event -> it.id
            is TimelineItem.ReadMarker -> it.id
            is TimelineItem.TimelineStart -> it.id
        }
    }

    @Test
    fun changesAreMadeInOrderAndKeepWhatTheyDoNotName() {
        val (a, b, c, d) = listOf(day("a"), day("b"), day("c"), day("d"))
        val before = listOf(a, b, c, d)
        val changedB = day("b", 2)
        val now = withChanges(
            before,
            listOf(
                TimelineChange.Set(1u, changedB),
                // c, at 2 now that b is changed in its place
                TimelineChange.Remove(2u, 1u),
                TimelineChange.Insert(0u, listOf(day("x"), day("y"))),
                // At the end, after d
                TimelineChange.Insert(5u, listOf(day("z"))),
            ),
        )!!
        assertEquals(listOf("x", "y", "a", "b", "d", "z"), ids(now))
        assertSame(a, now[2])
        assertSame(changedB, now[3])
        assertSame(d, now[4])
        // The list it was made from is as it was.
        assertEquals(listOf("a", "b", "c", "d"), ids(before))
        assertSame(b, before[1])
    }

    @Test
    fun aResetIsTheWholeList() {
        val p = day("p")
        val now = withChanges(listOf(day("a")), listOf(TimelineChange.Reset(listOf(p, day("q"))), TimelineChange.Insert(2u, listOf(day("r")))))!!
        assertEquals(listOf("p", "q", "r"), ids(now))
        assertSame(p, now[0])
        assertEquals(listOf("o"), ids(withChanges(emptyList(), listOf(TimelineChange.Reset(listOf(day("o")))))!!))
    }

    @Test
    fun aChangeThatDoesNotFitChangesNothing() {
        val before = listOf(day("a"), day("b"))
        assertNull(withChanges(before, listOf(TimelineChange.Insert(3u, listOf(day("x"))))))
        assertNull(withChanges(before, listOf(TimelineChange.Remove(1u, 2u))))
        assertNull(withChanges(before, listOf(TimelineChange.Set(2u, day("b")))))
        // Not turned into a place counted from the end, nor past the end by overflowing.
        assertNull(withChanges(before, listOf(TimelineChange.Set(UInt.MAX_VALUE, day("b")))))
        assertNull(withChanges(before, listOf(TimelineChange.Remove(1u, UInt.MAX_VALUE))))
        // A change that fits only after one that does not: the first already did not.
        assertNull(withChanges(before, listOf(TimelineChange.Remove(0u, 3u), TimelineChange.Insert(0u, listOf(day("x"))))))
        assertEquals(listOf("a", "b"), ids(before))
        // Inserting at the end, and taking out nothing at the end, fit.
        assertEquals(listOf("a", "b", "c"), ids(withChanges(before, listOf(TimelineChange.Insert(2u, listOf(day("c")))))!!))
        assertEquals(listOf("a", "b"), ids(withChanges(before, listOf(TimelineChange.Remove(2u, 0u)))!!))
    }

    @Test
    fun noChangesIsTheSameList() {
        val before = listOf(day("a"))
        assertSame(before, withChanges(before, emptyList()))
    }
}
