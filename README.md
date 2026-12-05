# Smaltino

Smaltino is a Matrix chat app for the web, Android and iOS. Use an existing Matrix
account to send messages, share photos and make calls across homeservers.
A *smaltino* is a piece of coloured glass used in a mosaic.
[Project website](https://smaltino.org/) · [Open the web app](https://chat.cluephone.org/)

| Component | Implementation |
|---|---|
| Shared client | Rust on top of the Matrix Rust SDK in `crates/smaltino-core` |
| Web | React and TypeScript in `web/`, with WebAssembly bindings in `crates/smaltino-web` |
| Android | Jetpack Compose in `android/`, with Kotlin bindings from `crates/smaltino-ffi` |
| iOS | SwiftUI in `ios/`, with Swift bindings from `crates/smaltino-ffi` |
| SDK patches | The vendored crates and their local changes are described in [the vendor notes](vendor/README.md) |

See the [feature comparison](docs/FEATURES.md) for what each app supports and the
[architecture guide](docs/ARCHITECTURE.md) for how the clients share code. Integration
tests run against [Asaroton](https://github.com/Oele/asaroton) and Synapse.

## Build and run

Needed: Rust with the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` in the exact version
pinned in `crates/smaltino-web/Cargo.toml`, Node with pnpm, and for the lab homeservers an
`asaroton` binary with PostgreSQL, and Docker for Synapse. Cargo also needs access to
the [Vermiculatum](https://github.com/Oele/vermiculatum) revision pinned in `Cargo.lock`.

```sh
scripts/lab.sh start        # throwaway asaroton on http://localhost:38008, open registration
scripts/build-web.sh        # core → WebAssembly + TypeScript definitions (--dev: faster, bigger)
(cd web && pnpm install && pnpm dev)   # development server on http://localhost:5173
scripts/run-web.sh                     # the app as it would be published, on
                                       # http://localhost:4780, for use with a real server
```

Make yourself two users with `scripts/lab.sh user ada` and `scripts/lab.sh user grace`, and
sign in with server `http://localhost:38008`. "New chat" starts a conversation with the
other one.

There is a second lab server, Synapse, on port 38009. Every `scripts/lab.sh` command takes
`LAB_SERVER=synapse` to mean that one, and all tests run against whichever server
`SMALTINO_LAB_URL` names. Running the same tests against both tells a server bug from a client
bug: see "Testing" in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

```sh
scripts/check.sh            # format, lint, type check, then all tests against both servers
scripts/loop.sh             # all tests many times over against asaroton, on a frozen copy
scripts/soak.sh             # the same at night's length against both servers; report in .lab/soak/
scripts/build-bindings.sh   # Kotlin bindings of the core into target/bindings/kotlin
SMALTINO_LAB_URL=http://localhost:38008 cargo test -p smaltino-core --test lab   # core only, no UI
LAB_SERVER=synapse scripts/lab.sh start
SMALTINO_LAB_URL=http://localhost:38009 cargo test -p smaltino-core --test lab   # same, on Synapse
SMALTINO_LAB_URL=http://localhost:38008 cargo test -p smaltino-core --test faults   # the core behind
                            # scripts/lab-proxy.py, which makes chosen requests go wrong
cd web && pnpm exec playwright test                 # browser end-to-end tests
cd web && SMALTINO_E2E_BROWSER=firefox pnpm exec playwright test   # the same in Firefox
cd web && SHOTS=1 pnpm exec playwright test screens # screenshots into .lab/shots/
```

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
scripts/build-android.sh                # → android/app/build/outputs/apk/debug/app-debug.apk
scripts/build-android.sh --dev          # the core unoptimised: faster to build, bigger
scripts/build-android.sh --dev --only x86_64   # for an emulator on this machine: a minute or two
cd android && ./gradlew assembleDebug   # afterwards, when only Kotlin changed
scripts/test-android.sh                 # the app's tests on the one device or emulator adb shows
```

The versions belong together. Android Gradle plugin 9.5.1 (`android/build.gradle.kts`) needs
Gradle 9.6 or newer (the wrapper fetches 9.6.1), uses build-tools 36.0.0 and NDK
28.2.13676358 unless told otherwise, and knows Android up to 17 (API level 37). Raise them
together, with the plugin's release notes at hand.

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

Licence: Apache-2.0, see [LICENSE](LICENSE). The OpenMoji stickers (CC BY-SA 4.0), the fonts (SIL Open Font License 1.1) and the emoji data from Unicode keep their own terms: see [NOTICE](NOTICE).
