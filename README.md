# Smaltino

Smaltino is a Matrix chat app for the web, Android and iOS. Use an existing Matrix
account to send messages, share photos and make calls across homeservers.
A *smaltino* is a piece of coloured glass used in a mosaic.
[Project website](https://smaltino.org/) · [Open the web app](https://app.smaltino.org/)

| Component | Implementation |
|---|---|
| Shared client | Rust on top of the Matrix Rust SDK in `crates/smaltino-core` |
| Web | React and TypeScript in `web/`, with WebAssembly bindings in `crates/smaltino-web` |
| Android | Jetpack Compose in `android/`, with Kotlin bindings from `crates/smaltino-ffi` |
| iOS | SwiftUI in `ios/`, with Swift bindings from `crates/smaltino-ffi` |
| SDK patches | The vendored crates and their local changes are described in [the vendor notes](vendor/README.md) |

See the [feature comparison](docs/FEATURES.md) for what each app supports and the
[architecture guide](docs/ARCHITECTURE.md) for how the clients share code.
The [interface style guide](docs/STYLE.md) describes the design conventions
shared by the three apps. Integration tests run against
[Asaroton](https://github.com/Oele/asaroton) and Synapse.

## Build and run

The web build uses Rust with the `wasm32-unknown-unknown` target, `wasm-bindgen-cli`
at the exact version pinned in `crates/smaltino-web/Cargo.toml`, `rsync`, Node and pnpm.
Cargo fetches the [Vermiculatum](https://github.com/Oele/vermiculatum) revision pinned in `Cargo.lock`.

To run the Asaroton test homeserver, use Linux with a C compiler (`cc`). The
launcher builds a network guard and checks that it is loaded via `/proc`.
Install the Asaroton binary at `/usr/local/bin/asaroton` or set `ASAROTON_BIN`
to its absolute path. Install `psql` and provide a local PostgreSQL role with
login and `CREATEDB` privileges. Set `LAB_PG` to its connection URI without a
database name or trailing slash (default `postgres://asaroton:asaroton@127.0.0.1`).
The launcher creates the disposable `smaltino_lab` database. The Synapse and
authentication-service tests also need Docker.

```sh
scripts/lab.sh start        # throwaway asaroton on http://localhost:38008, open registration
scripts/build-web.sh        # web packages, WebAssembly and TypeScript definitions (--dev: faster, bigger)
(cd web && pnpm dev)        # development server on http://localhost:5173
```

To try a production build against an existing homeserver, run `scripts/run-web.sh`
and open `http://localhost:4780`. As published, it takes a server over HTTPS only, or one on
this computer (`localhost`, 127.0.0.0/8, `::1`); so do Android's release build and iOS's
Release builds, while development and test builds take plain HTTP too.

Make yourself two users with `scripts/lab.sh user ada` and `scripts/lab.sh user grace`, and
sign in with server `http://localhost:38008`. "New chat" starts a conversation with the
other one.

There is a second lab server, Synapse, on port 38009. Every `scripts/lab.sh` command takes
`LAB_SERVER=synapse` to mean that one, and all tests run against whichever server
`SMALTINO_LAB_URL` names. Running the same tests against both tells a server bug from a client
bug: see "Testing" in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

Install the browsers once with `(cd web && pnpm install && pnpm exec playwright install chromium firefox)`.
Run individual checks from the repository root.

```sh
scripts/check.sh            # format, lint, type check, then all tests against both servers
                            # (a failed test runs once more alone: "flaky" if it passes then)
scripts/loop.sh             # all tests many times over against asaroton, on a frozen copy
scripts/soak.sh             # the same at night's length against both servers; report in .lab/soak/
scripts/build-bindings.sh   # Kotlin bindings of the core into target/bindings/kotlin
SMALTINO_LAB_URL=http://localhost:38008 cargo test -p smaltino-core --test lab   # core only, no UI
LAB_SERVER=synapse scripts/lab.sh start
SMALTINO_LAB_URL=http://localhost:38009 cargo test -p smaltino-core --test lab   # same, on Synapse
SMALTINO_LAB_URL=http://localhost:38008 cargo test -p smaltino-core --test faults   # the core behind
                            # scripts/lab-proxy.py, which makes chosen requests go wrong
(cd web && pnpm exec playwright test)                 # browser end-to-end tests
(cd web && SMALTINO_E2E_BROWSER=firefox pnpm exec playwright test)   # the same in Firefox
(cd web && SHOTS=1 pnpm exec playwright test screens) # screenshots into .lab/shots/
```

## Hosting the web app

After `scripts/build-web.sh`, `(cd web && pnpm build)` puts the web app in `web/dist`: static
files for any web server, served over HTTPS. The browser talks to each user's homeserver
directly, so nothing is proxied. [deploy/chat.cluephone.org.conf](deploy/chat.cluephone.org.conf)
is the nginx site of the copy at chat.cluephone.org, with the Content-Security-Policy and the
caching the app expects.
[deploy/app.smaltino.org.conf](deploy/app.smaltino.org.conf) serves the same files at a second
address, without a preset server; `scripts/install-app-site.py` puts it on the host (run as
root; a preview unless given `--apply`).

Put an optional `config.json` beside `index.html` to set up your copy:

```json
{ "default_server": "example.org" }
```

- `default_server`: the server the sign-in form suggests, as a server name or an address.
  A browser that has signed in before gets the server it used last instead. Without it, the
  field starts empty.

Every setting is optional. The app reads the file once each time the page loads, from the
same origin, checked with the server rather than taken from the browser's cache, so a change
counts from the next load. A missing file, a file that is not JSON or a setting of the wrong
type counts as no setting, and the app shows no error for it. The repository has no
`config.json`: each host writes its own. (`map.json`, which the build puts beside
`index.html` from `web/public`, says where map tiles come from.)

`scripts/publish-web.sh` publishes `.lab/web/config.json` (or the file `SMALTINO_WEB_CONFIG`
names) as the site's `config.json` where there is one, and none otherwise.

## Android

For Android, `scripts/build-android.sh` compiles the core for phones (64-bit ARM) and for
the emulator (x86-64), generates its Kotlin bindings and packs both into the app in
`android/`. It takes minutes from nothing and is not part of `scripts/check.sh`. Needed on
top of the above:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
sdkmanager "platforms;android-37.0" "build-tools;36.0.0" "ndk;28.2.13676358"
```

and a JDK, 17 or newer. The script looks for the Android SDK in `$ANDROID_HOME` and for the
JDK in `$JAVA_HOME`; without them it takes `~/android-sdk` and the `jdk/` inside it.
`./gradlew` on its own needs both set. Gradle comes through the wrapper, and the app's
libraries through Gradle.

```sh
scripts/build-android.sh                # → android/app/build/outputs/apk/website/debug/app-website-debug.apk
scripts/build-android.sh --dev          # the core unoptimised: faster to build, bigger
scripts/build-android.sh --dev --only x86_64   # for an emulator on this machine: a minute or two
(cd android && ./gradlew assembleWebsiteDebug) # afterwards, when only Kotlin changed
scripts/test-android.sh                 # the app's tests on the one device or emulator adb shows
```

The app comes in two builds, Gradle product flavors of one dimension, `distribution`, with
the same application ID and signing key so that each updates the other on a device:

- `website` (the default): the APK published on the project's own site by
  `scripts/publish-android.sh` and as a [GitHub release](docs/ANDROID-RELEASES.md) by
  `scripts/publish-android-github.py`. It updates itself, saying what changed in each version
  ([docs/changes](docs/changes/README.md), written with each change), can "Stay connected"
  where there is no push, and shows the device's recent photos at the top of the attach panel.
- `play`: the build for Google Play, published by `scripts/publish-play.sh` as an app bundle
  through the Google Play Developer API (`--dry-run` builds and checks it without sending).
  It leaves out what Play does not allow: no updater and no `REQUEST_INSTALL_PACKAGES`, no
  "Stay connected" and its special-use service, and no permission to read the device's
  photos and videos (Android's own photo picker in the attach panel instead). A place is
  sent once through Android's location button.

What differs lives in `android/app/src/website` and `android/app/src/play`, behind the
interface in `Distribution.kt`; each has its own tests beside the shared ones
(`src/androidTestWebsite`, `src/androidTestPlay`). Gradle's tasks carry the flavor's name:
`assembleWebsiteDebug`, `assemblePlayDebug`, `bundlePlayRelease`, and so on.

```sh
scripts/build-android.sh --dev --only x86_64 --flavor play   # → apk/play/debug/app-play-debug.apk
SMALTINO_ANDROID_FLAVOR=play scripts/test-android.sh         # the play build's tests
(cd android && ./gradlew bundlePlayRelease -Psmaltino.debugSigned=1)   # a bundle to try, debug-signed
```

A released build of either is made small by R8: code and resources that nothing uses are left
out, and what remains is shortened. `android/app/minify.pro` keeps what is found by name, which
R8 cannot see, and every such build is looked into at its end: it fails, saying what is missing,
where something that native code looks up is gone (`scripts/check-minified.py`). The debug build
the tests usually run against is not made small. To run them against one that is, before a
release that changed a library, the bindings or those rules:

```sh
scripts/build-android.sh --dev --only x86_64 --minified      # → apk/website/minified/app-website-minified.apk
scripts/test-android.sh --minified                           # results: SERVER-minified.xml
```

[What that build holds beyond the published one](docs/ANDROID-RELEASES.md#made-small-by-r8), and
how a stack trace from a published version is read, is in the page about releases.

The versions belong together. Android Gradle plugin 9.5.1 (`android/build.gradle.kts`) needs
Gradle 9.6 or newer (the wrapper fetches 9.6.1), uses build-tools 36.0.0 and NDK
28.2.13676358 unless told otherwise, and knows Android up to 17 (API level 37). Raise them
together, with the plugin's release notes at hand.

### Lab emulators

The emulator scripts run on Linux with a working user systemd instance. On a
new machine, set `ANDROID_HOME` to your SDK and use its command-line tools to
create the base Android virtual device (AVD), named `ex`, once:

```sh
sdkmanager "platform-tools" "emulator" "system-images;android-35;google_apis;x86_64"
avdmanager create avd --name ex --package "system-images;android-35;google_apis;x86_64" --device pixel_6
```

In the AVD settings, enable the hardware keyboard (`hw.keyboard=yes`) so the
on-screen keyboard stays out of the UI tests. The helper uses this device
definition to create `ex2` for the [Element X tests](docs/EXPEER.md) and
`auto` for [Android Auto](docs/ANDROID-AUTO-LAB.md).

## iOS

On a Mac with Xcode and Rust installed, add the ARM64 simulator target and build the app.

```sh
rustup target add aarch64-apple-ios-sim
scripts/build-ios.sh
```

See the [device testing guide](docs/IOS-DEVICE.md) for tests that require a physical device.

## Troubleshooting

To try another client against a real counterpart, `observer` is a headless participant
built on the core: it signs in as a new device, accepts invitations and prints every message
with whether it could decrypt it.

```sh
cargo run -p smaltino-core --example observer -- http://localhost:38009 grace grace-secret
```

In the browser the SDK logs warnings and errors to the console. For more, set a filter and
reload:

```js
localStorage["smaltino.log"] = "warn,matrix_sdk::event_cache=trace,matrix_sdk_ui::timeline=debug"
```

When a core test misbehaves, run it with the SDK's log and condense that into a timeline of
requests and warnings:

```sh
SMALTINO_TEST_LOG="warn,matrix_sdk_crypto=debug,matrix_sdk::http_client=debug" \
  cargo test -p smaltino-core --test lab -- --nocapture 2> run.log
scripts/condense-log.py run.log
```

Smaltino's own code is licensed under [Apache-2.0](LICENSE). The OpenMoji stickers use CC BY-SA 4.0 and the emoji picker data uses the Unicode License V3. The bundled fonts use the SIL Open Font License 1.1, except for Fixedsys Excelsior, which its authors dedicated to the public domain (CC0 where that is not possible). See [NOTICE](NOTICE) for the attributions and terms.
