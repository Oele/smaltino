package net.oele.smaltino

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.Icon
import android.os.Build
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.toArgb
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomList
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.ui.Pictures
import net.oele.smaltino.ui.hueOf
import net.oele.smaltino.ui.pictureId
import net.oele.smaltino.ui.initial

/**
 * The latest conversations as targets in Android's share sheet (from Android 10 on), by name
 * and picture: one chosen there opens with what is shared laid ready in its box, as one chosen
 * in the app does (ui/SendTo.kt). A long press on the app's icon offers the same ones, to open.
 *
 * The names and the pictures stand outside the app then, for whoever holds the device to see,
 * so they follow what else says how much may: there are none where notifications say nothing of
 * who wrote ([NotificationShows.NOTHING]), with an app lock ([AppLock]), or under parental
 * control; and those of the account on screen only, until it signs out. Android is given each
 * conversation's name and picture and an ID made up for it, never the room's or the account's:
 * which room it stands for is known here alone ([kept]).
 *
 * Everything here happens on the main thread.
 */
class ShareShortcuts(private val context: Context, private val account: Account, private val notifier: Notifier) {
    /** The account whose conversations Android has, and each one's room by the ID Android knows it by. */
    private val kept = context.getSharedPreferences(KEPT, Context.MODE_PRIVATE)

    /** The account followed now, and the conversations Android was last given; null before that. */
    private var watching: Client? = null
    private var subscription: RoomListSubscription? = null
    private var given: Set<Target>? = null
    private lateinit var scope: CoroutineScope
    private var fetching: Job? = null

    private data class Target(val room: String, val name: String, val picture: String?, val colour: String)

    /** Follows, for as long as [scope] lasts, which conversations there are, and whether they may be shown. */
    internal fun start(scope: CoroutineScope) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        this.scope = scope
        scope.launch(Dispatchers.Main.immediate) {
            combine(account.stage, account.accountState, snapshotFlow { AppLock.on }, notifier.changes) { _, _, _, _ -> }
                .collect { refresh() }
        }
    }

    /** Whether the conversations of this account may be seen outside the app. */
    private fun allowed(client: Client): Boolean {
        val stage = account.stage.value as? Stage.SignedIn
        return stage?.client === client && !stage.confirming && account.accountState.value is AccountState.Usable &&
            notifier.shows() != NotificationShows.NOTHING && !AppLock.on && !client.parental().enabled
    }

    /**
     * Has Android know the conversations it may, and no others: called whenever that may have
     * changed (by itself, but for parental control, which says so nowhere).
     */
    fun refresh() {
        // (Starting, the app does not know yet who is signed in: they stay as they are.)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || account.stage.value is Stage.Starting) return
        val next = (account.stage.value as? Stage.SignedIn)?.client?.takeIf(::allowed)
        if (next === watching && (if (next == null) given != null else subscription != null)) return
        subscription?.cancel()
        subscription = null
        fetching?.cancel()
        watching = next
        given = if (next == null) emptySet() else null
        // (Those of the same account stay as they are until its list is there.)
        if (next == null || kept.getString(OWNER, null) != next.userId()) give(null, emptyList(), emptyMap())
        if (next == null) return
        subscription = next.subscribeRooms(
            object : RoomListListener {
                override fun onUpdate(list: RoomList) = onMain { listed(next, list.rooms) }
            },
        )
    }

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun listed(client: Client, rooms: List<RoomSummary>) {
        if (watching !== client) return
        if (!allowed(client)) return refresh()
        // (The latest first, as the core has them.)
        val latest = rooms.asSequence()
            .filter { it.membership == Membership.JOINED && !it.isSpace && !it.isLowPriority && it.replacedBy == null }
            .filter { it.name.isNotBlank() && !MATRIX_ID.containsMatchIn(it.name) }
            .take(MOST)
            .map { Target(it.id, it.name.trim().take(LONGEST), it.avatarUrl, it.pictureId) }
            .toList()
        // (The same ones in another order stay as they are: Android counts how often an app that
        // is not in front changes them, and puts them in an order of its own.)
        if (latest.toSet() == given) return
        given = latest.toSet()
        fetching?.cancel()
        fetching = scope.launch(Dispatchers.Main.immediate) {
            val pictures = latest.map { target ->
                async {
                    target.room to (Pictures.avatarAtHand(target.picture)
                        ?: target.picture?.let { withTimeoutOrNull(PICTURE_WITHIN) { Pictures.avatar(client, it) } })
                }
            }.awaitAll().toMap()
            if (watching !== client || !allowed(client)) return@launch
            if (!give(client.userId(), latest, pictures.mapValues { it.value?.asAndroidBitmap() })) given = null
        }
    }

    /** What an ID stands for: the account and the room; null for any but those Android was given and still has. */
    fun known(id: String): Pair<String, String>? {
        val owner = kept.getString(OWNER, null) ?: return null
        return kept.getString(id, null)?.takeIf { id.startsWith(PREFIX) }?.let { owner to it }
    }

    /**
     * The room of this account that is meant by the target chosen in the share sheet; null
     * where it is not to be had by it. (Any app that shares can say it was one.)
     */
    fun chosen(client: Client, id: String): String? =
        known(id)?.takeIf { (owner, _) -> owner == client.userId() && allowed(client) }?.second

    /**
     * Has Android know these conversations of [user], and none but these; false where it would
     * not have them (it is asked again with the next change).
     */
    @RequiresApi(Build.VERSION_CODES.Q)
    private fun give(user: String?, latest: List<Target>, pictures: Map<String, Bitmap?>): Boolean = try {
        val manager = context.getSystemService(ShortcutManager::class.java)
        val before = if (user != null && user == kept.getString(OWNER, null)) kept.all.filterKeys { it.startsWith(PREFIX) } else emptyMap()
        val offered = manager?.dynamicShortcuts.orEmpty().filter { it.id.startsWith(PREFIX) }
        val pinned = manager?.pinnedShortcuts.orEmpty().filter { it.id.startsWith(PREFIX) && it.isEnabled }
        val now = latest.take(manager?.maxShortcutCountPerActivity ?: 0).associateBy { target ->
            offered.firstOrNull { before[it.id] == target.room }?.id ?: (PREFIX + UUID.randomUUID())
        }
        // One that the user put on the home screen stays there, and opens its conversation, also
        // when that is no longer among the latest; until they may not be shown at all.
        val stays = before.filterKeys { id -> id in now || pinned.any { it.id == id } }
        // (Forgotten here first: what Android would not take back leads nowhere.)
        kept.edit().clear().apply {
            if (user != null) putString(OWNER, user)
            stays.forEach { (id, room) -> putString(id, room as String) }
        }.apply()
        if (manager != null) {
            // On the home screen Android keeps them, greyed: without the name, where it lets that be changed.
            val nameless = pinned.filter { it.id !in stays }
                .map { ShortcutInfo.Builder(context, it.id).setShortLabel(NAMELESS).setIcon(Icon.createWithResource(context, R.mipmap.ic_launcher)).build() }
            if (nameless.isNotEmpty()) runCatching { manager.updateShortcuts(nameless) }
            manager.disableShortcuts((nameless + offered.filter { it.id !in stays }).map { it.id }.distinct())
            manager.removeDynamicShortcuts(offered.map { it.id }.filter { it !in now })
        }
        if (now.isEmpty()) {
            true
        } else {
            val given = manager?.addDynamicShortcuts(now.entries.mapIndexed { rank, (id, target) -> shortcut(id, rank, target, pictures[target.room]) }) == true
            if (given) kept.edit().apply { now.forEach { (id, target) -> putString(id, target.room) } }.apply()
            given
        }
    } catch (e: RuntimeException) {
        // (No shortcuts while the device is locked after a start, or from a launcher without them:
        // sharing goes by way of the app's own list then.)
        Log.w("smaltino", "the conversations for the share sheet could not be changed", e)
        false
    }

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun shortcut(id: String, rank: Int, target: Target, picture: Bitmap?): ShortcutInfo =
        ShortcutInfo.Builder(context, id)
            .setShortLabel(target.name)
            .setIcon(drawn(target, picture))
            .setRank(rank)
            .setCategories(setOf(CATEGORY))
            // Touched under the app's icon: by the way in that no other app can take.
            .setIntent(Notifier.opening(context).setAction(Intent.ACTION_VIEW).putExtra(TOUCHED, id))
            .build()

    /**
     * A conversation's picture, or its letter in its colour, as the app draws them (Avatar); Android
     * cuts it to the shape its icons have, out of the middle two thirds.
     */
    private fun drawn(target: Target, picture: Bitmap?): Icon {
        val side = (108 * context.resources.displayMetrics.density).toInt()
        val middle = side * 72f / 108
        val hue = hueOf(target.colour, dark = false)
        val icon = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(icon)
        canvas.drawColor(hue.ground.toArgb())
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        if (picture != null) {
            val square = minOf(picture.width, picture.height)
            val (left, top) = (picture.width - square) / 2 to (picture.height - square) / 2
            val edge = (side - middle) / 2
            canvas.drawBitmap(picture, Rect(left, top, left + square, top + square), RectF(edge, edge, side - edge, side - edge), paint)
        } else {
            paint.color = hue.ink.toArgb()
            paint.textSize = middle * 0.44f
            paint.textAlign = Paint.Align.CENTER
            paint.typeface = Typeface.DEFAULT_BOLD
            canvas.drawText(initial(target.name), side / 2f, side / 2f - (paint.ascent() + paint.descent()) / 2, paint)
        }
        return Icon.createWithAdaptiveBitmap(icon)
    }

    companion object {
        /** Which conversation's shortcut was touched under the app's icon, by its ID. */
        const val TOUCHED = "net.oele.smaltino.shortcut"

        /** What the IDs begin with. */
        const val PREFIX = "share-"

        /** As res/xml/share_targets.xml has it. */
        private const val CATEGORY = "net.oele.smaltino.SHARE"
        private const val KEPT = "share-shortcuts"
        private const val OWNER = "owner"

        /** What one that may no longer say its name is called, on the home screen. */
        private const val NAMELESS = "Smaltino"

        /** How many there are at most: Android's share sheet shows a few of each app. */
        private const val MOST = 4

        /** The longest name given, in characters. */
        private const val LONGEST = 60

        /** How long their pictures are waited for, in milliseconds: the letter, for one that takes longer. */
        private const val PICTURE_WITHIN = 5_000L

        /** A person's or a room's Matrix ID, which stands in for a name where there is none. */
        private val MATRIX_ID = Regex("""[!@][^\s:]+:\S+|![-_A-Za-z0-9]{43}""")
    }
}
