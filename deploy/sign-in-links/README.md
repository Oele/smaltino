# links.smaltino.org: mobile sign-in and links to rooms

The HTTPS callback for Smaltino's native apps is `https://links.smaltino.org/oauth`.
When a browser reaches this address, nginx serves one line asking the user to start sign-in
again in the app. It discards the query. The two public association files identify the apps
that can receive this address on the device.

The same host gives one shareable link to a room, a message or a person: matrix.to's
fragment after this host's root, `https://links.smaltino.org/#/<identifier>`:

| Link | Leads to |
|---|---|
| `https://links.smaltino.org/#/%23pottery:example.org` | the room with that address |
| `https://links.smaltino.org/#/!roomid:example.org?via=example.org` | the room with that ID |
| `https://links.smaltino.org/#/!roomid:example.org/$eventid?via=example.org` | a message in that room |
| `https://links.smaltino.org/#/@ada:example.org` | a person |

The identifier may also be written unencoded (`#/#pottery:example.org`), as matrix.to
accepts. On a device with the app, Android (the distributed build, verified) and iOS (the
opted-in Release build and the device test build, universal link) open the link in the app. In a browser, the root
serves a small static page ([index.html](index.html), [links.js](links.js),
[links.css](links.css), [favicon.svg](favicon.svg)). Its script reads the fragment,
which the browser never sends to the server, and offers "Open in the web app"
(`https://chat.cluephone.org/#/<identifier>`, the web app's own route), "Get Smaltino"
(`https://smaltino.org/download/`), "Other apps" (`https://matrix.to/#/<identifier>`)
and, on Android and iOS, "Open in the app" (the `matrix:` URI). `scripts/test-links-page.cjs`
tests how the page reads a link.

Other forms the apps open from outside: `matrix:` URIs as the Matrix specification defines
them (`matrix:r/pottery:example.org`, `matrix:roomid/roomid:example.org/e/eventid?via=example.org`,
`matrix:u/ada:example.org`, with `action=join` or `action=chat`) on all three apps
(the web app once the browser has been allowed to open them from its settings), and
`https://matrix.to/#/…` on Android once the user allows that domain under "Open by default".

## Upgrade the existing sign-in site

Run [install-links.py](../../scripts/install-links.py) on the nginx host with
Python 3.9 or later. The script works as a standalone file. It downloads the
six site files and the nginx configuration from a pinned GitHub commit and
checks each SHA-256 digest. If you have the matching checkout on the host,
add `--deploy ./deploy` to read those files locally.

```sh
sudo /usr/bin/python3 -I ./install-links.py          # preview
sudo /usr/bin/python3 -I ./install-links.py --apply  # install and verify
```

The script reads `nginx -T` and skips the TLS frontend in `stream.d/`, which
can also name this host. It requires a single matching HTTP site with
`root /var/www-smaltino-links;` and keeps the sites-enabled symlink intact.
If multiple HTTP files match, it lists their paths and stops before writing.
By default it expects the original sign-in site or the updated version. If managed files
differ, it reports the conflicts together before writing anything. Review
those local edits before proceeding. The web directories must be root-owned
and only root may have write access. The script
leaves the stream frontend, certificates, ACME and shared snippets alone.

The original sign-in site returns 404 at `/`. If it already has a regular
`index.html`, the installer leaves that file in place, installs the page as
`smaltino-links.html` and uses a separately checksummed nginx configuration
to serve it at `/`. Both HTML filenames still return 404 when requested
directly. Subsequent runs keep the same layout.

To replace manual changes with the published files, use `--overwrite-local`.
The preview marks each affected file with `Replace local edits`. The option
covers the HTML, JavaScript, CSS, favicon, both app association files and the
dedicated nginx site. It replaces whole files, including any custom app
entries. On the original sign-in site it uses `index.html` even if one
already exists. The installer still refuses a shared nginx configuration
or a symlink in place of a managed web file.

```sh
sudo /usr/bin/python3 -I ./install-links.py --overwrite-local          # preview
sudo /usr/bin/python3 -I ./install-links.py --apply --overwrite-local  # back up and replace
```

The installer saves replaced files under `/var/backups/smaltino-links-*`,
tests nginx and reloads the service with systemd if the configuration changed.
The host must be able to reach its own public HTTPS address. On failure it
restores the previous files and reports the backup path if recovery fails.
Repeat the HTTPS checks from another machine with
`python3 -I ./install-links.py --check`. The checks cover the six public
responses and the sign-in callback. Opening a room on a device still requires
a device test; on iOS, `scripts/ios-device.sh test asaroton PhoneLinkTests`
([iOS device tests](../../docs/IOS-DEVICE.md)).

## Manual site setup

1. Install the two files from `.well-known/` under `/var/www-smaltino-links/.well-known/`
   on the host, and the page's four files (`index.html`, `links.js`, `links.css`,
   `favicon.svg`) directly under `/var/www-smaltino-links/`. Give nginx permission to
   traverse the directories and read the files (for example 0755 for directories and 0644
   for the files). Keep this document root separate from the web client's publication
   directory. The page names the web app by the site in
   [chat.cluephone.org.conf](../chat.cluephone.org.conf); the page's test checks that.
2. On cluephone.org, `stream.d/https.conf` selects the certificate for
   `links.smaltino.org` by SNI. It terminates TLS and forwards HTTP with a PROXY
   header to `127.0.0.1:10080`. The site includes the host's shared
   `snippets/oele-https-listen.conf` so all sites on this listener agree on its options.
   On port 80, `snippets/oele-acme.conf` serves ACME challenges from `/var/www-acme`.
   Other HTTP requests receive 404. Use Certbot's webroot mode with that same directory
   for issuance and renewal. The stream frontend owns port 443. Test the nginx
   configuration before reloading and check renewal with `certbot renew --dry-run`.
   Keep raw request URLs and referrers out of HTTP-layer proxy logs.
   [nginx site](../links.smaltino.org.conf)
3. Check both HTTPS URLs from outside. Each must return its committed JSON directly with
   status 200 and content type `application/json`. Use a synthetic callback query to check
   the static browser response and the logging configuration.

```sh
curl -i https://links.smaltino.org/.well-known/assetlinks.json
curl -i https://links.smaltino.org/.well-known/apple-app-site-association
curl -i 'https://links.smaltino.org/oauth?code=example&state=example'
curl -i https://links.smaltino.org/
curl -i https://links.smaltino.org/links.js
```

For a local check, `scripts/test-sign-in-links.sh` runs nginx with its stream module,
temporary Unix sockets and a test certificate. It checks TLS termination, PROXY forwarding,
the HTTP challenge, JSON types and contents, host and path matching, the browser
response, the page and its headers, the logs and the iOS build entitlements. It requires
nginx, OpenSSL, curl, jq, Python 3 and Node.

## App identities and rollout

- **Android.** The site associates `net.oele.smaltino` with the signing certificate of the
  APK distributed by this project. Verify the SHA-256 certificate digest with
  `apksigner verify --print-certs RELEASE.apk` and the package name with
  `aapt2 dump badging RELEASE.apk`. Android 15 and later can apply the site's dynamic
  rules: the exact path `/oauth`, and the root `/` with a fragment that begins with `/`
  (the links to rooms). The app's verified intent filters must also restrict
  the host and exact paths for older devices. The same app also declares unverified
  filters for `matrix:` and `https://matrix.to`. Android 12 and later verify each host
  separately, so these filters do not affect this host. Android 11 and earlier verify all hosts together,
  so there the links to rooms show the chooser, and sign-in already keeps the private scheme. [Android website associations](https://developer.android.com/training/app-links/configure-assetlinks)
  For the distributed Android build (`smaltino.home=https://chat.cluephone.org/`),
  the App Link and `https://smaltino.org/` are its OAuth redirect and public client URI.
  The public client URI identifies Smaltino on the server's consent screen.
  Debug builds and releases configured with another home use their private scheme and
  client URI. Existing OAuth sessions keep their original client registrations after an update.
  Android chooses the route once, when a new browser sign-in starts. On Android 12+
  the host must be verified, link handling enabled, and this app the default handler.
  Android 7–11 keeps the private callback because its public resolver also accepts
  a manually selected default for an unverified domain.
  If the link cannot be used, the distributed app still accepts
  `org.cluephone.chat:/oauth` for attempts started on that route. As in earlier builds,
  the pending attempt lives in the app process. Start sign-in again if Android stops
  the process or installs an update while the browser is open.
  Test a signed APK with real host verification, and test again with “Open supported
  links” disabled. Complete both browser sign-in methods on the device. Also update
  an installation already signed in with the private scheme and check session renewal.
  On Android 12+ the following command shows the domain and user state.
  [Android verification checks](https://developer.android.com/training/app-links/verify-applinks)

  ```sh
  adb shell pm get-app-links --user cur net.oele.smaltino
  ```
- **iOS.** The signed main application has the application identifier
  `Y5U8QWXW6P.net.oele.smaltino`.
  Check the `application-identifier` entitlement of
  `Payload/Smaltino.app` in a distribution export using
  `codesign -d --entitlements - Payload/Smaltino.app`.
  The site lists the exact universal-link path `/oauth` and the root with a fragment that
  begins with `/` (the links to rooms) under `applinks`, and the same app under
  `webcredentials` for the HTTPS web authentication session. Apple's CDN caches the file:
  a device picks up a change when the app is installed or updated after the CDN has it. The matching app capability,
  signing profile and entitlements for this host are needed before switching iOS sign-in.
  Set `SMALTINO_IOS_SIGN_IN_LINKS=1` for an opted-in Release build. Its main app requests
  `applinks:links.smaltino.org` and `webcredentials:links.smaltino.org`. On iOS 17.4
  and later, that build registers `https://smaltino.org/` as its public OAuth client URI.
  Inspect the signed app's entitlements and its embedded profile before testing OAuth and
  SSO browser returns on a device. Other builds and iOS 17.0–17.3 use `net.oele.smaltino:/oauth`.
  `SMALTINO_IOS_APP_LINKS=1` requests `applinks:links.smaltino.org` alone, in any build
  configuration, and leaves sign-in unchanged. `scripts/ios-device.sh` sets it for the
  development build it installs on the test device, so that `PhoneLinkTests` can open links
  to rooms through iOS. Its build log names the signed app's associated domains.
  [Apple associated domains](https://developer.apple.com/documentation/xcode/supporting-associated-domains)
- **Switching sign-in.** Verify the hosted files and reciprocal links on signed builds
  before choosing the new callback for new sign-in attempts. Use the same exact redirect
  URI throughout each OAuth attempt and a public Matrix client URI whose host is a common
  base for the callback host. Debug builds and iOS 17.0–17.3 retain their existing callback.
  The web client uses its own `/oauth.html`.
  [Matrix redirect validation](https://spec.matrix.org/latest/client-server-api/#redirect-uri-validation) ·
  [Apple HTTPS callback availability](https://developer.apple.com/documentation/authenticationservices/aswebauthenticationsession/callback/https%28host%3Apath%3A%29.md)
