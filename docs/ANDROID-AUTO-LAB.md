# Testing Android Auto

Smaltino tells Android Auto about messages through its notifications: one for each
conversation, a MessagingStyle with who said what, and the actions Reply and Mark as read.
`NotifyTest` checks what the app puts in them. What Android Auto then does with them, on a
car's screen, is tested here: Google's Desktop Head Unit (DHU), a car's screen as a program
on this machine, joined to Android Auto on an emulator of its own, against a lab server
(`scripts/lab.sh`: Asaroton or Synapse).

## What it is made of

- **The emulator `auto`** (adb `emulator-5558`): a Pixel 6 with Android 15, x86_64, as the
  [base AVD `ex`](../README.md#lab-emulators) is defined, but with the system image that has
  Google Play (`system-images;android-35;google_apis_playstore;x86_64`).
  `scripts/android-emulators.sh start auto` makes it the first time and starts it, without a
  window, on the graphics card. It is started only when named, and
  `scripts/test-android.sh` never takes it unless `ANDROID_SERIAL` names it. It needs
  emulator 37.3.10 or later.
- **A Google account** signed in on `auto`: a test account made for this, never a person's
  own. Google Play needs one, and so does Android Auto's voice.
- **Android Auto** (`com.google.android.projection.gearhead`), with its developer settings on:
  "Unknown sources" (a Smaltino build not from Google Play) and its head unit server.
- **The head unit**: `extras;google;auto` from the SDK manager, version 2.0.
  `scripts/auto-dhu.py` starts and drives it.
- **Smaltino**: the dev build for x86_64 (`scripts/build-android.sh --dev --only x86_64`),
  which the test puts on `auto` at the start of each run.

## Setting it up

Done once; this is what it takes when `auto` is made anew.

1. **The SDK's parts**: `sdkmanager --install
   "system-images;android-35;google_apis_playstore;x86_64" "extras;google;auto"`. Then
   `scripts/android-emulators.sh start auto`, with at least 8 GB of memory free (`free -g`).
2. **The Google account**: Settings, Passwords & accounts, Add account, Google (or `adb -s
   emulator-5558 shell am start -a android.settings.ADD_ACCOUNT_SETTINGS`). A password is
   typed with `scripts/auto-dhu.py type-file FILE`, which reads it from a file that only the
   test's user can read and types it on the emulator, so that it is on no command line and
   in no log. Google's welcome page and the Play Store's terms are for the account's owner to
   accept; decline everything optional (backup, payment, offers). A sign-in that asks for
   more (a phone to confirm on, a code) is also the owner's.
3. **Android Auto.** The system image has a stub of it, and Google Play says Android Auto "is
   not compatible with your device" on every emulator. So the app comes from outside Play: a
   copy of the release that Play distributes, as a bundle of split APKs (`.apkm`, a zip) for
   arm64-v8a, which the x86_64 image runs through its ARM translation. Treat the download as
   untrusted: unpack it as a zip into a folder of its own, run nothing in it, and check every
   APK with `apksigner verify --print-certs` against the certificate of the stub in the
   system image (Google's key for Android Auto):
   SHA-256 `1ca8dcc0bed3cbd872d2cb791200c0292ca9975768a82d676b8b424fb65b5295` (its lineage
   also has the older `fdb00c43dbde8b51cb312aa81d3b5fa17713adb94b28f598d77f8eb89daceedf`).
   Refuse anything signed otherwise. Then `adb -s emulator-5558 install-multiple` the split
   APKs (base, `split_config.arm64_v8a`, a language and a density). Keep the files outside
   the repository. Tried with 18.2.664614-release (versionCode 182664614). It never updates
   itself: a newer one is fetched and checked the same way.
4. **Android Auto's first run**: its consent screens, terms and permissions are the account
   owner's to accept. It also needs to read notifications, which a phone asks for when it
   first meets a car. Here it is granted by hand, quoted because the name has a `$`:

   ```sh
   adb -s emulator-5558 shell cmd notification allow_listener \
     'com.google.android.projection.gearhead/com.google.android.gearhead.notifications.SharedNotificationListenerManager$ListenerService'
   ```

   Without it the car shows Android Auto's welcome, which says it needs notification
   access, and stays there.
5. **Developer settings**: Android Auto's settings (`adb -s emulator-5558 shell am start -n
   com.google.android.projection.gearhead/.companion.settings.DefaultSettingsActivity`),
   "Version" at the bottom touched ten times, "OK" to "Allow development settings?". Then
   the menu (⋮), "Developer settings", "Unknown sources" on.
6. **The head unit server**: the menu (⋮), "Start head unit server". It listens on port 5277
   on the phone, and the notification "Head unit server running" says so. It does not
   survive a cold start of `auto`. `scripts/auto-dhu.py server` turns it on through the same
   touches (uiautomator), and `scripts/auto-dhu.py start` does that first where it is off:
   nothing is left to do by hand after a start.
7. **The head unit** wants libc++, which this machine does not have installed:
   `scripts/auto-dhu.py` gives it the NDK's (`LD_LIBRARY_PATH`). It joins the phone over adb
   (`-a`, through `adb forward tcp:5277 tcp:5277`), draws on the shared headless display
   (`~/.local/bin/with-emu-display`), and uses its `default.ini`: a car screen of 800×480,
   touch. It plays what the car says on this machine's default sound output.

## Running it

```sh
free -g                                    # 8 GB or more available
scripts/android-emulators.sh start auto
scripts/build-android.sh --dev --only x86_64
systemd-run --user --unit=smaltino-auto-dhu -p KillMode=process \
  --working-directory="$PWD" "$PWD/scripts/auto-dhu.py" start
LAB_SERVER=asaroton scripts/auto-test.py   # or some of: a b c d e g h i r
LAB_SERVER=synapse scripts/auto-test.py
AUTO_LIGHT=night scripts/auto-test.py b c  # the car in night mode
scripts/auto-dhu.py stop
scripts/android-emulators.sh stop auto
```

The head unit outlives the command that starts it, so it runs in a unit of its own
(`KillMode=process`: the unit's command ends once the head unit is connected, and the head
unit stays). `scripts/auto-test.py` also starts it, and the head unit server, where they are
not running. `scripts/auto-dhu.py status` says whether it is up and connected; `log` shows
what it said; `shot FILE` and `tap X Y` work on the car's screen; `mic FILE.wav` speaks into
the car's microphone; `server [start|stop|status]` is Android Auto's head unit server.

`scripts/auto-test.py` is opt-in: where `auto` is not up, or has no real Android Auto, it
says "auto-test: skipped: …" and why, and ends with 0. Each run puts the APK under test on
`auto` (`install -r`), clears the app, and signs it in as a new lab user (ole). Other lab
users (Pam, Quinn) write to him through the server's API: a conversation of two, a group of
three ("Weekend plans"), and "Notices", where ole may read but not write. The run turns
smaltino's notifications on as a person would (the room list's "Turn on", then Android's
"Allow"), which also keeps it connected in the background. Use disposable lab accounts
only. What a run saw is kept in `.lab/auto/run-TIME-SERVER/`: the car's screen at each step
(`car-NN-*.png`), Android Auto's log of the run (`android-auto.log`), the recordings of what
the car said (`*.wav`), and, on a failure, the phone's screen and notifications. They can
hold the conversations under test.

### The cases

- **a**: Pam writes; the message pops up on the car's screen: a heads-up ("Pam", "Tap to
  read aloud", with "Play aloud", "Reply" and "Mute").
- **b**: "Play aloud" on it: Android Auto reads the conversation out and then marks it as
  read through smaltino's "Mark as read". The server has ole's read receipt at the message,
  and the notification is gone from the phone. Then the Assistant asks whether to answer:
  "no".
- **c**: an answer from the car. "Play aloud", then "yes" when the Assistant asks whether to
  answer (a WAV into the car's microphone), then "see you at five". It shows the answer with
  "Cancel" and "Send" and asks once more; "Send" is touched. The answer must arrive in the
  room, from ole.
- **d**: the fault seen in a real car on 2026-11-22: a message that came seconds after an
  answer from the car, in that same conversation, did not pop up; one a minute later did.
  Right after c, Pam writes again `AUTO_D_DELAY` seconds (4) after the touch on "Send", and
  the message must pop up. When it does not, the test tries again a minute later and says
  whether that one did.
- **e**: "Show in notifications: Name only", set in smaltino's settings as a person does.
  The phone's notification, which is what Android Auto is given, says who wrote and "New
  message" and never the words. It pops up, "Play aloud" reads that out, and the read receipt
  reaches the server.
- **g**: the group of three. Pam, Quinn and Pam write; the group's notification is one
  conversation named "Weekend plans", with the messages in order. The car pops it up under
  the room's name, reads the four messages as one conversation, and an answer from the car
  arrives in the group.
- **h**: read on another device of ole's. The notification goes from the phone within
  seconds. The test also says what the car's notification list (the bell on its rail) does
  with it.
- **i**: an answer from the car that the server refuses, in "Notices". The phone must say
  "Your answer was not sent". The test says what the car showed and said meanwhile.
- **r**: "Reply" on the heads-up. Android Auto must start a reply (`directReplyMessage`).
  The test says whether the Assistant then listened.

At the end, Android Auto's warnings about smaltino's notifications ("No semantic reply
action found", "No semantic mark-as-read action found", "MessagingStyle has no messages")
are matched to what smaltino put up or took away in the second before each (Android's event
log). A warning that only a message's notification can have drawn fails the run.

### How the car is seen

Android Auto draws the car's screen on displays of its own that uiautomator does not see.
The test reads the car three ways:

- Android Auto's log on the phone. A heads-up is a window it attaches
  (`CAR.WM.CW: HUN.onWindowAttached`). Reading out is `GH.Assistant.Controller:
  readMessage`, with the number of messages, and "Reply" is `directReplyMessage`. Each time
  the Assistant listens is `GH.CarMicRecorder: Start new recording`. After each voice session
  `GH.AssistantUtils` logs what happened in it, such as
  `ASSISTANT_TO_GEARHEAD_OPEN_MICROPHONE`.
- The head unit's screenshots. The places to touch are found in them, not fixed for one
  screen size. A heads-up is a row of buttons on a dark card, the first ("Play aloud")
  filled in Android Auto's light blue; "Reply" is the next in that row. "Send" on the
  Assistant's card is filled in the same blue. The notification list opens from the right
  end of the rail along the bottom. Day and night mode look the same there. A heads-up
  can come first as a small card in the column on the right, with two round buttons, and
  widen within a second or two into the bar across the top. The wide bar has "Mute" where
  the small card had its play button. So the test touches only buttons that stay in the
  same place across two screenshots. A touch that lands on "Mute" mutes that conversation
  in Android Auto. After that the car pops up nothing more from it, and its row in the
  notification list shows the bell crossed out in a light circle. Touching that circle
  again unmutes it.
- What the car says. The head unit plays it on this machine's default sound output, and the
  test records that output's monitor (`parec`). It keeps the recordings and says how many
  seconds were sound; no words are made of them.

## Results

2026-12-20: Android Auto 18.2.664614 on `auto` (Android 15, emulator 37.3.10), head unit
2.0, smaltino's dev build of that day. Two whole runs on each lab server in day mode, and
cases a, b, c, g and r once more in night mode:

| Case | Asaroton | Synapse | Night (Asaroton) |
|---|---|---|---|
| a heads-up | passed 2 of 2 | passed 2 of 2 | passed |
| b read out, marked as read | passed 2 of 2 | passed 2 of 2 | passed |
| c answer by voice | passed 2 of 2 | passed 2 of 2 | passed |
| d message right after an answer | passed 2 of 2 | passed 2 of 2 | |
| e name only | passed 2 of 2 | passed 2 of 2 | |
| g group of three | passed 2 of 2 | passed 2 of 2 | passed |
| h read on another device | passed 2 of 2 (the car keeps it) | passed 2 of 2 (the car keeps it) | |
| i refused answer | passed 2 of 2 | passed 2 of 2 | |
| r Reply on the heads-up | passed 2 of 2 (no microphone) | passed 2 of 2 (no microphone) | passed (no microphone) |

The first two night runs failed from case b or c on: their touches came while a heads-up
widened, and muted the conversation (see "How the car is seen"). The test now waits for
the buttons to stay put.

What the car did:

- a: the heads-up comes about a second after Pam sends.
- b: the read receipt arrives, and the phone's notification goes, within seconds of the
  reading.
- c: the answer arrived as "see you at 5:00" or "see you at 5:00 a.m." (the Assistant writes
  "five" as a time).
- d: Pam's message 4 s after the touch on "Send" popped up. **The fault seen in the car is
  still not reproduced here.**
- e: with name only, the car was given "Pam: New message" and read that out: about 2 s of
  speech before it asked whether to answer, where b's two messages took about 7 s.
- g: the heads-up is titled "Weekend plans"; the car read the four messages as one
  conversation, and the answer ("see you at 10:00") arrived in the group.
- h: the phone's notification went within a second. **The car's notification list kept the
  conversation**, with "Play aloud" and "Reply" still offered. It also keeps conversations
  that were read and answered in the car. Android Auto logs "MessagingStyle has no messages"
  when a notification goes. The copy of a removed notification that Android hands to
  listeners has lost its messages, and that is what Android Auto parses then. Whether a real
  car keeps them too is not known from this lab.
- i: the phone said "Your answer was not sent" with the server's refusal. **The car showed
  nothing of it**: no heads-up, only a short sound after "Send". The driver is not told.
- r: Android Auto starts a reply, but the Assistant never opens the microphone: it speaks
  for about 3.5 s and ends the reply after about 7 s. Its log then says it could not find
  the app's name for the package, and that the account has not opted in to Gemini. The
  test therefore answers through "Play aloud", which asks whether to answer after reading.
- Warnings: "No semantic reply action found" and "No semantic mark-as-read action found"
  came after the group summary that Android itself puts up once smaltino has two
  notifications ("Smaltino stays connected" and a message), and after "Your answer was not
  sent". Neither is a message, and neither should have those actions. "MessagingStyle has no
  messages" came each time a message's notification was taken away. No message's
  notification drew a warning.

2026-12-03, the first run of the lab: a to d passed in four runs, with `AUTO_D_DELAY` 0, 1,
2 and 4. Messages came 2.1 to 4.6 s after "Send" and popped up each time.

## Limits

- **It is not a car.** The phone is an emulator, joined to the head unit over adb instead of
  a USB cable or Wi-Fi. Android Auto is an arm64 build running through translation. Timings
  are those of this lab.
- **Voice is the weak part.** The Assistant takes espeak's WAVs and writes what it heard,
  but not always, so the answering cases try up to three times, each with a message of its
  own. The last question ("send it?") is not taken spoken, so the test touches "Send", as a
  driver may. "Reply" on the heads-up does not listen here (case r). Whether it does in a car
  is not known from this.
- **No words from the recordings**: what the car said is measured in seconds of sound only.
- **Android Auto from outside the Play Store** does not update itself. Google can still
  change behaviour on its servers: the Assistant's answers come from there, and Gemini is
  taking its place in Android Auto.
- **Google's account and its screens** are the account owner's: a sign-in that asks for more,
  or new terms, stops the work until the owner has answered.
- The car's screen shows "Google Maps needs location access" where the map would be: the
  emulator gives Maps no location. It does not matter for messages.
- Only the default car (800×480, touch) has been tried, in day and night mode. The places
  touched are found on the screen, so other sizes (`scripts/auto-dhu.py start --config
  default_720p`) should work, but have not been run.
