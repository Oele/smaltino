package net.oele.smaltino.ui

import androidx.compose.foundation.layout.size
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * One set of drawings for the buttons that are an action rather than an answer: the same
 * lines as the web client's (web/src/Icon.tsx), of one weight on a 24 by 24 grid. A button
 * that asks for a decision ("Create room", "They match") keeps its words; but for a ring's
 * answers and leaving a call, which are drawn as a telephone's are.
 */
enum class Drawing(private val lines: String) {
    Back("m15 18-6-6 6-6"),
    // At the end of a row that leads to a page behind it (ListRow.kt): Back the other way.
    Onward("m9 6 6 6-6 6"),
    Down("m6 9 6 6 6-6"),
    Search(circle(11f, 11f, 7f) + "M20 20l-4-4"),
    // An open book: the community rules.
    Book("M12 7v14M12 7a4 4 0 0 0-4-4H3v15h6a3 3 0 0 1 3 3M12 7a4 4 0 0 1 4-4h5v15h-6a3 3 0 0 0-3 3"),
    Invite(circle(9f, 8f, 4f) + "M2 21v-1a6 6 0 0 1 6-6h2a6 6 0 0 1 6 6v1M19 8v6M16 11h6"),
    Leave("M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9"),
    // A telephone's handset, and the same put down: for answering and joining a call, and for
    // declining one and leaving it (as the web's, and iOS's phone.fill / phone.down.fill).
    Phone("M5 3L8.5 3L10 7.5L8 9.5A12 12 0 0 0 14.5 16L16.5 14L21 15.5L21 19A2 2 0 0 1 19 21A17 17 0 0 1 3 5A2 2 0 0 1 5 3Z"),
    HangUp("M21.73 13.22L19.6 15.34L15.95 13.52L15.95 11.09A10.32 10.32 0 0 0 8.05 11.09L8.05 13.52L4.4 15.34L2.27 13.22A1.72 1.72 0 0 1 2.27 10.78A14.62 14.62 0 0 1 21.73 10.78A1.72 1.72 0 0 1 21.73 13.22Z"),
    Call("M4 6h9a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2ZM15 10l6-3v10l-6-3"),
    Account(circle(12f, 8f, 4f) + "M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1"),
    Lock("M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2ZM8 11V7a4 4 0 0 1 8 0v4"),
    // The same open, its shackle lifted out on one side: a room that is not encrypted.
    LockOpen("M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2ZM8 11V7a4 4 0 0 1 7.9-1"),
    // A globe: a room anyone may join.
    Public(circle(12f, 12f, 9f) + "M3 12h18M12 3c2.3 2.4 3.5 5.4 3.5 9s-1.2 6.6-3.5 9c-2.3-2.4-3.5-5.4-3.5-9s1.2-6.6 3.5-9Z"),
    Edit("M13 20h8M16.5 3.6a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"),
    Close("M18 6 6 18M6 6l12 12"),
    // The key that takes away what stands before the cursor.
    Backspace("M21 5H8.5L2 12l6.5 7H21a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1ZM17 9.5l-5 5M12 9.5l5 5"),
    // A paper clip, as Material's "attach file" but upright.
    Microphone("M12 2a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3ZM5 11a7 7 0 0 0 14 0M12 18v4"),
    MicrophoneOff("M12 2a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3ZM5 11a7 7 0 0 0 14 0M12 18v4M4 3l16 18"),
    Poll("M5 20V12M12 20V4M19 20v-6"),
    Report("M5 22V4M5 4h13l-2.5 4L18 12H5"),
    Photo("M4 7h3l2-2h6l2 2h3a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1ZM12 16a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z"),

    // The system's picker of photos and videos (the attach panel's Gallery): a picture in its
    // frame, a sun over a hill. The same on the web and iOS.
    Gallery("M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM21 15l-4.5-4.5L5 20" + circle(9f, 9.5f, 1.75f)),
    CameraOff("M4 6h9a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2ZM15 10l6-3v10l-6-3M3 3l18 18"),
    Send("M21.5 12 4.5 4.5 8 12l-3.5 7.5ZM8 12h6"),
    Save("M20 6 9 17l-5-5"),
    // What can be started from the list's "+": a room, a space (rooms
    // side by side), and joining one.
    Plus("M12 5v14M5 12h14"),
    Minus("M5 12h14"),
    Place("M12 21s-7-6.2-7-12a7 7 0 0 1 14 0c0 5.8-7 12-7 12Z" + circle(12f, 9f, 2.5f)),
    Locate(circle(12f, 12f, 7f) + circle(12f, 12f, 2f) + "M12 2v3M12 19v3M2 12h3M19 12h3"),
    Room("M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2Z"),
    Space("M5 4h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM15 4h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM5 14h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1ZM15 14h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1Z"),
    Join("M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4M10 17l5-5-5-5M15 12H3"),
    // What the room's info leads to: its people, its files, its settings.
    People("M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M9 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM22 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8"),
    File("M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8Zm0 0v5h5M9 13h6M9 17h6"),
    Settings("M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1M15 4v4M9 10v4M17 16v4"),
    Sticker("M14 3H7a4 4 0 0 0-4 4v10a4 4 0 0 0 4 4h10a4 4 0 0 0 4-4v-7ZM14 3v4a3 3 0 0 0 3 3h4M8.5 14.5s1.2 1.5 3.5 1.5 3.5-1.5 3.5-1.5M9 10.5h.01"),
    Emoji(circle(12f, 12f, 9f) + "M8 14.5s1.5 2 4 2 4-2 4-2M9 9.5h.01M15 9.5h.01"),
    /** A raised hand, in a call. */
    Hand("M7 14V6.5a1.5 1.5 0 0 1 3 0V11M10 11V4.5a1.5 1.5 0 0 1 3 0V11M13 11V5.5a1.5 1.5 0 0 1 3 0V11M16 11V8.5a1.5 1.5 0 0 1 3 0V15a7 7 0 0 1-7 7h-.4a7 7 0 0 1-5.4-2.6L3.4 15.9a1.6 1.6 0 0 1 2.4-2.1L7 15"),
    Gif("M9.2 9.7a3.7 3.7 0 1 0 .5 4.6v-2.1H7.3M13.2 8.4v7.2M16.8 15.6V8.4h4.4M16.8 12h3.4"),
    Pin("M12 17v5M9 3h6l-1 6 3 3v2H7v-2l3-3Z"),
    Play("M7 4v16l13-8Z"),
    Stop("M6 6h12v12H6Z"),
    Pause("M8 5v14M16 5v14"),
    Speaker("M11 5 6 9H2v6h4l5 4ZM15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14"),
    SpeakerOff("M11 5 6 9H2v6h4l5 4ZM22 9l-6 6M16 9l6 6"),
    Chat("M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2ZM8 8h8M8 12h5"),
    Open("M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6M15 3h6v6M10 14 21 3"),
    Arrange("M4 6h16M7 12h10M10 18h4"),
    // A bell, and the same struck through: how much is heard of a room, at the head of its info
    // (as the web's "bell" and "bell-off").
    Bell("M6 9a6 6 0 0 1 12 0c0 6 2.5 8 2.5 8h-17S6 15 6 9M10 21h4"),
    BellOff("M8.5 4.1A6 6 0 0 1 18 9c0 2.6.5 4.5 1 5.8M17 17H3.5S6 15 6 9c0-.8.1-1.5.4-2.2M10 21h4M3 3l18 18"),
    // A clock with the hand turned back: what was said before, shared with whoever is asked
    // in (MSC4268), on a room's info and on such a message (as the web's "history").
    History("M3 12a9 9 0 1 0 2.6-6.4L3 8M3 3v5h5M12 7v5l3 2"),
    // Over a picture or video by itself, and at the head of a room's info.
    Share(circle(18f, 5f, 3f) + circle(6f, 12f, 3f) + circle(18f, 19f, 3f) + "M8.6 13.5l6.8 4M15.4 6.5l-6.8 4"),
    // As the web's "info": the details of a picture or video by itself.
    Info("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM12 16v-5M12 8h.01"),
    Help("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3M12 17h.01"),
    Mail("M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1ZM3.5 6.5 12 13l8.5-6.5"),
    Download("M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3"),
    // The formatting bar's: a letter T, then each mark as it shows (as on the web).
    Format("M5 6h14M12 6v13M8 19h8"),
    Bold("M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z"),
    Italic("M10 5h8M6 19h8M14 5l-4 14"),
    Underline("M7 4v7a5 5 0 0 0 10 0V4M6 20h12"),
    Strike("M5 12h14M16 7.5C15.5 6 14 5 12 5c-2.5 0-4 1.3-4 3 0 1.5 1 2.4 3 3M8 16.5c.5 1.5 2 2.5 4 2.5 2.5 0 4-1.3 4-3 0-.8-.3-1.5-1-2"),
    Code("M9 8l-4 4 4 4M15 8l4 4-4 4"),
    Link("M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"),
    Quote("M5 5v14M10 8h9M10 12h9M10 16h6"),
    Bullets("M10 6h10M10 12h10M10 18h10M5 6h.01M5 12h.01M5 18h.01"),
    Numbers("M10 6h10M10 12h10M10 18h10M4 5l1.5-1v5M4 14.5c0-1 .7-1.5 1.5-1.5S7 13.5 7 14.3c0 1.2-3 2-3 3.7h3"),
    // A screen on its foot, as the web's "screen": showing one's own in a call.
    Screen("M5 4h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM8 20h8M12 16v4"),
    TurnCamera("M4 7h3l2-2h6l2 2h3a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1ZM9 13a3 3 0 0 1 5.2-2M15 13a3 3 0 0 1-5.2 2M14 9v2h-2M10 17v-2h2"),
    // A picture by itself turned a quarter the other way round and this way: an arrow round,
    // as the web viewer's bar draws them (Viewer.tsx), on this grid.
    TurnLeft("M5.4 12.6a6.75 6.75 0 1 0 1.95-5.4L4.5 9.9M4.5 4.8v5.1h5.1"),
    TurnRight("M18.6 12.6a6.75 6.75 0 1 1-1.95-5.4L19.5 9.9M19.5 4.8v5.1H14.4"),
    // A shield: the account vouches for a device, or does not.
    Verified("M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10ZM9 12l2 2 4-4"),
    Unverified("M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10ZM12 8v4M12 16h.01"),
    // A painter's palette: how the app looks, in the settings.
    Palette("M12 3a9 9 0 0 0 0 18c1.4 0 2.2-1 2.2-2.1 0-1.5-1.2-1.8-1.2-3 0-1 .8-1.7 1.9-1.7H17a4 4 0 0 0 4-4C21 6.2 17 3 12 3ZM7.5 12h.01M9.5 7.8h.01M14.5 7.5h.01"),
    // The same shield bare, for who may do what in a room ("Roles & permissions"); and a
    // number sign, for what a room is called by the server (its ID).
    Shield("M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z"),
    Hash("M4 9h16M4 15h16M10 3 8 21M16 3l-2 18"),
    // What can be done with a message, as the web's menu of it draws them: answered, copied
    // (also by the button in a block of code, Formatted.kt), sent on, deleted.
    Reply("m9 14-5-5 5-5M4 9h10a6 6 0 0 1 6 6v4"),
    Forward("m15 14 5-5-5-5M20 9H10a6 6 0 0 0-6 6v4"),
    Copy("M9 9h10a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V10a1 1 0 0 1 1-1ZM16 9V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"),
    Delete("M3 6h18M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6M10 11v6M14 11v6"),
    // What can be done about a room in the list's sheet of it (not on the web yet): kept as a
    // favourite (a star), put aside (down the list), marked read (a bubble with a tick) and
    // as not read yet (a bubble with a dot at its corner).
    Favourite("M12 3.2l2.4 6.1 6.5.4-5 4.2 1.6 6.3-5.5-3.5-5.5 3.5 1.6-6.3-5-4.2 6.5-.4Z"),
    LowPriority("M4 6h9M4 12h6M4 18h6M18 5v14M14.5 15.5 18 19l3.5-3.5"),
    Read("M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2ZM8.5 10l2.5 2.5 4.5-4.5"),
    Unread("M13 3H5a2 2 0 0 0-2 2v16l4-4h12a2 2 0 0 0 2-2v-5" + circle(19f, 5f, 2.5f)),
    // A room the user muted, in its row of the list: a bell struck through (the web's "bell-off").
    Muted("M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10 21a2 2 0 0 0 4 0M3 3l18 18"),
    // A filter that leaves nothing (the room list's empty page): lines shorter one under another.
    Filter("M4 7h16M7 12h10M10 17h4"),
    // A window with a pane down its start: how the list shows beside the conversation, and
    // the way to show it again where it is hidden (the web's and iOS's "sidebar").
    Panel("M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM9 4v16"),
    // What a row of the settings does (not on the web yet): a key, for a password or a
    // recovery key; a device of one's own, to verify with; once more from the start, for a new
    // identity; and up, to a newer version of a room.
    Key(circle(7.5f, 15.5f, 4.5f) + "M10.7 12.3 21 2M17 6l3 3M14.5 8.5l2 2"),
    // What a hidden field holds, shown or hidden again (Fields.kt): an eye, and the eye struck
    // through, as the web's.
    Eye("M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z" + circle(12f, 12f, 3f)),
    EyeOff("M9.9 5.2A9.6 9.6 0 0 1 12 5c6.4 0 10 7 10 7a17 17 0 0 1-2.4 3.3M14.1 14.1a3 3 0 0 1-4.2-4.2M17.5 17.5A10 10 0 0 1 12 19c-6.4 0-10-7-10-7a17 17 0 0 1 4.5-5.5M2 2l20 20"),
    Device("M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2ZM11 18h2"),
    Again("M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5"),
    Upgrade("M12 19V5M5 12l7-7 7 7"),
    // More of the same, as the web's "more": three dots, each a circle so small that the
    // stroke fills it (the lines here are all of one weight).
    More(circle(5f, 12f, 0.6f) + circle(12f, 12f, 0.6f) + circle(19f, 12f, 0.6f)),
    // At the start of a banner (Banner.kt): no connection (a wave struck through), and
    // something that went wrong (a triangle with a mark in it).
    Offline("M5 12.6a10 10 0 0 1 3.3-2.1M2 8.8a15 15 0 0 1 4.3-2.7M10.7 5.1A15 15 0 0 1 22 8.8M16.7 10.9A10 10 0 0 1 19 12.6M8.5 16.4a5 5 0 0 1 7 0M12 20h.01M2 2l20 20"),
    Warning("M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0ZM12 9v4M12 17h.01"),
    ;

    val image: ImageVector by lazy {
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).addPath(
            pathData = PathParser().parsePathString(lines).toNodes(),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 1.8f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        ).build()
    }
}

/** A circle as the two arcs a path needs for it. */
private fun circle(x: Float, y: Float, r: Float): String = "M${x - r} ${y}a$r $r 0 1 0 ${2 * r} 0a$r $r 0 1 0 ${-2 * r} 0Z"

/**
 * A button that is a drawing, of 24 as a row's drawings are. [label] is what it does: its name
 * for a screen reader, and what shows after a long press on it, or when a pointer rests on it.
 * [filled] is the composer's main action (send, record, save), and nothing else's. [selected],
 * where it is given, makes it a drawing that is switched on or off (one's screen in a call):
 * on, it stands on the tonal ground, and a screen reader hears it as chosen.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DrawnButton(
    drawing: Drawing,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    filled: Boolean = false,
    selected: Boolean? = null,
) {
    val said = if (selected != null) modifier.semantics { this.selected = selected } else modifier
    TooltipBox(
        positionProvider = TooltipDefaults.rememberPlainTooltipPositionProvider(),
        tooltip = { PlainTooltip { Text(label) } },
        state = rememberTooltipState(),
    ) {
        val drawn = @Composable { Icon(drawing.image, contentDescription = label, modifier = Modifier.size(24.dp)) }
        if (filled) {
            FilledIconButton(onClick = onClick, enabled = enabled, modifier = said) { drawn() }
        } else {
            // (One button, on or off, that only changes its ground: as Material's tonal one.)
            val colors = if (selected == true) {
                IconButtonDefaults.iconButtonColors(
                    containerColor = MaterialTheme.colorScheme.secondaryContainer,
                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                )
            } else {
                IconButtonDefaults.iconButtonColors()
            }
            IconButton(onClick = onClick, enabled = enabled, colors = colors, modifier = said) { drawn() }
        }
    }
}
