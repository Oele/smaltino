package net.oele.smaltino

import android.app.KeyguardManager
import android.net.Uri
import net.oele.smaltino.ui.JoinFailedToast
import net.oele.smaltino.ui.SpaceInfoScreen
import net.oele.smaltino.ui.ToastOverAll
import net.oele.smaltino.ui.Told
import net.oele.smaltino.ui.LinkJoining
import net.oele.smaltino.ui.LinkedPerson
import net.oele.smaltino.ui.ShareToRooms
import net.oele.smaltino.ui.LocalMatrixLinks
import net.oele.smaltino.ui.pictureRulesOf
import net.oele.smaltino.ui.LocalPictureRules
import net.oele.smaltino.ui.LocalPictureSetting
import net.oele.smaltino.ui.PICTURES_SETTING
import net.oele.smaltino.ui.LocalMediaAsked
import net.oele.smaltino.ui.MediaAsked
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.material3.TextButton
import net.oele.smaltino.ui.AlertDialog
import androidx.compose.foundation.layout.Column
import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Bundle
import net.oele.smaltino.ui.SearchTab
import net.oele.smaltino.ui.AccountLockedScreen
import net.oele.smaltino.ui.LocalParentalLock
import net.oele.smaltino.ui.LocalInvitationReports
import net.oele.smaltino.ui.rememberInvitationReports
import net.oele.smaltino.ui.LocalSuspended
import net.oele.smaltino.ui.ParentalCodeDialog
import net.oele.smaltino.ui.CallPip
import net.oele.smaltino.ui.CallScreen
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import androidx.compose.runtime.compositionLocalOf
import android.util.Rational
import android.os.Build
import android.content.res.Configuration
import android.content.pm.PackageManager
import android.app.PictureInPictureParams
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import net.oele.smaltino.core.AccountState
import net.oele.smaltino.core.RoomListFilter
import net.oele.smaltino.core.RoomSummary
import net.oele.smaltino.ui.AccountScreen
import net.oele.smaltino.ui.DeviceCheck
import net.oele.smaltino.ui.NewChatScreen
import net.oele.smaltino.ui.Starting
import net.oele.smaltino.core.Membership
import net.oele.smaltino.ui.RoomDetailsScreen
import net.oele.smaltino.ui.RoomScreen
import net.oele.smaltino.ui.OpeningScreen
import net.oele.smaltino.ui.AgreedToRules
import net.oele.smaltino.ui.RoomsScreen
import net.oele.smaltino.ui.screenChange
import net.oele.smaltino.ui.Search
import net.oele.smaltino.ui.SearchPosition
import net.oele.smaltino.ui.SearchScreen
import net.oele.smaltino.ui.SignInScreen
import net.oele.smaltino.ui.RingingBar
import net.oele.smaltino.ui.SmaltinoTheme
import net.oele.smaltino.ui.Appearance
import net.oele.smaltino.ui.FollowTheme
import net.oele.smaltino.ui.isDark
import net.oele.smaltino.ui.rememberRooms
import net.oele.smaltino.ui.rememberTrust
import net.oele.smaltino.ui.ListBeside
import net.oele.smaltino.ui.FoldedListNotices
import net.oele.smaltino.ui.ListNotices
import net.oele.smaltino.ui.VERIFYING_PAGE
import net.oele.smaltino.ui.VerificationNotice
import net.oele.smaltino.ui.listFoldedAway
import net.oele.smaltino.ui.NothingOpen
import net.oele.smaltino.ui.besideChange
import net.oele.smaltino.ui.wideWindow

/** The app's one window. What it shows follows the account: the sign-in form, or the rooms. */
// (A FragmentActivity: the app lock's fingerprint is asked through one.)
class MainActivity : androidx.fragment.app.FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The phone was given another language while the app was there: begin again in it.
        if (Language.stale(this)) return Language.restart(this)
        barsFor(Appearance.darkIn(resources.configuration))
        val account = (application as SmaltinoApplication).account
        asked(intent)
        // A call that ends while it is in the small window (left from its notification, or
        // ended by the others) takes the window with it: nothing of the app stays over other
        // apps, to take touches meant for them. The app goes behind them, as it was, still
        // among the recent apps, and opens again where it was. (The window stayed, with the
        // conversation in it, until 23 December 2026.)
        lifecycleScope.launch {
            combine(Calls.state, pip) { call, small -> small && call?.over != false }
                .distinctUntilChanged()
                .collect { ended -> if (ended && isInPictureInPictureMode) moveTaskToBack(true) }
        }
        setContent {
            val dark = isDark()
            LaunchedEffect(dark) { barsFor(dark) }
            SmaltinoTheme {
                // While a call goes on, Android takes the app into a small window by itself
                // when it is left (from Android 12 on).
                val call by Calls.state.collectAsStateWithLifecycle()
                val calling = call?.over == false
                LaunchedEffect(calling) { runCatching { setPictureInPictureParams(inCallWindow()) } }
                // In the small window the call alone shows (CallPip, below), over the app, which
                // stays as it was underneath: out of it again, the screen it left is there at
                // once, the same, with all it knew. Made anew from nothing instead, the call's
                // screen named the others by their user IDs until the list of rooms came, and
                // Google Play's build said "Starting…" first (23 December 2026).
                val small by pip.collectAsStateWithLifecycle()
                // Locked: nothing of the app shows, in it or among the recent apps. Below Android
                // 13 only a secure window keeps it from those, which keeps screenshots of the app
                // out as well; and the picture there is taken as the app is left, before it locks,
                // so it is kept out for as long as there is a lock.
                LaunchedEffect(AppLock.on) {
                    val hidden = AppLock.hiding(Build.VERSION.SDK_INT)
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(hidden != AppLock.Hidden.NO_PICTURE)
                    if (hidden == AppLock.Hidden.SECURE) {
                        window.addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
                    } else {
                        window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
                    }
                }
                // Locked, the lock lies over the app, which stays where it was underneath, out
                // of sight and out of reach of what reads the screen out. (So does the small
                // window of a call.)
                val locked by AppLock.locked.collectAsStateWithLifecycle()
                Box(Modifier.fillMaxSize()) {
                Surface(
                    Modifier.fillMaxSize().then(if (locked || small) Modifier.clearAndSetSemantics {} else Modifier),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    CompositionLocalProvider(LocalSmallWindow provides small) {
                    val stage by account.stage.collectAsStateWithLifecycle()
                    val rung by Ringing.rings.collectAsStateWithLifecycle()
                    Column(Modifier.fillMaxSize()) {
                        // Being called: said above whatever screen is open, which makes room
                        // for it, so that nothing of the screen lies under it out of reach.
                        RingingBar()
                        Box(
                            Modifier.weight(1f).fillMaxWidth()
                                // (The bar stands under the status bar then, not the screen.)
                                .then(if (rung.isNotEmpty()) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier),
                        ) {
                            when (val now = stage) {
                                is Stage.Starting -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                    Text(t("Starting…"), color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                // (A form of its own for each account to sign in again, or that could not be
                                // read: nothing typed carries over.)
                                is Stage.SignedOut -> key(now.again, now.unread) {
                                    SignInScreen(account, now.notice, now.back, now.again, now.unread, now.noticeServer)
                                }
                                // Another account is another app as far as the screens go: nothing
                                // that was remembered for the one holds for the other.
                                // In a store's build, the community rules first, where the account has not
                                // agreed to them (ui/CommunityRules.kt, Distribution.kt).
                                is Stage.SignedIn -> key(now.client) {
                                    if (Built.asksRules) {
                                        AgreedToRules(now.client, onSignOut = account::signOut) { Chat(account, now) }
                                    } else {
                                        Chat(account, now)
                                    }
                                }
                            }
                            // Over whatever screen is open.
                            Built.updates?.Offer(Modifier.align(Alignment.TopCenter))
                        }
                    }
                    }
                }
                // (A surface takes the touches that land on it: none reaches the app.)
                if (locked) {
                    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) { net.oele.smaltino.ui.LockScreen() }
                }
                // The call in the small window, over everything: the lock too, as a phone's call is.
                if (small) CallPip(call)
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        Built.updates?.seen(true)
        AppLock.came()
        // A place shared as it changes goes on after a restart: followed again, while the
        // app is on screen, as Android lets that begin.
        lifecycleScope.launch { runCatching { LocationSharing.refresh(this@MainActivity) } }
        // Files decrypted for other apps a while ago go (ui/Attachments.kt).
        lifecycleScope.launch(kotlinx.coroutines.Dispatchers.IO) { net.oele.smaltino.ui.clearSharedOnward(this@MainActivity) }
    }

    /** Whether the app is in Android's small window over other apps (picture in picture). */
    internal val pip = MutableStateFlow(false)

    /**
     * Leaving the app while in a call takes the call along in a small window over the
     * others, as phones do (and Android 12 on does that by itself, see [inCallWindow]).
     */
    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        intoSmallWindow()
    }

    /** Into the small window, if a call is going on and the phone has such windows. */
    internal fun intoSmallWindow() {
        if (Calls.state.value?.over != false) return
        if (!packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)) return
        runCatching { enterPictureInPictureMode(inCallWindow()) }
    }

    /** How the small window is, and whether Android takes the app into it by itself. */
    private fun inCallWindow(): PictureInPictureParams = PictureInPictureParams.Builder()
        .setAspectRatio(Rational(3, 4))
        .apply { if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) setAutoEnterEnabled(Calls.state.value?.over == false) }
        .build()

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        pip.value = isInPictureInPictureMode
    }

    private var answerWhenVisible: Intent? = null
    private var answering: Job? = null

    override fun onResume() {
        super.onResume()
        Built.updates?.front(true)
        // "Answer" on a ring's notification or its window. Joining opens the microphone, so the
        // device must be unlocked, and the app too: where its lock is on (onStart has just
        // looked), the call is joined once the code is given, if it is still ringing then.
        // Leaving the app meanwhile lets go of the answer (onStop).
        val answer = answerWhenVisible ?: return
        answerWhenVisible = null
        if (getSystemService(KeyguardManager::class.java).isKeyguardLocked) return
        answering?.cancel()
        answering = lifecycleScope.launch {
            AppLock.locked.first { !it }
            Ringing.live(answer)?.let(Ringing::answer)
        }
    }

    override fun onPause() {
        Built.updates?.front(false)
        super.onPause()
    }

    override fun onStop() {
        Built.updates?.seen(false)
        AppLock.left()
        answering?.cancel()
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        asked(intent)
    }

    /**
     * A touched notification says which room it was about; "Share" in another app hands
     * over words or files, which then wait for a conversation (see [Sharing]); a link into
     * Matrix from another app or a page waits to be followed (see [OutsideLinks]).
     */
    private fun asked(intent: Intent?) {
        // What another app put in that cannot be unpacked is let go of, before anything is read.
        val readable = intent?.extrasReadable()
        val data = intent?.data
        if (intent?.action == Intent.ACTION_VIEW && data != null) {
            if (OutsideLinks.isOne(data)) {
                OutsideLinks.waiting.value = data.toString()
            } else {
                // The browser, back from a server's sign-in page with what finishes the sign-in.
                (application as SmaltinoApplication).account.cameBack(data.toString())
            }
            // Taken once: turning the screen must not bring it back.
            intent.action = Intent.ACTION_MAIN
            intent.data = null
            return
        }
        if (intent?.isShare == true) {
            if (readable == true) intent.readShare(this)?.let { what ->
                // (A newer share takes the place of one still laid ready for a conversation.)
                Sharing.laid.value = null
                Sharing.waiting.value = what
            }
            // Taken once: turning the screen must not bring it back.
            intent.action = Intent.ACTION_MAIN
            return
        }
        // What a notification says, only from the app's own (any app may start this
        // activity, with any extras: it could open a conversation, change the account on
        // screen, or answer a ring with the microphone on).
        if (intent == null || intent.component?.className != Notifier.NOTIFIED) return
        // The notification of a call: back to its own screen.
        if (intent.getBooleanExtra(Calls.SCREEN, false)) {
            intent.removeExtra(Calls.SCREEN)
            Calls.showScreen(true)
        }
        // A conversation touched under the app's icon (ShareShortcuts.kt), in its account.
        intent.getStringExtra(ShareShortcuts.TOUCHED)?.let { id ->
            intent.removeExtra(ShareShortcuts.TOUCHED)
            val signedIn = (application as SmaltinoApplication).account
            val (owner, room) = signedIn.shortcuts.known(id) ?: return
            signedIn.show(owner)
            (application as SmaltinoApplication).notifier.wanted.value = room
            return
        }
        val room = intent.getStringExtra(Notifier.ROOM) ?: return
        // "Answer" on the notification of a ring: the conversation, and into its call.
        val account = intent.getStringExtra(Notifier.ACCOUNT)
        if (intent.getBooleanExtra(Ringing.ANSWER, false) && account != null) {
            // Taken once: turning the screen must not answer again.
            intent.removeExtra(Ringing.ANSWER)
            answerWhenVisible = intent
            return
        }
        // A notification of another account than the one on screen: that one first.
        account?.let((application as SmaltinoApplication).account::show)
        (application as SmaltinoApplication).notifier.wanted.value = room
    }
}

/**
 * Drawn to the edges, under the status bar and the navigation bar, whose icons are
 * dark on a light app and light on a dark one: as light or dark was chosen in the
 * settings, not only as the phone is set (the scrims are Android's own).
 */
internal fun ComponentActivity.barsFor(dark: Boolean) = enableEdgeToEdge(
    statusBarStyle = SystemBarStyle.auto(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT) { dark },
    navigationBarStyle = SystemBarStyle.auto(
        android.graphics.Color.argb(0xE6, 0xFF, 0xFF, 0xFF),
        android.graphics.Color.argb(0x80, 0x1B, 0x1B, 0x1B),
    ) { dark },
)

/**
 * Whether the app is in Android's small window, where the call alone shows, over the app as
 * it was: what is open under it is out of sight then, and what comes there is announced.
 */
private val LocalSmallWindow = compositionLocalOf { false }

/** Signed in: the room list, or the one room that is open on top of it. */
@Composable
private fun Chat(signedIn: Account, session: Stage.SignedIn) {
    val client = session.client
    // Locked or suspended by the server's admin (ui/Restricted.kt).
    val restricted by signedIn.accountState.collectAsStateWithLifecycle()
    val trust = rememberTrust(client)
    // Just signed in: this device first. A notification that was touched, or something shared,
    // waits for the conversations meanwhile.
    if (session.confirming) {
        val scope = rememberCoroutineScope()
        when (val state = restricted) {
            is AccountState.Locked -> AccountLockedScreen(state.reason) { scope.launch { signedIn.signOut() } }
            else -> DeviceCheck(client, trust, onDone = { signedIn.confirmed(client) }, onSignOut = signedIn::signOut)
        }
        return
    }
    val rooms = rememberRooms(client)
    val list by rooms.list.collectAsStateWithLifecycle()
    val sync by signedIn.sync.collectAsStateWithLifecycle()
    val catchingUp by signedIn.catchingUp.collectAsStateWithLifecycle()
    // The conversation that is open. A new start of the app begins where the last one was.
    var open by rememberSaveable(client) { mutableStateOf(signedIn.openRoom) }
    // The settings, over whatever else is open.
    var account by rememberSaveable(client) { mutableStateOf(false) }
    // Where it opens: at a page of the settings (ui/SettingsList.kt), from what asks for something
    // to be done there, or at when pictures show, from the offer of that choice by a picture that
    // waits (MediaOffer.kt); else at the list of them.
    var accountAt by rememberSaveable(client) { mutableStateOf<String?>(null) }
    // Parental control, as it stands: while it holds, the settings ask for its code,
    // and the ways to what it refuses are left out. Left, that screen locks it again.
    var parental by remember(client) { mutableStateOf(client.parental()) }
    var askingCode by remember(client) { mutableStateOf(false) }
    fun openAccount(at: String? = null) {
        accountAt = at
        if (parental.locked) askingCode = true else account = true
    }
    // Left by whichever way (a share, a notification or a link takes one out of it too), and
    // parental control holds again.
    fun closeAccount() {
        if (account && parental.enabled) parental = client.lockParental()
        account = false
        accountAt = null
    }
    val openPictureSetting = remember(client) { { openAccount(PICTURES_SETTING) } }
    // The screen for starting a conversation or a room, and the details of the open room.
    // (What is being started, by its id, as chosen from the list's "+".)
    var starting by rememberSaveable(client) { mutableStateOf<String?>(null) }
    // The space chosen above the list, kept here: a room started while it is chosen goes
    // into it, and a space that was just made is chosen. And how many rooms were made
    // here, after each of which the space's rooms are asked again.
    var space by rememberSaveable(client) { mutableStateOf<String?>(null) }
    var made by remember(client) { mutableStateOf(0) }
    // The space looked at closely, over the list (ui/SpaceInfo.kt); and that one was left.
    var spaceInfo by rememberSaveable(client) { mutableStateOf<String?>(null) }
    val spaceTold = remember(client) { mutableStateOf<Told?>(null) }
    var details by rememberSaveable(client) { mutableStateOf(false) }
    // The page of them it opens on: the info, or the people or settings behind it (RoomLock.kt).
    var detailsPage by rememberSaveable(client) { mutableStateOf("info") }
    // The search, over whatever else is open, and what it holds: kept while its finds are
    // looked at. `found` is the message a find, a link or a file's "Show in conversation"
    // led to, by its room: gone to in that room, which lies on top of the search while that
    // is open. Once that room is left, or another is opened, it is gone (as on the web).
    var searching by rememberSaveable(client) { mutableStateOf(false) }
    val search = remember(client) { Search() }
    // Reading a hit covers the search. Keep its place until the search or its scope changes.
    val searchPosition = remember(
        search, searching, if (search.everywhere) null else open, search.tab,
        search.text.trim(), search.sender?.first, search.period, search.kind,
    ) { SearchPosition() }
    var found by remember(client) { mutableStateOf<Pair<String, String>?>(null) }
    // How many times a message was asked for from here (a find, a link, a file's message):
    // the same one again is gone to again, also where it is the one gone to last.
    var seeks by remember(client) { mutableStateOf(0) }
    // A thread asked for from the room's info, by room and the message it hangs under.
    var threadTo by remember(client) { mutableStateOf<Pair<String, String>?>(null) }
    // The room whose pinned messages were asked for from its info, to be shown over its conversation.
    var pinnedOf by remember(client) { mutableStateOf<String?>(null) }
    // Whether the search was begun from the room list, which is then where it leads back to.
    var searchFromList by remember(client) { mutableStateOf(false) }
    // A room that was asked for before the list holds it: just made, just found, or the one
    // that was open when the app was last used.
    var awaited by remember(client) { mutableStateOf(open) }
    fun go(roomId: String) {
        awaited = roomId
        open = roomId
        starting = null
        spaceInfo = null
        details = false
    }
    // A touched notification leads to its room, whatever is on screen; and what was said
    // about the room that is on screen is seen.
    // Something shared from another app waits for the conversations it is for: the list is
    // shown, whatever was on screen, under the dialog to choose them in (ui/SendTo.kt), which
    // opens the one it went to, if one.
    val shared by Sharing.waiting.collectAsStateWithLifecycle()
    // (Asked about once all that is closed: the conversation that is open may be the one it is
    // for, and what is laid ready is for a box of its own, `shares`.)
    var cleared by remember(shared) { mutableStateOf(false) }
    var shares by rememberSaveable(client) { mutableStateOf(0) }
    LaunchedEffect(shared) {
        if (shared == null) return@LaunchedEffect
        closeAccount()
        searching = false
        found = null
        starting = null
        spaceInfo = null
        details = false
        open = null
        cleared = true
    }
    ShareToRooms(client, shared.takeIf { cleared && restricted !is AccountState.Locked }, signedIn.shortcuts) { room ->
        if (Sharing.laid.value != null) shares++
        go(room)
    }
    val notifier = (LocalContext.current.applicationContext as SmaltinoApplication).notifier
    val wanted by notifier.wanted.collectAsStateWithLifecycle()
    LaunchedEffect(wanted) {
        val room = wanted ?: return@LaunchedEffect
        closeAccount()
        searching = false
        found = null
        go(room)
        notifier.wanted.value = null
    }
    LaunchedEffect(open) {
        signedIn.openRoom = open
        open?.let { notifier.seen(it, client.userId()) }
        // A message is gone to once: the room opened again later is not at it. (Not while the
        // search is open, whose find that is: the way back leads there.)
        if (!searching && found?.first != open) found = null
    }
    // Also when the app comes back with that room still open: what was announced while it
    // was away is on screen now, without a touch on the notification. (Also out of the small
    // window of a call, where the app is not away as far as Android goes.)
    LifecycleEventEffect(Lifecycle.Event.ON_START) { open?.let { notifier.seen(it, client.userId()) } }
    val small = LocalSmallWindow.current
    LaunchedEffect(small) { if (!small) open?.let { notifier.seen(it, client.userId()) } }

    val id = open
    val onPage = id?.let { list?.rooms?.find { room -> room.id == it } }
    // A quick filter can show a conversation beyond the global list's first page. Watch
    // that room by ID while it is open, including after opening it marks it as read.
    val needsRoom = id != null && onPage == null && (list?.hasMore == true || rooms.sought.isNotBlank())
    val byId = if (needsRoom && id != null) key(client, id) {
        rememberRooms(client, RoomListFilter.ALL, listOf(id)).list.collectAsStateWithLifecycle().value
    } else null
    val listed = onPage ?: byId?.rooms?.firstOrNull()
    val waitingForList = list == null || (needsRoom && byId == null)
    val last = remember(client) { LastShown() }
    if (listed != null) last.room = listed
    val room = listed ?: last.room?.takeIf { it.id == id && waitingForList }
    // Gone from the whole list: left, or an invitation declined or withdrawn. One that is
    // awaited has not come yet; it is not waited for forever.
    LaunchedEffect(id, room == null, waitingForList, awaited) {
        if (id != null && room == null && !waitingForList && id != awaited) {
            open = null
            details = false
        }
    }
    LaunchedEffect(awaited, listed != null) {
        if (awaited == null) return@LaunchedEffect
        if (listed?.id != awaited) delay(AWAITED_FOR)
        awaited = null
    }
    // What is open of a room, or else the list: on a wide window, what is in the pane beside
    // the list (ui/Panes.kt), the list being there all the time.
    val inPane = when {
        room != null && details -> Showing(Kind.DETAILS, room)
        searching && found == null -> Showing(Kind.SEARCH, room)
        // A room that a search led to lies further in than the search: the way back from
        // it leads there.
        room != null -> Showing(Kind.ROOM, room, depth = if (searching) 3 else 1, shares = shares)
        id != null && id == awaited -> Showing(Kind.OPENING)
        else -> Showing(Kind.LIST)
    }
    // The space looked at closely, as the list has it; as it was while the list is narrowed by a
    // search. Left, there is nothing more to look at.
    val lastSpace = remember(client) { LastShown() }
    val spaceListed = spaceInfo?.let { asked -> list?.rooms?.find { it.id == asked && it.isSpace && it.membership == Membership.JOINED } }
    if (spaceListed != null) lastSpace.room = spaceListed
    val spaceUnsure = list == null || list?.hasMore == true || rooms.sought.isNotBlank()
    val spaceShown = spaceListed ?: lastSpace.room?.takeIf { it.id == spaceInfo && spaceUnsure }
    LaunchedEffect(spaceInfo, spaceShown == null, spaceUnsure) { if (spaceInfo != null && spaceShown == null && !spaceUnsure) spaceInfo = null }
    // What is on screen, of all that could be; and with it the room it is about, so that a
    // screen on its way out can still be drawn after the room is no longer the open one.
    val showing = when {
        account -> Showing(Kind.ACCOUNT)
        starting != null -> Showing(Kind.STARTING)
        spaceShown != null && !parental.locked -> Showing(Kind.SPACE, spaceShown)
        else -> inPane
    }
    // The list beside the conversation, on a window wide enough for both; one screen at a
    // time on a narrower one, as on a device held upright.
    val wide = wideWindow()
    // The conversation on screen: while the app is in front, what comes there is seen as it
    // comes, and not announced; what comes for any other room is (Notifier.kt). (On a wide
    // window, the one beside the list, unless the settings or a new conversation's
    // lies over it. Not while the app is in the small window of a call, where it stays
    // underneath, out of sight.)
    val onScreen = showing.room?.id?.takeIf { showing.kind == Kind.ROOM && !small }
    DisposableEffect(client, onScreen) {
        val account = client.userId()
        notifier.showing(account, onScreen)
        onDispose { notifier.showing(account, null) }
    }
    // Screens slide, as in Element X: one that lies further in comes from the right over
    // the one before it, which gives way a little; the way back is the same in reverse.
    // A link to a room or a message leads there, in the app; to a room the user is not
    // in, after asking; to a person, to who they are (ui/LinkedPerson.kt). Anything else, or
    // a link nothing can be told about, is for a browser: but not one that came from outside
    // (`fromOutside`), nor a `matrix:` one, which Android would hand back to this app.
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var joining by remember(client) { mutableStateOf<Joining?>(null) }
    var linkedPerson by remember(client) { mutableStateOf<String?>(null) }
    var nowhere by remember(client) { mutableStateOf(false) }
    fun followLink(link: String, fromOutside: Boolean) {
        scope.launch {
            val target = try {
                client.linkTarget(link)
            } catch (_: ClientException) {
                null
            }
            val room = target?.roomId
            val address = target?.address
            val person = target?.userId
            when {
                room != null && target.joined -> {
                    target.eventId?.let {
                        found = room to it
                        seeks++
                    }
                    // (Out of the room's or the space's info, where the link was in what it is about.)
                    if (room != open) go(room) else { spaceInfo = null; details = false }
                }
                address != null -> joining = Joining(address, target.eventId)
                person != null -> linkedPerson = person
                fromOutside || link.startsWith("matrix:") -> nowhere = true
                else -> try {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link)))
                } catch (_: ActivityNotFoundException) {
                    // Nothing on this device opens links.
                }
            }
        }
    }
    val follow: (String) -> Unit = { link -> followLink(link, fromOutside = false) }
    // A link from another app or a page (OutsideLinks.kt): followed once, also where a sign-in
    // came between; whatever lay over the conversations gives way to it. (A room the user is in
    // that has not come yet, so soon after signing in, the core finds all the same.)
    val outside by OutsideLinks.waiting.collectAsStateWithLifecycle()
    LaunchedEffect(outside) {
        val link = outside ?: return@LaunchedEffect
        OutsideLinks.waiting.value = null
        closeAccount()
        searching = false
        starting = null
        spaceInfo = null
        details = false
        followLink(link, fromOutside = true)
    }
    if (nowhere) {
        AlertDialog(
            onDismissRequest = { nowhere = false },
            title = { Text(t("Matrix links")) },
            text = { Text(t("This link does not lead to a room, a message or a person.")) },
            confirmButton = { TextButton(onClick = { nowhere = false }) { Text(t("Close")) } },
        )
    }
    joining?.let { asked ->
        key(asked) {
            LinkJoining(client, asked.address, restricted is AccountState.Suspended, onDismiss = { joining = null }) { room ->
                joining = null
                asked.eventId?.let {
                    found = room to it
                    seeks++
                }
                go(room)
            }
        }
    }
    askingCode.takeIf { it }?.let {
        ParentalCodeDialog(
            client,
            onOpened = { now ->
                parental = now
                askingCode = false
                account = true
            },
            onDismiss = { askingCode = false },
        )
    }
    // The theme is the account's: shown as it is kept, and as it changes on another device.
    FollowTheme(client)
    // Locked: nothing else works, and nothing else is shown. Signing out is the way out.
    (restricted as? AccountState.Locked)?.let { locked ->
        AccountLockedScreen(locked.reason) { scope.launch { signedIn.signOut() } }
        return
    }
    CompositionLocalProvider(
        LocalMatrixLinks provides follow,
        LocalParentalLock provides parental.locked,
        LocalSuspended provides (restricted is AccountState.Suspended),
        LocalInvitationReports provides rememberInvitationReports(client),
        LocalPictureRules provides pictureRulesOf(client),
        // Others' pictures asked for one by one: one list for the account (PictureRules.kt).
        LocalMediaAsked provides MediaAsked.of(client),
        LocalPictureSetting provides openPictureSetting,
    ) {
    // (In here: parental control holds for them too.)
    linkedPerson?.let { person ->
        LinkedPerson(client, person, onDismiss = { linkedPerson = null }, onOpenRoom = ::go)
    }
    // The list of conversations: by itself, or beside what is open on a wide window, where the
    // room open beside it is lit.
    val roomsScreen: @Composable () -> Unit = {
        RoomsScreen(
            client,
            rooms,
            sync,
            catchingUp,
            trust,
            onOpen = {
                // (Beside a search, on a wide window, a room chosen in the list ends it.)
                searching = false
                searchFromList = false
                open = it
                details = false
            },
            onAccount = { openAccount(it) },
            onNew = { starting = it.id },
            onSearch = {
                found = null
                search.everywhere = true
                // From the list: conversations by name, first.
                search.tab = SearchTab.CHATS
                searchFromList = true
                searching = true
            },
            space = space,
            onSpace = { space = it },
            onSpaceInfo = { spaceInfo = it },
            made = made,
            selected = open.takeIf { wide },
        )
    }
    // Over what stands in a conversation's place beside a list that is compact or hidden
    // (nothing open, the search): what the list would say over itself, as over a conversation.
    val foldedNotices: @Composable () -> Unit = {
        FoldedListNotices(client, sync, catchingUp, trust, onOpen = ::go, onAccount = { openAccount(it) })
    }
    // Each screen, drawn by whichever of the layers below shows it.
    val screen: @Composable (Showing) -> Unit = { showing ->
        when (showing.kind) {
            // The screen's own way back also calls off a verification that is under way.
            Kind.ACCOUNT -> AccountScreen(
                client,
                trust,
                onBack = ::closeAccount,
                onSignOut = signedIn::signOut,
                parental = parental,
                rooms = list?.rooms.orEmpty(),
                onParental = {
                    parental = it
                    signedIn.shortcuts.refresh()
                },
                // (Counted where the whole list is there: of a part of it, how many is not known.)
                muted = list?.takeIf { !it.hasMore }?.rooms?.count { it.isMuted && it.membership == Membership.JOINED },
                at = accountAt,
            )
            Kind.STARTING -> NewChatScreen(
                client,
                Starting.entries.firstOrNull { it.id == starting } ?: Starting.PERSON,
                spaces = list?.rooms.orEmpty().filter { it.isSpace && it.membership == Membership.JOINED },
                // (None while a list of the user's own is shown in place of the space's rooms.)
                inSpace = space.takeIf { rooms.ownLists.shown == null },
                onBack = { starting = null },
                onOpened = {
                    made += 1
                    go(it)
                },
                onSpace = {
                    starting = null
                    rooms.ownLists.choose(null)
                    space = it
                },
            )
            Kind.SPACE -> SpaceInfoScreen(
                client,
                showing.room!!,
                spaces = list?.rooms.orEmpty().filter { it.isSpace && it.membership == Membership.JOINED },
                onBack = { spaceInfo = null },
                onOpenRoom = {
                    searching = false
                    found = null
                    go(it)
                },
                onVerifying = { openAccount(VERIFYING_PAGE) },
                onChanged = { made += 1 },
                onLeft = { left, departure ->
                    if (open in departure.left) open = null
                    if (departure.spaceLeft) {
                        if (space == left.id) space = null
                        if (spaceInfo == left.id) spaceInfo = null
                        spaceTold.value = Told(t("You left {name}.", "name" to left.name.ifEmpty { t("Unnamed space") }))
                    }
                },
            )
            Kind.DETAILS -> RoomDetailsScreen(
                client,
                showing.room!!,
                onBack = { details = false },
                onLeft = {
                    details = false
                    open = null
                },
                onOpenRoom = ::go,
                onVerifying = {
                    details = false
                    openAccount(VERIFYING_PAGE)
                },
                onJump = { eventId ->
                    found = showing.room!!.id to eventId
                    seeks++
                    details = false
                },
                onThread = { root ->
                    threadTo = showing.room!!.id to root
                    details = false
                },
                startAt = detailsPage,
                onPinned = {
                    pinnedOf = showing.room!!.id
                    details = false
                },
                // Marked as unread, the room is left for the list, where it stays so.
                onMarkedUnread = {
                    details = false
                    open = null
                },
            )
            Kind.SEARCH -> SearchScreen(
                client,
                showing.room,
                search,
                searchPosition,
                rooms,
                onOpenRoom = { roomId ->
                    searching = false
                    searchFromList = false
                    go(roomId)
                },
                onBack = {
                    searching = false
                    if (searchFromList) {
                        searchFromList = false
                        // (Beside the list, a room that is open stays open, as on the web.)
                        if (!wide) open = null
                    }
                },
                onJump = { roomId, eventId ->
                    found = roomId to eventId
                    seeks++
                    if (roomId != open) go(roomId)
                },
                notices = foldedNotices,
            )
            Kind.ROOM -> key(showing.shares) {
                val room = showing.room!!
                // One step back, as from the room without a message gone to: from a find, to
                // the search and its other finds; from anywhere else, out of the room, to the
                // list. A message a link, a file or what is pinned led to goes with the room:
                // it is no screen of its own, to be left first (Android's back is one screen).
                val back = {
                    found = null
                    if (!searching) open = null
                }
                // Beside the list on a wide window, the list is in sight: Back leaves the app from
                // there, as it does from the list (Material's list-detail; the room stays open).
                BackHandler(enabled = !wide || searching, onBack = back)
                RoomScreen(
                    client,
                    room,
                    sync,
                    catchingUp,
                    sought = found?.takeIf { it.first == room.id }?.second,
                    seeks = seeks,
                    threadAsked = threadTo?.takeIf { it.first == room.id }?.second,
                    onThreadOpened = { threadTo = null },
                    pinnedAsked = pinnedOf == room.id,
                    onPinnedOpened = { pinnedOf = null },
                    onBack = back,
                    onDetails = {
                        detailsPage = "info"
                        details = true
                    },
                    onDetailsPage = { page ->
                        detailsPage = page
                        details = true
                    },
                    onSearch = {
                        found = null
                        searchFromList = false
                        // From a conversation: its messages, first.
                        search.everywhere = false
                        search.tab = SearchTab.MESSAGES
                        searching = true
                    },
                    onOpenRoom = ::go,
                    onVerifying = { openAccount(VERIFYING_PAGE) },
                    backToRooms = !wide || searching,
                    listNotices = {
                        if (listFoldedAway()) {
                            ListNotices(trust) { openAccount(it) }
                        } else if (!wide) {
                            VerificationNotice(trust) { openAccount(it) }
                        }
                    },
                )
            }
            Kind.OPENING -> {
                BackHandler(enabled = !wide) { open = null }
                OpeningScreen(onBack = { open = null }, backToRooms = !wide)
            }
            // (On a wide window the list is beside the pane, which holds this then.)
            Kind.LIST -> if (wide) NothingOpen(foldedNotices) else roomsScreen()
        }
    }
    // On a wide window the settings, the screen that starts something and a space's lie over
    // both panes, the whole window, as their dialogs do on the web.
    val over = showing.takeIf { wide && (it.kind == Kind.ACCOUNT || it.kind == Kind.STARTING || it.kind == Kind.SPACE) }
    ListBeside(wide, list = roomsScreen, covered = over != null) {
        AnimatedContent(
            // (On a wide window, what is beside the list: the rest lies over both, below.)
            targetState = if (wide) inPane else showing,
            contentKey = { it.kind to it.room?.id.takeIf { _ -> it.kind == Kind.ROOM } },
            transitionSpec = {
                // Beside the list, one conversation takes the place of another, or of the empty
                // pane, by fading in, as on the web; what lies further in still slides.
                if (wide && initialState.depth <= Kind.ROOM.depth && targetState.depth <= Kind.ROOM.depth) {
                    besideChange()
                } else {
                    // From one room straight to another, or to one that was being waited for, is a
                    // step further in as well.
                    // (In Material's time and with its easing, as a room's details page: Moving.kt.)
                    screenChange(
                        inward = targetState.depth > initialState.depth ||
                            (targetState.depth == initialState.depth && targetState.kind == Kind.ROOM),
                    )
                }
            },
            label = "screens",
        ) { showing -> screen(showing) }
    }
    if (wide) {
        AnimatedContent(
            targetState = over,
            modifier = Modifier.fillMaxSize(),
            contentKey = { it?.kind },
            transitionSpec = { screenChange(inward = targetState != null) using null },
            label = "over both panes",
        ) { shown ->
            // (A surface takes the touches that land on it: none reaches the panes under it.)
            shown?.let { Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) { screen(it) } }
        }
    }
    }
    // The call with the whole screen, over whatever else is open: from when it is started or
    // answered until the way back to its conversation is taken, which leads there.
    val call by Calls.state.collectAsStateWithLifecycle()
    val callScreen by Calls.screen.collectAsStateWithLifecycle()
    val inCall = call
    if (inCall != null && callScreen && inCall.account == client.userId()) {
        val back = {
            Calls.showScreen(false)
            closeAccount()
            searching = false
            found = null
            go(inCall.roomId)
        }
        BackHandler(onBack = back)
        CallScreen(
            client,
            inCall,
            list?.rooms?.find { it.id == inCall.roomId },
            known = list != null,
            onVerifying = {
                back()
                openAccount(VERIFYING_PAGE)
            },
            onBack = back,
        )
    }
    ToastOverAll(spaceTold)
    JoinFailedToast()
}

/** A room that a link led to and the user is not in: asked about before it is joined. */
private data class Joining(val address: String, val eventId: String?)

/** The screens of a signed-in app, and how far in each lies from the list of conversations. */
private enum class Kind(val depth: Int) { LIST(0), OPENING(1), ROOM(1), SEARCH(2), DETAILS(4), SPACE(5), STARTING(5), ACCOUNT(6) }

private data class Showing(val kind: Kind, val room: RoomSummary? = null, val depth: Int = kind.depth, val shares: Int = 0)

/** How long a room that was just made or found is waited for, in milliseconds. */
private const val AWAITED_FOR = 15_000L

private class LastShown {
    var room: RoomSummary? = null
}
