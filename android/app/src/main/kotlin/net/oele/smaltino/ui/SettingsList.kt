package net.oele.smaltino.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import net.oele.smaltino.BuildConfig
import net.oele.smaltino.Built
import net.oele.smaltino.Client
import net.oele.smaltino.Language
import net.oele.smaltino.Push
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.UnifiedPushing
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.Parental
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.Security
import net.oele.smaltino.t

/**
 * The settings' subjects, each with a page of its own (Account.kt, [AccountScreen]). [key] names
 * them for tests, and as a place the settings open at. The division, the names and the drawings
 * are the same on the web (SettingsList.tsx) and iOS (SettingsList.swift).
 */
enum class SettingsPage(val key: String) {
    ACCOUNT("account"),
    DEVICES("devices"),
    SECURITY("security"),
    NOTIFICATIONS("notifications"),
    PRIVACY("privacy"),
    PARENTAL("parental"),
    CONVERSATIONS("conversations"),
    APPEARANCE("appearance"),
    LANGUAGE("language"),
    ABOUT("about");

    /** What it is called, on its row and as its page's title. */
    val title: String
        get() = when (this) {
            ACCOUNT -> t("Account")
            DEVICES -> t("Devices")
            SECURITY -> t("Security")
            NOTIFICATIONS -> t("Notifications")
            PRIVACY -> t("Privacy")
            PARENTAL -> t("Parental control")
            CONVERSATIONS -> t("Conversations")
            APPEARANCE -> t("Appearance")
            LANGUAGE -> t("Language")
            ABOUT -> t("About and help")
        }

    internal val drawing: Drawing
        get() = when (this) {
            ACCOUNT -> Drawing.People
            DEVICES -> Drawing.Device
            SECURITY -> Drawing.Shield
            NOTIFICATIONS -> Drawing.Bell
            PRIVACY -> Drawing.Lock
            PARENTAL -> Drawing.People
            CONVERSATIONS -> Drawing.Chat
            APPEARANCE -> Drawing.Palette
            LANGUAGE -> Drawing.Public
            ABOUT -> Drawing.Help
        }

    companion object {
        fun of(key: String): SettingsPage? = entries.firstOrNull { it.key == key }

        /** The subjects under the account, those that belong together in one card. */
        internal val GROUPS = listOf(
            listOf(DEVICES, SECURITY),
            listOf(NOTIFICATIONS, PRIVACY, PARENTAL),
            listOf(CONVERSATIONS, APPEARANCE, LANGUAGE),
            listOf(ABOUT),
        )
    }
}

/**
 * The first page of the settings: over it what asks for something to be done, then who is signed
 * in ([me]), the subjects in groups, each a row with its drawing, its name and, where it says
 * something, how it stands now; and signing out at the foot. A touch leads to its page ([onGo]);
 * [here] is the one that stands beside the list, on a wide window.
 */
@Composable
internal fun SettingsList(
    client: Client,
    security: Security?,
    me: Person?,
    /** Parental control as it stands; null where there is none here. */
    parental: Parental?,
    /** How many rooms are muted, where the whole list of rooms is known. */
    muted: Int?,
    here: SettingsPage?,
    onGo: (SettingsPage) -> Unit,
    signOut: @Composable () -> Unit,
) {
    Column(Modifier.testTag("settings-list"), verticalArrangement = Arrangement.spacedBy(Space.l)) {
        // (Each a band that takes no room while it has nothing to say.)
        val rounded = Modifier.clip(RoundedCornerShape(Radius.m))
        Column {
            SafetyNotices(security, rounded) { onGo(it) }
            Band(notArriving(client)) {
                Banner(
                    Tone.Warning,
                    t("Notifications do not arrive on this device."),
                    rounded.testTag("settings-silent"),
                    icon = Drawing.BellOff,
                    actions = listOf(BannerAction(t("See why"), { onGo(SettingsPage.NOTIFICATIONS) }, main = true)),
                )
            }
        }
        val name = me?.displayName ?: localpart(client.userId())
        Section(null, list = true) {
            ListRow(
                name,
                Modifier.outset().testTag("settings-${SettingsPage.ACCOUNT.key}"),
                supporting = client.userId(),
                leading = Leading.Picture(client, client.userId(), me?.avatarUrl, name),
                trailing = Trailing.Chevron(),
                selected = here == SettingsPage.ACCOUNT,
                onClick = { onGo(SettingsPage.ACCOUNT) },
            )
        }
        for (group in SettingsPage.GROUPS) {
            Section(null, list = true) {
                for (page in group) {
                    if (page == SettingsPage.PARENTAL && parental == null) continue
                    ListRow(
                        page.title,
                        Modifier.outset().testTag("settings-${page.key}"),
                        supporting = when (page) {
                            SettingsPage.SECURITY -> security?.let(::securityNow)
                            SettingsPage.NOTIFICATIONS -> notificationsNow(muted)
                            SettingsPage.PARENTAL -> if (parental?.enabled == true) t("On") else t("Off")
                            SettingsPage.APPEARANCE -> appearanceNow()
                            SettingsPage.LANGUAGE -> languageNow()
                            SettingsPage.ABOUT -> BuildConfig.VERSION_NAME
                            else -> null
                        },
                        density = RowDensity.OneLine,
                        // (How it stands in full: "Zoals het apparaat is ingesteld".)
                        wrap = true,
                        leading = Leading.Icon(page.drawing),
                        trailing = Trailing.Chevron(),
                        selected = here == page,
                        onClick = { onGo(page) },
                    )
                }
            }
        }
        signOut()
    }
}

/**
 * What to do about the account's safety, each in a band that opens out as it comes: that its
 * identity was replaced on another device, this device to be confirmed, or recovery to be set up.
 * Over the list of rooms ([ListNotices]) and over that of the settings; [onOpen] leads to the page
 * of the settings where it is done.
 */
@Composable
internal fun SafetyNotices(security: Security?, modifier: Modifier = Modifier, onOpen: (SettingsPage) -> Unit) {
    // The account's identity was replaced on another device: was that the user?
    BandOf(security?.replaced) { replaced ->
        ReplacedBanner(replaced, onYes = { onOpen(SettingsPage.SECURITY) }, onNo = { onOpen(SettingsPage.DEVICES) }, modifier)
    }
    // What the user should do about the account's safety: something to act on.
    BandOf(security?.takeIf { it.replaced == null }?.let(::advice)) { advised ->
        Banner(
            Tone.Warning,
            advised.text,
            modifier,
            icon = advised.drawing,
            actions = listOf(BannerAction(advised.action, { onOpen(SettingsPage.SECURITY) }, main = true)),
        )
    }
}

/** How the account's safety stands, in a word or two; none until it is known. */
private fun securityNow(security: Security): String? = when {
    security.device == DeviceTrust.UNKNOWN || security.recovery == RecoveryStatus.UNKNOWN -> null
    security.device == DeviceTrust.UNVERIFIED || security.recovery == RecoveryStatus.INCOMPLETE -> t("Not verified")
    security.recovery == RecoveryStatus.DISABLED -> t("No recovery key")
    else -> t("Verified")
}

/** Whether notifications are on, and in how many rooms they are not ([muted], where that is known). */
@Composable
private fun notificationsNow(muted: Int?): String {
    val notifier = (LocalContext.current.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val on = remember(decisions) { notifier.enabled() }
    return when {
        !on -> t("Off")
        muted == null || muted == 0 -> t("On")
        muted == 1 -> t("On, except 1 room")
        else -> t("On, except {n} rooms", "n" to muted.toString())
    }
}

/** Light or dark as it is chosen, after the theme's name where that is not smaltino's own. */
private fun appearanceNow(): String {
    val theme = Themes.offered.firstOrNull { it.id == Appearance.theme && it.id != "smaltino" }
    // (Black is dark in a known scheme.)
    val chosen = Appearance.chosen.let { if (theme != null && it == Brightness.BLACK) Brightness.DARK else it }
    val brightness = when (chosen) {
        Brightness.SYSTEM -> t("System")
        Brightness.LIGHT -> t("Light")
        Brightness.DARK -> t("Dark")
        Brightness.BLACK -> t("Black")
    }
    return when {
        theme == null -> brightness
        !theme.light -> theme.name
        else -> "${theme.name}, $brightness"
    }
}

@Composable
private fun languageNow(): String {
    val chosen = Language.chosen(LocalContext.current)
    return Language.ALL.firstOrNull { it.first == chosen }?.second ?: t("As the device has it")
}

/**
 * Whether notifications were asked for here and do not arrive: Android does not let the app show
 * them, or nothing wakes the device for them (the homeserver does not know it, or Google gives
 * it no token) and the app does not stay connected instead. The page of notifications says why.
 */
@Composable
private fun notArriving(client: Client): Boolean {
    val context = LocalContext.current
    val notifier = (context.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val woken by Push.registered.collectAsStateWithLifecycle()
    var silent by remember(client) { mutableStateOf(false) }
    LaunchedEffect(client, decisions, woken) {
        silent = when {
            !notifier.wanted() -> false
            // (Not yet asked for is not refused.)
            !notifier.allowed() -> notifier.decided()
            // (Woken through a distributor, or staying connected: their own story, on the page.)
            UnifiedPushing.chosen(context) != null || Built.staying?.wanted(context) == true -> false
            else -> Push.check(context, client).let { it == Push.Check.NOT_KNOWN || it == Push.Check.NO_TOKEN }
        }
    }
    return silent
}
