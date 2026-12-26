# Android's website build: releases and updates

The `website` build of the Android app (`Distribution.kt`) updates itself. This says where
its versions are published, and what an installed copy asks of whom. Google Play's build has
none of it: Play updates it, and it is told no address to look at.

## Where versions are

1. **GitHub Releases of `Oele/smaltino`**, one release for each version, tagged
   `android-<version code>`, with `smaltino.apk`, `smaltino.apk.sha256` and `version.json`
   (`scripts/publish-android-github.py`). A first install can go by
   `https://github.com/Oele/smaltino/releases/latest/download/smaltino.apk`.
2. **A folder on the project's own site** (`scripts/publish-android.sh`), for builds that know
   nothing of GitHub, for as long as versions are put in both places. Its address is not to be
   known.

Both hold the same APK, byte for byte, and the same `version.json` but for the name of the
file: the version's code and name, the APK's SHA-256, and what changed (`docs/changes`).

**The repository's latest release has to be an Android one.** The app asks for the *latest*
release, so a release of anything else there is made with `gh release create --latest=false`.
(Where one is the latest all the same, the app finds no `version.json` in it and hears of no
new version until the next Android release.)

## Publishing one

On the commit to publish, which is on GitHub's `main`:

```sh
scripts/publish-android.sh                      # builds, signs, publishes on the site
scripts/publish-android-github.py --dry-run     # what would go to GitHub; sends nothing
scripts/publish-android-github.py               # the same APK as a GitHub release
```

The second one takes the APK and the `version.json` that the first left in `.lab/android`,
and looks at the APK: signed with Smaltino's key, this very version, the website release build,
and one that looks at GitHub. It makes a draft, has GitHub say the size and the SHA-256 of
each file it holds, and only then makes the release public and the latest, in one step. Cut
off, it is run again and finishes its draft; run again after that, it changes nothing. A
version that is out is never replaced.

Two properties of the build say where it looks (`android/app/build.gradle.kts`):
`smaltino.releases`, the releases on GitHub, and `smaltino.updates`, the folder.
`scripts/publish-android.sh` builds with the first alone, so every version it publishes has to
become a GitHub release as well: the builds it makes know no other place. The folder is filled
for older builds. `SMALTINO_SITE_FALLBACK=ADDRESS scripts/publish-android.sh` gives a build a
second place to ask, where GitHub has no answer.

An APK that has the folder's address in it tells it to whoever takes the APK apart. The
GitHub script therefore refuses such an APK, unless it is told
`--site-address-may-be-known`.

`scripts/test-publish-android.py` tries both scripts with stand-ins for all they call.

## Made small by R8

A released build, the site's as Google Play's, goes through R8 (`isMinifyEnabled` and
`isShrinkResources` in `android/app/build.gradle.kts`). R8 follows what the code uses from the
places Android starts it at, and leaves out the rest. What is used by name only it cannot see:

- **Rules** say what stays all the same. Most come with the libraries. Ours are in
  `android/app/minify.pro`, each with its reason: JNA and what the core's bindings hand
  through it, and the Kotlin half of the certificate check.
- **A look at the end of every such build** (`scripts/check-minified.py`, run by Gradle for the
  APK and for the bundle). It reads out of the native libraries in the package which classes,
  fields and methods they look up, and out of the bindings what JNA goes over, and fails the
  build, naming each, where one is gone or renamed. Nothing is listed by hand, so it holds for
  a new version of a library as well.
- **The tests against such a build**: `scripts/build-android.sh --minified`, then
  `scripts/test-android.sh --minified`. That is the build type `minified`: the release build,
  signed with the debug key, with one thing more. The tests are an APK of their own that uses
  classes of the app and of the libraries in it, some of which no line of the app uses; what
  they use is read out of them and kept (`KeptForTests` in the build file; the list is in
  `android/app/build/intermediates/kept-for-tests`). So these tests cannot say of a class that
  only they use whether the published build has it.

### Reading a stack trace

In a stack trace from a released build some names and lines are R8's. The mapping file that R8
wrote with that very build turns them back. It is made once, with the build, and cannot be made
again later:

- of the site's build, `scripts/publish-android.sh` keeps it beside the APK, as
  `.lab/android/smaltino-NAME-mapping.txt.gz`. It is not published and not in the repository;
- of Google Play's, it is inside the bundle (`BUNDLE-METADATA/com.android.tools.build.obfuscation/proguard.map`),
  and `scripts/publish-play.sh` refuses a bundle without it. Play Console reads it from there
  and shows stack traces as they were written. The bundle itself is kept in `.lab/android` too.

```sh
zcat .lab/android/smaltino-NAME-mapping.txt.gz > mapping.txt
$ANDROID_HOME/cmdline-tools/latest/bin/retrace mapping.txt trace.txt
```

## The core, built for size

The core is four fifths of the app. `scripts/build-android.sh` (and `scripts/build-ios.sh --release`)
build it with the profile `mobile` (`Cargo.toml`): optimised for size, and linked as a whole, so
that what nothing calls is left out across all crates. Measured on 25 December 2026, for arm64 and
stripped as it is in the app:

| How the core is built | Size |
| --- | --- |
| `release`, as before | 95.5 MB |
| speed (`3`), linked thinly as a whole | 69.2 MB |
| `2`, linked as a whole | 67.0 MB |
| **`mobile`**: size (`s`), linked as a whole | **46.0 MB** |

The push gateway and the tools keep `release`.

## What an installed copy asks

`Updater.kt` says when, `UpdateSources.kt` whom.

- **When.** On screen, as it comes there or stays: at most once every 30 minutes. Off screen,
  while Android lets the app run: at most once every 6 hours. The time is kept, so starting
  the app again, or a push that wakes it, does not count anew. When nobody could be reached
  (no network), again after 10 minutes. When GitHub answers `429`, or `403` or `503` with a
  `Retry-After`, not before that has passed (a day at most; an hour for a `429` without
  one). An APK that could not be fetched is a reason to ask once more, at once.
- **What it asks GitHub.** `GET https://github.com/Oele/smaltino/releases/latest/download/version.json`.
  GitHub answers with a redirect that names the latest release's tag. Where that is the version
  installed, an older one, or the one known already, this one request, whose answer has no
  body, is all.
- **For a new version, once:** that release's `version.json`, and a `HEAD` for its APK, so
  that a release without one is not offered. Then the APK itself: ahead of being asked, over a
  network that costs nothing (Wi-Fi, Ethernet), else when the user presses "Install".
- **Whom.** `github.com`, and the host it sends every download on to, which is
  `release-assets.githubusercontent.com` (December 2026). The app goes along to `github.com` and
  to hosts under `githubusercontent.com` only, over HTTPS only.
- **What it tells them.** The device's IP address, as any request does, and
  `User-Agent: smaltino/<version code> (Android <version>)`; beside that only what HTTP itself
  needs (`Host`, `Connection`, `Accept-Encoding`). No account, no identifier, no cookie: those
  GitHub sets are not kept.
- **The second place**, in a build that has one, is asked, the same questions as often, only where GitHub has no
  answer: it cannot be reached, answers with an error, wants to be left alone, or its latest
  release is not whole. And for the APK, where GitHub does not give it whole.

Not GitHub's REST API, which allows 60 requests an hour from one IP address without a sign-in,
all devices behind that address together, and answers with far more than is needed. Nor
conditional requests (`ETag`) there: they are answered by the file host only, two redirects
on, where the first redirect has said already whether anything is new. A second place is
asked with them.

What is fetched is trusted as before: the APK is kept only if its SHA-256 is the one in
`version.json`, a version that is not newer is never offered, and Android installs it only if
it is signed with the key of the app that is there.

The map's tile settings (`map.json`) used to be read from the site's folder too, in both
builds. They are now asked for at `https://links.smaltino.org/map.json` (`ui/Map.kt`), once
in a run of the app, as it draws its first map. While there is no such file, the answer is a 404 and the
tiles are OpenStreetMap's.
