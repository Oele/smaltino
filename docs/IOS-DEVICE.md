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

## Privacy

The physical-device allowlist lives in `ios/SmaltinoUITests/Phone.swift`. Before adding a test, check its interactions with Settings, notifications, media pickers and screenshot capture. A test must restrict queries outside Smaltino to the settings and notifications it needs.

Use `AppTest.shot` for screenshots. It checks that Smaltino is in front and looks for system overlays both before and after the capture. Use the app's delivered-notification view or `Phone.notifications` for Smaltino's notifications. Avoid saving system UI trees or unrelated notification text in failure messages.

`PhoneSiriTests` asks Siri itself to open Smaltino and about Smaltino's messages, and nothing else. It gives Siri its request as recognized speech (`XCUISiriService.activate(voiceRecognitionText:)`), in Siri's own language, which the app reads from iOS (`INPreferences.siriLanguageCode()`) and notes with the device's own languages and region (`siri-status`). It first sends Smaltino to the background and asks Siri to open it by name; whether Smaltino came to the front is kept as a note (`siri-open`), not asserted. It checks what Siri did through the lab server (the message sent, the read receipt) and through the steps the app's intent handlers record in a build for testing (`SiriHeard` in `Siri.swift`, shown to the test by the car lab in `CarLab.swift`), including the messages a search returned to Siri. It takes no screenshot while Siri is up. It reads Siri's screen (`com.apple.siri`) as words only and keeps a line only when it names Smaltino, the test's sender or his words, or is one of Siri's buttons. Any other line is counted, not kept. Siri may answer with web results, which can name people who share the app's name; a line keeps the name only where it is written as the app's (not after a first name) or is the app's own site, and the notes count how many lines came from web results. Each request is tried in a few phrasings. If Siri takes none of them to the app, the test skips and says so in its notes (`siri-read`, `siri-send`). In December 2026 (iOS 27.2) Siri took none of them to the app, in Dutch ("Daar zie ik geen app voor") or, in one control run, in English. Asked to open Smaltino by name, Siri searched the web in both languages. This did not change after the app gave Siri a spoken name and alternative names (`CFBundleSpokenName`, `INAlternativeAppNames`). Siri's index may lag behind a fresh install, and every device run installs the app again, so a separate probe (`testSiriOpensTheAppByNameAWhileAfterItsInstall`) waits after the install before it asks Siri to open the app. It runs only with `SMALTINO_SIRI_OPEN_WAIT=MINUTES[,MINUTES AGAIN]` set for `scripts/ios-device.sh`. In Dutch, Siri still searched the web 11 to 34 minutes after the install. "Open Smaltino" and "Start Smaltino" are also the phrases of the app's App Shortcut (`Shortcuts.swift`). The probe then asks the App Shortcut's phrases that are not Siri's own commands for opening an app, in Siri's language ("Chat met Smaltino", "Berichten in Smaltino"). The `siri-open` notes say whether the App Shortcut ran (its step in `SiriHeard`), apart from whether the app came to the front. With the App Shortcut in the app, Siri in Dutch (iOS 27.2.1, December 2026) ran it for none of these phrases, 11 to 37 minutes after the install. It searched the web for "Open Smaltino" and "Start Smaltino", and showed nothing more than the words it was asked for the other two. With `SMALTINO_SIRI_OPEN_CONTROL=1` as well, the probe is a control for the way Siri is asked: whether Siri opens any app by name when the words are injected. After the same wait it asks, a minute apart, for two of Apple's apps ("Open Instellingen", "Open Klok" in Dutch) and then for Smaltino in a few ways, and notes which of Settings, Clock and Smaltino came to the front (`siri-control-1`…). Of Settings and Clock it checks only that (`XCUIApplication.state`): one that comes to the front is sent away at once with the home button and closed, and nothing in it is read, touched or pictured. In Dutch (iOS 27.2.1, December 2026), 11 to 17 minutes after the install, "Open Instellingen" and "Open Klok" opened Settings and Clock, so the injected words do reach Siri's way of opening apps. "Open Smaltino" and "Smaltino openen" still searched the web. "Open de app Smaltino" showed the two installed apps with the name in theirs, Smaltino and the tests' runner (`SmaltinoUITests-Runner`), apparently as a choice, and opened neither within 15 s. `SMALTINO_IOS_UITESTS_NAME=NAME` for `scripts/ios-device.sh` builds the UI tests as NAME, so the runner on the device is NAME-Runner and no other app has "Smaltino" in its name. `SMALTINO_SIRI_OPEN_PHRASES="A;B;…"` gives the control other phrases. `SMALTINO_SIRI_OPEN_READ=1` signs in first, with one new message from a made-up sender, and after the control asks Siri once to read out the new messages in Smaltino; whether the app's handlers were asked is noted (`siri-read-asked`, `siri-heard`). The probe keeps no picture, not even of the sign-in form. With the runner called `ProbeUITests-Runner` (same day, 11 to 17 minutes after the install), "Open de app Smaltino" opened Smaltino at once, without a choice. "Open Smaltino" and "Smaltino openen" still searched the web, and "Lees mijn nieuwe berichten in Smaltino voor" still reached none of the app's handlers. The runner's name explains the choice, not the web searches or the read-out. On the test device Siri reaches the app's handlers only through the car (`PhoneCarPlayTests`).

The device runner disables XCTest recordings, automatic attachments and failure diagnostics. It copies the allowlisted app screenshots and test notes from the result bundle, then removes the remote bundle. With `SMALTINO_IPHONE_KEEP_RESULTS=1` it first copies the bundle itself, but only when every attachment in it is one of the allowlisted ones. Results in `.lab/ios-device/` include build and test logs, summaries, screenshots and optional gateway or lab access logs. Keep these out of version control and review them before sharing a failure report.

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
