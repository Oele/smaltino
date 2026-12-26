package net.oele.smaltino.ui

import net.oele.smaltino.carriedThrough
import net.oele.smaltino.t
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.foundation.text.KeyboardOptions
import kotlinx.coroutines.launch
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.RoomSettingsListener
import net.oele.smaltino.core.History
import net.oele.smaltino.core.Joining
import net.oele.smaltino.core.Levels
import net.oele.smaltino.core.Role
import net.oele.smaltino.core.RoomSettings
import net.oele.smaltino.onMain

// The choices, in the order they are offered, each with the name the tests know it by (as
// iOS's RoomSettingsPage.swift has them).

private val JOINING = listOf(
    Triple(Joining.INVITED, "invited", t("Only people who are invited")),
    Triple(Joining.ANYONE, "anyone", t("Anyone who has the address or finds the room")),
    Triple(Joining.ASKING, "asking", t("Anyone may ask; someone in the room lets them in")),
)

/** Who may join, of a space: in words that do not speak of a room. */
private val SPACE_JOINING = listOf(
    Triple(Joining.INVITED, "invited", t("Only people who are invited")),
    Triple(Joining.ANYONE, "anyone", t("Anyone who has the address or finds the space")),
    Triple(Joining.ASKING, "asking", t("Anyone may ask; someone in the space lets them in")),
)

/**
 * The choices of who may join that the room is offered (the core says which: those for the
 * members of a space where there is a space to name and the room's version knows the rule),
 * the one it has among them, each with the space it names.
 */
private fun joiningChoices(now: RoomSettings, isSpace: Boolean): List<Triple<Joining, String, String>> {
    val space = now.joiningSpace.orEmpty()
    val all = (if (isSpace) SPACE_JOINING else JOINING) + listOf(
        Triple(Joining.SPACE_MEMBERS, "space-members", t("Members of {space}", "space" to space)),
        Triple(Joining.ASKING_OR_SPACE_MEMBERS, "asking-space-members", t("Members of {space}; anyone else may ask", "space" to space)),
    )
    return all.filter { it.first in now.joiningChoices || it.first == now.joining }
}

private val HISTORY = listOf(
    Triple(History.SINCE_JOINED, "joined", t("Members, from when they joined")),
    Triple(History.SINCE_INVITED, "invited", t("Members, from when they were invited")),
    Triple(History.EVERYTHING, "everything", t("Members, all of it")),
    Triple(History.ANYONE, "anyone", t("Anyone, without being in the room")),
)

private val ROLES = listOf(
    Role.MEMBER to t("Everyone"),
    Role.MODERATOR to t("Moderators and admins"),
    Role.ADMIN to t("Admins only"),
)

/**
 * One of a few, each a sentence: rows with their radio at the start and their words in full,
 * all seen at once (a menu would hide them), reaching out over the page's padding so that the
 * radios stand where the field's words begin. [tag] names each row: `<tag>-<name>`.
 */
@Composable
private fun <T> Rows(options: List<Triple<T, String, String>>, value: T, enabled: Boolean, tag: String, onChoose: (T) -> Unit) {
    Column(Modifier.selectableGroup()) {
        for ((option, name, words) in options) {
            ListRow(
                words,
                Modifier.outset().testTag("$tag-$name"),
                leading = Leading.Radio(value == option) { if (value != option) onChoose(option) },
                enabled = enabled,
                wrap = true,
            )
        }
    }
}

/**
 * A select of who may do a thing: everyone, moderators and admins, or admins only. Without a
 * [value] it stands for things whose roles differ: those are chosen one by one, as one for all
 * of them would undo what was chosen there.
 */
@Composable
private fun Level(label: String, value: Role?, enabled: Boolean, tag: String, onChoose: (Role) -> Unit) = Select<Role?>(
    label,
    value,
    ROLES.map { (role, name) -> SelectOption<Role?>(role, name, tag = "$tag-${role.name.lowercase()}") },
    { it?.let(onChoose) },
    Modifier.fillMaxWidth().testTag(tag),
    enabled = enabled && value != null,
    otherwise = if (value == null) t("Different roles") else t("A rule of another kind, set elsewhere"),
)

/**
 * The two pages a room's settings are on, as Element X has them: who may come in and read,
 * its address, encryption and version ([SECURITY]); and what it takes to do each thing
 * ([ROLES]).
 */
enum class SettingsPart { SECURITY, ROLES }

/**
 * How a room is run: who may come in, who may read what was said before, its address,
 * encryption ("Security & privacy"); or what it takes to do each thing ("Roles &
 * permissions"), as [part] says. Each choice is made at once; what the user may not change
 * is shown and cannot be touched. A page of the room's info, behind it as its people and
 * files are; and so of a space ([isSpace]: SpaceInfo.kt), which has no messages: what is
 * about those is left out.
 */
@Composable
fun RoomSettingsPage(
    client: Client,
    roomId: String,
    modifier: Modifier = Modifier,
    part: SettingsPart = SettingsPart.SECURITY,
    isSpace: Boolean = false,
    onOpenRoom: (String) -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    var settings by remember { mutableStateOf<RoomSettings?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var address by remember { mutableStateOf("") }
    var encrypting by remember { mutableStateOf(false) }
    var upgrading by remember { mutableStateOf(false) }
    // What was just chosen, shown as chosen while the server is asked (as on the web): a
    // radio or a select would show the choice before it until the settings are read again.
    var asked by remember { mutableStateOf<RoomSettings?>(null) }
    suspend fun load() {
        val now = client.roomSettings(roomId)
        settings = now
        address = now.address.orEmpty()
    }
    fun follow(now: RoomSettings) {
        if (address == settings?.address.orEmpty()) address = now.address.orEmpty()
        settings = now
    }
    LaunchedEffect(client, roomId) {
        try {
            load()
        } catch (e: ClientException) {
            problem = e.message
        }
    }
    // And whatever the room says of them later: changed by someone else, or first known where the
    // room was only just made. (An address being typed stays.)
    DisposableEffect(client, roomId) {
        val listening = try {
            client.subscribeRoomSettings(
                roomId,
                object : RoomSettingsListener {
                    override fun onUpdate(settings: RoomSettings) = onMain { follow(settings) }
                },
            )
        } catch (_: ClientException) {
            // (Said by the first look.)
            null
        }
        onDispose { listening?.cancel() }
    }
    // One change at a time, and the settings are read again after each.
    fun change(chosen: RoomSettings? = null, what: suspend () -> Unit) {
        busy = true
        problem = null
        asked = chosen
        scope.launch {
            try {
                what()
            } catch (e: ClientException) {
                problem = e.message
            }
            try {
                load()
            } catch (_: ClientException) {
                // What was shown stays.
            }
            asked = null
            busy = false
        }
    }
    val now = asked ?: settings
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).pageWide().padding(horizontal = Space.l, vertical = Space.m),
        verticalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        problem?.let { ErrorText(it) }
        if (now == null) {
            if (problem == null) Text(t("Loading…"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            return@Column
        }
        if (part == SettingsPart.ROLES) {
            Levels(client, roomId, now, busy, isSpace) { chosen, what -> change(chosen, what) }
            return@Column
        }
        // Who may join and who may read what was said: each choice a sentence, so radio rows
        // under their headers, all of them seen at once, as on iOS and the web.
        Column {
            SectionHeader(t("Who may join"), Modifier.outset(), tone = HeaderTone.Primary, atTop = true)
            Rows(joiningChoices(now, isSpace), now.joining, !busy && now.maySetJoining, "joining") { change(now.copy(joining = it)) { client.setJoining(roomId, it) } }
            // (A rule set elsewhere is said, and cannot be chosen here.)
            if (now.joining == Joining.OTHER) {
                ListRow(t("A rule of another kind, set elsewhere"), Modifier.outset(), leading = Leading.Radio(true) {}, enabled = false, wrap = true)
            }
            if (!isSpace) {
                SectionHeader(t("Who may read what was said before"), Modifier.outset(), tone = HeaderTone.Primary)
                Rows(HISTORY, now.history, !busy && now.maySetHistory, "history") { change(now.copy(history = it)) { client.setHistory(roomId, it) } }
                Text(
                    t("A change holds for what is said from now on."),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        TextInput(
            address,
            { address = it },
            Modifier.fillMaxWidth().testTag("room-address"),
            label = t("Address"),
            placeholder = "#name:your.server",
            enabled = !busy && now.maySetAddress,
            keyboard = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false),
        )
        val typed = address.trim()
        if (now.maySetAddress && typed != now.address.orEmpty()) {
            OutlinedButton(enabled = !busy, onClick = { change { client.setAddress(roomId, typed.ifEmpty { null }) } }) {
                Text(if (typed.isEmpty()) t("Remove address") else t("Save address"))
            }
        }
        // A box the whole row ticks, reaching out over the page's padding, its box in line with the field.
        ListRow(
            t("Listed in the server's room directory"),
            Modifier.outset(),
            leading = Leading.Check(now.listed) { listed -> change { client.setListed(roomId, listed) } },
            enabled = !busy && now.maySetAddress,
            wrap = true,
        )
        if (isSpace) return@Column
        when {
            now.encrypted -> Text(t("Encrypted end to end. That cannot be switched off."))
            !now.mayEncrypt -> Text(t("Not encrypted."))
            else -> {
                Text(t("Not encrypted."))
                ListRow(
                    t("Switch encryption on…"),
                    Modifier.outset(),
                    leading = Leading.Icon(Drawing.Lock),
                    enabled = !busy,
                    onClick = { encrypting = true },
                )
            }
        }
        // Its version, and the way to a newer one for those who may: a new room in its place.
        val newer = now.upgradeTo.takeIf { now.mayUpgrade }
        now.version?.let { version ->
            Text(t("Room version {version}.", "version" to version))
            newer?.let {
                ListRow(
                    t("Upgrade to version {version}…", "version" to it),
                    Modifier.outset().testTag("upgrade-room"),
                    leading = Leading.Icon(Drawing.Upgrade),
                    enabled = !busy,
                    onClick = { upgrading = true },
                )
            }
        }
        // Asked as upgrading is, in a dialog (it was a question in the page, its answer first).
        // It cannot be undone, but takes nothing away: a plain answer.
        if (encrypting && now.mayEncrypt && !now.encrypted) {
            AlertDialog(
                onDismissRequest = { encrypting = false },
                title = { Text(t("Switch encryption on?")) },
                text = { Text(t("It cannot be switched off again, and what was said before stays unencrypted.")) },
                confirmButton = {
                    TextButton(
                        enabled = !busy,
                        onClick = {
                            encrypting = false
                            change { client.encryptRoom(roomId) }
                        },
                        modifier = Modifier.testTag("encrypt-confirm"),
                    ) { Text(t("Switch on")) }
                },
                dismissButton = { TextButton(onClick = { encrypting = false }) { Text(t("Cancel")) } },
            )
        }
        if (upgrading && newer != null) {
            AlertDialog(
                onDismissRequest = { upgrading = false },
                title = { Text(t("Upgrade this room?")) },
                text = {
                    Text(t("Upgrade to version {version}? A new room is made in its place, and its members are invited to it. This room stays, with what was said in it, and leads to the new one.", "version" to newer))
                },
                confirmButton = {
                    TextButton(
                        enabled = !busy,
                        onClick = {
                            upgrading = false
                            busy = true
                            problem = null
                            scope.launch {
                                try {
                                    // (To its end: the room's members are invited after the upgrade itself.)
                                    val newRoom = carriedThrough { client.upgradeRoom(roomId) }
                                    busy = false
                                    onOpenRoom(newRoom)
                                } catch (e: ClientException) {
                                    problem = e.message
                                    busy = false
                                }
                            }
                        },
                        modifier = Modifier.testTag("upgrade-confirm"),
                    ) { Text(t("Upgrade")) }
                },
                dismissButton = { TextButton(onClick = { upgrading = false }) { Text(t("Cancel")) } },
            )
        }
    }
}

/**
 * What it takes to do each thing in the room, under its header: the page "Roles & permissions".
 * [change] makes a change as the settings' page makes one, showing [RoomSettings] as chosen meanwhile.
 */
@Composable
private fun Levels(client: Client, roomId: String, now: RoomSettings, busy: Boolean, isSpace: Boolean, change: (RoomSettings, suspend () -> Unit) -> Unit) {
    SectionHeader(t("Who may…"), Modifier.outset(), tone = HeaderTone.Primary, atTop = true)
    val levels = now.levels
    val may = !busy && now.maySetLevels
    fun set(changed: Levels) = change(now.copy(levels = changed)) { client.setLevels(roomId, levels, changed) }
    // Each a select: three values, each a few words, in a form (as on the web).
    if (!isSpace) Level(t("Write messages"), levels.say, may, "level-say") { set(levels.copy(say = it)) }
    Level(t("Invite people"), levels.invite, may, "level-invite") { set(levels.copy(invite = it)) }
    Level(t("Remove people"), levels.remove, may, "level-remove") { set(levels.copy(remove = it)) }
    Level(t("Ban people"), levels.ban, may, "level-ban") { set(levels.copy(ban = it)) }
    if (!isSpace) Level(t("Delete what others wrote"), levels.delete, may, "level-delete") { set(levels.copy(delete = it)) }
    Level(t("Change name, topic and picture"), levels.name.takeIf { it == levels.topic && it == levels.avatar }, may, "level-describe") {
        set(levels.copy(name = it, topic = it, avatar = it))
    }
    Level(t("Change these settings"), levels.settings, may, "level-settings") { set(levels.copy(settings = it)) }
    // (Opened also by who may change nothing, to look.)
    var advanced by remember { mutableStateOf(false) }
    SectionHeader(
        t("Advanced"),
        Modifier.outset().testTag("levels-advanced"),
        tone = HeaderTone.Primary,
        expanded = advanced,
        onFold = { advanced = !advanced },
    )
    if (advanced) {
        Level(t("Change name"), levels.name, may, "level-name") { set(levels.copy(name = it)) }
        Level(t("Change topic"), levels.topic, may, "level-topic") { set(levels.copy(topic = it)) }
        Level(t("Change picture"), levels.avatar, may, "level-avatar") { set(levels.copy(avatar = it)) }
    }
    if (isSpace || !now.maySetLevels || LocalSuspended.current) return
    var resetting by remember { mutableStateOf(false) }
    ListRow(
        t("Reset permissions"),
        Modifier.outset().testTag("reset-levels"),
        leading = Leading.Icon(Drawing.Again),
        enabled = !busy,
        wrap = true,
        onClick = { resetting = true },
    )
    if (resetting) {
        AlertDialog(
            onDismissRequest = { resetting = false },
            title = { Text(t("Reset permissions?")) },
            // (At a large text size the words take more than the window has: they scroll.)
            text = {
                Text(
                    t("Everyone will be able to write and invite people. The other actions shown here will require a moderator or admin. People keep their roles."),
                    Modifier.verticalScroll(rememberScrollState()),
                )
            },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        resetting = false
                        change(now) { client.resetLevels(roomId) }
                    },
                    modifier = Modifier.testTag("reset-levels-confirm"),
                ) { Text(t("Reset permissions")) }
            },
            dismissButton = { TextButton(onClick = { resetting = false }) { Text(t("Cancel")) } },
        )
    }
}
