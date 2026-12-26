# Interface style

Smaltino uses the same component names and design tokens on web, Android and iOS.
When changing a screen, start with the corresponding component in each app. For
example, a room and its last message use a two-line `ListRow`. A menu action uses
a compact row. A checkbox row exposes one labelled checkbox to a screen reader.

| Platform | List row | Spacing, corners, motion and elevation |
|---|---|---|
| Web | [ListRow.tsx](../web/src/ListRow.tsx) | [CSS tokens](../web/src/tokens.css) |
| Android | [ListRow.kt](../android/app/src/main/kotlin/net/oele/smaltino/ui/ListRow.kt) | [Kotlin tokens](../android/app/src/main/kotlin/net/oele/smaltino/ui/Tokens.kt) |
| iOS | [ListRow.swift](../ios/Smaltino/ListRow.swift) | [Swift tokens](../ios/Smaltino/Tokens.swift) |

## Text and colour

Use the theme's roles for text, surfaces, selected items and errors. The timeline
and composer have their own conversation colours. The default palette uses dark
text on white by day and light text on black by night. Other palettes supply their
own colours for the conversation. Pair each text or icon colour with its intended
background. Use the user's chosen typeface and text size. Tabular figures keep a
timestamp or count steady as its digits change.

What an empty field shows of what goes in it is in on-surface-variant on all three apps,
4.5:1 or more on its ground. On iOS a field is given it as its prompt (`Text.quiet`,
[Fields.swift](../ios/Smaltino/Fields.swift)), and named for VoiceOver by its label, which a
field with a prompt does not say of itself: iOS's own grey for it, in which a field without
a prompt shows its title, was 1.7:1 to 2.4:1 on a form's row. A system alert's field keeps
iOS's own. The rows of a form on a sheet of its own (`Asked`) are solid in smaltino's own
theme too, iOS's row colour (`solidRows`, Looks.swift): at half height iOS draws the sheet
as glass, and its rows there let through what lies under it, the prompt 4.5:1 in dark over
the account's screen.

Destructive actions use the theme's error colour on all three apps. On iOS that
includes `role: .destructive` buttons the app draws (`DangerWords`); iOS's own red
remains only in system alerts and menus. Text on iOS's glass bar buttons uses
`glassAccent` (`onGlass()`): the accent, lightened in its own hue until it reaches
4.5:1 on the lightest glass grey seen by night (`glass` in
[pairs.json](../scripts/theme/pairs.json)). Where iOS itself writes white on the
accent (its calendar's chosen today), the accent there is `accentUnderWhite`: the
accent, darkened in its own hue until white holds 4.6:1 on it (`white` in
pairs.json), used only while that white is drawn. A form's day (the export's, the
search's) is a field of the app's own (`DateField`) that opens that calendar: its words
stay in the words' colour, where iOS's compact date picker wrote them in the calendar's
accent while it was open.

iOS's bordered buttons (what matters beside or under the main thing: Verify, Send this
place, Try again) are `.borderedPrimary` ([Buttons.swift](../ios/Smaltino/Buttons.swift)):
the accent's words on a solid, quiet grey of the theme's own that every theme holds the
accent to at 4.5:1 or more. On a page, a sheet or a card that grey is surface-container-high;
on the conversation's ground, the conversation's surface-container-high; on a message, the
conversation's own ground. iOS's own `.bordered` tinted its ground with the accent over
whatever lay under it, which left the words at 3.0 to 4.4:1, by night and by day (a voice
message's speed, a picture that waits, Verify, Use Face ID; ThemesTests measures each in
every look). It stays only on the viewer's black, outside the theme as the picture is, where
its words are white (a video's Try again, 12.7:1 or more). Android's outlined buttons
(Material's, their words in on-surface-variant) and the web's (the accent's words) have no
ground of their own, and the grounds they stand on hold their words. A picture or video
that waits to be asked for says so in the accent's words on all three, as a voice
message's speed beside it does: iOS's bordered button, Android's outlined one with its
words in the accent, the web's dashed box; its name under it in on-surface-variant.

The accent's words (a link, a voice message's speed, a picture that waits) hold 4.5:1 or
more on every ground a message can have, the ground of one that names the user and of one a
search led to included: where they fell short there (3.97:1 on Nord's mention ground,
4.31:1 on Dracula's), the ground moves and not the accent ([pairs.json](../scripts/theme/pairs.json)).
On the web a button lays a layer of its words' colour over its ground while hovered (8%,
Material's state layer) and another while pressed (10%, over the hover's where the pointer
is on it too). Under them its words are `--hover-<name>` and `--pressed-<name>`: their
colour moved in its own hue until it holds 4.55:1 under those layers on each ground it
stands on (`states` in pairs.json: a little to spare, as browsers round the layer). That is
so for the accent's words (a text button, an outlined one, a voice message's speed, the open
tab, a picture that waits), the error colour's (a danger text button, a row that takes
someone out) and a warning and an error banner's actions (an info banner's are the
accent's). Under the layers the accent itself fell to 3.5:1 hovered and to 3.75:1 pressed,
the error colour to 3.37:1 and a banner's action to 3.39:1 pressed. Where no tone of a
banner's words holds on its ground (Nord's warning banner, pressed), the ground moves
instead, on all three platforms.

Use short sentences and the same words for the same action across the three apps.
Label buttons with the action in sentence case, such as “Set up recovery”. End
feedback such as “Link copied.” with a full stop. Use “device” when the same text
can appear on a phone or computer. Keep emoji for messages and reactions.

## Large text

At the accessibility sizes of text, words that the design holds to a line or two wrap
instead of being cut short. At those sizes a line holds a word or two, and what is cut
off is lost. Below them nothing changes. All three apps draw the line at the same place:

| Platform | Accessibility size | Where |
|---|---|---|
| iOS | `dynamicTypeSize.isAccessibilitySize`: AX1 to AX5 | [LargeText.swift](../ios/Smaltino/LargeText.swift) |
| Android | a font scale of 1.45 or more | [LargeText.kt](../android/app/src/main/kotlin/net/oele/smaltino/ui/LargeText.kt) |
| Web | a root font size of 1.45 × 16 px or more, marked as `data-large-text` | [textSize.ts](../web/src/textSize.ts) |

Each measure includes the app's own text size on top of the device's or browser's. iOS's
usual sizes end at 1.35 times the default and AX1 begins at 1.65. Android's usual font
scales end at 1.3; Android 14 adds 1.5, 1.8 and 2. The app's “Larger” and “Largest”
(1.125 and 1.25 on Android and the web) are one and two of iOS's steps. A threshold of
1.45 matches iOS for every combination: 1.3 with “Larger” (1.46) is AX1 on iOS, and 1.15
with “Largest” (1.44) is still iOS's largest usual size. The web uses the same factor.

At those sizes:

- Names, titles, banners, error reasons, setting rows, buttons and the rows of a list wrap
  as far as they need. A banner's actions are never wider than the banner: their words
  wrap too.
- What stands beside words never squeezes them to a letter or two a line. A button at the
  end of a row moves under the row's words, where they begin: on Android and the web where
  beside them a word of the row would break, on iOS unless each of the row's lines fits
  beside it unwrapped. A setting's switch stands under its words always, in all three, where
  they begin, its words the whole width (the owner's choice, 2026-12-11): beside it, words
  that fitted stood in a narrow column, one setting's switch beside its words where the next
  one's stood under them, and on the web, where the switch grows with the text, beside
  “Effects” it left “E”, “ff”. On the web a theme's swatch goes under where beside it a word
  would break, as it grows with the text there. So does whatever else stands at a row's end in words, a room's time and
  badge or someone's role: on the web and Android where beside it a word of the row would
  break, on iOS at every accessibility size, the smallest of which, AX1, is already 1.65
  times the usual text (beside its time “Mosaic workshop” was “Mosa”, “ic”, “works”, “hop”
  on the web, “Glazing masterclass” “masterclas”, “s” on Android, and on iOS at AX5
  “Glazin”, “g”, its time “11:28A”, “M”); and so, in all three, do the two answers of a call
  that rings, together, where they begin (a caller's “Bartholome”, “w” on the web,
  “Bartholo”, “mew” on iOS); on the web the × of the card of what is answered too, and on
  iOS that × goes over the card's words, at its top right, where they then take its whole
  width (“Bartholome”, “w”). (iOS measures a ring's words and the card's heading one by
  one, and for a row's button its lines; what is known at a row's end it does not measure.)
  A preview of what was said, which breaks where it must (a link), has no say in it. A
  drawing or a small control stays beside them. iOS's drawings at a row's start and end (a
  box to tick, a choice, a drawing) grow with the text, and their frame grows with them, so
  that the 16 points between them and the words stay (the tick of “Select all” touched its
  words).
  Buttons side by side that do not fit go one under the other (the profile's “Change name”
  and “Change picture” on Android; how many devices are chosen and the way to sign them out,
  in iOS's bar under the list; a room left's “Forget” and “Join again” in all three, where
  side by side iOS had “Verget”, “en” and “Opni”, “euw”, “deeln”, “emen” in Dutch at AX5; an invitation's answers, the tools over a picture looked at,
  a message's actions, as many to a line as fit, on the web, where one's own six reached past
  a device's conversation at 200 %; Android and iOS offer them in a sheet, a row each). The
  attach panel puts as many of its round buttons to a line as fit whole, two at least,
  rather than four that share the width (“Formatt”, “ing” on the web, “Forma”, “tting” on
  Android, “Format…”, made smaller, on iOS). On iOS a word of a name that is wider than half
  the line even so is made smaller, on one line, as before, rather than broken. The
  reactions one touch away over a message's actions, six emoji and the way to more in equal
  shares of the sheet's width, grow on iOS only as far as its largest usual size, as a
  drawing does: at AX5 each emoji filled its share and touched the next.
- A name of one word that is wider than the line, as a Matrix ID often is, goes to a line of
  its own in the conversation and breaks where it reaches the line's end, in a line of who
  came and went (“You invited …”) and over a message, rather than being cut off. A word that
  fits on a line is not broken. Android's and iOS's text breaks such a word of itself; the
  web's does where `overflow-wrap: anywhere` says so (at any size there), which a line of who
  came lacked: at 200 % “You invited”, “bartholomewvermeerm” ran past the conversation's edge.
- The message box keeps room for its words. On the web, whose buttons grow with the text,
  the words take a line of their own in the box, with the plus and the emoji under them at
  its foot, at its start and its end. Android's and iOS's buttons keep their size, and the
  words keep their room beside them (“Message…” fits there at 2.0 and at AX5). On iOS the
  card of what is answered or corrected, over the words, is no higher than 104 points at
  those sizes, its words scrolling within it, cut through the middle of a line so that it
  shows there is more: at AX5, with the keyboard up and a room's name of three lines in the
  band that then stood under the bar, a name of two lines over its message left 27 points of the box's words
  in sight (the card's × under its words, 5), and now 54 are.
- Tabs that share the width scroll sideways instead, each as wide as its name (the
  account's on Android, as the web's already do; the web's groups of emoji too). On
  Android this holds at every size of text, wherever a name would not fit its share whole
  (`TabsThatFit`, Tabs.kt, as Material's tab layout does in its "auto" mode): in Dutch the
  account's “Instellingen” was cut to “Instellinge” in a quarter of a 411 dp screen at the
  usual size, and the reactions' three (“Alles 128”) from 1.15 times that size on a 280 dp
  one. The web's share a narrow dialog only as far as their names let them, and scroll
  beyond that.
  Segmented choices become chips, one for each choice, the chosen one ticked, that go whole
  to the next line where they do not fit.
  A segment's share of the width broke their words on Android, iOS cut them short (“Lar…”
  for both “Larger” and “Largest”), and on the web the appearance's four reached past the
  account dialog's edge (“Dar”, “La”). The web draws the same buttons as chips, so that the
  one with the focus keeps it as the size changes. A chip's words wrap where it alone is
  wider than the line, on Android and the web, rather than being cut short.
- A dialog's spacing keeps its usual measures. Android's and iOS's spacing is in dp and
  points, which the size of text leaves as they are; the web's is in rem and grows with it,
  so a dialog there sets it back to its usual measures in px, and its margins from the
  window's edges too: the padding of a device's dialog and of its cards took half its width
  at 200 %, and “Account” and “Conversations” broke in two. On the web a dialog's title
  stands beside its × where the whole of it fits there on one line, and under the × where it
  does not, with the dialog's width, as iOS's large title stands under its sheet's bar;
  Android's dialogs have no ×. Beside the ×, which grows with the text there, “Leave Mosaic
  workshop?” broke as “workshop”, “?”.
- On the web the layout goes by the window's width in the page's own size of text (container
  queries on the window, whose rem is the root's; a media query's is the browser's size
  alone), so that text twice as large lays a window out as one half as wide is at the usual
  size. One pane at a time below 44rem: the list's 21 and a conversation of 23, some 50
  characters of its text to a line, at any size of text. A panel beside the conversation
  covers it below 60rem, and a message's actions come over it, not beside it, below 40rem.
  At 200 % a desktop's window of 1200 shows one pane at a time, as one of 600 does at the
  usual size: laid out by the browser's 16 px, the list took more than half of it and left
  the conversation a few words to a line.
- The bar over a conversation is one row, in all three, as at the usual sizes (the owner's
  choice, 2026-12-11): the way back, the room's picture, its name on one line, cut short
  where it is long, and “More” (⋯) at its end. “More” holds what the bar holds at the usual
  sizes, in its order: the pinned messages (Android and the web, where the bar has them),
  the call and the search; and the room's info, apart, at its end. The line under the name is left out; the name still leads to the room's
  info. On iOS the bar's text is at most at iOS's largest usual size, as iOS's own bars cap
  theirs; held, the name is shown large and whole. (The name and the line under it wrapped,
  in a band under the bar on iOS and Android and on a line of their own in the bar on the
  web: bar and band took a third of a device's screen.) Other bars' titles keep one line.
  On iOS, where a sheet's bar also holds its answer, a title that has no room beside it
  (“Add packs from a link” beside “Join and add”; in Dutch at the usual size already) stands
  whole at the head of the page instead (`HeadTitle`), as the question over leaving a space
  does.
- A conversation of two has two buttons for a call, by voice (the receiver) and by video (the
  camera), in the place of the one: in its bar, in its “More” and at the head of its info, and
  the same two on a person's page. Where the bar has no room for them beside the picture and
  the least of the name, they go into “More” together, at the usual sizes of text too, never
  one without the other.
- A preview of what was said keeps three lines: a room's last message in the room list, a
  thread in the room's threads and under its message, and the message a reply quotes (over
  the message box too, while the answer is written, whose heading wraps). The whole is a
  touch away, and a list whose rows grew without end would show one room to a screen. iOS's
  accessibility audit lets these, and fields of one line, be cut short; it fails on anything
  else that is.
- Link previews, pinned messages and a room's topic in its preview keep the limits they
  already have.

The web's walk through its screens (web/e2e/screens.spec.ts, with `A11Y=1` or `SHOTS=1`)
is taken a second time with the text at 200 %, and measures each screen of a device's width
for these: no word broken over two lines that would fit between where its words begin and
the edge of what it stands in, nothing past the edge of its dialog, panel or window
sideways but in what scrolls sideways, and nothing cut short but what this section lets be.

## Layout and interaction

- Reserve room for images and previews while they load. A typing indicator,
  reaction or read receipt should keep the message being read in place.
- Use the short motion token for a change of state, medium for content appearing
  inside a screen and long for a screen transition. Respect reduced motion and
  keep status changes readable when animation is disabled.
- Give a small icon a generous hit area. Aim for 48 CSS pixels on a coarse
  pointer, 48 dp on Android and 44 pt on iOS. Preserve keyboard focus on web,
  Material press feedback on Android, and native navigation and sheets on iOS.

Compare changes on the actual screen in light and dark themes. Run
[scripts/check-design.py](../scripts/check-design.py) for spacing, radii and iOS
roles, and [scripts/check-theme.py](../scripts/check-theme.py) for text and
control contrast and palette agreement across platforms.
