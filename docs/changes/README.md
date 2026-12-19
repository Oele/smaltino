# What changed

What a person who uses Smaltino notices of a change, in a sentence, in each of the app's
languages. The Android app shows them as "What's new" on the banner of a new version (from
`version.json`, which `scripts/publish-android.sh` writes), and TestFlight shows them as "What
to Test" of an iOS build (`scripts/testflight-what-to-test.py`). The web shows none yet.

Write an entry in the commit that makes the change, so that it arrives with the work: one file
here for each change, named `YYYY-MM-DD-what-changed.toml` after the day it is written.

```toml
# Optional: the apps it applies to (all three where left out).
platforms = ["android", "ios"]
en = "Tabs whose names do not fit scroll sideways instead of cutting a name short."
nl = "Tabbladen waarvan de namen niet passen, schuiven opzij in plaats van een naam af te kappen."
es = "Las pestañas cuyos nombres no caben se desplazan de lado en vez de cortar un nombre."
```

- One short sentence in each language, as the user sees it: what is new or works now, not
  what the code does. At most 160 characters, beginning with a capital and ending with a full
  stop. The apps' own words for what it names ("View source", "Jump to first unread").
- The rules of every text the apps show hold: "device", never "phone", "telefoon" or
  "teléfono"; "Smaltino" with a capital. `scripts/check-i18n.py` (in `scripts/check.sh`) checks
  them all.
- A change no user notices (tests, tooling, an internal release, a refactor) has no entry.
- `platforms` says which apps it is about: `android`, `ios`, `web`.
- No build number: it is not known yet. The build an entry first came in is worked out when a
  version is published: the build of main that first held the commit that added the file
  (`scripts/changes.py list` shows them). Only an entry written after its change shipped says
  `build = N`, the build it shipped in.

Renaming an entry keeps its build; changing its words changes what is shown from the next
version on. `scripts/test-changes.py` tests how the scripts read them.
