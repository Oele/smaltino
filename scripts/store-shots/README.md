# Store and website screenshots

Marketing screenshots of Smaltino on the web, Android and iOS, for smaltino.org, Google Play and
the App Store: taken from the real apps, signed in to a made-up demo account on the **lab**
asaroton (never a production server), in light and dark. One command per platform:

| Command | What it makes | Takes |
| --- | --- | --- |
| `scripts/store-shots/web.sh` | `web/desktop/` (1440 × 900 at 2×) and `web/mobile/` (390 × 844 at 3×) | the desktop's test locks; a Vite of its own on port 5381 |
| `scripts/store-shots/android.sh` | `play/phone/` (1080 × 2160) | the desktop's test locks and emulator-5554's |
| `scripts/store-shots/ios.sh [6.9\|6.3\|ipad]…` | `appstore/iphone-6.9/` (1320 × 2868), `appstore/iphone-6.3/` (1206 × 2622), `appstore/ipad-13/` (2064 × 2752) | a turn on the Mac per size (`.lab/ioslock/tools/ios-slot.sh`) |
| `scripts/store-shots/play.sh` | `play/feature-graphic.png` (1024 × 500, no alpha) and `play/icon-512.png` | nothing |
| `scripts/store-shots/site.sh [INBOX]` | `site/web-desktop/`, `site/web-mobile/`, `site/android/`, `site/ios/`: every picture at most 1600 px; with `INBOX`, a choice of them copied there with a `README.md` (file, what it shows, date, alternative text) | nothing |

Everything lands in `.lab/storeshots/DATE/` (or `$STORE_SHOTS_OUT`), as PNG; the App Store's
without alpha. `STORE_SHOTS_NO_BUILD=1` skips the build step of `web.sh` and `android.sh` where
the app is built already. Each run also leaves `world-NAME.json` and `world-NAME.log` there: the
demo world it was taken in.

## The demo world

`crates/smaltino-core/examples/store_shots.rs` makes it, with the core itself (so that it is
end-to-end encrypted as the apps are), each run anew, under fresh account names (`maya42`: a lab
server keeps every account it ever had):

- nine invented people (Maya, whose account is pictured, Leo, Inês, Sam, Noor, Priya, Jonas, Tomás,
  Ana), most with a picture of their own: drawings from `assets/*.svg` (a sunflower, a wave, a cat…);
- **Weekend in Lisbon**, an encrypted group: photos (drawings, and our own
  `deploy/smaltino.org/mozaiek.webp`), a reply, reactions, a poll about dinner with votes, and a
  voice message at the end;
- conversations of two with Leo and Noor, a **Book club** with a thread of four replies under a
  message, reactions and a mention, a **Family** group and **Climbing Tuesdays**;
- **Riverside Commons**, a space with three public rooms (Community garden, with a photo,
  Tool library, Saturday market);
- unread messages in the first rooms of the list, and everyone else's read marks.

It goes in two steps. First the people and the rooms, and recovery for Maya (her recovery key goes
into the world's JSON). Then, once the app's device has signed in and has been verified with that
key (the run's test does both, and pictures the verified state), everything is said, so that the
app reads each message as it comes, with no grey shield of a key from the backup.

No real people, brands, testers or host names, and no maps. The times shown are a morning's: the
apps are put in a time zone where it is about 9:40 when the world is said (`morning_zone` in
`lib.sh`), to go with the 9:41 of the status bars.

## The pictures, per platform

Each run pictures, in light and dark: `01-room-list` (on the desktop and the iPad: the list beside
the Lisbon group), `02-conversation` (the Lisbon group), `02-poll` (desktop: the poll),
`03-thread` (the book club's thread), `04-sign-in` (the form as it first comes) and `05-security`
(the device verified with the recovery key). No call: a call screen with nobody's camera on
says little.

- **Web** (`web/e2e/storeshots.spec.ts`, Chromium): a desktop's window and a device's, both
  signed in; the device's room list is pictured before either opens a room.
- **Android** (`android/.../StoreShotsTest.kt`): on emulator-5554, set to 1080 × 2160 for the run
  (Google Play takes no side longer than twice the other) and to the system's demo mode (9:41,
  full battery and Wi-Fi, no notifications); both are put back afterwards (`wm size reset`, demo
  mode off), and the app is taken off the emulator.
- **iOS** (`ios/SmaltinoUITests/StoreShotsTests.swift`): through `scripts/ios.sh test` on
  simulators of this checkout (iPhone 18 Pro Max, iPhone 18 Pro, iPad Pro 13-inch (M5)), their
  status bar set with `simctl status_bar … override` (9:41, full). Light or dark is the app's
  own setting, given as it starts (`-brightness`): the simulator's appearance, set from the
  test, does not reach the app's windows. So the test goes through the screens in a pass of
  each, the room list pictured in both before a room is opened. Afterwards, `scripts/ios.sh
  forget` (and with `SMALTINO_IOS_DEVICE="iPhone 18 Pro Max"` and `"iPad Pro 13-inch (M5)"`) takes
  them off the Mac.

Look at every picture before it is used: a half-loaded picture, a toast or a keyboard can slip in.
