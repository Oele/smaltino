package net.oele.smaltino.ui

import net.oele.smaltino.Language
import net.oele.smaltino.t
import android.content.ActivityNotFoundException
import android.content.Context
import android.graphics.Paint
import androidx.emoji2.text.EmojiCompat
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.semantics.heading
import kotlinx.coroutines.launch
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.size
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.backOnMain
import net.oele.smaltino.core.EmojiPermissions
import net.oele.smaltino.core.ImagePack
import net.oele.smaltino.core.PackImage
import net.oele.smaltino.core.PackUse
import net.oele.smaltino.core.Attachment
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.TextButton
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.withContext

/**
 * One emoji with the name Unicode gives it, in the app's language, and what a search finds it
 * by ([Emojis.folded]): that name, the words it is known by, and its English name and words.
 */
data class Emoji(val symbol: String, val name: String, val sought: String = Emojis.folded(name))

/** The emoji of one of Unicode's groups, in Unicode's order. */
data class EmojiGroup(val name: String, val emoji: List<Emoji>)

/**
 * Every emoji this device can draw, by Unicode's groups, and the ones picked most often.
 * The list comes with the app (made by scripts/make-emoji.py) and is read once.
 */
object Emojis {
    /** The name of the tab with the emoji picked before. */
    const val MOST_OFTEN = "Picked most often"
    private const val KEPT_AT_MOST = 24

    /** One emoji standing for each group, on its tab. */
    val SIGNS = mapOf(
        MOST_OFTEN to "🕒",
        "Smileys & Emotion" to "😀",
        "People & Body" to "👋",
        "Animals & Nature" to "🐻",
        "Food & Drink" to "🍔",
        "Travel & Places" to "🚗",
        "Activities" to "⚽",
        "Objects" to "💡",
        "Symbols" to "🔣",
        "Flags" to "🏁",
    )

    @Volatile
    private var read: List<EmojiGroup>? = null

    @Volatile
    private var named: EmojiNames? = null

    /** An emoji with and without its variation selectors is the same emoji: the key of [names]. */
    fun plain(emoji: String): String = emoji.replace("\uFE0F", "")

    private val MARKS = Regex("\\p{M}+")

    /** Words as a search compares them: in small letters, without accents ("corazón" is found by "corazon"). */
    fun folded(words: String): String = MARKS.replace(java.text.Normalizer.normalize(words.lowercase(), java.text.Normalizer.Form.NFD), "")

    /**
     * Every emoji's name in the app's language and what a search finds it by, from the lists
     * that come with the app: Unicode's English names (emoji.txt, scripts/make-emoji.py), and
     * from Unicode's CLDR (scripts/make-emoji-names.py) each one's name in the app's language
     * and the words it is known by, in that language and in English (emoji-LANG.txt). By the
     * emoji without its variation selectors ([plain]), whether this device draws it or not:
     * what a reaction is called, in who reacted. Read once: the app's language is chosen
     * before it starts. As on the web (emojiNames.ts) and iOS (EmojiPicker.swift).
     */
    suspend fun names(context: Context): EmojiNames = named ?: withContext(Dispatchers.IO) {
        fun table(file: String): Map<String, Pair<String, String>> = try {
            context.assets.open(file).bufferedReader().useLines { lines ->
                lines.mapNotNull { line ->
                    val parts = line.split('\t')
                    if (parts.size < 3 || parts[0].isEmpty()) null else plain(parts[0]) to (parts[1] to parts[2])
                }.toMap()
            }
        } catch (_: java.io.IOException) {
            emptyMap()
        }
        val english = table("emoji-en.txt")
        val own = if (Language.current == "en") null else table("emoji-${Language.current}.txt")
        val names = HashMap<String, String>()
        val sought = HashMap<String, String>()
        context.assets.open("emoji.txt").bufferedReader().useLines { lines ->
            for (line in lines) {
                val tab = line.indexOf('\t')
                if (tab <= 0 || line.startsWith("# ")) continue
                val key = plain(line.substring(0, tab))
                val unicode = line.substring(tab + 1)
                val (ownName, ownWords) = own?.get(key) ?: ("" to "")
                names.putIfAbsent(key, ownName.ifEmpty { unicode })
                sought.putIfAbsent(key, folded(listOf(ownName, ownWords, unicode, english[key]?.second.orEmpty()).joinToString("\n")))
            }
        }
        // The tones, by their names in the app's language (English's in its own table).
        for ((key, value) in english) if (EmojiNames.isToneKey(key)) names[key] = own?.get(key)?.first?.ifEmpty { null } ?: value.first
        EmojiNames(names, sought).also { named = it }
    }

    suspend fun groups(context: Context): List<EmojiGroup> = read ?: withContext(Dispatchers.Default) {
        val named = names(context)
        val paint = Paint()
        val compat = Compat.now()
        val groups = mutableListOf<Pair<String, MutableList<Emoji>>>()
        context.assets.open("emoji.txt").bufferedReader().useLines { lines ->
            for (line in lines) {
                if (line.startsWith("# ")) {
                    groups += line.substring(2) to mutableListOf()
                } else {
                    val tab = line.indexOf('\t')
                    if (tab <= 0 || groups.isEmpty()) continue
                    val symbol = line.substring(0, tab)
                    // An emoji that neither draws would show as an empty box.
                    if (Compat.drawn(symbol, paint, compat)) {
                        val unicode = line.substring(tab + 1)
                        groups.last().second += Emoji(symbol, named.name(symbol) ?: unicode, named.sought(symbol) ?: folded(unicode))
                    }
                }
            }
        }
        // (Read again next time while EmojiCompat is still fetching its font.)
        groups.filter { it.second.isNotEmpty() }.map { EmojiGroup(it.first, it.second) }.also { if (compat.settled) read = it }
    }

    /**
     * What draws an emoji in the app's text: the device's emoji font, and EmojiCompat, which
     * Compose's `Text` hands every emoji to. EmojiCompat takes a font that Google Play keeps
     * up to date (where the device has Play): emoji newer than the system's, in messages as
     * in the picker. A keyboard asks it the same (`getEmojiMatch`).
     */
    class Compat private constructor(private val compat: EmojiCompat?, val settled: Boolean) {
        companion object {
            /** EmojiCompat as it is now: with its font, without one, or still fetching it. */
            fun now(): Compat {
                val state = if (EmojiCompat.isConfigured()) EmojiCompat.get().loadState else EmojiCompat.LOAD_STATE_FAILED
                val ready = state == EmojiCompat.LOAD_STATE_SUCCEEDED
                return Compat(if (ready) EmojiCompat.get() else null, ready || state == EmojiCompat.LOAD_STATE_FAILED)
            }

            /** Whether `symbol` is drawn as one picture, by the device's font or EmojiCompat's. */
            fun drawn(symbol: String, paint: Paint, compat: Compat): Boolean =
                paint.hasGlyph(symbol) || compat.compat?.getEmojiMatch(symbol, Int.MAX_VALUE) == EmojiCompat.EMOJI_SUPPORTED
        }
    }

    /**
     * Where this device keeps its own lists of the emoji picked: one for each account, by its
     * Matrix ID ([keyOf]), so that another account here does not start from this one's. They
     * were once kept as one list for the whole device ([DEVICE_WIDE]); whose that was is not
     * known, so it goes.
     */
    private fun kept(context: Context) = context.getSharedPreferences("emoji", Context.MODE_PRIVATE).also {
        if (it.contains(DEVICE_WIDE)) it.edit().remove(DEVICE_WIDE).apply()
    }

    private const val DEVICE_WIDE = "lately"

    private fun keyOf(user: String) = "lately:$user"

    /**
     * This device's own list of the emoji picked by [user]'s account: the account's as it was
     * last read here, with what was picked here since put first. It stands in for the
     * account's until that is read, a moment after what offers them opens, and where the
     * account has none. Without an account, none.
     */
    fun ownList(context: Context, user: String?): List<String> {
        if (user == null) return emptyList()
        return kept(context).getString(keyOf(user), "").orEmpty().split('\n').filter(String::isNotEmpty)
    }

    /** Makes [emoji] this device's own list for [user]'s account. */
    fun keep(context: Context, user: String?, emoji: List<String>) {
        if (user == null) return
        kept(context).edit().putString(keyOf(user), emoji.take(KEPT_AT_MOST).joinToString("\n")).apply()
    }

    /** Forgets this device's own list for [user]'s account, which signed out. */
    fun forget(context: Context, user: String) {
        kept(context).edit().remove(keyOf(user)).apply()
    }

    /** For telling the account, which outlives the sheet the emoji was picked in. */
    private val telling = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    /**
     * Tells this device and the account that [emoji] was picked, from the picker or from the
     * reactions one touch away: it counts once more, here (in [user]'s own list) and on every
     * device. Without an [account] to tell, only here.
     */
    fun picked(context: Context, emoji: String, account: Client?, user: String? = account?.userId()) {
        val app = context.applicationContext
        keep(app, user, listOf(emoji) + ownList(app, user).filter { it != emoji })
        // With the account too, for every device; nothing is lost where that fails. Then this
        // device's own list is the account's again, in its order (the core's: the most often
        // picked first), so that what opens next starts as it will stay; unless the account
        // signed out meanwhile, and its list went with it.
        account?.let { client ->
            telling.launch {
                runCatching { client.emojiPicked(emoji) }
                runCatching { client.recentEmoji() }.getOrNull()?.let {
                    if (ownList(app, user).isNotEmpty()) keep(app, user, it)
                }
            }
        }
    }

    /** The reactions one touch away before any emoji was picked, in this order. */
    val USUAL_REACTIONS = listOf("👍", "❤️", "😂", "🎉", "😮", "😢")

    /**
     * The reactions one touch away, from the emoji picked most often
     * ([rememberPickedMostOften]): those first, in that order, then the usual ones, six in all
     * and each once. With none picked yet, the usual ones. (The same rule on the web and iOS.)
     */
    fun quickReactions(often: List<String>): List<String> = (often + USUAL_REACTIONS).distinct().take(USUAL_REACTIONS.size)
}

/**
 * The emoji's names in the app's language ([Emojis.names]), and what a search finds each by,
 * by the emoji without its variation selectors.
 */
class EmojiNames(private val names: Map<String, String>, private val sought: Map<String, String>) {
    /**
     * An emoji's name in the app's language (Unicode's English where it has none); one in a
     * skin tone (or two, as people holding hands) by its emoji's and its tones', as CLDR names
     * them: "thumbs up: medium skin tone".
     */
    fun name(emoji: String): String? {
        val key = Emojis.plain(emoji)
        names[key]?.let { return it }
        val points = key.codePoints().toArray()
        val tones = points.filter(::isTone)
        if (tones.isEmpty()) return null
        val bare = names[String(points.filterNot(::isTone).toIntArray(), 0, points.size - tones.size)] ?: return null
        return "$bare: " + tones.joinToString(", ") { tone -> String(Character.toChars(tone)).let { names[it] ?: it } }
    }

    /** What a search finds the emoji by ([Emojis.folded]): its name and words, in the app's language and in English. */
    fun sought(emoji: String): String? = sought[Emojis.plain(emoji)]

    companion object {
        /** One of the five skin tones, U+1F3FB to U+1F3FF. */
        fun isTone(point: Int): Boolean = point in 0x1F3FB..0x1F3FF

        fun isToneKey(key: String): Boolean = key.codePointCount(0, key.length) == 1 && isTone(key.codePointAt(0))
    }
}

/**
 * The emoji picked, the most often picked first (of those picked as often, the latest), as
 * they were when what offers them opened: they do not shift while one picks. The account's,
 * which every device shares (and Element), once they are read; this device's own for [user]'s
 * account until then, or where the account has none.
 */
@Composable
fun rememberPickedMostOften(account: Client?, user: String? = account?.userId()): List<String> {
    val context = LocalContext.current
    var often by remember(user) { mutableStateOf(Emojis.ownList(context, user)) }
    LaunchedEffect(account, user) {
        val kept = account?.let { runCatching { it.recentEmoji() }.getOrNull() }
        // An explicit clear on another device also clears this device's list.
        if (kept != null) {
            Emojis.keep(context, user, kept)
            often = kept
        }
    }
    return often
}

/**
 * The emoji of the room's own (custom emoji, from its packs and those the user takes along),
 * where a picker offers them: what is picked of them goes to [onPick].
 */
class CustomEmoji(
    val client: Client,
    val roomId: String,
    /** Told while an emoji is being added, in a dialog of its own. */
    val onAdding: (Boolean) -> Unit = {},
    val onPick: (PackImage) -> Unit,
)

/** Every emoji there is, to pick one from (see [EmojiBody]), coming up from below. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EmojiPicker(onDismiss: () -> Unit, custom: CustomEmoji? = null, user: String? = custom?.client?.userId(), onPick: (String) -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.semantics { paneTitle = t("Emoji") }.fillMaxWidth().height(460.dp)
                .padding(start = Space.m, end = Space.m, bottom = Space.m),
        ) { EmojiBody(onPick, custom, user, inSheet = true) }
    }
}

/**
 * The emoji themselves, without a window around them: for whatever picker shows them. All
 * of them in one list that scrolls, group after group under its name, those picked most often
 * first, as WhatsApp has them; the row above has a sign for each group,
 * which goes to it, and marks the group being looked at. A search in their names shows only
 * what it finds. Those picked most often are [user]'s account's (the account of [custom]'s
 * room, unless said otherwise), and what is picked counts for it. In a sheet ([inSheet]), each
 * is kept from the edge of the screen, as a sheet's rows are ([keptFromEdge]). Where it stands
 * in the keyboard's place, a key beside the search takes away what is before the cursor
 * ([onErase]), as the keyboard's does.
 */
@Composable
@OptIn(ExperimentalFoundationApi::class)
fun ColumnScope.EmojiBody(
    onPick: (String) -> Unit,
    custom: CustomEmoji? = null,
    user: String? = custom?.client?.userId(),
    inSheet: Boolean = false,
    onErase: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val groups by produceState<List<EmojiGroup>?>(null) { value = Emojis.groups(context) }
    // The room's own emoji, first, pack by pack, where there are any; asked again once one
    // was added.
    var added by remember { mutableStateOf(0) }
    val save = if (custom != null) rememberPackZip(custom.client, custom.roomId, personal = true) else null
    var adding by remember(custom?.client, custom?.roomId) { mutableStateOf(false) }
    // One asked about, to take it out of its pack, and what went wrong with that.
    var leaving by remember(custom?.client, custom?.roomId) { mutableStateOf<Pair<ImagePack, PackImage>?>(null) }
    var problem by remember(custom?.client, custom?.roomId) { mutableStateOf<String?>(null) }
    val packs by produceState(emptyList<ImagePack>(), custom?.client, custom?.roomId, added) {
        val asked = custom ?: return@produceState
        val loaded = try {
            asked.client.emoticonPacks(asked.roomId).filter { it.images.isNotEmpty() }
        } catch (_: ClientException) {
            emptyList()
        }
        backOnMain { value = loaded }
    }
    // Those picked before this picker opened.
    val account = custom?.client
    val often = rememberPickedMostOften(account, user)
    var sought by rememberSaveable { mutableStateOf("") }
    val all = groups
    val names = remember(all) { all.orEmpty().flatMap { it.emoji }.associate { it.symbol to it.name } }
    val words = Emojis.folded(sought).split(' ').filter(String::isNotEmpty)
    val found = remember(all, sought) {
        if (words.isEmpty() || all == null) null else all.flatMap { it.emoji }.filter { emoji -> words.all { it in emoji.sought } }
    }
    val foundOwn = remember(packs, sought) {
        // (Each once: a space's pack can hold the picture that the room's holds.)
        if (words.isEmpty()) emptyList() else packs.flatMap { it.images }.filter { image -> words.all { it in Emojis.folded(image.name) } }.distinctBy { it.name to it.url }
    }
    // The groups in the order they are listed, and where in the list each begins (its name).
    val sections = remember(all, often) {
        (if (often.isNotEmpty()) listOf(EmojiGroup(Emojis.MOST_OFTEN, often.map { Emoji(it, names[it] ?: it) })) else emptyList()) +
            all.orEmpty()
    }
    // Where in the list each section begins (its name): the room's packs, then the groups.
    val starts = remember(packs, sections) {
        (packs.map { it.images.size } + sections.map { it.emoji.size }).runningFold(0) { at, size -> at + 1 + size }.dropLast(1)
    }
    val grid = rememberLazyGridState()
    // The room's own come first once they have come: a list keeps what it showed in view when
    // something comes above it, which would leave them out of sight.
    LaunchedEffect(packs) { if (packs.isNotEmpty()) grid.scrollToItem(0) }
    // The group at the top of what is shown; or the one gone to, where the list cannot go
    // far enough to bring it to the top (the last ones).
    var goneTo by remember { mutableStateOf<Int?>(null) }
    val looking by remember(starts) {
        derivedStateOf {
            goneTo?.takeIf { !grid.canScrollForward } ?: starts.indexOfLast { it <= grid.firstVisibleItemIndex }.coerceAtLeast(0)
        }
    }

    // The search, and beside it the way to add an emoji of one's own, where the room's
    // own are offered: taking nothing of the list's height.
    Row(verticalAlignment = Alignment.CenterVertically) {
        SearchField(sought, { sought = it }, t("Search emoji"), "emoji-search", Modifier.weight(1f), size = SearchSize.Compact)
        if (custom != null) {
            DrawnButton(
                Drawing.Plus,
                t("Add emoji"),
                onClick = {
                    custom.onAdding(true)
                    adding = true
                },
                modifier = Modifier.testTag("add-emoji"),
            )
        }
        if (onErase != null) DrawnButton(Drawing.Backspace, t("Erase"), onClick = onErase, modifier = Modifier.testTag("erase"))
    }
    if (custom != null) {
        if (adding) {
            val done = {
                adding = false
                custom.onAdding(false)
            }
            // A file returned by the picker and its preview belong to this room alone.
            key(custom.client, custom.roomId) {
                AddEmoji(
                    custom.client,
                    custom.roomId,
                    onAdded = {
                        done()
                        sought = ""
                        added++
                    },
                    onDismiss = done,
                )
            }
        }
    }
    problem?.let { ErrorText(it) }
    leaving?.let { (pack, image) ->
        AlertDialog(
            onDismissRequest = { leaving = null },
            title = { Text(t("Take this emoji out of the pack?")) },
            text = { Text(t("If the pack has it as a sticker too, that goes with it. Where it was sent before, it stays.")) },
            confirmButton = {
                DangerTextButton(onClick = {
                    leaving = null
                    problem = null
                    val client = custom?.client ?: return@DangerTextButton
                    scope.launch {
                        val failed = try {
                            pack.roomId?.let { client.removeFromPack(it, pack.key, image.name) } ?: client.removeFromOwnPack(image.name)
                            null
                        } catch (e: ClientException) {
                            errorWords(e)
                        }
                        backOnMain {
                            problem = failed
                            if (failed == null) added++
                        }
                    }
                }) { Text(t("Take out")) }
            },
            dismissButton = { TextButton(onClick = { leaving = null }) { Text(t("Cancel")) } },
        )
    }
    if (found == null) {
        // Each wide enough to touch; with more of them than fit, the row moves sideways.
        Row(Modifier.fillMaxWidth().padding(top = Space.s).horizontalScroll(rememberScrollState())) {
            val tab: @Composable (Int, String, @Composable () -> Unit) -> Unit = { index, name, sign ->
                val here = index == looking
                Box(
                    Modifier
                        .width(40.dp)
                        .clip(RoundedCornerShape(Radius.s))
                        .background(if (here) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surface.copy(alpha = 0f))
                        .clickable {
                            goneTo = index
                            scope.launch { grid.scrollToItem(starts[index]) }
                        }
                        .padding(vertical = Space.s)
                        .clearAndSetSemantics {
                            contentDescription = name
                            role = Role.Tab
                            selected = here
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    sign()
                }
            }
            val client = custom?.client
            packs.forEachIndexed { index, pack ->
                tab(index, pack.name) { if (client != null) PackPicture(client, pack.images[0], Modifier.size(22.dp)) }
            }
            sections.forEachIndexed { index, group ->
                tab(packs.size + index, t(group.name)) { Text(Emojis.SIGNS[group.name] ?: "", fontSize = 18.sp) }
            }
        }
    }
    val tile: @Composable (Emoji) -> Unit = { emoji ->
        val (kept, cut) = if (inSheet) keptFromEdge() else Modifier to false
        Box(
            kept
                .aspectRatio(1f)
                .clip(RoundedCornerShape(Radius.s))
                .then(
                    if (cut) {
                        Modifier
                    } else {
                        Modifier.clickable {
                            Emojis.picked(context, emoji.symbol, account, user)
                            onPick(emoji.symbol)
                        }
                    },
                )
                .clearAndSetSemantics {
                    contentDescription = emoji.name
                    role = Role.Button
                },
            contentAlignment = Alignment.Center,
        ) {
            Text(emoji.symbol, fontSize = 24.sp)
        }
    }
    // One of the room's own, by its name as it is written; taken out by a long press where it
    // is told of a pack that the user may change here.
    val ownTile: @Composable (PackImage, ImagePack?) -> Unit = { image, pack ->
        val (kept, cut) = if (inSheet) keptFromEdge() else Modifier to false
        Box(
            kept
                .aspectRatio(1f)
                .clip(RoundedCornerShape(Radius.s))
                .then(
                    if (cut) {
                        Modifier
                    } else {
                        Modifier.combinedClickable(
                            onLongClickLabel = pack?.let { t("Take out of the pack") },
                            onLongClick = pack?.let { { leaving = it to image } },
                            onClick = { custom?.onPick?.invoke(image) },
                        )
                    },
                )
                // (Before what clears: a tag after it would be cleared as well.)
                .testTag("own-emoji")
                .clearAndSetSemantics {
                    contentDescription = ":${image.name}:"
                    role = Role.Button
                },
            contentAlignment = Alignment.Center,
        ) {
            custom?.client?.let { PackPicture(it, image, Modifier.size(28.dp)) }
        }
    }
    when {
        all == null -> Text(t("Fetching the emoji…"), modifier = Modifier.padding(top = Space.m))
        found != null && found.isEmpty() && foundOwn.isEmpty() -> Text(t("No emoji by that name."), modifier = Modifier.padding(top = Space.m))
        found != null -> LazyVerticalGrid(GridCells.Adaptive(44.dp), Modifier.fillMaxWidth().weight(1f).padding(top = Space.xs)) {
            items(foundOwn, key = { "own:${it.name}:${it.url}" }) { ownTile(it, null) }
            items(found, key = { it.symbol }) { tile(it) }
        }
        else -> LazyVerticalGrid(GridCells.Adaptive(44.dp), Modifier.fillMaxWidth().weight(1f).padding(top = Space.xs), state = grid) {
            packs.forEachIndexed { index, pack ->
                item(key = "pack:$index", span = { GridItemSpan(maxLineSpan) }) {
                    // (One item with where it comes from: `starts` counts one before the pictures.)
                    Column(Modifier.fillMaxWidth()) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                pack.name,
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f).padding(top = Space.s, bottom = Space.xxs, start = Space.xs).semantics { heading() },
                            )
                            if (pack.roomId == null) save?.Personal()
                        }
                        PackOrigin(pack, Modifier.padding(start = Space.xs, bottom = Space.xxs))
                    }
                }
                val changed = pack.takeIf { custom != null && it.editableIn(custom.roomId) }
                items(pack.images, key = { "pack:$index:${it.name}" }) { ownTile(it, changed) }
            }
            for (group in sections) {
                item(key = "group:${group.name}", span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        t(group.name),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = Space.s, bottom = Space.xxs, start = Space.xs).semantics { heading() },
                    )
                }
                items(group.emoji, key = { "${group.name}:${it.symbol}" }) { tile(it) }
            }
        }
    }
}

/** A name for an emoji as it is written between colons: letters, digits, `-` and `_`. */
private fun emojiName(said: String): String =
    said.trim().lowercase().replace(Regex("[^a-z0-9_-]+"), "_").trim('_').take(100)

/**
 * A picture made an emoji of one's own: the user's own, with them in every room, or the
 * room's, for everyone in it, where they may change the room's pack; an emoji only, or a
 * sticker as well. Its name is what is written between colons. As on the web.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AddEmoji(
    client: Client,
    roomId: String,
    onAdded: () -> Unit,
    onDismiss: () -> Unit,
    paste: (Context) -> EmojiSelection.Paste = { pasteEmojiPictures(it) },
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var picture by remember { mutableStateOf<Attachment?>(null) }
    var name by remember { mutableStateOf("") }
    var mine by remember { mutableStateOf(true) }
    var usage by remember { mutableStateOf(PackUse.EMOJI) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    // The answer can come on a core thread while the dialog is first being composed.
    // Publish it on the main thread so the picker sees the permission change.
    val permissions by produceState<EmojiPermissions?>(null, client, roomId) {
        val editable = try {
            client.emojiPermissions(roomId)
        } catch (_: ClientException) {
            null
        }
        backOnMain { value = editable }
    }
    val packKey = permissions?.packKey
    val picking = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        problem = null
        scope.launch {
            try {
                val read = readPicked(context, uri)
                if (!read.mime.startsWith("image/")) {
                    problem = t("{name} is not a picture.", "name" to read.filename)
                    return@launch
                }
                picture = read
                if (name.isEmpty()) name = emojiName(read.filename.substringBeforeLast('.'))
            } catch (_: java.io.IOException) {
                problem = t("That picture could not be read.")
            }
        }
    }
    var selection by remember { mutableStateOf<EmojiSelection?>(null) }
    val pickingZip = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && !busy && selection == null) selection = EmojiSelection.Zip(uri)
    }
    val pickingPictures = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty() && !busy && selection == null && permissions?.mayImport == true) {
            selection = EmojiSelection.Pictures(uris)
        }
    }
    val pickingFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null && !busy && selection == null && permissions?.mayImport == true) {
            selection = EmojiSelection.Folder(tree)
        }
    }
    var linked by remember { mutableStateOf(false) }
    if (linked) return AddLinkedPacks(client, onAdded, onDismiss)
    var fromServer by remember { mutableStateOf(false) }
    if (fromServer) return ServerEmojiDialog(client, roomId, onAdded, onDismiss)
    val selected = selection
    if (selected != null) {
        key(selected) {
            EmojiImportDialog(client, roomId, selected, onAdded, onCancel = { selection = null })
        }
        return
    }
    val written = emojiName(name)
    fun add() {
        if (busy || selection != null) return
        val shown = picture ?: return
        busy = true
        problem = null
        scope.launch {
            try {
                if (!mine && packKey != null) {
                    client.addToPack(roomId, packKey, written, shown.mime, shown.bytes, shown.width, shown.height, usage)
                } else {
                    val url = client.uploadForPack(shown.mime, shown.bytes)
                    client.putInOwnPack(
                        listOf(PackImage(written, url, written, shown.mime, shown.width, shown.height, shown.bytes.size.toULong())),
                        null,
                        usage,
                    )
                }
                backOnMain { onAdded() }
            } catch (e: ClientException) {
                backOnMain {
                    problem = e.message
                    busy = false
                }
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("Add emoji")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                PackPictureNotice()
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                    OutlinedButton(onClick = { picking.launch("image/*") }, modifier = Modifier.testTag("emoji-picture-pick")) {
                        Text(picture?.filename ?: t("Picture"))
                    }
                    if (permissions?.mayImport == true) {
                        OutlinedButton(
                            onClick = { pickingZip.launch(arrayOf("application/zip", "application/x-zip-compressed")) },
                            enabled = !busy,
                            modifier = Modifier.testTag("emoji-zip-pick"),
                        ) { Text(t("Import ZIP")) }
                        OutlinedButton(
                            onClick = {
                                try {
                                    pickingPictures.launch(arrayOf("image/png", "image/gif", "image/jpeg", "image/webp"))
                                } catch (_: ActivityNotFoundException) {
                                    problem = t("That picture could not be read.")
                                }
                            },
                            enabled = !busy,
                            modifier = Modifier.testTag("emoji-files-pick"),
                        ) { Text(t("Import pictures")) }
                        OutlinedButton(
                            onClick = {
                                if (!busy && selection == null && permissions?.mayImport == true) {
                                    selection = paste(context)
                                }
                            },
                            enabled = !busy,
                            modifier = Modifier.testTag("emoji-paste").semantics {
                                stateDescription = t("Paste pictures from the clipboard.")
                            },
                        ) { Text(t("Paste pictures")) }
                        OutlinedButton(
                            onClick = {
                                try {
                                    pickingFolder.launch(null)
                                } catch (_: ActivityNotFoundException) {
                                    problem = t("Could not read the folder. Check access and select up to 16 MiB of pictures.")
                                }
                            },
                            enabled = !busy,
                            modifier = Modifier.testTag("emoji-folder-pick").semantics {
                                stateDescription = t("Includes pictures in subfolders.")
                            },
                        ) { Text(t("Import folder")) }
                    }
                    // Whole packs of another room, for oneself: whoever may not add any here has this too.
                    OutlinedButton(onClick = { linked = true }, enabled = !busy, modifier = Modifier.testTag("packs-from-link")) {
                        Text(t("Packs from a link"))
                    }
                    OutlinedButton(onClick = { fromServer = true }, enabled = !busy, modifier = Modifier.testTag("emoji-from-server")) {
                        Text(t("From a Mastodon server"))
                    }
                }
                if (permissions?.mayImport == true) {
                    Text(t("Includes pictures in subfolders."), style = MaterialTheme.typography.bodySmall)
                } else if (permissions?.mayImport == false) {
                    Text(
                        t("You need permission to manage this room’s emoji packs to import pictures or a ZIP."),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                // How it is written, as the field's help.
                TextInput(
                    name,
                    { name = it },
                    Modifier.fillMaxWidth().testTag("emoji-name"),
                    label = t("Name"),
                    supporting = if (written.isNotEmpty()) t("Written as {name}", "name" to ":$written:") else null,
                    keyboard = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false),
                )
                SectionHeader(t("For whom"), Modifier.outset(), tone = HeaderTone.Primary)
                Choosing(t("Me, in every room"), mine, enabled = true, tag = "emoji-mine") { mine = true }
                Choosing(
                    if (packKey != null) t("Everyone in this room") else t("Everyone in this room (only for who may change the room)"),
                    !mine,
                    enabled = packKey != null,
                    tag = "emoji-room",
                ) { mine = false }
                SectionHeader(t("As"), Modifier.outset(), tone = HeaderTone.Primary)
                Choosing(t("An emoji"), usage == PackUse.EMOJI, enabled = true, tag = "emoji-only") { usage = PackUse.EMOJI }
                Choosing(t("An emoji and a sticker"), usage == PackUse.BOTH, enabled = true, tag = "emoji-both") { usage = PackUse.BOTH }
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            TextButton(
                onClick = ::add,
                enabled = picture != null && written.isNotEmpty() && !busy,
                modifier = Modifier.testTag("emoji-add").semantics { stateDescription = packPictureNotice },
            ) {
                Text(t("Add"))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/** One of a few choices: a list's row with a choice at its start, in line with the dialog's title. */
@Composable
private fun Choosing(said: String, chosen: Boolean, enabled: Boolean, tag: String, onChoose: () -> Unit) {
    ListRow(
        said,
        Modifier.outset().testTag(tag),
        leading = Leading.Radio(chosen, onChoose),
        density = RowDensity.Compact,
        enabled = enabled,
        wrap = true,
    )
}
