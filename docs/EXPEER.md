# Testing calls with Element X

The interoperability suite exercises MatrixRTC call signalling and messages between
Smaltino and a released Element X Android build. Element X runs on a dedicated
emulator, driven through its UI. Its notifications are delivered by a local ntfy
UnifiedPush distributor. The pinned Element X and ntfy binaries are downloaded
separately and their checksums verified by `scripts/ex-peer.py`.

## Set-up

Start a disposable test homeserver with `scripts/lab.sh start` and create
the [base Android virtual device named `ex`](../README.md#lab-emulators).
`scripts/ex-peer.py setup` starts the dedicated emulator (`ex2`, created
from the base device definition) and the local ntfy server.
`scripts/ex-peer.py install` installs the apps on that emulator.
The wrapper performs both steps before running the suite.

Use test accounts. The login step resets the previous client state and signs
out earlier devices for that test account. The emulator reaches the homeserver
over adb reverse. For calls, use the lab Asaroton with its SFU enabled.
The Synapse test configuration covers messaging.

## Running tests

```sh
scripts/ex-peer-tests.sh asaroton
scripts/ex-peer-tests.sh asaroton gives_up
scripts/ex-peer-tests.sh synapse
```

The optional second argument filters Rust test names. Cases exercise delivery
of messages in both directions, answering and declining calls, hanging up, and
cancelling while the receiver is in the background. The headless core verifies
Matrix signalling. The graphical clients exercise their own call screens.

To test an outgoing call with stable `m.rtc.member`, use an unencrypted room
where an ordinary caller can send that event but cannot write
`org.matrix.msc3401.call.member` state. Open the canonical `m.call#room` slot
and check that the homeserver keeps sticky events as Vermiculatum decides it: Matrix
1.20 or later in `/_matrix/client/versions`, or one of the `org.matrix.msc4354` flags.
Repeat the call in the same room after both parties hang up. Look for an incoming
ring in Element X, wait 15 seconds before answering, and check audio in both
directions. A “Call started” timeline entry alone only confirms the room event.

## Smaltino through ntfy

The same emulator and ntfy server also serve `NtfyTest`, which checks Smaltino's
UnifiedPush support with the released ntfy app as the distributor.
`scripts/test-android.sh` passes the ntfy server to the test when that server answers and
the device has the ntfy app. Without either, the test is skipped:

```sh
ANDROID_SERIAL=emulator-5556 SMALTINO_ANDROID_CLASS=net.oele.smaltino.NtfyTest scripts/test-android.sh
```

The lab Asaroton reaches the ntfy server only at 127.0.0.2, so the test gives the
pusher that gateway address. The lab Synapse cannot reach this machine. Against it,
the test posts the gateway notification itself.

## iOS

`scripts/ex-peer-ios.py` coordinates Element X on Android with the Smaltino iOS
simulator. It signs in a test account, runs the test through `scripts/ios.sh`
and checks that an incoming call cancelled while the iOS app is away does not
ring again when the app returns. The test requires the Android emulator and
a Mac configured for the iOS simulator suite.
