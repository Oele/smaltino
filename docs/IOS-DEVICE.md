# iOS UI tests on a physical device

Use a **dedicated, disposable test device** to check behaviour that the simulator cannot reproduce, such as a push notification arriving on the lock screen. These tests install the app with its distribution bundle ID and launch it with `--forget-everything`. This replaces any existing Smaltino installation and clears its accounts and keys. Use lab accounts and media.

## Setup

1. Connect the device to a Mac with Xcode, pair it, enable Developer Mode and check that `xcrun devicectl list devices` lists it. The unattended lock-screen tests need a lab device which XCTest can wake without entering a passcode.
2. Connect the Mac, the device and the lab server to the same trusted test network. During a run, `scripts/lab-lan.sh` exposes the local Matrix server and lab proxy to that network. It rewrites localhost discovery URLs and forwards WebSockets. The app and its UI test runner need Local Network access. The runner may enable its own Local Network switch in Settings.
3. Set `SMALTINO_MAC` to the build machine's SSH alias and `SMALTINO_IPHONE` to the name shown by `devicectl`. The latter selects the physical device that the test build can overwrite.
4. Sign the app, its extensions and the test runner with development provisioning profiles for the test device. `scripts/ios-device-signing.sh` creates a certificate request on the Mac and installs the issued Apple Development certificate in a dedicated keychain. Follow the script's instructions to complete the request in Apple's developer portal. Automatic provisioning uses the App Store Connect credentials configured for `scripts/publish-ios.sh`.
5. Run the preflight check before a suite.

```sh
scripts/ios-device.sh check
scripts/ios-device.sh test asaroton ChatTests
scripts/ios-device.sh test synapse ChatTests
```

With no class or method filter the runner executes the tests cleared for the device. The device build claims the project's links to rooms (`applinks:links.smaltino.org`) unless `SMALTINO_IOS_APP_LINKS=0` is set, so `PhoneLinkTests` can check that iOS hands `https://links.smaltino.org/#/…` to the app. The build log lists the signed app's associated domains. `SMALTINO_IOS_APPLE=local` enables the optional local push gateway for tests that use Apple's sandbox. A gateway URL can also be supplied. Tests lock and wake the device and may grant permissions to the app and runner.

## Notification filtering

Apple granted the managed entitlement `com.apple.developer.usernotifications.filtering` ("Notification (NSE) Filtering") for the notification service extension's App ID, `net.oele.smaltino.notifications`, and it is enabled on that App ID in the developer portal. With it the extension shows nothing at all for a push that the app would not show. This covers what parental control does not allow, a message deleted before it could be read and the other cases listed in `ios/Shared/NotificationFilter.swift`, which also match what Android does. Without the entitlement such a push arrives as a bare "New message". A push the extension cannot check, for example before the first unlock or after a failure or timeout, still arrives as "New message".

Every build claims the entitlement by default: simulator builds (`scripts/ios.sh`), device builds (`scripts/ios-device.sh`) and release builds (`scripts/publish-ios.sh`). `scripts/ios-nse-entitlements.py` writes the extension's entitlements to `ios/generated/SmaltinoNotifications.entitlements` and tells the extension and the UI tests whether the build claims the entitlement (`Filtering.claimed`, `Build.notificationFiltering`). If signing has a profile without the entitlement, it fails with a message that names `com.apple.developer.usernotifications.filtering`. In that case either enable the capability on the App ID or build with `SMALTINO_IOS_NSE_FILTERING=0`. That build shows those pushes as "New message" again. `scripts/ios-device.sh` writes `the extension is signed with notification filtering: yes|no` to its build log and fails if the signature does not match the setting. `scripts/publish-ios.sh --export-only` lists each part's entitlements.

```sh
SMALTINO_IOS_APPLE=local scripts/ios-device.sh test asaroton NotificationFilterTests
SMALTINO_IOS_NSE_FILTERING=0 scripts/publish-ios.sh   # only while the profile lacks it
```

## Call screen

A ring that comes while the app is not in front is shown by iOS's own call screen (CallKit). The extension reads the push and hands the ring to the app with `CXProvider.reportNewIncomingVoIPPushPayload`, which iOS allows with the same filtering entitlement, so a build with `SMALTINO_IOS_NSE_FILTERING=0` has rings as notifications. No other entitlement and no VoIP push certificate is needed; the app declares the background mode `voip`. The simulator has no call screen: `SystemCallTests` play it with a stand-in there, and `PhoneCallScreenTests` use the real one on a device, with Apple's sandbox.

```sh
SMALTINO_IOS_APPLE=local scripts/ios-device.sh test asaroton PhoneCallScreenTests
```

The tests read what the extension, the app and iOS said to each other from the app's own note (`call-screen-told`, in builds for testing). `--no-call-screen` gives rings as notifications, for the tests of those.

## Privacy

The physical-device allowlist lives in `ios/SmaltinoUITests/Phone.swift`. Before adding a test, check its interactions with Settings, notifications, media pickers and screenshot capture. A test must restrict queries outside Smaltino to the settings and notifications it needs.

Use `AppTest.shot` for screenshots. It checks that Smaltino is in front and looks for system overlays both before and after the capture. Use the app's delivered-notification view or `Phone.notifications` for Smaltino's notifications. Avoid saving system UI trees or unrelated notification text in failure messages.

`PhoneCallScreenTests` asks of iOS's call screen only whether it says the made-up name of the test's caller and has its buttons, and touches those only where it does. It takes no picture of it.

`PhoneSiriTests` reads Siri's screen as words only and takes no picture while Siri is up; see Siri below.

The device runner disables XCTest recordings, automatic attachments and failure diagnostics. It copies the allowlisted app screenshots and test notes from the result bundle, then removes the remote bundle. With `SMALTINO_IPHONE_KEEP_RESULTS=1` it first copies the bundle itself, but only when every attachment in it is one of the allowlisted ones. Results in `.lab/ios-device/` include build and test logs, summaries, screenshots and optional gateway or lab access logs. Keep these out of version control and review them before sharing a failure report.

## Siri

`PhoneSiriTests` asks Siri itself to open Smaltino and about Smaltino's messages, and nothing else. It gives Siri its request as recognized speech (`XCUISiriService.activate(voiceRecognitionText:)`, so Siri's own speech recognition is skipped), in Siri's own language, which the app reads from iOS (`INPreferences.siriLanguageCode()`) and notes with the device's own languages and region (`siri-status`). It first sends Smaltino to the background and asks Siri to open it by name; whether Smaltino came to the front is kept as a note (`siri-open`), not asserted. It checks what Siri did through the lab server (the message sent, the read receipt) and through the steps the app's intent handlers record in a build for testing (`SiriHeard` in `Siri.swift`, shown to the test by the car lab in `CarLab.swift`), including the messages a search returned to Siri. Each request is tried in a few phrasings. If Siri takes none of them to the app, the test skips and says so in its notes (`siri-read`, `siri-send`).

It takes no screenshot while Siri is up. It reads Siri's screen (`com.apple.siri`) as words only and keeps a line only when it names Smaltino, the test's sender or his words, or is one of Siri's buttons. Any other line is counted, not kept. Siri may answer with web results, which can name people who share the app's name; a line keeps the name only where it is written as the app's (not after a first name) or is the app's own site, and the notes count how many lines came from web results.

Siri's index may lag behind a fresh install, and every device run installs the app again, so a separate probe (`testSiriOpensTheAppByNameAWhileAfterItsInstall`) waits after the install, with the app alone in front, before it asks Siri anything. It runs only with `SMALTINO_SIRI_OPEN_WAIT=MINUTES[,MINUTES AGAIN]` set for `scripts/ios-device.sh`. A minute apart, it asks Siri to open the app by name and then gives Siri the App Shortcut's phrases (`Shortcuts.swift`) that are not Siri's own commands for opening an app ("Chat met Smaltino", "Berichten in Smaltino" in Dutch). The `siri-open` notes say whether the App Shortcut ran (its step in `SiriHeard`), apart from whether the app came to the front. More settings for `scripts/ios-device.sh`:

- `SMALTINO_SIRI_OPEN_CONTROL=1` makes the probe a control for the way Siri is asked: whether Siri opens any app by name when the words are injected. After the same wait it asks for two of Apple's apps ("Open Instellingen", "Open Klok" in Dutch) and then for Smaltino in a few ways, and notes which of Settings, Clock and Smaltino came to the front within 15 s (`siri-control-1`…). Of Settings and Clock it checks only that (`XCUIApplication.state`): one that comes to the front is sent away at once with the home button and closed, and nothing in it is read, touched or pictured.
- `SMALTINO_SIRI_OPEN_PHRASES="A;B;…"` gives the control other phrases.
- `SMALTINO_SIRI_OPEN_READ=1` signs in first, with one new message from a made-up sender, and after the control asks Siri once to read out the new messages in Smaltino; whether the app's handlers were asked is noted (`siri-read-asked`, `siri-heard`). The probe keeps no picture, not even of the sign-in form.
- `SMALTINO_IOS_UITESTS_NAME=NAME` builds the UI tests as NAME. The runner that every XCTest run installs is then NAME-Runner rather than `SmaltinoUITests-Runner`, and no other app on the device has "Smaltino" in its name.

### What Siri did (December 2026)

The tests ran on the test device with iOS 27.2 and 27.2.1. Siri's language was Dutch (nl-NL), and English in two runs. The app is allowed to use Siri. It declares the three messaging intents it handles (`INIntentsSupported`: send, search and set attribute), has Dutch example phrases (`AppIntentVocabulary.plist`), gives Siri a spoken name and alternative names (`CFBundleSpokenName`, `INAlternativeAppNames`) and has an App Shortcut. The waiting probe asked 11 to 37 minutes after the install; `PhoneSiriTests` itself asks a few minutes after it.

- **Through CarPlay, Siri does use the app.** Touching a conversation in the CarPlay Simulator makes Siri ask the app's handlers for that conversation's unread messages, read them out and mark them as read (`PhoneCarPlayTests`, below). Siri in Dutch leaves out the words of a message it takes for English and says only the sender: `INMessage` has no way to tell Siri a message's language. This is the only way in which Siri reached the app's handlers on the test device.
- **Requests that name Smaltino never reached the app.** Siri was asked, as text, to read out the new messages, to send an answer and to mark them as read "in Smaltino" ("Lees mijn nieuwe berichten in Smaltino voor", "Stuur een bericht naar Tom met Smaltino: ik kom eraan", "Markeer mijn Smaltino-berichten als gelezen", other phrasings and their English counterparts), with an unread message waiting. None of the app's handlers was asked. In Dutch, Siri answered "Daar zie ik geen app voor" or showed nothing more than the words, asked a yes-or-no question that named neither the app nor the message, or offered to open Apple's Messages. In English it also offered Messages, and it made a message draft that did not name Smaltino (the probe did not send it).
- **An Intents extension did not change that.** An experimental build, not merged, moved the three intents to an Intents app extension (`com.apple.intents-service`, with the intents in its `IntentsSupported`) and no longer declared them in the app. In two Dutch runs, 11 to 22 minutes after the install, Siri reached the extension for no request, not even its `handler(for:)`. A test signal sent along the same path was seen, so a step of the extension's would have shown. The experiment signed the extension without the app group, which does not bear on whether Siri chooses it.
- **"Open Smaltino" was a web search.** "Open Smaltino" and "Smaltino openen" in Dutch, and "Open Smaltino" and "Open the Smaltino app" in English, gave web results from smaltino.org, and the app did not come to the front. In the one run with the runner renamed, the Dutch "Open de app Smaltino" opened the app at once. With the runner still called `SmaltinoUITests-Runner`, Siri listed both apps, apparently as a choice, and opened neither within 15 s. The runner's name explains that choice, not the web searches or the requests above: with the runner renamed they failed in the same way. The web searches were the same before and after the app gave Siri its spoken name and alternative names.
- **The injected words do reach Siri's way of opening apps.** As controls, "Open Instellingen" and "Open Klok" opened Settings and Clock within 2 s in Dutch. In two runs, one Dutch and one English, Clock did not come to the front within 15 s, while Siri did act on the other words of those runs.
- **The App Shortcut never ran.** Siri in Dutch ran it for none of its phrases ("Open Smaltino", "Start Smaltino", "Chat met Smaltino", "Berichten in Smaltino"). It searched the web for the first two and showed nothing more than the words for the others.
- **Spoken, Siri does not recognise the name.** Asked aloud by hand rather than by a test, in Dutch and in English, Siri heard the name differently each time ("small tino", "smile tino"), searched the web for "tino" or "smino", or answered that there is no app called "smile Tino". In the same session, "Open Clock" and opening another installed app by name worked.

These findings were reported to Apple through Feedback Assistant in December 2026 (FB26097069): the routing of requests that name the app, the spoken name, and the lack of a language for a message that Siri reads out.

## CarPlay Simulator

Xcode 27 has no separate CarPlay Simulator app. It is a plug-in of Xcode's Device Hub (`Xcode.app/Contents/Applications/DeviceHub.app`). It acts as a car on a USB cable, so it needs the cabled test device, not a simulator:

1. Open Device Hub (`open -a /Applications/Xcode.app/Contents/Applications/DeviceHub.app`). If no window is open, choose File → New Window.
2. Select the test device in the sidebar.
3. Choose Device → CarPlay Simulator, or right-click the device and choose CarPlay Simulator. A window called "CarPlay Simulator - NAME" opens and connects to the device. The toolbar's Connected/Disconnected button connects or disconnects it.

Notes:

- If nothing opens and the log shows `com.apple.CarPlaySimulator:Plugin failed to get device`, restart Device Hub with Device Hub → Quit and Keep Simulators Running. A Device Hub that was started before the device was plugged in does not find it.
- Siri in the CarPlay Simulator uses the Mac's microphone, so Device Hub needs Microphone access in Privacy & Security. Without it, touching a conversation starts Siri, the session fails (`AirPlay Session Failed … -10879`, CoreAudio `Could not find default device`) and the device leaves CarPlay.
- The car's screen has no accessibility elements. Drive it with clicks in the window and take pictures with `screencapture -l WINDOW_ID`, which captures only that window.
- What Siri says in the car comes out of Device Hub. To hear it, record Device Hub's sound (ScreenCaptureKit, audio of one app) and write it down with whisper.cpp. Digital silence (-90 dB) in a read-out marks words Siri left out.
- Give Siri only test sound: make a virtual input (BlackHole 2ch) the Mac's default input. In December 2026 Siri's input did open on it after a Device Hub restart, and TCC allowed Device Hub the microphone. Siri still heard nothing that `say -a "BlackHole 2ch"` played into it. Words for Siri go in through the session test instead (`siri TEXT`, `XCUIDevice.siriService`). Siri then answers in the car, but it cannot be answered back by voice.
- Siri in the CarPlay Simulator draws over the car's screen. Take no pictures while it is there.

`PhoneCarPlayTests` keeps Smaltino signed in to the lab during a CarPlay session. It sets up conversations with unread messages and then waits. `scripts/carplay-session.py` asks for a session and controls it while the test waits. For example, it can send a message from one of the other accounts, lock or wake the device, or say something to Siri on the device. It also reads what the app's CarPlay list shows. The test starts the app with `--ask-siri` and answers iOS's question with OK, if iOS still has to ask whether Siri may use the app. Without a session request the test skips at once.

```sh
scripts/carplay-session.py asaroton hold 60
scripts/ios-device.sh test asaroton PhoneCarPlayTests   # holds until the session ends
scripts/carplay-session.py asaroton send tom kiln "The kiln is at 900 degrees."
scripts/carplay-session.py asaroton state car-items
scripts/carplay-session.py asaroton siri "Stuur een bericht naar Tom Baker met Smaltino"
scripts/carplay-session.py asaroton end
```

## Running on a shared Mac

The runner serializes physical-device runs and waits for conflicting builds and scheduled suites. Device builds use a separate remote checkout. `scripts/ios-device.sh forget` removes that checkout. Development and release builds use different APNs environments; the device test build requests the sandbox.
