# Testing Android Auto

Smaltino sends conversation notifications with Reply and Mark as read actions.
`NotifyTest` checks the app's notification data. To exercise the car interface,
run the Desktop Head Unit (DHU) from the Android SDK against Android Auto and
a local Asaroton test homeserver.

## Setting it up

1. Create the [base AVD named `ex`](../README.md#lab-emulators). Install the
   matching Android 35 Google Play emulator image and the head unit with
   `sdkmanager "system-images;android-35;google_apis_playstore;x86_64" "extras;google;auto"`.
2. Run `scripts/android-emulators.sh start auto`. The test harness uses the
   dedicated `auto` emulator and its adb serial `emulator-5558`. Use a separate
   test account if Google Play requires sign-in.
3. Install Android Auto on the emulator. Enable notification access, turn
   on Android Auto developer settings, and allow apps from unknown sources
   so the local Smaltino build can supply its notifications. Start the head
   unit server from Android Auto settings after each emulator restart.
4. Start the lab with `scripts/lab.sh start` and build Smaltino with
   `scripts/build-android.sh --dev --only x86_64`.

## Running the tests

Run `scripts/auto-test.py` for the whole suite, or pass case letters to run individual
cases, e.g. `scripts/auto-test.py a`. The harness uses `scripts/auto-dhu.py` to
control the head unit. Run the tests on disposable lab accounts. Notification
text, UI hierarchy dumps and screenshots can contain the conversations under test.
