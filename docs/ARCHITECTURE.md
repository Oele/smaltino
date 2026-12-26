# Architecture

```
┌──────────────┐  ┌──────────────┐  ┌──────────────┐
│ web/         │  │ android/     │  │ ios/         │   thin user interfaces:
│ React, TS    │  │ Compose      │  │ SwiftUI      │   draw view models, forward actions
└──────┬───────┘  └──────┬───────┘  └──────┬───────┘
       │ wasm-bindgen    │ UniFFI          │ UniFFI
┌──────┴───────┐  ┌──────┴─────────────────┴───────┐
│ smaltino-web    │  │ smaltino-ffi                      │   bindings: translate types, nothing else
└──────┬───────┘  └──────┬─────────────────────────┘
┌──────┴─────────────────┴─────────────────────────┐
│ smaltino-core                                       │   the application: sessions, sync, room
│                                                  │   list, timelines, sending
├──────────────────────────────────────────────────┤
│ matrix-rust-sdk (matrix-sdk, matrix-sdk-ui)      │   protocol, sliding sync, end-to-end
│ vodozemac, ruma                                  │   encryption, storage, send queue
└──────────────────────────────────────────────────┘
```

## Why this shape

- **Encryption and sync are not rewritten.** matrix-rust-sdk is the engine of Element X; its
  cryptography (vodozemac) is audited. Smaltino uses it the way Asaroton uses ruma: as the
  protocol layer under code of its own.
- **One core, tested without a user interface.** `crates/smaltino-core/tests/lab.rs` drives the
  core against a real homeserver in under a second. Behaviour is fixed there once instead of
  three times in three interface languages.
- **Native interfaces.** The web client is real HTML (accessible, selectable, small), the
  mobile clients use Jetpack Compose and SwiftUI. Only the logic is shared.

## Rules

1. **No Matrix logic outside `smaltino-core`.** An interface never builds an event, interprets
   a sync response or decides what a room is called. If an interface needs something, the
   core grows a function or a field.
2. **The core speaks in view models.** Plain data (`RoomSummary`, `TimelineItem`, …) that
   serialises to every binding. No SDK types cross the boundary. Structure, not prose: the
   core says `membership / joined`, the interface chooses the words and the language. Where
   the core does word something itself (why something could not be done: `Error`), it writes
   it in English and looks it up in the interface's own tables, which each app hands it as it
   starts (`words.rs`); what the server or the SDK said stays in their words.
3. **Snapshots through callbacks.** A subscription (`subscribe_rooms`, `open_timeline`) calls
   back with the complete current list on every change; dropping the returned handle stops
   it. Items carry stable `id`s so interfaces can diff cheaply. A timeline, whose lists run
   to hundreds of items in a long room, can also be opened to tell only what changed
   (`open_timeline_changes` and its siblings, `TimelineChange`), for the conversation on
   screen: the core still makes the whole list, compares it by `id` with the one it sent
   before, and sends the changes; in debug builds, and so in every test, it checks that the
   changes give the list.
4. **Types are generated, not copied.** TypeScript definitions of the view models come from
   the Rust types (`ts-rs`, exported by `scripts/build-web.sh` into
   `web/src/core/generated/`, committed so API changes show up in review).
5. **Same source for every platform.** `smaltino-core` compiles natively (SQLite, tokio) and
   for the browser (IndexedDB, the page's event loop). Platform differences are confined to
   `Callback`/`Subscription` and store set-up in `app.rs`.
6. **Every feature lands with a core test and, if visible, a browser test**, and both pass
   against both lab homeservers.
7. **Cargo uses the SDK copies in `vendor/`.** The workspace overrides eight Matrix
   Rust SDK crates and `ruma-client-api` with local copies of their published sources.
   The [vendor notes](../vendor/README.md) list their versions, explain each local
   patch and describe when it can be removed.
8. **What may not leave is refused where everything leaves.** That nothing goes to someone the
   user had verified and whose identity changed since (`held.rs`) holds in the core and, for
   what goes through the SDK's queue, in our copy of the SDK: a new way of sending asks
   `refuse_where_held` (or the SDK does), whatever the interface shows. In a call that is
   going on, their devices are left out of who gets the key to this device's sound and picture,
   in our copy of the SDK as well. The interfaces say what happened
   (`IdentityChange.holds_back`, `Posting.held_back`, `NotSent::IdentityChanged`,
   `Error::CallNotBegun`).

## Testing

The Rust integration tests create disposable accounts on Asaroton and Synapse.
The browser suite drives the same flows through the web UI. The
[build instructions](../README.md) include commands for starting either server,
running an individual suite and running `scripts/check.sh` against both. Known
homeserver-specific exceptions are listed by `scripts/lab.sh issues`.

`scripts/check.sh` runs every core test program against every server, even after one of
them fails, and writes each program's output to `target/check/core-SERVER/PROGRAM.log`.
When a server's run is over, each failed test runs once more, alone, against the same
server: a core test as `PROGRAM TEST --exact`, the browser tests with Playwright's
`--last-failed`, one at a time. A test that passes then is listed in the summary as
"flaky (passed on retry)"; only a test that fails twice fails the check, and the summary
names it with its program. A program that hangs or dies, or more than ten failures in one
program or browser run, is not run again.

An `App` is one device on one store, and a process has one `App` on a store at a time: the
SDK keeps two clients of one store apart only by the name each holds its locks under, and
both are the app's. In the apps a restart is a new process. Where an app is made again on
the store of one in the same process, the old one is put away first with `App::put_away`:
in the lab tests, to restart a device (the tests' `put_away` helper, where the old app may
still have something under way); in the Android and iOS apps, when a device signs in again
after its server ended its sign-in (`SyncState::SignInAgain`): the account's client is put
away as it is set aside, and signing in again (`Client.loginAgain`, `beginOauthAgain`,
`beginSsoAgain`, which open the store anew) or letting the account go waits for that
(`putAwayFirst` in Account.kt and Account.swift). A browser tab never makes a second
client: every change of account, signing in again among them, loads the page anew. Dropping
an app does not end what the SDK began in tasks of its own, such as a page of a room's
events on its way or the event cache filling a hole; they write to the store when they are
done, after the new app has loaded from it (`CannotConnectTwoChunks` at the next page back,
2026-12-20). `put_away` stops syncing, lets what is under way finish as a pause does
(`pause.rs`), and closes the stores, so that whatever comes later is refused. The process
woken for a notification (`woken.rs`) holds its locks under a name of its own, and may run
beside the app.

Use `scripts/loop.sh` for repeated runs of a frozen build. For an overnight
comparison, `scripts/soak.sh` writes its report under `.lab/soak/`. Tests wait for
observable events, such as a join appearing in sync or an incoming message reaching
the timeline. They can run concurrently with separately generated test accounts.

### The browser tests on the Mac

`scripts/web-tests-mac.sh [PATTERN] [SERVER...]` runs Playwright on a second Mac.
Configure `SMALTINO_MAC` with that machine's SSH host alias. Install Node and
pnpm under `~/.local/node` and put ffmpeg and ffprobe in `~/.local/bin`. Build
the WebAssembly core locally with `scripts/build-web.sh`. The script synchronises
the frontend to a case-sensitive filesystem on the Mac, installs dependencies
and drives the local test homeservers through SSH tunnels.

Use `BROWSER=webkit` to exercise WebKit or `BROWSER=firefox` for Firefox.
An optional pattern filters test titles. Results are copied to `.lab/web-mac/`.
Local push gateway and Linux font configuration tests run in the Linux suite.

### Forcing an ordering: the lab proxy

Some failures need an answer to arrive late, not at all, or after the client has moved on.
A healthy network on one machine almost never does that, so looping finds such a failure
once in twenty or forty runs. `scripts/lab-proxy.py` makes it happen on every run. It is a
small reverse proxy (Python, standard library only) that a test puts between one client and
the lab homeserver. The test tells it which requests to hold until released, to delay, to
keep from the server for a while, to drop after the server has acted on them, to fail as if
offline, or to pass on with one part of the answer taken out. A rule picks its requests by
method, path, access token, request body and the server's answer. The proxy's log of what
passed lets a test wait for "the client has made this request" instead of for time.

The tests that use it are in `crates/smaltino-core/tests/faults.rs`, with the helper `Proxy`
in `tests/common/mod.rs`; they run with the other core tests and against both servers.
Most of them pin one defence in the core. Such a test is only done when it has been seen to
fail, on both servers, with that defence taken out: a fault test that passes without the
code it is for proves nothing.

The proxy decides what travels between a client and a server, and when. It cannot reach
inside either. A race between two tasks of the SDK (the timeline that got an update twice,
the room name computed in two places) or inside a homeserver (a room that shows up in sync
before its creation has finished, a wake-up that Synapse misses) stays with the statistical
loops. Where a server's behaviour is the fault, the proxy can only imitate what the client
gets to see, as the tests that withhold device lists do for an announcement that never
comes. That shows what the core does about it, not that a server does it.

## Adding a feature

1. Core: function and/or view-model field in `smaltino-core`, with a case in `tests/lab.rs`.
2. Bindings: a method in `smaltino-web/src/lib.rs` and the same one in `smaltino-ffi/src/lib.rs`
   (one line of translation each). A new view model gets both derives, `ts` and `uniffi`.
3. Web: typed wrapper in `web/src/core/index.ts`, then the component.
4. Mobile interfaces: add the applicable Android and iOS screens in
   `android/app/src/main/kotlin` and `ios/Smaltino`, and record platform support.
5. `docs/FEATURES.md`: the feature's row, with yes or no for each client. The table is how
   the clients are kept in step; `scripts/check-bindings.py` fails the check when a row
   leaves a client out or when one set of bindings has a call the other lacks.
6. `scripts/check.sh`.

## The mobile bindings

- `smaltino-ffi` exports the same calls as `smaltino-web` through UniFFI: a `Client`, a `Timeline`,
  listeners for the room list, a timeline and the sync state, and one error type that
  carries a message. The view models are the core's own types, made visible to UniFFI by
  the core's `uniffi` feature.
- `scripts/build-bindings.sh` generates the Kotlin side into `target/bindings/kotlin`
  (packages `net.oele.smaltino` and `net.oele.smaltino.core`). It is not committed: an app
  generates it in its own build, together with `smaltino-ffi` compiled for each device target.
- All of the core's work runs on one tokio runtime owned by `smaltino-ffi`. A call that is
  not `async` enters it; an `async` call, which becomes a Kotlin `suspend` function or a
  Swift `async` function, wraps its body in `in_runtime`, and a test in the crate fails
  when one does not. UniFFI's own tokio support is not used: it ran `async` calls on a
  second runtime with one thread.
- `in_runtime` makes the call a task of that runtime, and the app's thread only waits for
  its answer: the core never runs at the priority of the thread that asked (on iOS a task
  above normal priority then waited on locks that sync holds at normal priority, and iOS
  warned of a priority inversion each time), nor on its stack (Swift's threads have 512 KiB;
  the runtime's have 8 MiB, a main thread's). A call the app gives up, a Swift task or a
  Kotlin coroutine cancelled, ends its task. The app's waker is woken by tokio alone, as
  the task ends: the core's futures never hold it, so it is never woken under a lock that
  the app's continuation, run on the spot, would also need.
- On Android every thread of that runtime makes itself known to the Java VM when it
  starts. The bindings call Kotlin through JNA, which otherwise attaches a thread for one
  call and detaches it after, and does that wrongly when one call into Kotlin leads to
  another on the same thread: the VM then stops the app.
- `scripts/build-android.sh` is that build for Android. `cargo ndk` compiles `smaltino-ffi` with
  the NDK's compiler, once for each processor; the bindings are generated from one of
  those libraries, so the Kotlin side cannot be of another version than the library it
  calls; both go to `android/app/generated/`, which Gradle takes as source and which is not
  in git. Gradle refuses to build the app while they are missing.
- Nothing in the Rust crates is particular to Android. The C code among the dependencies
  (SQLite, aws-lc) compiles from the sources its crates bring along.
- `android/gradle.properties` holds what the library and the app must agree on: the oldest
  Android (`smaltino.minSdk`, also the API level the library is linked for), the processors
  and the NDK. The script and Gradle both read it.
- The bindings need two libraries in the app: JNA, through which they call into
  `libsmaltino_ffi.so`, and kotlinx-coroutines for the `suspend` functions. JNA finds the
  bindings' structures and callbacks, and its native half finds JNA's own classes, by name:
  a released build, which R8 makes small, keeps those names (`app/minify.pro`), and is not
  finished where one of them is gone (`scripts/check-minified.py`).
- On Android the SDK's HTTP client has certificates checked by the system
  (`rustls-platform-verifier`). That takes the crate's Kotlin half in the app (from its
  makers' own Maven repository, in the version `Cargo.lock` names) and one call as the app
  starts, `Platform.init(context, log)`, the bindings' only JNI function. The same call
  sends the core's log to logcat under the tag `smaltino`: warnings and errors, or what the
  file `log-filter` among the app's files asks for. That Kotlin half brings network
  settings that forbid plain HTTP to Android's own HTTP stack; the core's requests do
  not go through it. The core holds a rule of its own, on every platform: a released build
  reaches servers over HTTPS only, but for one on the device itself, and a debug build
  (`Platform` calls `allowPlainHttp(BuildConfig.DEBUG)`) takes plain HTTP for the lab servers
  (`crates/smaltino-core/src/transport.rs`). The same holds for a call's SFU and its token
  service, before the core hands an SFU's address to the app's media library (LiveKit's,
  which does go through Android's stack: a release build takes the library's network settings
  with the device itself added, `localhost`, `127.0.0.1` and `::1`, made from them as it is
  built, `NetworkOnThisDevice` in `app/build.gradle.kts`; a debug build has its own,
  `src/debug`).
- The app (`android/app/src/main/kotlin`): `Account` keeps the one signed-in session
  across restarts, in files Android leaves out of backups; the screens in `ui/` are
  Compose and hold no Matrix logic. The core's listeners feed `StateFlow`s, each through
  `onMain`: a listener is called on a thread of the core, and nothing of the app runs
  there. `MainActivity.kt` decides which screen shows (the list, a room, its details, the
  search, the account) from a handful of saved values, without a navigation library.
  `Notifier` announces what the core says deserves it while no screen of the app is in
  front. Its tests (`androidTest`) run the app on a device against a lab server, with a
  second person who is the core itself, called from the test; the system's own screens
  (picking a file, saying where to keep one) are stood in for with espresso-intents.

## The browser build

- `scripts/build-web.sh` compiles `smaltino-web` with the `web` profile (size-optimised, LTO)
  and runs `wasm-bindgen --target web`; Vite serves the result as an ordinary asset.
- The module runs in a worker (`web/src/core/worker.ts`), so syncing, decrypting and the
  local databases never hold up the page. `web/src/core/index.ts` is the page's end: every
  call is a numbered message, every listener a numbered stream of updates, and bytes are
  handed over rather than copied. The rest of the web app sees the same `Client` and
  `Timeline` as before and does not know there is a worker.
- Nothing in `smaltino-web` takes `&mut self`, and the web side never calls `free()` on an
  object that has `async` methods: `wasm-bindgen` throws on both while one of those calls
  is still running, and a room is often closed with a request under way. `close()` drops
  what the object holds; the garbage collector frees the shell.
- One tab at a time (`web/src/tab.ts`): the core is started only in the tab that holds
  the browser lock `smaltino.tab`. Another tab can ask for it over a `BroadcastChannel`; the
  holder gives way by reloading, which stops everything the core had running.
- An error while drawing shows a "Something went wrong" screen with a way to load again,
  not an empty page (`ErrorBoundary`). The browser tests fail on that screen and on any
  uncaught error, on every page they open.
- The SDK's log goes to the browser console, warnings and errors only. For more, set
  `localStorage["smaltino.log"]` to a filter such as `warn,matrix_sdk::event_cache=trace` and
  reload; the page passes it to the worker, which has no `localStorage`.
- A session is one JSON string in `localStorage` plus IndexedDB databases named
  `smaltino-<random>::…`, one set per signed-in device. Sign-out marks the set as stale and it
  is deleted on the next page load, when no connection holds it open.
