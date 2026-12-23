# Reading the production homeservers' logs

The morning report counts requests, errors and repeated calls from the local
`asaroton.service` journal on each homeserver. Only aggregates leave the host.
The tools live in `scripts/prodlog/`. Each host runs `collect.py`, and `report.py`
reads the results and compares them with earlier measurements.

## What the morning report measures

Configure the collector with `{"source":"asaroton-journal"}` and enable the INFO
target `asaroton::request` on the homeserver. The collector reads systemd journal
timestamps and handles both Asaroton text and JSON messages. It counts
`/_matrix/`, `/_synapse/`, `/_lithostroton/` and `/.well-known/matrix/` by
endpoint. Other request paths contribute to one count. For a custom OAuth
mount, set `oauth_path` to its path in the collector configuration.

An HTTP status and duration describe the request through the moment Asaroton has the
response headers ready. Confirming that a client received a complete media download
requires evidence from the client. A request rejected by the reverse proxy before
reaching Asaroton produces no homeserver request event.

The default window is 24 hours. The reporter asks an SSH collector for `journal HOURS`,
where the window is a whole number from 1 to 72. An older installation rejects this
command before opening any access log. A host whose collector supplies another source, fails
to read its journal, or returns no usable request records is reported as unavailable.
Its last successful measurement is preserved.

## How Smaltino requests are recognised

| Kind | Evidence in Asaroton's request event |
|---|---|
| `smaltino-web` | `origin` matches a configured web app origin, such as `https://chat.cluephone.org`. |
| `smaltino-native` | The user agent contains `smaltino`, case-insensitively, and is not `smaltino-desktop`'s. |
| `smaltino-desktop` | A `smaltino` user agent that says `(desktop` or ends in `; bridge)`: the core on a computer, such as the agents' Matrix bridges and the core's tools. No app says either. |
| `sdk` | The user agent starts with `matrix-rust-sdk`. This includes older Smaltino iOS builds. |
| `browser-noref` | A browser user agent with no usable web origin. The app is unknown. |
| `browser-other` | A browser user agent with another origin. |
| `federation` | The request has a signing server or uses a federation or server-key route. |
| `other` | Remaining requests. |

Asaroton records the origin's scheme, host and optional port. It uses the browser's
`Origin` header and can derive the origin from `Referer` when `Origin` is absent.
A browser accessing a homeserver cross-origin can therefore be recognised even when the
web app sets `Referrer-Policy: no-referrer`. Older journal records may lack the
`origin` field. They cannot establish which site a browser request came from.

## What the apps send

Every request of the core on a device names the app, its build and the system it runs on
(`crates/smaltino-core/src/http.rs`), and the apps send the same with their own requests
outside the core (push gateway, updates, map tiles, a call's connection on Android). The apps
say their build and the system as they start (`name_the_app`). So a server's log tells
Smaltino from the other apps built on matrix-rust-sdk, the Android app from the iOS one, and
one build or system version from another:

| From | User-Agent |
|---|---|
| the Android app | `smaltino/1351 (Android 15)`: its `versionCode`, and `Build.VERSION.RELEASE` |
| the iOS app | `smaltino/1327 (iOS 26.1)`: its `CFBundleVersion`, and the version of iOS |
| the iOS app's extension for notifications | `smaltino/1327 (iOS 26.1; notifications)` |
| the core's tests and tools on a computer | `smaltino/dev (desktop)` |
| a call's connection on iOS (LiveKit's SDK, through Apple's URLSession, which the app cannot name) | Apple's own: `Smaltino/1327 CFNetwork/… Darwin/…` |
| the web app | the browser's own (a page cannot set it); known by its `Origin` |

No device model, nothing else about the device. Until December 2026 the Android core sent
`smaltino` alone and the iOS core `matrix-rust-sdk`, which the collector counted as `sdk`. Its
rule did not change for the new strings: they all contain `smaltino`.

## What it outputs

One JSON document, aggregates only:

- `log` records the source, files and lines read, Matrix requests, parse failures, first
  and last request time, whether timing and origin fields were found, and read errors.
  Journal lines include other service messages. `in_window` counts recognised request
  events, and `unidentified_requests` counts Matrix requests without a client identity.
- `kinds`: requests, status classes and number of clients per kind.
- `endpoints` gives counts per kind, method and endpoint. For nginx, identifiers are blanked
  with placeholders such as `{id}` for room, user and event IDs or `{media}` for media IDs.
  For the journal, only exact public
  route templates known to the collector appear, e.g. `/_matrix/client/v3/rooms/{room_id}/messages`.
  Unmatched paths, catch-all templates and newly introduced routes share `{other-route}`.
  This bucket has no loop threshold because it can contain many different endpoints.
  Custom journal methods share `OTHER`. Each entry includes requests, HTTP status classes
  and codes, clients, peak requests per client per minute, threshold and counts over the
  threshold. Nginx's optional `$request_time` and the journal's `ms` both feed the duration
  histogram (`duration_buckets`, seconds) and its maximum.
- `top_4xx` and `top_5xx` list the most frequent errors per kind, endpoint and status code
  (15 per kind). Where Asaroton logged a Matrix error code, `matrix_errors` counts known
  codes such as `M_UNKNOWN_POS` and groups unfamiliar values under `{other}`.
- `loops`: every endpoint where a client went over the threshold: more than 30 a minute on
  sync, 300 on media and federation, 60 elsewhere (`thresholds` in the host's config).

The collector hashes identities with a fresh salt on every run. Only counts leave the host.
For nginx it uses the address and user agent. For the journal it uses the signed-in user and
device (or the user alone if the device is absent), the signing federation server, or, for
an anonymous request, a valid client address and user agent. Asaroton logs addresses only
when configured to do so. Anonymous requests with no address still count toward traffic,
errors and durations. They contribute zero clients and cannot trigger a loop.

Asaroton's text logger prints opaque fields such as device IDs without escaping spaces. When
the optional fields cannot be separated, the collector keeps the method, route, HTTP status
and duration and counts the request as unidentified. A value that looks exactly like another
valid field is indistinguishable in text. Asaroton's JSON logging preserves those boundaries.

Clients with the same build and system version can share an address and user agent behind a
carrier's NAT. When the collector uses those fields, it may count them as one client. A journal
record with an account but no device ID can also group several devices. A loop spanning a minute boundary is split over two minutes.
The daily counts cannot identify clients across runs. No addresses, user agents, ids, server
names, tokens, query strings or raw lines appear in the report.

## Installation

For a new installation, run this command as root on the homeserver from the
directory containing both scripts.

    sh install-collector.sh collect.py 'ssh-ed25519 AAAA… smaltino-prodlog' --asaroton-journal

The installer puts the collector at `/usr/local/sbin/smaltino-log-collect` (root, 0755), writes the
source configuration to `/etc/smaltino-log-collect.json`, puts the key in root's `authorized_keys` as

    restrict,command="/usr/bin/python3 /usr/local/sbin/smaltino-log-collect" ssh-ed25519 AAAA… smaltino-prodlog

(replacing an older line with that comment), and runs the collector over the last hour to
show that the log is found. Run it again to update. The config may also set
`path_prefixes`, `web_origins` and `thresholds` (keys as in `DEFAULTS` in `collect.py`); it
must belong to root and be writable only by root. The morning report requires
the journal source even on hosts that previously ran an nginx collector.

## Reading the report

`report.py` reads `.lab/prodlog/hosts.toml` (local, not committed; see
`scripts/prodlog/hosts.example.toml`), invokes each host through its restricted SSH key or a configured
local command, and saves successful measurements under
`.lab/prodlog/state/NAME/DATE.json` (30 days). Set `--state-dir` to keep the same
state directory when running a newer checkout. Switching from nginx to the journal
starts a new comparison series. Older nginx counts remain historical. The summary
includes requests without a client identity and up to three Matrix error codes per
error line when available. The digest highlights the following conditions.

- a log that was not read or ends hours ago;
- every loop over the threshold;
- a 5xx that is new or at least doubled (3 or more);
- for the kinds that are or may be Smaltino, a 4xx that is new or at least doubled (20 or
  more);

or `nothing stands out`. Counts are scaled to a day when windows differ. `--dry-run` keeps
nothing, `--host NAME` reads one host, `--from NAME=FILE` reads a collector's output from a
file. Review the digest locally before sharing it.

Both suites use synthetic nginx and journal records. Run `python3 scripts/prodlog/test_collect.py`
and `python3 scripts/prodlog/test_report.py`.
