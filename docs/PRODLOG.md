# Reading the production homeservers' logs

Maintainers can run this collector on homeservers they administer to count failing endpoints, rising error rates and repeated requests. The collector reads the configured logs locally and returns aggregates.

Three parts, all in `scripts/prodlog/`:

- `collect.py` runs on each host, as root, as the forced command of one ssh key.
- `install-collector.sh` puts it there, once, run by the owner.
- `report.py` runs here, calls the collector on each host and prints a digest.

## What the collector reads

Each host selects one source in `/etc/smaltino-log-collect.json`. Both count requests under
`/_matrix/`, `/_synapse/`, `/_lithostroton/` and `/.well-known/matrix/`. Other paths
contribute to a single count.

- **nginx** is the default for existing configurations. The collector reads each access log
  in `logs` in nginx's `combined` format, including its rotated copies (`NAME.1`,
  `NAME.2.gz`, `NAME-20261127.gz`) as far back as the window needs.
- **Asaroton's journal** is selected with `{"source":"asaroton-journal"}`. The collector
  reads the local `asaroton.service` journal with `journalctl`, using its timestamps and
  the INFO events from `asaroton::request`. Both Asaroton text and JSON logging work. Keep
  that target enabled in Asaroton's logging filter. The journal captures the status and
  duration up to the homeserver sending the response headers. Proxy failures can be
  visible only in nginx. If journalctl fails, collection fails and the report keeps the
  previous baseline.

The window is the last 24 hours, or what the caller asks for: the only thing it takes from
the caller is `SSH_ORIGINAL_COMMAND`, which must be empty or a whole number from 1 to 72.
Anything else is refused with exit status 2 and no output.

## How smaltino's requests are recognised

| Kind | Rule | What it is |
|---|---|---|
| `smaltino-web` | `Origin` (or `Referer`) is the web app's address (`https://chat.cluephone.org`) | the web app |
| `smaltino-native` | user agent contains `smaltino` (in any case) | the Android and iOS apps and the iOS app's extension for notifications: every request of their core and their own (below) |
| `sdk` | user agent starts with `matrix-rust-sdk` | other matrix-rust-sdk clients (smaltino's iOS core was among them until December 2026) |
| `browser-noref` | a browser, with no `Referer` and no `Origin` | today this is where the web app lands (below), together with any other browser without a referer |
| `browser-other` | a browser with another site's `Referer` or `Origin` | other web clients |
| `federation` | `/_matrix/federation/…`, `/_matrix/key/…` | other servers |
| `other` | the rest | other apps, bots, scripts |

The web app's site sends `Referrer-Policy: no-referrer`, so the browser sends homeservers no
`Referer` at all. It does send `Origin: https://chat.cluephone.org` (every request it makes
to a homeserver is cross-origin), but nginx's `combined` format does not log that header.
Asaroton records neither header, so its journal counts browsers in `browser-noref`.
On nginx, the owner can use the format below to log the origin and request duration. Timing
helps distinguish repeated instant answers from long polls.

    # http block
    log_format matrix '$remote_addr - $remote_user [$time_local] "$request" $status $body_bytes_sent '
                      '"$http_referer" "$http_user_agent" $request_time "$http_origin"';
    # the Matrix site's server block
    access_log /var/log/nginx/SITE.access.log matrix;

The collector takes the first bare decimal after the user agent as `$request_time` and the
first quoted origin (or `null`) as `$http_origin`; old lines without them still count.

## What the apps send

Every request of the core on a device names the app, its build and the system it runs on
(`crates/smaltino-core/src/http.rs`), and the apps send the same with their own requests
outside the core (push gateway, updates, map tiles, a call's connection on Android). The apps
say their build and the system as they start (`name_the_app`). So a server's log tells
smaltino from the other apps built on matrix-rust-sdk, the Android app from the iOS one, and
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

As root on the host, with a checkout or a copy of the two files, choose the source for that host.
The Asaroton journal uses the following command.

    sh install-collector.sh collect.py 'ssh-ed25519 AAAA… smaltino-prodlog' --asaroton-journal

The existing nginx command takes one or more absolute paths.

    sh install-collector.sh collect.py 'ssh-ed25519 AAAA… smaltino-prodlog' /var/log/nginx/SITE.access.log

Run from another machine through ssh, quote the whole command once more: ssh joins its
arguments into one line for the remote shell, which would otherwise split the key into three
words (the script then refuses it, before changing anything):

    ssh -t HOST "sudo sh /tmp/install-collector.sh /tmp/collect.py 'ssh-ed25519 AAAA… smaltino-prodlog' /var/log/nginx/SITE.access.log"

It installs the collector as `/usr/local/sbin/smaltino-log-collect` (root, 0755), writes the
source configuration to `/etc/smaltino-log-collect.json`, puts the key in root's `authorized_keys` as

    restrict,command="/usr/bin/python3 /usr/local/sbin/smaltino-log-collect" ssh-ed25519 AAAA… smaltino-prodlog

(replacing an older line with that comment), and runs the collector over the last hour to
show that the log is found. Run it again to update. The config may also set
`path_prefixes`, `web_origins` and `thresholds` (keys as in `DEFAULTS` in `collect.py`); it
must belong to root and be writable only by root, or the collector refuses it.

## Reading the report

`report.py` reads `.lab/prodlog/hosts.toml` (local, not committed; see
`scripts/prodlog/hosts.example.toml`), runs `ssh -i ~/.config/smaltino-prodlog/id_ed25519
root@HOST 24` per host, keeps the result in `.lab/prodlog/state/NAME/DATE.json` (30 days)
and compares it with the last earlier day if both use the same source. Switching sources starts a
new baseline because Asaroton and nginx observe different stages of a request. Error lines
show up to three Matrix error codes when available. The summary includes the count of requests
without a client identity. The digest highlights the following conditions.

- a log that was not read or ends hours ago;
- every loop over the threshold;
- a 5xx that is new or at least doubled (3 or more);
- for the kinds that are or may be smaltino, a 4xx that is new or at least doubled (20 or
  more);

or `nothing stands out`. Counts are scaled to a day when windows differ. `--dry-run` keeps
nothing, `--host NAME` reads one host, `--from NAME=FILE` reads a collector's output from a
file. Review the digest locally before sharing it.

Both suites use synthetic nginx and journal records. Run `python3 scripts/prodlog/test_collect.py`
and `python3 scripts/prodlog/test_report.py`.
