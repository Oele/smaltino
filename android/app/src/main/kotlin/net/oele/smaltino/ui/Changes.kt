package net.oele.smaltino.ui

import android.util.Log
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import net.oele.smaltino.Timeline
import net.oele.smaltino.TimelineChangeListener
import net.oele.smaltino.core.TimelineChange
import net.oele.smaltino.core.TimelineItem
import net.oele.smaltino.onMain

/**
 * The items of the conversation on screen, kept as the core tells what changed in them
 * ([TimelineChangeListener]) rather than sending all of them at every change: in a long room
 * that was hundreds of items, read in on the core's thread and compared whole on the main
 * thread, one to two and a half times a second, for the two or three that had changed.
 *
 * The changes are made on the main thread, in the order the core told them, to a copy of the
 * list before. Every item that no change names is the very object it was: comparing the list
 * with the one before is a matter of references, and so is comparing a row's item with the
 * one it was drawn with, by which Compose leaves the rows of all other items as they are.
 * What depends on an item's neighbours (who speaks first in a run, the line of a day) is
 * still worked out from the whole list as it is drawn.
 */
@Stable
class Changes {
    private val held = mutableStateOf<List<TimelineItem>>(emptyList(), referentialEqualityPolicy())

    /**
     * All items loaded, oldest first: a new list at every change, never changed itself, and
     * told from the one before by reference alone.
     */
    val items: State<List<TimelineItem>> get() = held

    /**
     * Which opening of the timeline is the one heard: what one opened before it still tells
     * (it may be a moment in closing) is left aside.
     */
    private val opening = AtomicInteger()

    /** The timeline the changes come from, once it is open; none once it is closing. */
    private val timeline = AtomicReference<Timeline?>()

    /** A change did not fit: all is passed over until the whole list comes again. Main thread only. */
    private var lost = false

    /** What hears one opening of the timeline, from when it is asked to open. */
    fun listener(): TimelineChangeListener {
        val mine = opening.incrementAndGet()
        return object : TimelineChangeListener {
            override fun onChanges(changes: List<TimelineChange>) = onMain {
                if (opening.get() == mine) take(changes)
            }
        }
    }

    /** The timeline the last listener hears is open. */
    fun opened(open: Timeline) {
        timeline.set(open)
        // (A change that did not fit before it was open asks now.)
        onMain { if (lost && timeline.get() === open) resend(open) }
    }

    /** [open] is closing: not to be asked anything more. (Not one opened after it.) */
    fun closing(open: Timeline) {
        timeline.compareAndSet(open, null)
    }

    private fun take(changes: List<TimelineChange>) {
        val from = if (lost) changes.indexOfLast { it is TimelineChange.Reset } else 0
        if (from < 0) return
        val now = withChanges(held.value, if (from == 0) changes else changes.subList(from, changes.size))
        if (now == null) {
            // Never to be: the list here is not the one the core changed.
            Log.w(TAG, "a change did not fit the conversation's ${held.value.size} items; asking for all of them again")
            lost = true
            timeline.get()?.let { resend(it) }
            return
        }
        lost = false
        held.value = now
    }

    private fun resend(open: Timeline) {
        try {
            open.resend()
        } catch (_: IllegalStateException) {
            // Closed in the meantime: the next opening begins with the whole list.
        }
    }

    private companion object {
        const val TAG = "smaltino"
    }
}

/**
 * [items] with [changes] made to them, in order, each to the list as the one before left it:
 * a new list, which holds the same objects as [items] for every item no change names. None
 * where a change does not fit (an `at` beyond the list's end), which leaves [items] as it is.
 */
fun withChanges(items: List<TimelineItem>, changes: List<TimelineChange>): List<TimelineItem>? {
    // (Copied once, at the first change that is not the whole list.)
    var list: ArrayList<TimelineItem>? = null
    fun list() = list ?: ArrayList(items).also { list = it }
    for (change in changes) {
        when (change) {
            is TimelineChange.Reset -> list = ArrayList(change.items)
            is TimelineChange.Insert -> {
                val to = list()
                val at = change.at.toLong()
                if (at > to.size) return null
                to.addAll(at.toInt(), change.items)
            }
            is TimelineChange.Remove -> {
                val to = list()
                val at = change.at.toLong()
                val end = at + change.count.toLong()
                if (end > to.size) return null
                to.subList(at.toInt(), end.toInt()).clear()
            }
            is TimelineChange.Set -> {
                val to = list()
                val at = change.at.toLong()
                if (at >= to.size) return null
                to[at.toInt()] = change.item
            }
        }
    }
    return list ?: items
}
