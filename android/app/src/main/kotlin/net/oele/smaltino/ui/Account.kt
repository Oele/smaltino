package net.oele.smaltino.ui

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.runtime.rememberUpdatedState
import net.oele.smaltino.t
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.VerticalDivider
import android.Manifest
import android.os.Build
import androidx.core.app.ActivityCompat
import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import net.oele.smaltino.core.ThemeChoice
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.runtime.withFrameNanos
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.material3.Surface
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import net.oele.smaltino.UnifiedPushing
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.runtime.key
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.LazyColumn
import net.oele.smaltino.core.ShowMedia
import net.oele.smaltino.core.Membership
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.core.Parental
import net.oele.smaltino.core.Privacy
import net.oele.smaltino.core.Status
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.annotation.RequiresApi
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import android.content.pm.verify.domain.DomainVerificationManager
import android.content.pm.verify.domain.DomainVerificationUserState
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import net.oele.smaltino.AppLock
import net.oele.smaltino.BuildConfig
import net.oele.smaltino.Client
import net.oele.smaltino.ClientException
import net.oele.smaltino.Stage
import net.oele.smaltino.Subscription
import net.oele.smaltino.HearingListener
import net.oele.smaltino.DevicesListener
import net.oele.smaltino.Language
import net.oele.smaltino.NotificationShows
import net.oele.smaltino.Push
import net.oele.smaltino.SmaltinoApplication
import net.oele.smaltino.Built
import net.oele.smaltino.core.Device
import net.oele.smaltino.core.EmailAddresses
import net.oele.smaltino.core.DeviceTrust
import net.oele.smaltino.core.IdentityReplaced
import net.oele.smaltino.core.IdentityReset
import net.oele.smaltino.core.Hearing
import net.oele.smaltino.core.Notifying
import net.oele.smaltino.core.Person
import net.oele.smaltino.core.RecoveryStatus
import net.oele.smaltino.core.Security
import net.oele.smaltino.core.SignOutRisk
import net.oele.smaltino.core.Verification
import net.oele.smaltino.onMain

/**
 * The settings: a list of subjects (SettingsList.kt), each with a page of its own, which slides
 * in over it from the side; on a wide window ([wideWindow]) the two beside each other, as the
 * rooms and a conversation. Comparing emoji and a recovery key that was just made take the
 * place of all of it while they last. The words and the steps are the web client's
 * (web/src/Security.tsx).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AccountScreen(
    client: Client,
    trust: Trust,
    onBack: () -> Unit,
    onSignOut: suspend () -> Unit,
    parental: Parental? = null,
    rooms: List<RoomSummary> = emptyList(),
    onParental: (Parental) -> Unit = {},
    /** How many rooms are muted, where the whole list of rooms is known. */
    muted: Int? = null,
    /**
     * Opened at a page, by its key ([SettingsPage]); at when pictures show, [PICTURES_SETTING] (from
     * the offer of that choice, MediaOffer.kt); or for a verification that goes on,
     * [VERIFYING_PAGE]: over with it, back to where it was opened from.
     */
    at: String? = null,
) {
    val security by trust.security.collectAsStateWithLifecycle()
    val verification by trust.verification.collectAsStateWithLifecycle()
    val party by trust.party.collectAsStateWithLifecycle()
    // Once a key has been made it stays on screen until the user says it is saved, whatever
    // the state changes to in the meantime.
    var newKey by rememberSaveable { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val attempt = remember(scope) { Attempt(scope) }
    // Signing out is always asked first, with what it would cost where messages can be lost.
    // Recovery set up from that question brings it back once the key is saved.
    var weighing by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    var question by remember { mutableStateOf<SignOutRisk?>(null) }
    var settingUp by rememberSaveable { mutableStateOf(false) }
    fun signOut() {
        question = null
        leaving = true
        attempt {
            try {
                onSignOut()
            } finally {
                leaving = false
            }
        }
    }
    fun askToSignOut() {
        weighing = true
        attempt {
            question = try {
                client.signOutRisk()
            } finally {
                weighing = false
            }
        }
    }

    // Leaving in the middle of a verification calls it off.
    fun leave() {
        if (verification !is Verification.Idle) scope.launch { client.endVerification() }
        onBack()
    }

    // Opened for a verification, there is nothing to stay for once that is over. (It may not have
    // been told of yet as this opens.)
    var verifying by rememberSaveable { mutableStateOf(false) }
    val left by rememberUpdatedState(onBack)
    LaunchedEffect(verification is Verification.Idle) {
        if (verification !is Verification.Idle) verifying = true else if (verifying && at == VERIFYING_PAGE) left()
    }

    // The way through the settings: the list ([LIST]) and the pages opened from it and from one
    // another, by their keys, the last one shown. Opened straight at a page, Back leads from there
    // to where it was opened from.
    var trail by rememberSaveable {
        mutableStateOf(
            listOf(
                when (at) {
                    PICTURES_SETTING -> SettingsPage.CONVERSATIONS.key
                    VERIFYING_PAGE -> SettingsPage.SECURITY.key
                    else -> at ?: LIST
                },
            ),
        )
    }
    val state = security
    val wide = wideWindow()
    // Beside the list a page is always open. The first is what asks for attention: Security
    // while this device is not vouched for or nothing would bring the messages back, else who is
    // signed in.
    var first by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(state != null) {
        if (first == null && state != null) first = (if (advice(state) != null) SettingsPage.SECURITY else SettingsPage.ACCOUNT).key
    }
    fun go(page: SettingsPage) {
        // (Set up on the way to signing out only as long as one stays with it.)
        settingUp = false
        if (trail.last() == page.key) return
        // Beside the list one page takes the place of another; the way back is out of both.
        trail = if (wide) listOf(LIST, page.key) else trail + page.key
    }
    // While a new key is shown or emoji are compared, that is all there is here.
    val quiet = newKey == null && verification is Verification.Idle
    val key = newKey
    val pageShown = SettingsPage.of(trail.last()) ?: (SettingsPage.of(first ?: SettingsPage.ACCOUNT.key).takeIf { wide })
    fun back() {
        if (quiet && !wide && trail.size > 1) {
            settingUp = false
            trail = trail.dropLast(1)
        } else {
            leave()
        }
    }
    // On the way to starting over, from what to do where somebody else replaced the account's
    // identity (Replaced.kt): the Security page asks about it at once.
    var startingOver by rememberSaveable { mutableStateOf(false) }
    // Who is signed in, for the list and the page of the account; asked again after every change
    // made here.
    var changes by remember { mutableStateOf(0) }
    val me by produceState<Person?>(null, client, changes) {
        value = try {
            client.profile()
        } catch (_: ClientException) {
            null
        }
    }

    // This device's safety: verifying it, the recovery key, or what of either goes on.
    val safety: @Composable ColumnScope.() -> Unit = {
        when {
            key != null -> NewKey(key, onSaved = {
                newKey = null
                // Set up on the way out: back to signing out, asked anew.
                if (settingUp) {
                    settingUp = false
                    trail = listOf(LIST)
                    askToSignOut()
                }
            })
            verification !is Verification.Idle -> {
                // Who it is, past doubt: their Matrix ID.
                party?.let {
                    Text(
                        it.userId,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.testTag("verifying-id"),
                    )
                }
                Comparison(client, trust.verification, verification, verified = state?.device == DeviceTrust.VERIFIED, party, attempt)
            }
            state == null || state.device == DeviceTrust.UNKNOWN || state.recovery == RecoveryStatus.UNKNOWN ->
                LoadingInline(Modifier.outset(), words = t("Checking this device…"))
            state.device == DeviceTrust.UNVERIFIED || state.recovery == RecoveryStatus.INCOMPLETE -> {
                state.replaced?.let { ReplacedNote(it, onNotMe = { go(SettingsPage.DEVICES) }) }
                Recover(client, state, attempt, startOver = startingOver, onAsked = { startingOver = false })
            }
            state.recovery == RecoveryStatus.DISABLED -> {
                Text(
                    t("Your messages are end-to-end encrypted, and the keys to them are only on this device. A recovery key lets you get your message history back on a new device, and proves there that it is you."),
                )
                Button(enabled = !attempt.busy, onClick = { attempt { newKey = client.newRecoveryKey() } }) {
                    Text(if (attempt.busy) t("Creating…") else t("Create recovery key"))
                }
            }
            else -> {
                Text(
                    if (state.backingUp) {
                        t("This device is verified, and your message keys are backed up.")
                    } else {
                        t("This device is verified.")
                    },
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                Quiet(t("Lost your recovery key? You can make a new one here. The old key stops working."))
                ListRow(
                    if (attempt.busy) t("Creating…") else t("Create a new recovery key"),
                    Modifier.outset(),
                    leading = Leading.Icon(Drawing.Key),
                    enabled = !attempt.busy,
                    onClick = { attempt { newKey = client.newRecoveryKey() } },
                )
            }
        }
    }

    /** What stands on a page, its parts under each other. */
    val content: @Composable ColumnScope.(SettingsPage) -> Unit = { page ->
        when (page) {
            SettingsPage.ACCOUNT -> {
                Section(null) { Profile(client, attempt, me) { changes += 1 } }
                Section(null) { OwnStatus(client) }
                Section(t("Accounts"), list = true) { Accounts(client) }
                AccountItself(client)
            }
            SettingsPage.DEVICES -> {
                // (While the account's identity is in question this device lets no other in: its devices alone.)
                if (state?.replaced == null) Section(null, list = true) { LinkDevice(client) }
                Devices(client, mayVerify = state?.device == DeviceTrust.VERIFIED, state?.replaced) {
                    startingOver = true
                    go(SettingsPage.SECURITY)
                }
            }
            SettingsPage.SECURITY -> {
                Section(null, content = safety)
                // The lock over the whole app, on this device.
                Section(null, list = true) { AppLockSetting() }
            }
            SettingsPage.NOTIFICATIONS -> {
                Section(null, list = true) {
                    Notifications()
                    NotificationShowsChoice()
                    Divider()
                    NotificationSounds()
                    Divider()
                    // (Looked at again once the way it is woken is changed.)
                    var through by remember { mutableStateOf(0) }
                    WokenThrough { through++ }
                    key(through) { PushStatus(client) }
                    // (Only in the build that has it: Google Play's has none.)
                    if (Built.staying != null) {
                        Divider()
                        StayingConnected()
                    }
                }
                Section(null, list = true) { HearingSettings(client) }
            }
            // What others, and servers, learn of the user.
            SettingsPage.PRIVACY -> {
                Section(null, list = true) { PrivacySettings(client) }
                Section(null, list = true) {
                    LinkPreviews()
                    MapsInEncrypted()
                }
                Section(null, list = true) { IgnoredPeopleRow(client) }
            }
            SettingsPage.PARENTAL -> parental?.let {
                Section(null, list = true) { ParentalSettings(client, it, rooms, onParental) }
            }
            // What the user sees and sends.
            SettingsPage.CONVERSATIONS -> {
                Section(null, list = true) {
                    PictureChoices(client, sought = at == PICTURES_SETTING)
                    SmallerSetting()
                }
                Section(null, list = true) {
                    UnreadCountsSetting()
                    EffectsSetting()
                    AdultRoomsSetting(client)
                }
                // (Nothing to set before Android 12.)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) Section(null, list = true) { MatrixLinks() }
            }
            SettingsPage.APPEARANCE -> Section(null, list = true) {
                AppearanceChoice(client)
                TextSizeChoice()
                Column(Modifier.padding(vertical = Space.s), verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    FontChoice(t("Typeface of the interface"), "font-interface", Fonts.ofInterface, Fonts::chooseInterface)
                    FontChoice(t("Typeface of conversations"), "font-chat", Fonts.ofChat, Fonts::chooseChat)
                }
            }
            SettingsPage.LANGUAGE -> Section(null) { LanguageChoice() }
            SettingsPage.ABOUT -> {
                Section(null, Modifier.testTag("about"), list = true) {
                    Fact(t("Account"), client.userId())
                    Fact(t("This device"), client.deviceId())
                    Fact(t("Version"), BuildConfig.VERSION_NAME)
                    ProblemReport(client)
                    // Where to turn, as both app stores ask an app to say in it; as on the web and iOS.
                    LinkFact(Drawing.Mail, t("Contact"), CONTACT_ADDRESS, "mailto:$CONTACT_ADDRESS", "about-contact")
                    LinkFact(Drawing.Help, t("Help"), "smaltino.org/help", HELP_PAGE, "about-help")
                    LinkFact(Drawing.Book, t("Community rules"), "smaltino.org/terms", RULES_PAGE, "about-rules")
                    LinkFact(Drawing.Lock, t("Privacy policy"), "smaltino.org/privacy", PRIVACY_PAGE, "about-privacy")
                    LicencesRow()
                }
                // "View source" and "Developer tools", read-only (Sources.kt).
                Section(null, list = true) { DeveloperSetting() }
            }
        }
    }
    val list: @Composable () -> Unit = {
        SettingsList(client, state, me, parental, muted, here = pageShown.takeIf { wide }, onGo = ::go) {
            OutlinedButton(
                enabled = !leaving && !weighing,
                modifier = Modifier.fillMaxWidth().testTag("sign-out"),
                onClick = ::askToSignOut,
            ) {
                Text(if (leaving) t("Signing out…") else t("Sign out"))
            }
        }
    }
    // (Where one was in the list, while a page is over it.)
    val listScroll = rememberScrollState()

    BackHandler(onBack = ::back)
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    val within = quiet && !wide && trail.last() != LIST
                    DrawnButton(Drawing.Back, if (within) t("Back") else t("Back to rooms"), ::back, Modifier.testTag("settings-back"))
                },
                // Comparing emoji with another person is about them, and says so, as the
                // web's dialog does.
                title = {
                    val other = party.takeIf { verification !is Verification.Idle }
                    Text(
                        when {
                            other != null -> t("Verify {name}", "name" to other.name)
                            !quiet -> SettingsPage.SECURITY.title
                            wide || pageShown == null -> t("Settings")
                            else -> pageShown.title
                        },
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.testTag("settings-title"),
                    )
                },
            )
        },
    ) { inner ->
        // (The keyboard takes room from what is under the bar, never from the bar.)
        val under = Modifier.fillMaxSize().padding(inner).consumeWindowInsets(inner).imePadding()
        if (!quiet) {
            SettingsColumn(under, rememberScrollState()) {
                attempt.problem?.let { ErrorText(it, urgent = true) }
                Section(null, content = safety)
            }
        } else if (wide) {
            Row(under) {
                Column(Modifier.width(SETTINGS_LIST).fillMaxHeight().verticalScroll(listScroll).padding(Space.l)) { list() }
                VerticalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Box(Modifier.weight(1f).fillMaxHeight()) {
                    // (Each page from its top.)
                    val page = pageShown ?: SettingsPage.ACCOUNT
                    key(page) {
                        SettingsColumn(Modifier.fillMaxSize().semantics { paneTitle = page.title }.testTag("settings-page-${page.key}"), rememberScrollState()) {
                            Text(page.title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
                            attempt.problem?.let { ErrorText(it, urgent = true) }
                            content(page)
                        }
                    }
                }
            }
        } else {
            AnimatedContent(
                targetState = trail,
                contentKey = { it.last() },
                // Deeper in from the right, back out to the list again, as one screen gives way to
                // another (Moving.kt).
                transitionSpec = { screenChange(inward = targetState.size > initialState.size) },
                label = "settings page",
            ) { way ->
                val page = SettingsPage.of(way.last())
                val ground = under.background(MaterialTheme.colorScheme.background)
                if (page == null) {
                    SettingsColumn(ground, listScroll) {
                        attempt.problem?.let { ErrorText(it, urgent = true) }
                        list()
                    }
                } else {
                    SettingsColumn(ground.semantics { paneTitle = page.title }.testTag("settings-page-${page.key}"), rememberScrollState()) {
                        attempt.problem?.let { ErrorText(it, urgent = true) }
                        content(page)
                    }
                }
            }
        }
    }
    if (quiet) {
        question?.let { risk ->
            SignOutQuestion(
                client,
                risk,
                onSignOut = ::signOut,
                onSetUpRecovery = {
                    question = null
                    go(SettingsPage.SECURITY)
                    settingUp = true
                },
                onCancel = { question = null },
            )
        }
    }
}

/** What scrolls of the settings, its parts [Space.l] from each other and no wider than a page. */
@Composable
private fun SettingsColumn(modifier: Modifier, scroll: ScrollState, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.verticalScroll(scroll).pageWide().padding(Space.l),
        verticalArrangement = Arrangement.spacedBy(Space.l),
        content = content,
    )
}

/** The list of the settings' subjects, in the way through them: no page's key. */
private const val LIST = ""

/** The list's width beside a page, as Material has a fixed pane beside another. */
private val SETTINGS_LIST = 360.dp

/**
 * The account itself, as Element has it and as on the web: its password changed and the
 * account deleted, each after the password; or, for an account that signs in at its
 * server's own page, the way to that page, where those are done.
 */
@Composable
private fun AccountItself(client: Client) {
    // The server's own page, for an account that signs in there; until that is known, and
    // for any other, the password's ways. (Shown at once: a part of the screen that came
    // a moment after it did moved it while it was still coming in.)
    val page by produceState<String?>(null, client) { value = client.accountPage() }
    var changing by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var said by remember { mutableStateOf<String?>(null) }
    val opener = LocalUriHandler.current
    val address = page
    // (A card of rows, or of words and a button where the server's page does it all.)
    Section(t("Account"), list = address == null) {
        if (address != null) {
            Quiet(t("Your account is managed at your server's own page: its password, its sessions, and deleting it."))
            Button(onClick = { runCatching { opener.openUri(address) } }, modifier = Modifier.testTag("manage-account")) { Text(t("Manage account")) }
            said?.let { Quiet(it) }
        } else {
            ListRow(
                t("Change password"),
                Modifier.outset().testTag("change-password"),
                leading = Leading.Icon(Drawing.Key),
                onClick = { changing = true },
            )
            ListRow(
                t("Delete account"),
                Modifier.outset().testTag("delete-account"),
                leading = Leading.Icon(Drawing.Delete),
                danger = true,
                onClick = { deleting = true },
            )
            said?.let { Note(it) }
        }
    }
    if (changing) {
        ChangePassword(client) { changed ->
            changing = false
            if (changed) said = t("Password changed.")
        }
    }
    if (deleting) DeleteAccount(client) { deleting = false }
    EmailAddressList(client)
}

/**
 * The account's email addresses, as Element lists them and as on the web: each with a way to
 * take it off, and a way to add one, where the server lets them be changed. Nothing is shown
 * where there is neither.
 */
@Composable
private fun EmailAddressList(client: Client) {
    var emails by remember { mutableStateOf<EmailAddresses?>(null) }
    var adding by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf<String?>(null) }
    var said by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var loaded by remember { mutableStateOf(0) }
    LaunchedEffect(client, loaded) {
        try {
            emails = client.emailAddresses()
        } catch (e: ClientException) {
            problem = errorWords(e)
        }
    }
    val known = emails
    if (known == null || (!known.canChange && known.addresses.isEmpty())) {
        when {
            problem != null -> ErrorText(problem.orEmpty(), onRetry = { problem = null; loaded += 1 }.takeIf { known == null })
            known == null -> LoadingInline(words = t("Loading…"))
        }
        return
    }
    Section(t("Email addresses"), list = true) {
        if (known.addresses.isEmpty()) {
            EmptyState(t("No email address is on your account yet."))
        }
        for (address in known.addresses) {
            ListRow(
                address,
                Modifier.outset().testTag("email-$address"),
                trailing = if (!known.canChange) {
                    Trailing.None
                } else {
                    Trailing.Control {
                        DangerTextButton(
                            onClick = { removing = address },
                            modifier = Modifier.semantics { contentDescription = t("Remove {address}", "address" to address) },
                        ) { Text(t("Remove")) }
                    }
                },
            )
        }
        if (known.canChange) {
            ListRow(
                t("Add an email address"),
                Modifier.outset().testTag("add-email"),
                leading = Leading.Icon(Drawing.Plus),
                onClick = { adding = true },
            )
        }
        said?.let { Note(it) }
        problem?.let { ErrorText(it, Modifier.padding(vertical = Space.s)) }
    }
    if (adding) {
        AddEmail(client) { added ->
            adding = false
            if (added != null) {
                said = t("{address} is on your account now.", "address" to added)
                loaded++
            }
        }
    }
    removing?.let { address ->
        var busy by remember { mutableStateOf(false) }
        var failed by remember { mutableStateOf<String?>(null) }
        val scope = rememberCoroutineScope()
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text(t("Remove this email address?")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    Text(t("{address} will no longer be on your account.", "address" to address))
                    failed?.let { ErrorText(it) }
                }
            },
            confirmButton = {
                DangerTextButton(
                    enabled = !busy,
                    onClick = {
                        busy = true
                        scope.launch {
                            try {
                                client.removeEmail(address)
                                removing = null
                                said = t("{address} was removed.", "address" to address)
                                loaded++
                            } catch (e: ClientException) {
                                failed = errorWords(e)
                                busy = false
                            }
                        }
                    },
                    modifier = Modifier.testTag("email-remove"),
                ) { Text(if (busy) t("Removing…") else t("Remove")) }
            },
            dismissButton = { TextButton(onClick = { removing = null }) { Text(t("Cancel")) } },
        )
    }
}

/**
 * An email address added, as on the web: the server mails a code to it, which is given here
 * (or the link in the mail is opened instead), and the password says it is the user.
 */
@Composable
private fun AddEmail(client: Client, onDone: (String?) -> Unit) {
    var address by rememberSaveable { mutableStateOf("") }
    var mailed by rememberSaveable { mutableStateOf(false) }
    var code by rememberSaveable { mutableStateOf("") }
    var password by rememberSaveable { mutableStateOf("") }
    var again by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun attempt(work: suspend () -> Unit, then: () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                work()
                busy = false
                then()
            } catch (e: ClientException) {
                problem = errorWords(e)
                busy = false
            }
        }
    }
    AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text(t("Add an email address")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                if (!mailed) {
                    TextInput(
                        address,
                        { address = it },
                        Modifier.fillMaxWidth().testTag("email-address").focusedAtOnce(),
                        label = t("Email address"),
                        supporting = t("Your server mails a code to it, to be sure it is yours."),
                        keyboard = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Email),
                    )
                } else {
                    Text(t("A mail is on its way to {address}. Give the code from it here, or open the link in it and leave the code empty.", "address" to address.trim()))
                    // (As long as the server makes it: asaroton's are six digits.)
                    TextInput(
                        code,
                        { code = it },
                        Modifier.fillMaxWidth().testTag("email-code").focusedAtOnce(),
                        label = t("Code from the mail"),
                        kind = FieldKind.Code(digits = 12, hidden = false),
                    )
                    TextInput(password, { password = it }, Modifier.fillMaxWidth().testTag("email-password"), label = t("Password"), kind = FieldKind.Password)
                    if (again) Quiet(t("Another mail is on its way."))
                    TextButton(
                        enabled = !busy,
                        onClick = { attempt({ client.sendEmailCode(address) }) { again = true } },
                        modifier = Modifier.testTag("email-again"),
                    ) { Text(t("Send again")) }
                }
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            if (!mailed) {
                TextButton(
                    enabled = !busy && '@' in address,
                    onClick = { attempt({ client.sendEmailCode(address) }) { mailed = true } },
                    modifier = Modifier.testTag("email-send"),
                ) { Text(if (busy) t("Sending…") else t("Send code")) }
            } else {
                TextButton(
                    enabled = !busy && password.isNotEmpty(),
                    onClick = { attempt({ client.addEmail(address, code.trim().ifEmpty { null }, password) }) { onDone(address.trim()) } },
                    modifier = Modifier.testTag("email-add"),
                ) { Text(if (busy) t("Adding…") else t("Add")) }
            }
        },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text(t("Cancel")) } },
    )
}

/** The account's password, changed after the one it has now; the new one given twice. */
@Composable
internal fun ChangePassword(client: Client, onDone: (Boolean) -> Unit) {
    var old by rememberSaveable { mutableStateOf("") }
    var password by rememberSaveable { mutableStateOf("") }
    var again by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    // A field's error under it, where its supporting words go, the field marked in error.
    @Composable
    fun field(value: String, label: String, tag: String, error: String? = null, first: Boolean = false, onChange: (String) -> Unit) =
        TextInput(value, onChange, Modifier.fillMaxWidth().testTag(tag).focusedAtOnce(first), label = label, error = error, kind = FieldKind.Password)
    AlertDialog(
        onDismissRequest = { onDone(false) },
        title = { Text(t("Change password")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                field(old, t("Current password"), "password-old", first = true) { old = it }
                field(password, t("New password"), "password-new") { password = it }
                field(
                    again,
                    t("New password again"),
                    "password-again",
                    error = t("The two new passwords are not the same.").takeIf { again.isNotEmpty() && again != password },
                ) { again = it }
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && old.isNotEmpty() && password.isNotEmpty() && password == again,
                onClick = {
                    busy = true
                    problem = null
                    scope.launch {
                        try {
                            client.changePassword(old, password)
                            onDone(true)
                        } catch (e: ClientException) {
                            problem = errorWords(e)
                            busy = false
                        }
                    }
                },
                modifier = Modifier.testTag("password-change"),
            ) { Text(if (busy) t("Saving…") else t("Change password")) }
        },
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text(t("Cancel")) } },
    )
}

/**
 * The account deleted for good, after its password and once more asked. Afterwards the
 * session is no more, and the app goes back to signing in by itself.
 */
@Composable
private fun DeleteAccount(client: Client, onCancel: () -> Unit) {
    var password by rememberSaveable { mutableStateOf("") }
    var erase by rememberSaveable { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(t("Delete your account?")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.l)) {
                Text(t("This cannot be undone: nobody can sign in to it again, and its name cannot be used again. What you sent stays with those who received it."))
                TextInput(password, { password = it }, Modifier.fillMaxWidth().testTag("delete-password"), label = t("Password"), kind = FieldKind.Password)
                ListRow(
                    t("Also ask the server to forget what you sent"),
                    Modifier.outset(),
                    leading = Leading.Check(erase) { erase = it },
                    density = RowDensity.Compact,
                    wrap = true,
                )
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            DangerTextButton(
                enabled = !busy && password.isNotEmpty(),
                onClick = {
                    busy = true
                    problem = null
                    scope.launch {
                        try {
                            client.deleteAccount(password, erase)
                        } catch (e: ClientException) {
                            problem = errorWords(e)
                            busy = false
                        }
                    }
                },
                modifier = Modifier.testTag("delete-confirm"),
            ) { Text(if (busy) t("Deleting…") else t("Delete account")) }
        },
        dismissButton = { TextButton(onClick = onCancel) { Text(t("Cancel")) } },
    )
}

/** The setting of when pictures and videos show, as a place the settings open at. */
const val PICTURES_SETTING = "pictures"

/** A verification that goes on, as a place the settings open at, and close with. */
const val VERIFYING_PAGE = "verifying"

/**
 * One part of a page of the settings, or of its list: a header over a card with what belongs together, in the primary
 * colour as a group of settings has it, its words in line with the card's. Without a title,
 * the card alone. A card of rows ([list]) has them touch, 8 from its top and bottom as a
 * list has them, each reaching out over the card's padding (`Modifier.outset()`); another
 * spaces what is in it.
 */
@Composable
internal fun Section(title: String?, modifier: Modifier = Modifier, list: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    Column(modifier) {
        // (The page spaces its parts: the header has no room of its own above it.)
        if (title != null) SectionHeader(title, tone = HeaderTone.Primary, atTop = true)
        Surface(
            shape = RoundedCornerShape(Radius.l),
            color = MaterialTheme.colorScheme.surfaceContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            if (list) {
                Column(Modifier.padding(horizontal = Space.l, vertical = Space.s), content = content)
            } else {
                Column(Modifier.padding(Space.l), verticalArrangement = Arrangement.spacedBy(Space.m), content = content)
            }
        }
    }
}

/** The header of a group of settings inside a card: in line with the card's words. */
@Composable
private fun GroupHeader(title: String, count: Int? = null) =
    SectionHeader(title, Modifier.outset(), count = count, tone = HeaderTone.Primary)

/** Between the groups of a card of rows: a line, with room above and under it. */
@Composable
private fun Divider() = HorizontalDivider(Modifier.padding(vertical = Space.s))

/** Words between the rows of a card of rows, spaced from them. */
@Composable
private fun Note(text: String) = Quiet(text, Modifier.padding(vertical = Space.s))

/**
 * Something that is on or off: a row of what it is and what that means as it stands, all of
 * it, with the switch at its end, which a touch anywhere on the row turns (ListRow). Named
 * for tests by what a touch does: "…-on" turns it on.
 */
@Composable
internal fun Setting(title: String, means: String, on: Boolean, tag: String, onChange: (Boolean) -> Unit) {
    ListRow(
        title,
        Modifier.outset().testTag(if (on) "$tag-off" else "$tag-on"),
        supporting = means,
        trailing = Trailing.Switch(on, onChange),
        wrap = true,
    )
}

/**
 * Runs what a button asks of the core, one thing at a time, and keeps what went wrong to
 * show it.
 */
internal class Attempt(private val scope: CoroutineScope) {
    var busy by mutableStateOf(false)
        private set
    var problem by mutableStateOf<String?>(null)
        private set

    /** Says what went wrong with something that is no call to the core. */
    fun say(problem: String) {
        this.problem = problem
    }

    operator fun invoke(action: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                action()
            } catch (e: ClientException) {
                problem = errorWords(e)
            } finally {
                busy = false
            }
        }
    }
}

/** How many placeholder rows stand for the devices while they come. */
private const val DEVICES_WAITING = 3

@Composable
internal fun Quiet(text: String, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier)
}

/** Keep a snapshot for this dialog only. Later sync changes must not change what is copied or shared. */
@Composable
private fun ProblemReport(client: Client) {
    val context = LocalContext.current
    val account = (context.applicationContext as SmaltinoApplication).account
    fun current() = !AppLock.locked.value && (account.stage.value as? Stage.SignedIn)?.client === client
    var preview by remember(client) { mutableStateOf<String?>(null) }
    ListRow(
        t("Report a problem"),
        Modifier.outset().testTag("about-report"),
        leading = Leading.Icon(Drawing.Report),
        trailing = Trailing.Chevron(),
        wrap = true,
    ) {
        if (current()) {
            preview = "Smaltino Android ${BuildConfig.VERSION_NAME}\n" + client.diagnosticLog()
        }
    }

    val log = preview ?: return
    var copied by remember(client) { mutableStateOf(false) }
    var failed by remember(client) { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = { preview = null },
        title = { Text(t("Report a problem")) },
        text = {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Space.m)) {
                Text(t("Only the app version and recent sync status changes are included. Nothing is sent automatically."))
                Text(
                    log,
                    modifier = Modifier.fillMaxWidth().testTag("diagnostic-preview"),
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
                if (failed) ErrorText(t("That did not work."), urgent = true)
            }
        },
        confirmButton = {
            // Through the device's own sheet: the user picks with whom.
            TextButton(
                modifier = Modifier.testTag("diagnostic-share"),
                onClick = {
                    if (current()) {
                        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, log)
                        failed = try {
                            context.startActivity(Intent.createChooser(send, null))
                            false
                        } catch (_: ActivityNotFoundException) {
                            true
                        }
                    }
                },
            ) { Text(t("Share")) }
            TextButton(
                modifier = Modifier.testTag("diagnostic-copy").semantics { liveRegion = LiveRegionMode.Polite },
                onClick = {
                    if (current()) {
                        copied = try {
                            val clipboard = context.getSystemService(ClipboardManager::class.java)
                            clipboard?.setPrimaryClip(ClipData.newPlainText(t("Copy log"), log))
                            clipboard != null
                        } catch (_: SecurityException) {
                            false
                        }
                        failed = !copied
                    }
                },
            ) { Text(if (copied) t("Copied") else t("Copy log")) }
        },
        dismissButton = {
            TextButton(onClick = { preview = null }, modifier = Modifier.testTag("diagnostic-close")) { Text(t("Close")) }
        },
    )
}

/** What is known, as Android's settings say what a device is: a row of what it is and its value, which can be copied. */
@Composable
private fun Fact(label: String, value: String) {
    SelectionContainer {
        ListRow(label, Modifier.outset(), supporting = value, wrap = true)
    }
}

/**
 * A row that leads out of the app, to a page of the project's site (in the browser) or a mail
 * to it (in the mail app): what it is, and where.
 */
@Composable
internal fun LinkFact(drawing: Drawing, label: String, value: String, uri: String, tag: String) {
    val opener = LocalUriHandler.current
    ListRow(
        label,
        Modifier.outset().testTag(tag),
        supporting = value,
        leading = Leading.Icon(drawing),
        trailing = Trailing.Control {
            Icon(Drawing.Open.image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
        },
        wrap = true,
    ) { runCatching { opener.openUri(uri) } }
}

/** The user's own name and picture ([me], as the server has them), both changeable. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Profile(client: Client, attempt: Attempt, me: Person?, onChanged: () -> Unit) {
    val name = me?.displayName ?: localpart(client.userId())
    var naming by rememberSaveable { mutableStateOf(false) }
    val context = LocalContext.current
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) {
            attempt {
                val picture = try {
                    readOwnPicture(context, uri)
                } catch (_: IOException) {
                    null
                }
                if (picture == null) {
                    attempt.say(t("That picture could not be read."))
                } else {
                    client.setAvatar(picture.first, picture.second)
                    onChanged()
                }
            }
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.l)) {
        OwnPicture(client, client.userId(), me?.avatarUrl, name, 56.dp)
        Column {
            Text(name, style = MaterialTheme.typography.titleMedium, maxLines = lines(2), overflow = TextOverflow.Ellipsis)
            Quiet(client.userId())
            // Suspended: the profile cannot be changed, and it says why (Restricted.kt).
            val suspended = LocalSuspended.current
            val ways: @Composable () -> Unit = {
                TextButton(enabled = !attempt.busy && !suspended, onClick = { naming = true }) { Text(t("Change name")) }
                TextButton(enabled = !attempt.busy && !suspended, onClick = { picker.launch("image/*") }) { Text(t("Change picture")) }
            }
            // (At an accessibility size of text, the second under the first where the two do not
            // fit beside each other: there "Change picture" broke in the middle of its words.)
            if (largeText) FlowRow { ways() } else Row { ways() }
            if (suspended) ErrorText(suspendedWords())
        }
    }
    if (naming) {
        var draft by rememberSaveable { mutableStateOf(me?.displayName.orEmpty()) }
        AlertDialog(
            onDismissRequest = { naming = false },
            title = { Text(t("Your name")) },
            text = {
                // (Ready to type in where there is no name yet: in one that is there, the cursor would
                // stand at its start.)
                TextInput(draft, { draft = it }, Modifier.fillMaxWidth().testTag("own-name").focusedAtOnce(draft.isEmpty()), label = t("Name"))
            },
            confirmButton = {
                TextButton(
                    enabled = draft.isNotBlank(),
                    onClick = {
                        naming = false
                        attempt {
                            client.setDisplayName(draft.trim())
                            onChanged()
                        }
                    },
                ) { Text(t("Save")) }
            },
            dismissButton = { TextButton(onClick = { naming = false }) { Text(t("Cancel")) } },
        )
    }
}

/** Statuses offered to choose from, as Element and Slack offer some: or one's own. */
private val SUGGESTED_STATUSES = listOf(
    "📅" to { t("In a meeting") },
    "🏠" to { t("Working from home") },
    "🚆" to { t("Travelling") },
    "🤒" to { t("Off sick") },
    "🌴" to { t("On holiday") },
)

/**
 * A status of one's own (MSC4426): an emoji and a few words beside one's name, for all who
 * share a room with one. Set from suggestions or written, and taken away. As on the web.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OwnStatus(client: Client) {
    var again by remember { mutableStateOf(0) }
    val known = statusOf(client, client.userId(), again)
    // What was set here, until the server says it back.
    var mine by remember(known) { mutableStateOf<Status?>(null) }
    var cleared by remember(known) { mutableStateOf(false) }
    val status = if (cleared) null else mine ?: known
    var editing by rememberSaveable { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun save(now: Status?) {
        problem = null
        scope.launch {
            try {
                client.setStatus(now)
                mine = now
                cleared = now == null
                editing = false
                again += 1
            } catch (e: ClientException) {
                problem = errorWords(e)
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(Space.xs), modifier = Modifier.testTag("own-status")) {
        Text(t("Status"))
        Text(
            statusLine(status) ?: t("No status"),
            color = if (status == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
        )
        // (A status is part of the profile, which a suspended account cannot change: Restricted.kt.)
        val suspended = LocalSuspended.current
        Row {
            TextButton(enabled = !suspended, onClick = { editing = true }, modifier = Modifier.testTag("set-status")) {
                Text(if (status == null) t("Set a status") else t("Change status"))
            }
            if (status != null) {
                TextButton(enabled = !suspended, onClick = { save(null) }, modifier = Modifier.testTag("clear-status")) { Text(t("Clear status")) }
            }
        }
        if (!editing) problem?.let { ErrorText(it) }
    }
    if (editing) {
        var emoji by rememberSaveable { mutableStateOf(status?.emoji?.ifEmpty { null } ?: "💬") }
        var text by rememberSaveable { mutableStateOf(status?.text.orEmpty()) }
        var picking by remember { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = { editing = false },
            title = { Text(t("Your status")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.l)) {
                    ChipSet {
                        for ((suggested, words) in SUGGESTED_STATUSES) {
                            Chip(
                                "$suggested ${words()}",
                                onClick = {
                                    emoji = suggested
                                    text = words()
                                },
                                kind = ChipKind.Suggestion,
                            )
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                        OutlinedButton(onClick = { picking = true }, modifier = Modifier.semantics { contentDescription = t("Emoji: {emoji}", "emoji" to emoji) }) {
                            Text(emoji, style = MaterialTheme.typography.titleLarge)
                        }
                        TextInput(
                            text,
                            { text = it },
                            // (Ready to type in where there is no status yet, as the name.)
                            Modifier.weight(1f).testTag("status-text").focusedAtOnce(text.isEmpty()),
                            label = t("Status"),
                            placeholder = t("What are you up to?"),
                            limit = 80,
                        )
                    }
                    Text(
                        t("Everyone who shares a room with you can see your status. It is not encrypted."),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    problem?.let { ErrorText(it) }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = text.isNotBlank(),
                    onClick = { save(Status(emoji, text.trim())) },
                    modifier = Modifier.testTag("save-status"),
                ) { Text(t("Save")) }
            },
            dismissButton = { TextButton(onClick = { editing = false }) { Text(t("Cancel")) } },
        )
        if (picking) {
            EmojiPicker(onDismiss = { picking = false }, user = client.userId()) {
                emoji = it
                picking = false
            }
        }
    }
}

/**
 * What the user hears of across the account, kept on the server so that it holds on every
 * device (as Element has it, and as on the web): every message or only mentions and
 * keywords, apart for conversations of two and for groups; messages to everyone in a room;
 * invitations; and keywords of their own. A room's own choice goes before it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HearingSettings(client: Client) {
    var hearing by remember { mutableStateOf<Hearing?>(null) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var word by rememberSaveable { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    fun heard(now: Hearing) {
        hearing = now
    }
    // As it changes too: from another device, and when this one's first sync brings what the
    // account holds (opened before that, it showed what a device comes with). As on the web.
    DisposableEffect(client) {
        var subscription: Subscription? = null
        var gone = false
        scope.launch {
            val now = client.subscribeHearing(
                object : HearingListener {
                    override fun onUpdate(hearing: Hearing) = onMain { if (!gone) heard(hearing) }
                },
            )
            if (gone) now.cancel() else subscription = now
        }
        onDispose {
            gone = true
            subscription?.cancel()
        }
    }
    fun change(action: suspend () -> Hearing) {
        busy = true
        problem = null
        scope.launch {
            try {
                hearing = action()
            } catch (e: ClientException) {
                problem = errorWords(e)
            } finally {
                busy = false
            }
        }
    }
    val now = hearing
    if (now == null) {
        problem?.let { ErrorText(it) } ?: LoadingInline(words = t("Loading…"))
        return
    }
    for ((oneToOne, title) in listOf(true to t("Conversations of two"), false to t("Groups"))) {
        val chosen = if (oneToOne) now.oneToOne else now.groups
        GroupHeader(title)
        ChipSet(Modifier.testTag(if (oneToOne) "hearing-one-to-one" else "hearing-groups"), radio = true) {
            for ((how, name) in listOf(Notifying.ALL to t("All messages"), Notifying.MENTIONS to t("Mentions and keywords"))) {
                Chip(
                    name,
                    onClick = { if (chosen != how) change { client.setDefaultHearing(oneToOne, how) } },
                    // The same two under each heading: a screen reader hears which it is of.
                    modifier = Modifier.semantics { contentDescription = t("{choice}, {scope}", "choice" to name, "scope" to title) },
                    chosen = chosen == how,
                    radio = true,
                    enabled = !busy,
                )
            }
        }
        Divider()
    }
    Setting(
        t("Messages to everyone (@room)"),
        if (now.roomMentions) {
            t("A message to everyone in a room is heard of, as a mention is.")
        } else {
            t("Off: a message to everyone in a room is heard of as any other.")
        },
        now.roomMentions,
        "room-mentions",
    ) { on -> change { client.setRoomMentionsHeard(on) } }
    Divider()
    Setting(
        t("Invitations"),
        if (now.invitations) t("An invitation to a room is heard of.") else t("Off: invitations come without a notification."),
        now.invitations,
        "invitations",
    ) { on -> change { client.setInvitationsHeard(on) } }
    Divider()
    GroupHeader(t("Keywords"))
    Column(Modifier.padding(bottom = Space.s), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        Quiet(t("Words that are heard of wherever they are said, as a mention is."))
        if (now.keywords.isNotEmpty()) {
            ChipSet(Modifier.testTag("keywords")) {
                // A touch takes it out.
                for (keyword in now.keywords) {
                    Chip(
                        keyword,
                        onClick = { change { client.removeKeyword(keyword) } },
                        kind = ChipKind.Input,
                        enabled = !busy,
                        removeLabel = t("Remove {name}", "name" to keyword),
                    )
                }
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
            TextInput(
                word,
                { word = it },
                Modifier.weight(1f).testTag("keyword-entry"),
                name = t("New keyword"),
                placeholder = t("A word of your own"),
            )
            Button(
                enabled = !busy && word.isNotBlank(),
                onClick = {
                    val adding = word
                    change { client.addKeyword(adding).also { word = "" } }
                },
                modifier = Modifier.testTag("keyword-add"),
            ) { Text(t("Add")) }
        }
        problem?.let { ErrorText(it) }
    }
}

/** Whether new messages are announced while the app is in the background, and the switch for it. */
@Composable
private fun Notifications() {
    val context = LocalContext.current
    val notifier = (context.applicationContext as SmaltinoApplication).notifier
    // Read again whenever smaltino comes back in front: Android's settings may have changed it.
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val on = remember(decisions) { notifier.enabled() }
    // Wanted, and Android does not let smaltino show them: refused when asked, or switched off
    // for this app in Android's own settings.
    val blocked = remember(decisions) { notifier.decided() && notifier.wanted() && !notifier.allowed() }
    // Asking for notifications is asking to hear of messages later. Where the device is
    // woken through push that is all it takes; elsewhere it takes staying connected, which
    // is then switched on along with them (in the build that has it). It can be switched off
    // by itself. (Off, the device is registered for push no longer: turned on, it is again,
    // unless Google gave it no token before.)
    val woken by Push.registered.collectAsStateWithLifecycle()
    val tokenless by Push.tokenless.collectAsStateWithLifecycle()
    fun turnOn() {
        notifier.want(true)
        if (Push.needsConnection(context)) Built.staying?.want(context, true)
    }
    var failed by remember { mutableStateOf(false) }
    fun openAndroidSettings() {
        failed = !notifier.openSettings()
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        // Kept as wanted either way: the switch shows what Android allows, and the way there.
        if (granted) turnOn() else notifier.want(true)
        // Allowed, and still not shown: switched off for this app in Android's settings,
        // which no question of the app's can change.
        if (granted && !notifier.allowed()) openAndroidSettings()
    }
    Setting(
        t("Notifications"),
        if (on) {
            t("New messages and invitations are announced while Smaltino is not on screen.")
        } else {
            if (Push.built && (woken || !tokenless) || Built.staying == null) {
                t("Off: nothing is announced.")
            } else {
                t("Off: nothing is announced. Turning this on also turns on Stay connected, which it needs.")
            }
        },
        on,
        "notify",
    ) { want ->
        if (!want) {
            notifier.want(false)
        } else if (notifier.allowed()) {
            turnOn()
        } else if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            // Before Android 13 there is nothing to ask: switched off in Android's settings.
            turnOn()
            openAndroidSettings()
        } else {
            val activity = context.findActivity()
            val refusedBefore = prefs(context).getBoolean(ASKED_TO_NOTIFY, false) &&
                activity != null &&
                !ActivityCompat.shouldShowRequestPermissionRationale(activity, Manifest.permission.POST_NOTIFICATIONS)
            if (refusedBefore) {
                // Refused twice: Android asks no more, and only its settings can allow them.
                notifier.want(true)
                openAndroidSettings()
            } else {
                prefs(context).edit().putBoolean(ASKED_TO_NOTIFY, true).apply()
                ask.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
    if (blocked) {
        Note(t("Android does not let Smaltino show notifications. They can be allowed in Android's settings for Smaltino."))
        ListRow(
            t("Open Android's settings"),
            Modifier.outset().testTag("notify-android"),
            leading = Leading.Icon(Drawing.Open),
            onClick = ::openAndroidSettings,
        )
    }
    if (failed) ErrorText(t("Android settings could not be opened."))
}

@Composable
private fun NotificationSounds() {
    val notifier = (LocalContext.current.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val silent = remember(decisions) { notifier.silentRingtone() }
    var failed by remember { mutableStateOf(false) }
    GroupHeader(t("Sounds"))
    ListRow(
        t("Message sound"),
        Modifier.outset().testTag("message-sound"),
        leading = Leading.Icon(Drawing.Open),
        supporting = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            t("Open Android's settings") + "\n" + t("Android also uses this sound for missed calls.")
        } else {
            t("Open Android's settings")
        },
        wrap = true,
        onClick = { failed = !notifier.openSettings(messages = true) },
    )
    if (failed) ErrorText(t("Android settings could not be opened."))
    Column(Modifier.padding(vertical = Space.s), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        Text(t("Call ringtone"), style = MaterialTheme.typography.bodyLarge)
        Segmented(
            silent,
            listOf(false to t("Default"), true to t("Silent")),
            notifier::silenceRingtone,
            Modifier.testTag("call-ringtone"),
            label = t("Call ringtone"),
            tag = { if (it) "call-ringtone-silent" else "call-ringtone-default" },
        )
    }
}

/**
 * How much a notification shows on this device, as Signal and WhatsApp let one choose: who
 * wrote, where and what; who and where only; or nothing but that something came. As on the
 * web, for its browser, and on iOS.
 */
@Composable
private fun NotificationShowsChoice() {
    val notifier = (LocalContext.current.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val shows = remember(decisions) { notifier.shows() }
    val choices = listOf(
        NotificationShows.ALL to t("Everything"),
        NotificationShows.NAMES to t("Name only"),
        NotificationShows.NOTHING to t("Nothing"),
    )
    GroupHeader(t("Show in notifications"))
    Column(Modifier.padding(bottom = Space.s), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        Quiet(
            when (shows) {
                NotificationShows.ALL -> t("Notifications on this device say who wrote, where, and what.")
                NotificationShows.NAMES -> t("Notifications on this device say who wrote and where, but not what.")
                NotificationShows.NOTHING -> t("Notifications on this device say only “New message” or “Incoming call”.")
            },
        )
        // What else follows this choice (ShareShortcuts.kt).
        if (shows != NotificationShows.NOTHING && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && !AppLock.on) {
            Quiet(t("When you share something from another app, your latest conversations are offered there too, by name and picture."), Modifier.testTag("notification-shows-sharing"))
        }
        Segmented(
            shows,
            choices,
            { notifier.show(it) },
            Modifier.testTag("notification-shows"),
            label = t("Show in notifications"),
            tag = { "notification-shows-${it.kept}" },
        )
    }
}

/** Kept once the app has asked Android for notifications: a later refusal without asking is then Android's. */
private const val ASKED_TO_NOTIFY = "asked-to-notify"

private fun prefs(context: Context) = context.getSharedPreferences("smaltino", Context.MODE_PRIVATE)

/** The activity a context stands for, if any. */
private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/**
 * Whether this phone is woken through push, said plainly: that decides whether staying
 * connected is needed. And a test that sends a notification the way the homeserver does,
 * through the gateway and Google's push service, to see it arrive.
 */
@Composable
private fun PushStatus(client: Client) {
    val context = LocalContext.current
    // Woken through a UnifiedPush distributor instead: its own story.
    val distributor = UnifiedPushing.chosen(context)
    if (distributor != null) {
        DistributorStatus(client, distributor)
        return
    }
    val scope = rememberCoroutineScope()
    val woken by Push.registered.collectAsStateWithLifecycle()
    val notifier = (context.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val enabled = remember(decisions) { notifier.enabled() }
    var check by remember(client, enabled) { mutableStateOf<Push.Check?>(null) }
    LaunchedEffect(client, woken, enabled) { check = Push.check(context, client) }
    // Where push fails, what else brings notifications: staying connected, in the build that has it.
    val staying = Built.staying != null
    var test by remember(client) { mutableStateOf<Push.Test?>(null) }
    var testing by remember { mutableStateOf(false) }
    Column(Modifier.testTag("push")) {
        ListRow(
            t("Push"),
            Modifier.outset(),
            supporting = when (check) {
                null -> t("Looking whether push works…")
                Push.Check.OFF -> t("Off: nothing is announced.")
                Push.Check.NOT_BUILT -> if (staying) {
                    t("This version of Smaltino has no push: staying connected is what brings notifications.")
                } else {
                    t("This version of Smaltino has no push: nothing is announced while it is not on screen.")
                }
                Push.Check.NO_TOKEN -> if (staying) {
                    t("No push on this device: Google's push service gave Smaltino no token, as is to be expected without Google Play services. Staying connected brings notifications instead.")
                } else {
                    t("No push on this device: Google's push service gave Smaltino no token. Until it does, nothing is announced while Smaltino is not on screen.")
                }
                Push.Check.NOT_KNOWN -> if (staying) {
                    t("The homeserver does not know this device, so it cannot wake it. Smaltino tells it again at its next start; until then, staying connected brings notifications.")
                } else {
                    t("The homeserver does not know this device, so it cannot wake it. Smaltino tells it again at its next start.")
                }
                Push.Check.UNKNOWN -> t("The homeserver could not be asked whether it knows this device.")
                Push.Check.WORKS -> if (staying) {
                    t("Push works: the homeserver wakes Smaltino through Google's push service when something arrives. Staying connected is not needed.")
                } else {
                    t("Push works: the homeserver wakes Smaltino through Google's push service when something arrives.")
                }
            },
            wrap = true,
        )
        val token = check == Push.Check.WORKS || check == Push.Check.NOT_KNOWN || check == Push.Check.UNKNOWN
        if (token) {
            ListRow(
                if (testing) t("Sending a test notification…") else t("Send a test notification"),
                Modifier.outset().testTag("push-test"),
                leading = Leading.Icon(Drawing.Send),
                enabled = !testing,
                onClick = {
                    testing = true
                    test = null
                    scope.launch {
                        test = Push.test()
                        testing = false
                    }
                },
            )
        }
        test?.let { result ->
            Note(
                when (result) {
                    is Push.Test.Arrived -> {
                        val seconds = String.format(java.util.Locale.ROOT, "%.1f", result.millis / 1000.0)
                        t("It arrived after {seconds} s: push works on this device.", "seconds" to seconds)
                    }
                    Push.Test.Refused -> t("The push gateway refused this device's token: Google's push service no longer knows it. Smaltino has asked for a new one; try again in a moment.")
                    is Push.Test.Unreachable -> t("The push gateway could not be reached: {why}", "why" to result.why)
                    Push.Test.NeverCame -> t("The push gateway took it, and nothing arrived within half a minute: Google's push service did not deliver it to this device.")
                    Push.Test.NoToken -> t("There is no token to send it to.")
                },
            )
        }
    }
}

/**
 * Which way this phone is woken when something arrives: Google's push service, or a
 * UnifiedPush distributor installed on it (ntfy, Sunup, …), for phones without Google's
 * services. Only where a distributor is installed.
 */
@Composable
private fun WokenThrough(onChange: () -> Unit) {
    val context = LocalContext.current
    val distributors = remember { UnifiedPushing.distributors(context) }
    if (distributors.isEmpty()) return
    var chosen by remember { mutableStateOf(UnifiedPushing.chosen(context)) }
    Column(Modifier.selectableGroup().testTag("woken-through")) {
        GroupHeader(t("Woken through"))
        val way: @Composable (String, Boolean, String, () -> Unit) -> Unit = { said, here, tag, pick ->
            ListRow(said, Modifier.outset().testTag(tag), leading = Leading.Radio(here, pick), wrap = true)
        }
        val google = when {
            Push.built -> t("Google's push service")
            Built.staying != null -> t("Nothing: staying connected")
            else -> t("Nothing")
        }
        way(google, chosen == null, "woken-google") {
            if (chosen != null) {
                UnifiedPushing.stop(context)
                chosen = null
                onChange()
            }
        }
        for (distributor in distributors) {
            way(UnifiedPushing.name(context, distributor), chosen == distributor, "woken-$distributor") {
                if (chosen != distributor) {
                    UnifiedPushing.use(context, distributor)
                    chosen = distributor
                    onChange()
                }
            }
        }
    }
}

/** Whether the distributor the user chose wakes this phone: whether the homeserver knows it, while notifications are on. */
@Composable
private fun DistributorStatus(client: Client, distributor: String) {
    val context = LocalContext.current
    val name = remember(distributor) { UnifiedPushing.name(context, distributor) }
    val ready by UnifiedPushing.registered.collectAsStateWithLifecycle()
    // Off, the distributor has let go of Smaltino, and is asked again once they are on.
    val notifier = (context.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    val enabled = remember(decisions) { notifier.enabled() }
    var known by remember(client, ready) { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(client, ready) { known = UnifiedPushing.known(context, client) }
    Column(Modifier.testTag("push")) {
        ListRow(
            t("Push"),
            Modifier.outset(),
            supporting = when {
                !enabled -> t("Off: nothing is announced.")
                !ready -> t("Waiting for {name} to give Smaltino an address to be woken at…", "name" to name)
                known == true && Built.staying == null -> t("Push works: the homeserver wakes Smaltino through {name} when something arrives.", "name" to name)
                known == true -> t("Push works: the homeserver wakes Smaltino through {name} when something arrives. Staying connected is not needed.", "name" to name)
                known == false && Built.staying == null -> t("The homeserver does not know this device, so it cannot wake it. Smaltino tells it again at its next start.")
                known == false -> t("The homeserver does not know this device, so it cannot wake it. Smaltino tells it again at its next start; until then, staying connected brings notifications.")
                else -> t("The homeserver could not be asked whether it knows this device.")
            },
            wrap = true,
        )
    }
}

/**
 * Whether the app goes on running after the user has left it, which is what it takes to
 * announce anything later than some minutes after: StayConnected.kt, in the website build.
 */
@Composable
private fun StayingConnected() {
    val context = LocalContext.current
    val staying = Built.staying ?: return
    // Looked at again when the switch for notifications is turned, which turns this one on.
    val notifier = (context.applicationContext as SmaltinoApplication).notifier
    val decisions by notifier.changes.collectAsStateWithLifecycle()
    var wanted by remember(decisions) { mutableStateOf(staying.wanted(context)) }
    fun want(stay: Boolean) {
        staying.want(context, stay)
        wanted = stay
    }
    val woken by Push.registered.collectAsStateWithLifecycle()
    // Woken through push, the app hears of things without this.
    val pushed = Push.built && woken
    Setting(
        t("Stay connected"),
        when {
            wanted && pushed -> t("On, and not needed on this device: push wakes Smaltino when something arrives. Switched off, the notification that says Smaltino is running goes too.")
            wanted -> t("Smaltino goes on running after you leave it, and Android shows a notification that says so.")
            pushed -> t("Off. Not needed on this device: it is woken through push when something arrives.")
            else -> t("Off: Android stops Smaltino soon after you leave it. Until you open it again, nothing new is announced.")
        },
        wanted,
        "stay",
        ::want,
    )
}

/**
 * The other accounts this app is signed in to, and the way to a further one. All of them
 * hear from their servers; one is on screen at a time.
 */
@Composable
private fun Accounts(client: Client) {
    val account = (LocalContext.current.applicationContext as SmaltinoApplication).account
    val all by account.accounts.collectAsStateWithLifecycle()
    val shown = (account.stage.collectAsStateWithLifecycle().value as? net.oele.smaltino.Stage.SignedIn)?.client?.userId()
    // One list, the rows touching (the card spaces what is in it).
    Column {
        for (other in all.filter { it != shown }) {
            // Its name and picture as its server has them, over its Matrix ID, as on the web.
            val theirs = account.everyone().firstOrNull { it.userId() == other }
            val profile by produceState<Person?>(null, other, theirs) {
                value = try {
                    theirs?.profile()
                } catch (_: ClientException) {
                    null
                }
            }
            val name = profile?.displayName
            ListRow(
                name ?: other,
                Modifier.outset(),
                supporting = other.takeIf { name != null },
                // (Its picture fetched by its own account; its initial until that is there.)
                leading = Leading.Picture(theirs ?: client, other, profile?.avatarUrl, name ?: localpart(other)),
                trailing = Trailing.Control {
                    TextButton(
                        onClick = { account.show(other) },
                        modifier = Modifier.testTag("switch-account").semantics { contentDescription = t("Switch to {name}", "name" to (name ?: other)) },
                    ) { Text(t("Switch")) }
                },
                // Two lines from the start: the name comes a moment later, and moves nothing.
                density = RowDensity.TwoLine,
            )
        }
    }
    Note(t("You can be signed in to several accounts here. All of them notify you; one is shown at a time."))
    ListRow(t("Add account"), Modifier.outset().testTag("add-account"), leading = Leading.Icon(Drawing.Invite), onClick = account::add)
}

/** The language the app speaks: the phone's, or one chosen here. A choice starts the app again. */
@Composable
private fun LanguageChoice() {
    val context = LocalContext.current
    val chosen = remember { Language.chosen(context) }
    ChipSet(Modifier.testTag("language"), radio = true) {
        for ((code, name) in listOf<Pair<String?, String>>(null to t("As the device has it")) + Language.ALL) {
            Chip(name, onClick = { if (chosen != code) Language.choose(context, code) }, chosen = chosen == code, radio = true)
        }
    }
}

/** Whether pictures are made smaller before they are sent. */
@Composable
private fun SmallerSetting() {
    val context = LocalContext.current
    Setting(
        t("Send pictures smaller"),
        if (Sending.smaller) {
            t("Photos are sent at most 2048 pixels wide or high: sooner there, and with less data. What the camera wrote into them, such as where they were taken, is left out.") +
                " " + t("Videos larger than 720p go as 720p.")
        } else {
            t("Off: pictures are sent at their full size. What the camera wrote into them, such as where they were taken, is still left out.")
        },
        Sending.smaller,
        "send-smaller",
    ) { Sending.choose(context, it) }
}

/** How unread conversations are marked on this device. */
@Composable
private fun UnreadCountsSetting() {
    val context = LocalContext.current
    Setting(
        t("Show unread counts"),
        t("Turn off to show dots in the conversation list."),
        Appearance.showUnreadCounts,
        "unread-counts",
    ) { Appearance.chooseUnreadCounts(context, it) }
}

/** Whether messages may play their effects (confetti and the like) over the conversation. */
@Composable
private fun EffectsSetting() {
    val context = LocalContext.current
    Setting(
        t("Effects"),
        t("A message with 🎉, 🎆, ❄️, 💝, 🎈 or 🫧 plays confetti, fireworks, snow, hearts, balloons or bubbles over the conversation as it arrives. Also with /confetti, /fireworks, /snow, /hearts, /balloons and /bubbles. Never where the device asks for less motion."),
        Effects.on,
        "effects",
    ) { Effects.choose(context, it) }
}

/** smaltino's accents by their names in the user's language (Colors.kt has them by id). */
@Composable
private fun accentName(id: String): String = when (id) {
    "orange" -> t("Orange")
    "rose" -> t("Rose")
    "purple" -> t("Purple")
    "blue" -> t("Blue")
    "teal" -> t("Teal")
    "green" -> t("Green")
    else -> t("Gold")
}

/** A theme's ground with its accent on it, small, as the settings show each theme and accent; round, and larger, as an accent to choose. */
@Composable
private fun Swatch(sample: Sample, round: Boolean = false, modifier: Modifier = Modifier) {
    val shape = if (round) RoundedCornerShape(Radius.full) else RoundedCornerShape(Radius.s)
    Box(
        modifier
            .size(width = 40.dp, height = if (round) 40.dp else 24.dp)
            .clip(shape)
            .background(sample.ground)
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(if (round) 20.dp else 12.dp).clip(RoundedCornerShape(Radius.full)).background(sample.accent))
    }
}

/**
 * How the app looks: the theme (smaltino's own, or one of the known colour schemes), kept with
 * the account; smaltino's accent, with it; and light or dark, or as the device is set, kept on
 * the device (one of four as Material's segmented buttons; black is smaltino's only). A scheme
 * that comes in dark only offers no light or dark, rather than a choice that would change
 * nothing: its row says so, and so does the place of the choice. The same as in the web
 * client and on iOS.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AppearanceChoice(client: Client) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var problem by remember { mutableStateOf<String?>(null) }
    val named = Themes.offered.firstOrNull { it.id == Appearance.theme && it.id != "smaltino" }
    val dark = isDark()
    val systemDark = isSystemInDarkTheme()
    /** Whether the app would be dark in `theme`, as light or dark is chosen here now. */
    fun wouldBeDark(theme: OfferedTheme) = !theme.light || when (Appearance.chosen) {
        Brightness.SYSTEM -> systemDark
        Brightness.LIGHT -> false
        Brightness.DARK, Brightness.BLACK -> true
    }
    fun choose(theme: String, accent: String) {
        val before = Appearance.theme to Appearance.accent
        problem = null
        Appearance.show(context, theme, accent)
        scope.launch {
            try {
                client.setThemeChoice(ThemeChoice(theme, accent))
            } catch (e: ClientException) {
                Appearance.show(context, before.first, before.second)
                problem = errorWords(e)
            }
        }
    }
    GroupHeader(t("Theme"))
    Column(Modifier.selectableGroup().testTag("themes")) {
        for (offered in Themes.offered) {
            val accent = Themes.accents.firstOrNull { it.id == Appearance.accent }.takeIf { offered.id == "smaltino" }
            val darkHere = wouldBeDark(offered)
            val sample = when {
                accent != null -> if (darkHere) accent.sampleDark else accent.sampleLight
                darkHere -> offered.sampleDark
                else -> offered.sampleLight ?: offered.sampleDark
            }
            ListRow(
                offered.name,
                Modifier.outset().testTag("theme-${offered.id}"),
                supporting = when {
                    offered.id == "smaltino" -> t("Light, dark and black")
                    offered.light -> t("Light and dark")
                    else -> t("Dark only")
                },
                leading = Leading.Radio((named?.id ?: "smaltino") == offered.id) { choose(offered.id, Appearance.accent) },
                trailing = Trailing.Control { Swatch(sample) },
                wrap = true,
            )
        }
    }
    Note(t("Every device of your account shows the theme chosen here; light or dark is chosen on each device."))
    problem?.let { ErrorText(it) }
    if (named == null) {
        GroupHeader(t("Accent colour"))
        FlowRow(
            Modifier.padding(bottom = Space.s).selectableGroup().testTag("accents"),
            horizontalArrangement = Arrangement.spacedBy(Space.m),
            verticalArrangement = Arrangement.spacedBy(Space.m),
        ) {
            for (accent in Themes.accents) {
                val chosen = Appearance.accent == accent.id
                val name = accentName(accent.id)
                Box(
                    Modifier
                        .size(48.dp)
                        .clip(RoundedCornerShape(Radius.full))
                        .then(if (chosen) Modifier.border(2.dp, MaterialTheme.colorScheme.onSurface, RoundedCornerShape(Radius.full)) else Modifier)
                        .selectable(chosen, role = Role.RadioButton) { if (!chosen) choose("smaltino", accent.id) }
                        .semantics { contentDescription = name }
                        .testTag("accent-${accent.id}"),
                    contentAlignment = Alignment.Center,
                ) {
                    Swatch(if (dark) accent.sampleDark else accent.sampleLight, round = true)
                }
            }
        }
    }
    GroupHeader(t("Appearance"))
    if (named != null && !named.light) {
        Note(t("{name} comes in dark only.", "name" to named.name))
    } else {
        val choices = listOf(Brightness.SYSTEM to t("System"), Brightness.LIGHT to t("Light"), Brightness.DARK to t("Dark")) +
            if (named == null) listOf(Brightness.BLACK to t("Black")) else emptyList()
        // (Black is dark in a known scheme.)
        val shown = if (named != null && Appearance.chosen == Brightness.BLACK) Brightness.DARK else Appearance.chosen
        // (Spaced from what follows as a row would be.)
        Column(Modifier.padding(bottom = Space.s)) {
            Segmented(shown, choices, { Appearance.choose(context, it) }, Modifier.testTag("appearance"), tag = { "appearance-${it.id}" })
        }
    }
}

/** How large the text is, everywhere: as it comes, or larger. As on the web. */
@Composable
private fun TextSizeChoice() {
    val context = LocalContext.current
    val names = mapOf("normal" to t("Normal"), "larger" to t("Larger"), "largest" to t("Largest"))
    GroupHeader(t("Text size"))
    Column(Modifier.padding(bottom = Space.s)) {
        Segmented(
            TextSize.chosen,
            TextSize.choices.map { (size, _) -> size to names[size].orEmpty() },
            { TextSize.choose(context, it) },
            Modifier.testTag("text-size"),
            tag = { "text-size-$it" },
        )
    }
}

/** One of the two typefaces that can be chosen, from a select: each name shown in itself, its own sample. */
@Composable
private fun FontChoice(title: String, tag: String, chosen: Typeface, onChoose: (Context, Typeface) -> Unit) {
    val context = LocalContext.current
    Select(
        title,
        chosen,
        Typeface.entries.map { SelectOption(it, it.title, tag = "$tag-${it.id}", family = it.family) },
        { onChoose(context, it) },
        Modifier.fillMaxWidth().testTag(tag),
    )
}

/**
 * Whether links from encrypted rooms get previews too. The homeserver fetches the page of
 * a preview and so learns the link, which in an encrypted room it otherwise would not.
 */
@Composable
private fun LinkPreviews() {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(Previews.sealedToo(context)) }
    fun allow(now: Boolean) {
        Previews.allowSealed(context, now)
        allowed = now
    }
    Setting(
        t("Link previews in encrypted rooms"),
        if (allowed) {
            t("On: your homeserver fetches the page of every link, also from encrypted rooms, and so learns those links.")
        } else {
            t("Off: your homeserver is not asked about links in encrypted rooms, and does not learn them; a preview their sender sent along still shows. Other rooms always have previews.")
        },
        allowed,
        "previews",
        ::allow,
    )
}

/**
 * Links to rooms, messages and people open in the app: `matrix:` ones and the project's own
 * (OutsideLinks.kt). matrix.to's only where the user lets it: from Android 12 on, the browser
 * keeps an address of a site that did not name the app, until the user adds it in Android's
 * "Open by default" for the app; this says whether they did, and leads there. (Android 11 and
 * before ask which app opens such a link: nothing to set, nothing said.) As the web's "Matrix
 * links", which asks the browser for `matrix:` ones.
 */
@RequiresApi(Build.VERSION_CODES.S)
@Composable
private fun MatrixLinks() {
    val context = LocalContext.current
    // Looked at again whenever smaltino comes back in front, from Android's settings say.
    var looked by remember { mutableStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { looked++ }
    val allowed = remember(looked) {
        val state = try {
            context.getSystemService(DomainVerificationManager::class.java)?.getDomainVerificationUserState(context.packageName)
        } catch (_: android.content.pm.PackageManager.NameNotFoundException) {
            null
        }
        state?.isLinkHandlingAllowed == true &&
            state.hostToStateMap["matrix.to"].let { it == DomainVerificationUserState.DOMAIN_STATE_SELECTED || it == DomainVerificationUserState.DOMAIN_STATE_VERIFIED }
    }
    ListRow(
        t("Matrix links"),
        Modifier.outset().testTag(if (allowed) "matrix-links-allowed" else "matrix-links"),
        supporting = if (allowed) {
            t("Links to rooms, messages and people open in Smaltino, those from matrix.to too.")
        } else {
            t("Links to rooms, messages and people open in Smaltino. Those from matrix.to open in the browser until you allow them: in Android's settings for Smaltino, under “Open by default”, turn on “Open supported links” and add matrix.to.")
        },
        wrap = true,
    )
    if (!allowed) {
        ListRow(
            t("Open Android's settings"),
            Modifier.outset().testTag("matrix-links-android"),
            leading = Leading.Icon(Drawing.Open),
            onClick = {
                val intent = Intent(Settings.ACTION_APP_OPEN_BY_DEFAULT_SETTINGS, Uri.parse("package:${context.packageName}"))
                try {
                    context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (_: android.content.ActivityNotFoundException) {
                    // A device without that page: the app's own page of settings, where it is a row.
                    context.startActivity(
                        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    )
                }
            },
        )
    }
}

/**
 * What the user tells others, on every smaltino device of the account: how far they have
 * read (else only to their own devices), and whether they are online.
 */
@Composable
private fun PrivacySettings(client: Client) {
    var privacy by remember(client) { mutableStateOf<Privacy?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(client) { privacy = client.privacy() }
    val now = privacy ?: return
    fun change(to: Privacy) {
        privacy = to
        problem = null
        scope.launch {
            try {
                client.setPrivacy(to)
            } catch (e: ClientException) {
                privacy = now
                problem = errorWords(e)
            }
        }
    }
    Setting(
        t("Read receipts"),
        if (now.readReceipts) {
            t("On: others in a room see how far you have read.")
        } else {
            t("Off: others do not see how far you have read. You still see how far they have, and your other devices still know.")
        },
        now.readReceipts,
        "read-receipts",
    ) { change(now.copy(readReceipts = it)) }
    Setting(
        t("Online status"),
        if (now.presence) {
            t("On: people you share a room with see when you are online, and when you were last active.")
        } else {
            t("Off: you appear offline to others.")
        },
        now.presence,
        "online-status",
    ) { change(now.copy(presence = it)) }
    Setting(
        t("Send typing notifications"),
        if (now.typingNotices) {
            t("On: others in a room see when you are typing.")
        } else {
            t("Off: others do not see when you are typing. You still see when they are.")
        },
        now.typingNotices,
        "typing-notices",
    ) { change(now.copy(typingNotices = it)) }
    problem?.let { ErrorText(it) }
}

/**
 * Whether places sent in encrypted rooms are drawn on a map. OpenStreetMap, which draws
 * the map, then learns roughly where they are, which in an encrypted room only its people
 * otherwise would.
 */
@Composable
private fun MapsInEncrypted() {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(Maps.sealedToo(context)) }
    fun allow(now: Boolean) {
        Maps.allowSealed(context, now)
        allowed = now
    }
    Setting(
        t("Maps in encrypted rooms"),
        if (allowed) {
            t("On: a place sent in an encrypted room is shown on a map. OpenStreetMap, which draws the map, then learns roughly where it is.")
        } else {
            t("Off: a place sent in an encrypted room is shown in words, with a way to open it on a map. Other rooms always show the map.")
        },
        allowed,
        "maps",
        ::allow,
    )
}

/**
 * Hiding pictures from strangers, kept with the account (as Element X lets one): when
 * pictures and videos in conversations show by themselves, and whether invitations show
 * pictures. As on the web.
 */
@Composable
private fun PictureChoices(client: Client, sought: Boolean = false) {
    val rules = LocalPictureRules.current
    val scope = rememberCoroutineScope()
    // Opened at it (`sought`): its choice brought into sight. Again for a second, as what
    // stands above it comes from the server and moves it down.
    val inSight = remember { BringIntoViewRequester() }
    LaunchedEffect(sought) {
        if (!sought) return@LaunchedEffect
        repeat(4) {
            withFrameNanos {}
            inSight.bringIntoView()
            delay(250)
        }
    }
    var problem by remember { mutableStateOf<String?>(null) }
    fun act(what: suspend () -> Unit) {
        problem = null
        scope.launch {
            try {
                what()
            } catch (e: ClientException) {
                problem = errorWords(e)
            }
        }
    }
    GroupHeader(t("Show pictures and videos"))
    Column(Modifier.bringIntoViewRequester(inSight).padding(bottom = Space.s), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        Quiet(
            when (rules.media) {
                ShowMedia.ALWAYS -> t("Others' pictures and videos show by themselves.")
                ShowMedia.PRIVATE_ROOMS -> t("Others' pictures and videos show by themselves in rooms not anyone may join; elsewhere each shows when you ask.")
                ShowMedia.NEVER -> t("Others' pictures and videos show when you ask, each by itself.")
            },
        )
        // (While nothing is kept, the one shown chosen is the default: touched again, it is
        // kept, and the offer of the choice goes: MediaOffer.kt.)
        MediaChoices(rules.media, again = !rules.mediaChosen) { act { client.setMediaShown(it) } }
    }
    Setting(
        t("Pictures in invitations"),
        if (rules.invitePictures) {
            t("On: an invitation shows the picture of the room and of who invited you.")
        } else {
            t("Off: an invitation shows initials, not pictures, which someone you do not know could choose.")
        },
        rules.invitePictures,
        "invite-pictures",
    ) { on -> act { client.setInvitePictures(on) } }
    problem?.let { ErrorText(it) }
}

/** Whose pictures show by themselves; "In private rooms" on two lines where one is too narrow for it. */
@Composable
internal fun MediaChoices(value: ShowMedia, again: Boolean = false, onChoose: (ShowMedia) -> Unit) {
    val choices = listOf(ShowMedia.ALWAYS to t("Always"), ShowMedia.PRIVATE_ROOMS to t("In private rooms"), ShowMedia.NEVER to t("Never"))
    Segmented(
        value,
        choices,
        onChoose,
        Modifier.testTag("show-media"),
        tag = { "show-media-${it.name.lowercase()}" },
        again = again,
        wrapLabels = true,
    )
}

/**
 * Whether the server's room directory shows rooms marked as for adults (NSFW, 18+ and the
 * like in their name, topic or address: the core's directory.rs): off unless chosen, kept
 * with the account. As on the web.
 */
@Composable
private fun AdultRoomsSetting(client: Client) {
    var shown by remember(client) { mutableStateOf<Boolean?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(client) { shown = client.adultRoomsShown() }
    val now = shown ?: return
    Setting(
        t("Show rooms marked as adult in the directory"),
        if (now) {
            t("On: the server's room directory also shows rooms marked as for adults.")
        } else {
            t("Off: rooms with NSFW, 18+ or the like in their name, topic or address are left out of the server's room directory.")
        },
        now,
        "adult-rooms",
    ) { on ->
        shown = on
        problem = null
        scope.launch {
            try {
                client.setAdultRoomsShown(on)
            } catch (e: ClientException) {
                shown = now
                problem = errorWords(e)
            }
        }
    }
    problem?.let { ErrorText(it) }
}

/** Whether nothing can confirm this device: no recovery key, and no other device that could. */
internal fun nothingConfirms(security: Security): Boolean =
    security.recovery == RecoveryStatus.DISABLED && security.otherDevice == false

/**
 * Verifying this device with the account's recovery key, or asking another device. In the step
 * after signing in (`onTry`, told as the key is tried: DeviceCheck.kt), without the way of
 * starting over: that is not a way to sign in, and the account's own screen has it. With
 * [startOver] that is asked about at once, for who comes from an identity that is not theirs
 * (Replaced.kt), and [onAsked] told when that is over. An account without a recovery key is not
 * asked for one, and one without another device that could confirm this one is not sent to it.
 */
@Composable
internal fun Recover(
    client: Client,
    security: Security?,
    attempt: Attempt,
    startOver: Boolean = false,
    onAsked: () -> Unit = {},
    onTry: (() -> Unit)? = null,
) {
    val noKey = security?.recovery == RecoveryStatus.DISABLED
    val nothing = security != null && nothingConfirms(security)
    var key by rememberSaveable { mutableStateOf("") }
    var resetting by rememberSaveable { mutableStateOf(startOver) }
    Text(
        if (onTry != null) {
            t("Confirm it is you to read your message history on this device.")
        } else {
            t("This device is not verified yet. Until it is, it cannot read your earlier messages, and other people see a warning next to what you send from it.")
        },
    )
    if (!noKey) {
        TextInput(
            key,
            { key = it },
            Modifier.fillMaxWidth().testTag("recovery-key-entry"),
            label = t("Recovery key"),
            placeholder = "EsTc 5oNy …",
            supporting = t("You got it when you set up recovery, here or in another Matrix app such as Element. It may be called a security key there."),
            // Hidden as a password is, until its eye shows it, over three lines as it was written down.
            kind = FieldKind.Lines(3, monospaced = true, hidden = true),
            reveal = t("Show recovery key") to t("Hide recovery key"),
            // As a password is typed: no capitals, no corrections, nothing learnt.
            keyboard = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Password,
            ),
        )
    }
    // On success the security state changes and this screen shows the verified view.
    if (!noKey) {
        Button(
            enabled = !attempt.busy && key.isNotBlank(),
            onClick = {
                onTry?.invoke()
                attempt { client.recover(key) }
            },
        ) {
            Text(if (attempt.busy) t("Checking…") else t("Verify this device"))
        }
    }
    when {
        nothing -> Text(t("This account has no recovery key, and no other device that can confirm this one."), Modifier.testTag("nothing-confirms"))
        noKey -> Text(t("This account has no recovery key. Confirm this device with another one you are signed in on."), Modifier.testTag("no-recovery-key"))
        else -> Quiet(t("No recovery key at hand, but signed in somewhere else?"))
    }
    if (!nothing) {
        ListRow(
            t("Verify with another device"),
            Modifier.outset().testTag("verify-with-device"),
            leading = Leading.Icon(Drawing.Device),
            onClick = { attempt { client.requestVerification() } },
        )
    }
    if (onTry != null) return
    if (!nothing) Quiet(if (noKey) t("No other device left?") else t("Neither of those?"))
    ListRow(
        t("Start over with a new identity"),
        Modifier.outset().testTag("reset-identity"),
        leading = Leading.Icon(Drawing.Again),
        danger = true,
        onClick = { resetting = true },
    )
    if (resetting) {
        ResetIdentity(client, notTheirs = startOver) {
            resetting = false
            onAsked()
        }
    }
}

/**
 * Starting over with a new identity, for when no recovery key and no other device is left:
 * what it means, asked once more, and then what the server wants to allow it (the password,
 * or an approval at its own page), as on the web. Once done, this device is verified, and
 * the account has no recovery key until a new one is made. Or, [notTheirs], for when somebody
 * else replaced the account's identity: what it means is then something else.
 */
@Composable
private fun ResetIdentity(client: Client, notTheirs: Boolean, onDone: () -> Unit) {
    // What the reset waits for once begun; nothing while it is still being asked about.
    var step by remember { mutableStateOf<IdentityReset?>(null) }
    var password by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val opener = LocalUriHandler.current
    // Given up, at any step: what waits is let go of, and sync goes on.
    fun cancel() {
        if (step != null) scope.launch { client.cancelIdentityReset() }
        onDone()
    }
    fun run(action: suspend () -> Unit) {
        busy = true
        problem = null
        scope.launch {
            try {
                action()
            } catch (e: ClientException) {
                problem = errorWords(e)
            } finally {
                busy = false
            }
        }
    }
    val asked = step
    if (asked == null) {
        AlertDialog(
            onDismissRequest = ::cancel,
            title = { Text(t("Start over with a new identity?")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Space.l)) {
                    Text(
                        if (notTheirs) {
                            t("Do this once nobody else is signed in to your account. Your other devices then have to be verified again, and people who verified you are told that your identity changed and asked to verify you again.")
                        } else {
                            t("Only when your recovery key is lost and no other device of yours is signed in. Encrypted messages from before stay unreadable here, and people who verified you are told that your identity changed and asked to verify you again.")
                        },
                    )
                    problem?.let { ErrorText(it) }
                }
            },
            confirmButton = {
                DangerTextButton(
                    enabled = !busy,
                    onClick = {
                        run {
                            val now = client.resetIdentity()
                            if (now is IdentityReset.Done) onDone() else step = now
                        }
                    },
                    modifier = Modifier.testTag("reset-start"),
                ) { Text(t("Start over")) }
            },
            dismissButton = { TextButton(onClick = ::cancel) { Text(t("Cancel")) } },
        )
        return
    }
    val withPassword = asked is IdentityReset.Password
    AlertDialog(
        onDismissRequest = ::cancel,
        title = { Text(t("Start over with a new identity")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.l)) {
                if (asked is IdentityReset.Approval) {
                    Text(t("Your server asks you to allow this on its own page. Open it, allow the reset there, and come back."))
                    OutlinedButton(onClick = { runCatching { opener.openUri(asked.url) } }) { Text(t("Open the server's page")) }
                } else {
                    Text(t("Your server asks for your password to allow this."))
                    TextInput(password, { password = it }, Modifier.fillMaxWidth().testTag("reset-password").focusedAtOnce(), label = t("Password"), kind = FieldKind.Password)
                }
                problem?.let { ErrorText(it) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && (!withPassword || password.isNotEmpty()),
                onClick = {
                    run {
                        client.confirmIdentityReset(if (withPassword) password else null)
                        onDone()
                    }
                },
                modifier = Modifier.testTag("reset-confirm"),
            ) {
                Text(
                    when {
                        busy && withPassword -> t("Checking…")
                        busy -> t("Waiting for your approval…")
                        withPassword -> t("Continue")
                        else -> t("I have allowed it")
                    },
                )
            }
        },
        dismissButton = { TextButton(onClick = ::cancel) { Text(t("Cancel")) } },
    )
}

/** A recovery key that was just made: shown once, to be kept somewhere safe. */
@Composable
private fun NewKey(key: String, onSaved: () -> Unit) {
    val clipboard = LocalClipboardManager.current
    var copied by remember { mutableStateOf(false) }
    Text(
        t("This is your recovery key. Keep it somewhere safe, such as a password manager: it is shown only this once, and anyone who has it can read your messages."),
    )
    Secret(key, "recovery-key")
    TextButton(
        onClick = {
            clipboard.setText(AnnotatedString(key))
            copied = true
        },
    ) {
        Text(if (copied) t("Copied") else t("Copy"))
    }
    Button(onClick = onSaved) { Text(t("I have saved it")) }
}

/**
 * What is asked before signing out, its title and its words: where nothing can be lost, only
 * whether to, with the account's name; where messages can be, what it would cost, as Element and
 * Element X ask (and the web and iOS, in the same words). On the account's only device without
 * recovery, that the encrypted messages are lost for good; with another device left, that they
 * stay readable there only; with recovery, whether the user has the key.
 */
internal fun signOutWords(client: Client, risk: SignOutRisk): Pair<String, String> = when (risk) {
    SignOutRisk.LAST_DEVICE -> t("Sign out without recovery?") to
        t("This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again.")
    SignOutRisk.OTHER_DEVICES -> t("Sign out?") to
        t("There is no recovery key, so your encrypted messages stay readable on your other devices only.")
    SignOutRisk.KEY_NEEDED -> t("Do you have your recovery key?") to
        t("You need it to read your encrypted messages when you sign in again.")
    SignOutRisk.NOTHING_ENCRYPTED -> t("Sign out?") to
        t("You are signing out of {account} on this device.", "account" to client.userId())
}

/**
 * Asked before signing out, always (chosen on 26 December 2026) and once: [signOutWords]. Whether
 * the user has their recovery key can be checked here without leaving.
 */
@Composable
internal fun SignOutQuestion(
    client: Client,
    risk: SignOutRisk,
    onSignOut: () -> Unit,
    onSetUpRecovery: (() -> Unit)?,
    onCancel: () -> Unit,
) {
    // The key: typed in once asked for, and what the last check of it said.
    var checking by remember { mutableStateOf(false) }
    var key by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var right by remember { mutableStateOf<Boolean?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val field = remember { FocusRequester() }
    LaunchedEffect(checking) { if (checking) field.requestFocus() }
    fun check() {
        if (key.isBlank() || busy) return
        busy = true
        problem = null
        right = null
        scope.launch {
            try {
                right = client.checkRecoveryKey(key)
            } catch (e: ClientException) {
                problem = errorWords(e)
            } finally {
                busy = false
            }
        }
    }
    val (title, text) = signOutWords(client, risk)
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag("sign-out-question"),
        title = { Text(title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.m)) {
                Text(text)
                if (checking) {
                    TextInput(
                        value = key,
                        onValueChange = {
                            key = it
                            right = null
                        },
                        label = t("Recovery key"),
                        placeholder = "EsTc 5oNy …",
                        kind = FieldKind.Lines(3, monospaced = true, hidden = true),
                        reveal = t("Show recovery key") to t("Hide recovery key"),
                        readOnly = right == true,
                        // As a password is typed: no capitals, no corrections, nothing learnt.
                        keyboard = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None,
                            autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Password,
                            imeAction = ImeAction.Done,
                        ),
                        keyboardActions = KeyboardActions(onDone = { check() }),
                        modifier = Modifier.fillMaxWidth().focusRequester(field).testTag("sign-out-key"),
                    )
                }
                when (right) {
                    true -> Text(
                        t("That is your recovery key."),
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("sign-out-key-right"),
                    )
                    false -> Text(
                        t("That is not your recovery key."),
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Assertive }.testTag("sign-out-key-wrong"),
                    )
                    null -> {}
                }
                problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        // The way out first, signing out last; red where it loses the messages.
        confirmButton = {
            if (risk == SignOutRisk.LAST_DEVICE) {
                DangerTextButton(
                    onClick = onSignOut,
                    modifier = Modifier.testTag("sign-out-anyway"),
                ) { Text(t("Sign out anyway")) }
            } else {
                TextButton(onClick = onSignOut, modifier = Modifier.testTag("sign-out-confirm")) { Text(t("Sign out")) }
            }
        },
        dismissButton = {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                if (risk == SignOutRisk.LAST_DEVICE && onSetUpRecovery != null) {
                    TextButton(onClick = onSetUpRecovery, modifier = Modifier.testTag("sign-out-set-up")) {
                        Text(t("Set up recovery"))
                    }
                } else {
                    TextButton(onClick = onCancel, modifier = Modifier.testTag("sign-out-cancel")) { Text(t("Cancel")) }
                }
                // Asks for the key first, then checks what was typed (as Done on the keyboard does).
                if (risk == SignOutRisk.KEY_NEEDED && right != true) {
                    TextButton(
                        enabled = !busy && (!checking || key.isNotBlank()),
                        onClick = { if (checking) check() else checking = true },
                        modifier = Modifier.testTag("sign-out-check"),
                    ) { Text(if (busy) t("Checking…") else t("Check my key")) }
                }
            }
        },
    )
}

/** Something to read off exactly: in letters of one width, on a ground of its own. */
@Composable
private fun Secret(text: String, tag: String) {
    SelectionContainer {
        Text(
            text,
            fontFamily = FontFamily.Monospace,
            fontSize = 16.sp,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Radius.s))
                .background(MaterialTheme.colorScheme.surfaceVariant)
                .padding(Space.m)
                .testTag(tag),
        )
    }
}

/**
 * The steps of verifying another device of the same account, or `party`: by a code that one
 * shows and the other scans, or by comparing emoji. `stages` is where `verification` comes
 * from, for what must go on while the camera is over the app.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Comparison(
    client: Client,
    stages: StateFlow<Verification>,
    verification: Verification,
    verified: Boolean,
    party: Party?,
    attempt: Attempt,
) {
    @Composable
    fun Cancel() {
        TextButton(onClick = { attempt { client.endVerification() } }) { Text(t("Cancel")) }
    }
    when (verification) {
        is Verification.Requested -> {
            val device = verification.deviceName ?: "unnamed"
            Text(
                when {
                    party != null ->
                        t("{name} asks to verify with you, from their device {device}. Accept if you expect this from them.", "name" to party.name, "device" to (verification.deviceName ?: verification.deviceId))
                    verified ->
                        t("A device signed in to your account asks to be verified: {device} ({id}). Accept only if that is you, signing in somewhere just now.", "device" to device, "id" to verification.deviceId)
                    else ->
                        t("A verified device of your account offers to verify this one: {device} ({id}). Accept if you asked for that there just now.", "device" to device, "id" to verification.deviceId)
                },
            )
            Answers {
                TextButton(onClick = { attempt { client.endVerification() } }) {
                    Text(if (party != null) t("Not now") else t("That is not me"))
                }
                Button(onClick = { attempt { client.acceptVerification() } }) { Text(t("Accept")) }
            }
        }
        is Verification.Waiting -> {
            when {
                party != null ->
                    Text(
                        t("Waiting for {name} to accept. The request shows in their Matrix app, in the conversation with you.", "name" to party.name),
                    )
                verified -> Text(t("Accept the request on the device you are verifying. It shows there within moments."))
                else -> {
                    Text(
                        t("Open Smaltino, Element or another Matrix app on a device where you are signed in and verified, and accept the request that appears there."),
                    )
                    Quiet(t("Nothing appearing there?"))
                    TextButton(onClick = { attempt { client.requestVerification() } }) { Text(t("Ask again")) }
                }
            }
            Cancel()
        }
        is Verification.Choosing -> Choice(client, stages, verification, party, attempt)
        is Verification.WeScanned -> {
            Text(t("It worked."), style = MaterialTheme.typography.titleLarge)
            Text(
                if (party != null) {
                    t("{name} can now confirm that on their device.", "name" to party.name)
                } else {
                    t("Now confirm that on your other device.")
                },
            )
            Cancel()
        }
        is Verification.TheyScanned -> {
            Text(
                if (party != null) {
                    t("The code was scanned. Does {name}'s device say that it worked?", "name" to party.name)
                } else {
                    t("The code was scanned. Does your other device say that it worked?")
                },
                Modifier.testTag("code-scanned").semantics { liveRegion = LiveRegionMode.Polite },
            )
            Answers {
                TextButton(onClick = { attempt { client.denyCodeScanned() } }) { Text(t("No")) }
                Button(onClick = { attempt { client.confirmCodeScanned() } }) { Text(t("Yes")) }
            }
        }
        is Verification.Finishing -> {
            Text(if (party != null) t("Waiting for {name}'s device…", "name" to party.name) else t("Waiting for your other device…"))
            Cancel()
        }
        is Verification.Starting -> {
            // (The other side may have to begin: Element X asks for that once more after accepting.)
            Text(
                if (party != null) {
                    t("Waiting for {name}. Their app may ask them to start comparing first.", "name" to party.name)
                } else {
                    t("Waiting for your other device. It may ask you to start comparing first.")
                },
            )
            Cancel()
        }
        is Verification.Comparing -> {
            Text(
                if (party != null) {
                    t("Do you and {name} see these, in the same order? Compare over a call, or in person.", "name" to party.name)
                } else {
                    t("Do both devices show these, in the same order?")
                },
            )
            if (verification.emoji.isNotEmpty()) {
                // Seven: four and three under them, in the middle, each a quarter of the line; fewer
                // to a line where the name of one is wider than that, on a narrow screen or in
                // large text. (The quarter in whole pixels, or a fourth would not fit.)
                BoxWithConstraints(Modifier.fillMaxWidth()) {
                    val quarter = with(LocalDensity.current) { (constraints.maxWidth / 4).toDp() }
                    FlowRow(
                        Modifier.fillMaxWidth().testTag("emoji"),
                        horizontalArrangement = Arrangement.Center,
                        verticalArrangement = Arrangement.spacedBy(Space.m),
                        maxItemsInEachRow = 4,
                    ) {
                        for (emoji in verification.emoji) {
                            Column(Modifier.widthIn(min = quarter), horizontalAlignment = Alignment.CenterHorizontally) {
                                Text(emoji.symbol, fontSize = 42.sp)
                                Text(emoji.description, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                }
            } else {
                Secret(verification.numbers.joinToString(" · "), "numbers")
            }
            Answers {
                TextButton(onClick = { attempt { client.rejectVerification() } }) { Text(t("They do not match")) }
                Button(onClick = { attempt { client.confirmVerification() } }) { Text(t("They match")) }
            }
        }
        is Verification.Confirmed -> {
            Text(
                if (party != null) {
                    t("Waiting for {name} to confirm on their side…", "name" to party.name)
                } else {
                    t("Waiting for you to confirm on the other device…")
                },
            )
            Cancel()
        }
        is Verification.Done -> {
            Text(
                if (party != null) {
                    t("Done: you and {name} have verified each other.", "name" to party.name)
                } else {
                    t("Done: the two devices have verified each other.")
                },
            )
            Button(onClick = { attempt { client.endVerification() } }) { Text(t("Continue")) }
        }
        is Verification.Cancelled -> {
            val calledOff = when {
                verification.byUs -> t("The verification was called off here.")
                party != null -> t("The verification was called off by {name}.", "name" to party.name)
                else -> t("The verification was called off on the other device.")
            }
            Text(if (verification.reason.isEmpty()) calledOff else "$calledOff ${verification.reason}.")
            Button(onClick = { attempt { client.endVerification() } }) { Text(t("Close")) }
        }
        is Verification.Idle -> Unit
    }
}

/**
 * The choice between a code and the emoji: the code to show, where the other device can scan
 * one; the camera, where it shows one; and the emoji a step away.
 */
@Composable
private fun Choice(client: Client, stages: StateFlow<Verification>, choice: Verification.Choosing, party: Party?, attempt: Attempt) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val read = remember { MutableSharedFlow<ByteArray>(extraBufferCapacity = 1) }
    val scanner = rememberScanner { read.tryEmit(it) }
    LaunchedEffect(read) {
        read.collect { code ->
            attempt {
                // (Any other QR code, on a poster say, is none of this: the camera goes on.)
                if (!client.scanVerificationCode(code)) {
                    scanner.scan(t("That is not a code to verify with. Scan the one the other device shows"))
                }
            }
        }
    }
    val code = choice.code
    Text(codeWords(code != null, choice.canScan, party), Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    if (code != null) {
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { QrCode(code, t("QR code to verify with")) }
    }
    if (choice.canScan) {
        Button(
            onClick = {
                scanner.scan()
                // The other side can take the emoji, or give up, while the camera covers the
                // app: what follows is then under it.
                if (scanner.open) {
                    scope.launch {
                        stages.first { it !is Verification.Choosing }
                        scanner.close(context)
                    }
                }
            },
            modifier = Modifier.fillMaxWidth().testTag("verify-scan"),
        ) { Text(t("Scan a code")) }
    }
    if (party != null) Quiet(t("Not in the same place? Compare emoji over a call."))
    OutlinedButton(onClick = { attempt { client.compareEmojiInstead() } }, modifier = Modifier.fillMaxWidth().testTag("verify-emoji")) {
        Text(t("Compare emoji instead"))
    }
    TextButton(onClick = { attempt { client.endVerification() } }) { Text(t("Cancel")) }
}

/** What to do with the code on screen, and with the other side's where there is one to scan. */
private fun codeWords(shows: Boolean, scans: Boolean, party: Party?): String = when {
    party != null && shows && scans -> t("Have {name} scan this code, or scan the one on their device.", "name" to party.name)
    party != null && shows -> t("Have {name} scan this code with their device.", "name" to party.name)
    party != null -> t("Scan the code on {name}'s device.", "name" to party.name)
    shows && scans -> t("Scan this code with your other device, or scan the one it shows.")
    shows -> t("Scan this code with your other device.")
    else -> t("Scan the code your other device shows.")
}

/** Letting a new device in by a QR code: shown here, or scanned from it. */
@Composable
private fun LinkDevice(client: Client) {
    var linking by remember { mutableStateOf(false) }
    ListRow(
        t("Link a new device"),
        Modifier.outset(),
        supporting = t("Sign in on another device by a QR code, verified at once. Your server must allow signing in with a QR code."),
        trailing = Trailing.Control { Button(onClick = { linking = true }, modifier = Modifier.testTag("link-device-open")) { Text(t("Link")) } },
        wrap = true,
    )
    if (linking) LinkDeviceDialog(client) { linking = false }
}

/**
 * The account's sign-ins, in three groups: this one, those the account vouches for (green),
 * and the others (red); verifying a new one, and signing out the ones chosen, all at once.
 * Where the account's identity was [replaced] on another device, what to do if that was not the
 * user stands over them, and that device before the others; [onStartOver] leads to starting over
 * with a new identity, the last of it.
 */
@Composable
private fun Devices(client: Client, mayVerify: Boolean, replaced: IdentityReplaced?, onStartOver: () -> Unit) {
    // The core reads the list again every half minute while someone listens: only while
    // this is on screen, then.
    val listed = remember(client) { MutableStateFlow<List<Device>?>(null) }
    DisposableEffect(client) {
        val subscription = client.subscribeDevices(
            object : DevicesListener {
                override fun onUpdate(devices: List<Device>) = onMain { listed.value = devices }
            },
        )
        onDispose { subscription.cancel() }
    }
    val devices by listed.collectAsStateWithLifecycle()
    val suspect = devices?.find { !it.isCurrent && it.id == replaced?.deviceId }
    if (replaced != null && devices != null) Section(null) { NotMe(client, replaced, suspect, onStartOver) }
    Section(null, list = true) { DeviceGroups(client, mayVerify, devices, suspect) }
}

/** The devices in their groups ([Devices]), [suspect] in one of its own before them; [devices] is null while they come. */
@Composable
private fun DeviceGroups(client: Client, mayVerify: Boolean, devices: List<Device>?, suspect: Device?) {
    // The other devices chosen to be signed out together.
    var chosen by remember { mutableStateOf(setOf<String>()) }
    val shown = devices ?: return LoadingRows(RowShape.TwoLine, DEVICES_WAITING, t("Loading devices…"), Modifier.outset())
    val others = shown.filter { !it.isCurrent }
    val rest = others.filter { it != suspect }
    // (One that went meanwhile, signed out elsewhere, is no longer among the chosen.)
    val picked = others.filter { it.id in chosen }.map { it.id }
    fun choose(ids: List<String>, on: Boolean) {
        chosen = if (on) chosen + ids else chosen - ids.toSet()
    }
    DeviceGroup("suspect", t("Where it was probably done"), listOfNotNull(suspect), counted = false) {
        DeviceRow(client, it, mayVerify, chosen = it.id in chosen) { on -> choose(listOf(it.id), on) }
    }
    DeviceGroup("current", t("This device"), shown.filter { it.isCurrent }, counted = false) {
        DeviceRow(client, it, mayVerify, chosen = null) {}
    }
    DeviceGroup("verified", t("Verified"), rest.filter { it.trust == DeviceTrust.VERIFIED }) {
        DeviceRow(client, it, mayVerify, chosen = it.id in chosen) { on -> choose(listOf(it.id), on) }
    }
    val unverified = rest.filter { it.trust != DeviceTrust.VERIFIED }
    // All of them at once: the way to be rid of every sign-in nothing vouches for.
    DeviceGroup(
        "unverified",
        t("Not verified"),
        unverified,
        all = unverified.all { it.id in chosen } to { on: Boolean -> choose(unverified.map { it.id }, on) },
    ) {
        DeviceRow(client, it, mayVerify, chosen = it.id in chosen) { on -> choose(listOf(it.id), on) }
    }
    if (others.isEmpty()) EmptyState(t("No other devices are signed in."), Modifier.outset())
    if (picked.isNotEmpty()) SignOut(client, picked) { chosen = emptySet() }
}

/** A group of devices under its name; [all] is whether all are chosen, and the choosing of all. */
@Composable
private fun DeviceGroup(
    tag: String,
    title: String,
    devices: List<Device>,
    counted: Boolean = true,
    all: Pair<Boolean, (Boolean) -> Unit>? = null,
    row: @Composable (Device) -> Unit,
) {
    if (devices.isEmpty()) return
    Column(Modifier.fillMaxWidth().testTag("devices $tag")) {
        GroupHeader(title, count = devices.size.takeIf { counted })
        // All of them at once, a box as each has, over theirs.
        if (all != null) {
            ListRow(t("Select all"), Modifier.outset().testTag("select all"), leading = Leading.Check(all.first, all.second))
        }
        for (device in devices) row(device)
    }
}

/**
 * Signs the chosen devices out, all at once. The server wants the account's password for it,
 * which a dialog asks for: there the keyboard leaves it in view.
 */
@Composable
private fun SignOut(client: Client, ids: List<String>, onDone: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    val one = ids.size == 1
    val what = if (one) t("Sign out 1 device") else t("Sign out {n} devices", "n" to ids.size.toString())
    ListRow(
        if (one) t("1 device selected") else t("{n} devices selected", "n" to ids.size.toString()),
        Modifier.outset().testTag("signing out"),
        trailing = Trailing.Control {
            DangerTextButton(onClick = { asking = true }, modifier = Modifier.testTag("sign out chosen")) { Text(what) }
        },
        wrap = true,
    )
    if (!asking) return
    val scope = rememberCoroutineScope()
    val attempt = remember(scope) { Attempt(scope) }
    var password by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = { if (!attempt.busy) asking = false },
        title = { Text(what) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                TextInput(
                    password,
                    { password = it },
                    Modifier.fillMaxWidth().focusedAtOnce().testTag("sign-out password"),
                    label = if (one) t("Your password, to sign this device out") else t("Your password, to sign these devices out"),
                    error = attempt.problem,
                    urgent = true,
                    kind = FieldKind.Password,
                )
            }
        },
        confirmButton = {
            DangerTextButton(
                enabled = !attempt.busy && password.isNotEmpty(),
                modifier = Modifier.testTag("sign out confirm"),
                onClick = {
                    attempt {
                        client.signOutDevices(ids, password)
                        asking = false
                        onDone()
                    }
                },
            ) { Text(if (attempt.busy) t("Signing out…") else t("Sign out")) }
        },
        dismissButton = { TextButton(enabled = !attempt.busy, onClick = { asking = false }) { Text(t("Cancel")) } },
    )
}

/**
 * One of the account's sign-ins: whether the account vouches for it (green) or not (red), and
 * verifying it. [chosen] is whether it is chosen to be signed out; none for this device.
 */
@Composable
private fun DeviceRow(client: Client, device: Device, mayVerify: Boolean, chosen: Boolean?, onChoose: (Boolean) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val attempt = remember(scope) { Attempt(scope) }
    val name = device.name ?: t("Unnamed device")
    val good = device.trust == DeviceTrust.VERIFIED
    val trust = when (device.trust) {
        DeviceTrust.VERIFIED -> t("Verified")
        DeviceTrust.UNVERIFIED -> t("Not verified")
        DeviceTrust.UNKNOWN -> t("No encryption")
    }
    val seen = device.lastSeen?.let {
        " · " + t("last seen") + " " + DateUtils.formatDateTime(
            context,
            it.toLong(),
            DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_TIME or DateUtils.FORMAT_ABBREV_MONTH,
        )
    }
    ListRow(
        name,
        Modifier.outset().testTag("device ${device.id}"),
        supporting = device.id + seen.orEmpty(),
        // (This device is not chosen to be signed out: it signs out on the profile.)
        leading = if (chosen == null) Leading.None else Leading.Check(chosen, onChoose),
        // A device that is itself vouched for can vouch for a new one.
        trailing = if (!device.isCurrent && mayVerify && device.trust == DeviceTrust.UNVERIFIED) {
            Trailing.Control {
                OutlinedButton(onClick = { attempt { client.requestVerificationOf(device.id) } }, modifier = Modifier.testTag("verify ${device.id}")) { Text(t("Verify")) }
            }
        } else {
            Trailing.None
        },
        mark = RowMark(
            if (good) Drawing.Verified else Drawing.Unverified,
            trust,
            if (good) goodColour() else MaterialTheme.colorScheme.error,
        ),
        supportingLines = 2,
    )
    attempt.problem?.let { ErrorText(it, urgent = true) }
}

/** Green, for what the account vouches for: readable on the surface, light or dark. */
@Composable
private fun goodColour() = if (isDark()) Color(0xFF8FD6A0) else Color(0xFF1D6B33)

/** Whether parental control holds now: then the ways to what it refuses are not offered. */
val LocalParentalLock = compositionLocalOf { false }

/** Asks for parental control's code before the settings open; with the right one they are open until they are left. */
@Composable
fun ParentalCodeDialog(client: Client, onOpened: (Parental) -> Unit, onDismiss: () -> Unit) {
    var code by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(t("Parental control")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                TextInput(
                    code,
                    { code = it },
                    Modifier.fillMaxWidth().focusedAtOnce().testTag("parental-code"),
                    label = t("The code, to open the settings"),
                    error = problem,
                    urgent = true,
                    kind = FieldKind.Code(5, hidden = true),
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = code.length == 5,
                modifier = Modifier.testTag("parental-open"),
                onClick = {
                    try {
                        onOpened(client.unlockParental(code))
                    } catch (e: ClientException) {
                        problem = errorWords(e)
                        code = ""
                    }
                },
            ) { Text(t("Open")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("Cancel")) } },
    )
}

/**
 * The settings of parental control, kept short: the switch, what is allowed, and the ways
 * to the two dialogs that do the work: setting the code in steps, and choosing what is
 * allowed from a list that can be searched and ordered.
 */
@Composable
private fun ParentalSettings(client: Client, parental: Parental, rooms: List<RoomSummary>, onChange: (Parental) -> Unit) {
    val scope = rememberCoroutineScope()
    val attempt = remember(scope) { Attempt(scope) }
    var settingCode by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    Column(Modifier.testTag("parental")) {
        // What it does: said as what would happen while it is off, as what
        // happens while it is on.
        if (parental.enabled) {
            Note(t("Parental control is on: on this device, only the rooms and the people allowed here are shown, and only they can call or send notifications. Invitations from anyone else are not shown. New conversations, joining rooms, inviting and searching messages are switched off, and these settings ask for the code."))
        } else {
            Note(t("When parental control is on, only the rooms and the people allowed are shown on this device, and only they can call or send notifications. Invitations from anyone else are not shown then. New conversations, joining rooms, inviting and searching messages are switched off, and these settings ask for the code."))
        }
        if (!parental.hasCode) {
            Button(onClick = { settingCode = true }, modifier = Modifier.padding(vertical = Space.s).testTag("parental-setup")) {
                Text(t("Set up parental control"))
            }
        } else {
            // (Named for what it does, not for one of its states: "Parental control on" read
            // as on while it was off.)
            Setting(
                t("Use parental control"),
                if (parental.enabled) t("Only what is allowed is shown.") else t("Everything is shown."),
                parental.enabled,
                "parental",
            ) { on -> attempt { onChange(client.setParental(on, parental.rooms, parental.people)) } }
            // What is allowed is chosen on a page of its own; how much of it, before the way there.
            val rooms = parental.rooms.size
            val people = parental.people.size
            ListRow(
                t("Allowed"),
                Modifier.outset().testTag("parental-choose"),
                trailing = Trailing.Chevron(
                    t(
                        "{rooms}, {people}",
                        "rooms" to (if (rooms == 1) t("1 room") else t("{n} rooms", "n" to rooms.toString())),
                        "people" to (if (people == 1) t("1 person") else t("{n} people", "n" to people.toString())),
                    ),
                ),
                onClick = { choosing = true },
            )
            ListRow(
                t("Change the code"),
                Modifier.outset().testTag("parental-change-code"),
                leading = Leading.Icon(Drawing.Lock),
                onClick = { settingCode = true },
            )
        }
        attempt.problem?.let { ErrorText(it, urgent = true) }
    }
    if (settingCode) CodeWizard(client, onSet = onChange, onClose = { settingCode = false })
    if (choosing) {
        AllowedDialog(
            client,
            parental,
            rooms,
            onSaved = { now ->
                onChange(now)
                choosing = false
            },
            onClose = { choosing = false },
        )
    }
}

/**
 * Setting the code, step by step: choosing five digits, typing them again, and a clear word
 * that it is set. Two that differ lead back to the first step.
 */
@Composable
private fun CodeWizard(client: Client, onSet: (Parental) -> Unit, onClose: () -> Unit) {
    var step by remember { mutableStateOf(1) }
    var code by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = { if (!busy) onClose() },
        title = {
            Text(
                when (step) {
                    1 -> t("Choose a code")
                    2 -> t("Type the code again")
                    else -> t("The code is set")
                },
            )
        },
        text = {
            Column(
                Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(Space.m),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                if (step < 3) {
                    Quiet(t("Step {n} of 2", "n" to step.toString()))
                    Text(if (step == 1) t("Five digits that only you know: they open the settings of parental control.") else t("The same five digits, to be sure of them."))
                    key(step) {
                        TextInput(
                            if (step == 1) code else again,
                            { digits -> if (step == 1) code = digits else again = digits },
                            Modifier.fillMaxWidth().focusedAtOnce().testTag(if (step == 1) "parental-new-code" else "parental-new-code-again"),
                            label = t("A code of five digits"),
                            error = problem,
                            urgent = true,
                            kind = FieldKind.Code(5, hidden = true),
                        )
                    }
                } else {
                    // Done, and clearly so.
                    Box(Modifier.size(72.dp).clip(CircleShape).background(goodColour()), contentAlignment = Alignment.Center) {
                        Icon(Drawing.Save.image, contentDescription = null, tint = MaterialTheme.colorScheme.surface, modifier = Modifier.size(40.dp))
                    }
                    Text(t("Parental control can be switched on now, and its settings will ask for this code."), modifier = Modifier.testTag("parental-code-set"))
                }
            }
        },
        confirmButton = {
            when (step) {
                1 -> TextButton(
                    enabled = code.length == 5,
                    onClick = {
                        problem = null
                        step = 2
                    },
                    modifier = Modifier.testTag("parental-next"),
                ) { Text(t("Next")) }
                2 -> TextButton(
                    enabled = again.length == 5 && !busy,
                    onClick = {
                        if (again != code) {
                            problem = t("The two codes are not the same. Choose one again.")
                            code = ""
                            again = ""
                            step = 1
                        } else {
                            busy = true
                            scope.launch {
                                try {
                                    onSet(client.setParentalCode(code))
                                    step = 3
                                } catch (e: ClientException) {
                                    problem = errorWords(e)
                                } finally {
                                    busy = false
                                }
                            }
                        }
                    },
                    modifier = Modifier.testTag("parental-set-code"),
                ) { Text(t("Set the code")) }
                else -> TextButton(onClick = onClose, modifier = Modifier.testTag("parental-done")) { Text(t("Done")) }
            }
        },
        dismissButton = {
            if (step == 2) {
                TextButton(enabled = !busy, onClick = {
                    again = ""
                    step = 1
                }) { Text(t("Back")) }
            } else if (step == 1) {
                TextButton(onClick = onClose) { Text(t("Cancel")) }
            }
        },
    )
}

/** In what order the things that can be allowed are listed. */
private enum class AllowedOrder { ROOMS_FIRST, ALLOWED_FIRST, BY_NAME }

/** Something that can be allowed: a room, or a person. */
private data class Allowable(val id: String, val name: String, val avatarUrl: String?, val person: Boolean)

/**
 * Choosing what parental control allows, on a screen of its own: the rooms the user is in
 * and the people in them, in one list that a box at the top narrows down and a button
 * orders. Kept when saved; nothing changes before.
 */
@Composable
private fun AllowedDialog(client: Client, parental: Parental, rooms: List<RoomSummary>, onSaved: (Parental) -> Unit, onClose: () -> Unit) {
    val scope = rememberCoroutineScope()
    val attempt = remember(scope) { Attempt(scope) }
    val people by produceState<List<Person>?>(null, client) {
        value = try {
            client.peopleOfRooms()
        } catch (_: ClientException) {
            emptyList()
        }
    }
    var allowedRooms by remember { mutableStateOf(parental.rooms.toSet()) }
    var allowedPeople by remember { mutableStateOf(parental.people.toSet()) }
    var sought by remember { mutableStateOf("") }
    var order by remember { mutableStateOf(AllowedOrder.ROOMS_FIRST) }
    var ordering by remember { mutableStateOf(false) }
    fun allowed(it: Allowable) = if (it.person) it.id in allowedPeople else it.id in allowedRooms
    val all = rooms.filter { it.membership == Membership.JOINED }.map { Allowable(it.id, it.name.ifEmpty { t("Unnamed room") }, it.avatarUrl, false) } +
        people.orEmpty().map { Allowable(it.userId, it.displayName ?: localpart(it.userId), it.avatarUrl, true) }
    val text = sought.trim()
    val narrowed = all.filter { text.isEmpty() || it.name.contains(text, ignoreCase = true) || it.id.contains(text, ignoreCase = true) }
    val shown = when (order) {
        AllowedOrder.ROOMS_FIRST -> narrowed
        AllowedOrder.ALLOWED_FIRST -> narrowed.sortedByDescending(::allowed)
        AllowedOrder.BY_NAME -> narrowed.sortedBy { it.name.lowercase() }
    }
    FullScreenDialog(
        t("What is allowed"),
        t("Cancel"),
        onClose,
        modifier = Modifier.testTag("parental-allowed"),
        action = {
            TextButton(
                enabled = !attempt.busy,
                onClick = { attempt { onSaved(client.setParental(parental.enabled, allowedRooms.toList(), allowedPeople.toList())) } },
                modifier = Modifier.testTag("parental-save"),
            ) { Text(t("Save")) }
        },
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.xs),
        ) {
            SearchField(sought, { sought = it }, t("Find a room or a person"), "parental-find", Modifier.weight(1f))
            Box {
                DrawnButton(Drawing.Arrange, t("Order"), onClick = { ordering = true }, modifier = Modifier.testTag("parental-order"))
                DropdownMenu(expanded = ordering, onDismissRequest = { ordering = false }) {
                    for ((which, name) in listOf(
                        AllowedOrder.ROOMS_FIRST to t("Rooms first, then people"),
                        AllowedOrder.ALLOWED_FIRST to t("Allowed first"),
                        AllowedOrder.BY_NAME to t("By name"),
                    )) {
                        DropdownMenuItem(
                            text = { Text(name) },
                            trailingIcon = { if (order == which) Icon(Drawing.Save.image, contentDescription = null, modifier = Modifier.size(20.dp)) },
                            onClick = {
                                order = which
                                ordering = false
                            },
                            modifier = Modifier.testTag("parental-order-${which.name.lowercase()}"),
                        )
                    }
                }
            }
        }
        attempt.problem?.let { ErrorText(it, Modifier.padding(horizontal = Space.l), urgent = true) }
        if (people == null) LoadingRows(RowShape.TwoLine, 3, t("Loading…"))
        LazyColumn(Modifier.weight(1f).fillMaxWidth().testTag("parental-allowables"), contentPadding = PaddingValues(vertical = Space.s)) {
            items(shown, key = { (if (it.person) "person " else "room ") + it.id }) { thing ->
                ListRow(
                    thing.name,
                    Modifier.testTag("allow ${thing.id}"),
                    supporting = if (thing.person) t("Person") else t("Room"),
                    leading = Leading.Picture(client, thing.id, thing.avatarUrl, thing.name),
                    trailing = Trailing.Check(allowed(thing)) { now ->
                        if (thing.person) {
                            allowedPeople = if (now) allowedPeople + thing.id else allowedPeople - thing.id
                        } else {
                            allowedRooms = if (now) allowedRooms + thing.id else allowedRooms - thing.id
                        }
                    },
                )
            }
        }
    }
}
