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

## Privacy

The physical-device allowlist lives in `ios/SmaltinoUITests/Phone.swift`. Before adding a test, check its interactions with Settings, notifications, media pickers and screenshot capture. A test must restrict queries outside Smaltino to the settings and notifications it needs.

Use `AppTest.shot` for screenshots. It checks that Smaltino is in front and looks for system overlays both before and after the capture. Use the app's delivered-notification view or `Phone.notifications` for Smaltino's notifications. Avoid saving system UI trees or unrelated notification text in failure messages.

The device runner disables XCTest recordings, automatic attachments and failure diagnostics. It copies the allowlisted app screenshots and test notes from the result bundle, then removes the remote bundle. With `SMALTINO_IPHONE_KEEP_RESULTS=1` it first copies the bundle itself, but only when every attachment in it is one of the allowlisted ones. Results in `.lab/ios-device/` include build and test logs, summaries, screenshots and optional gateway or lab access logs. Keep these out of version control and review them before sharing a failure report.

## Running on a shared Mac

The runner serializes physical-device runs and waits for conflicting builds and scheduled suites. Device builds use a separate remote checkout. `scripts/ios-device.sh forget` removes that checkout. Development and release builds use different APNs environments; the device test build requests the sandbox.
