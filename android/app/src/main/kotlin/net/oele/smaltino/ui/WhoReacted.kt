package net.oele.smaltino.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.core.Reaction
import net.oele.smaltino.t
import org.json.JSONObject

/** Shows who gave which reaction to a message: given by the conversation, used where reactions are drawn. */
val LocalReactionsList = compositionLocalOf<(List<Reaction>) -> Unit> { {} }

/** How many reactions have tabs that share the sheet's width; with more, the tabs scroll. */
private const val FIXED_TABS = 3

/** How large a reaction is on its tab: as a tab's drawing is. */
private val ON_TAB = 20.dp

/**
 * Who gave which reaction to a message, in a sheet from below, as on the web
 * (WhoReacted.tsx) and iOS (MessageActions.swift), as in Slack:
 * tabs, "All" first and then one for each reaction in the message's order, each with how
 * many gave it. "All" has a row for each reaction of each person: the reaction as large as a
 * picture, where a picture stands ([Leading.Reaction]), the person's name, and under it what
 * the reaction is called ([reactionNames]). A reaction's own tab lists who gave it as people
 * are listed everywhere ([PersonRow]): their picture, their name and their address. One's own
 * is marked "You", as the room's people are; a touch on someone leads to who it is.
 *
 * The sheet stays as high whichever tab is open (asked 2026-12-01: it jumped between them):
 * as high as "All" needs, its longest list, up to as high as a sheet may be (and half up first
 * where that is more than half the screen), from the moment it opens. A reaction's tab keeps
 * the room "All" had, its rows at the top; a list longer than there is room for scrolls under
 * the title and the tabs. As on the web and iOS.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ReactionsList(client: Client, roomId: String, reactions: List<Reaction>, onPerson: (String) -> Unit, onDismiss: () -> Unit) {
    // The reaction whose tab is open; none for "All".
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    // How high "All"'s list is, as last laid out (px): a reaction's tab is at least as high,
    // so that the sheet stands where it stood.
    var allHigh by rememberSaveable { mutableIntStateOf(0) }
    val shown = reactions.firstOrNull { it.key == open }
    val names = reactionNames(client, roomId, reactions.map { it.key })
    fun nameOf(key: String) = names[key] ?: reactionName(key)
    val own = client.userId()
    fun marks(userId: String) = if (userId == own) Trailing.Meta(t("You")) else Trailing.None
    fun about(userId: String) {
        onDismiss()
        onPerson(userId)
    }
    // Half up where there are many, as high as it needs where there are few.
    ListSheet(t("Reactions"), onDismiss) {
        val all = reactions.sumOf { it.by.size }
        val tabs: @Composable () -> Unit = {
            ReactionTab("${t("All")} $all", shown == null, { open = null }) { Text("${t("All")} $all", maxLines = 1) }
            for (reaction in reactions) {
                val count = reaction.by.size
                // (An emoji by itself, as it reads; a picture by its name.)
                val label = "${if (reaction.key.startsWith("mxc://")) nameOf(reaction.key) else reaction.key} $count"
                ReactionTab(label, shown == reaction, { open = reaction.key }) {
                    Row(horizontalArrangement = Arrangement.spacedBy(Space.s), verticalAlignment = Alignment.CenterVertically) {
                        ReactionDrawn(client, reaction.key, ON_TAB)
                        Text("$count", maxLines = 1)
                    }
                }
            }
        }
        val selected = if (shown == null) 0 else reactions.indexOf(shown) + 1
        // Sharing the width while they fit, as the account's tabs do; scrolling sideways where
        // there are more.
        if (reactions.size <= FIXED_TABS) {
            PrimaryTabRow(selectedTabIndex = selected, containerColor = Color.Transparent) { tabs() }
        } else {
            PrimaryScrollableTabRow(selectedTabIndex = selected, containerColor = Color.Transparent, edgePadding = Space.s) { tabs() }
        }
        val held = with(LocalDensity.current) { allHigh.toDp() }
        LazyColumn(
            Modifier.fillMaxWidth()
                .then(if (shown == null) Modifier.onSizeChanged { allHigh = it.height } else Modifier.heightIn(min = held))
                .testTag("reactions-list"),
            contentPadding = PaddingValues(top = Space.s, bottom = Space.l),
        ) {
            if (shown == null) {
                for (reaction in reactions) {
                    items(reaction.by, key = { "${reaction.key} ${it.userId}" }) { person ->
                        val name = person.displayName ?: localpart(person.userId)
                        ListRow(
                            name,
                            Modifier.testTag("reacted"),
                            supporting = nameOf(reaction.key),
                            leading = Leading.Reaction { size -> ReactionDrawn(client, reaction.key, size, Modifier.testTag("reaction-drawn")) },
                            trailing = marks(person.userId),
                            density = RowDensity.TwoLine,
                            onClickLabel = t("About {sender}", "sender" to name),
                            onClick = { about(person.userId) },
                        )
                    }
                }
            } else {
                items(shown.by, key = { it.userId }) { person ->
                    PersonRow(client, person, modifier = Modifier.testTag("reactor"), trailing = marks(person.userId), onClick = { about(person.userId) })
                }
            }
        }
    }
}

/**
 * One of who reacted's tabs, read out by [label]: "All 3", "👍 2". Material's primary tab:
 * its words in the primary where it is chosen, in the on-surface-variant where not, as the
 * web's are.
 */
@Composable
private fun ReactionTab(label: String, selected: Boolean, onClick: () -> Unit, content: @Composable () -> Unit) {
    Tab(
        selected = selected,
        onClick = onClick,
        selectedContentColor = MaterialTheme.colorScheme.primary,
        unselectedContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.testTag("reactions-tab"),
        text = { Box(Modifier.clearAndSetSemantics { contentDescription = label }) { content() } },
    )
}

/**
 * What each reaction is called: an emoji by its name in Unicode's tables ([Emojis.names], the
 * picker's list), one of a room's own emoji by its `:name:` in a pack the room or the user
 * has; else as [reactionName] says it.
 */
@Composable
private fun reactionNames(client: Client, roomId: String, keys: List<String>): Map<String, String> {
    val context = LocalContext.current
    val names by produceState(emptyMap<String, String>(), client, roomId, keys) {
        val emoji = Emojis.names(context)
        val packs = if (keys.any { it.startsWith("mxc://") }) {
            try {
                client.emoticonPacks(roomId)
            } catch (_: ClientException) {
                emptyList()
            }
        } else {
            emptyList()
        }
        val byUrl = HashMap<String, String>()
        for (pack in packs) for (image in pack.images) byUrl.putIfAbsent(image.url, ":${image.name}:")
        value = keys.associateWith { key ->
            if (key.startsWith("mxc://")) byUrl[key] ?: reactionName(key) else emoji[Emojis.plain(key)] ?: key
        }
    }
    return names
}

/**
 * A reaction by itself, [size] square: an emoji in letters as large as that, which the emoji
 * font draws about as wide and high (in dp, as a picture beside it is, whatever the text
 * size; the glyph's own room at its sides, a little wider, reaches over the square's sides, in
 * the middle of them), or the picture of one of a room's own filling it. Drawn only: what
 * stands beside it says what it is.
 */
@Composable
fun ReactionDrawn(client: Client, key: String, size: Dp, modifier: Modifier = Modifier) {
    if (!key.startsWith("mxc://")) {
        val letters = with(LocalDensity.current) { size.toSp() }
        Box(modifier.size(size), contentAlignment = Alignment.Center) {
            Text(
                key,
                style = TextStyle(fontSize = letters, lineHeight = letters),
                maxLines = 1,
                softWrap = false,
                modifier = Modifier.wrapContentSize(unbounded = true).clearAndSetSemantics {},
            )
        }
        return
    }
    val picture by produceState<ImageBitmap?>(null, key) {
        value = runCatching { Pictures.media(client, JSONObject().put("url", key).toString()) }.getOrNull()
    }
    Box(modifier.size(size)) {
        picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize().testTag("custom-emoji")) }
    }
}
