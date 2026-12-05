#!/usr/bin/env bash
# Sets up, once, how the Mac signs a build for the test iPhone (scripts/ios-device.sh):
# a development certificate of the team's with its key, in a keychain of its own there.
#
#   scripts/ios-device-signing.sh          makes what is missing, and says what there is
#                                          and what is still to be done, and by whom
#
# Why not as Xcode would: Xcode signs a build for a device with the team's "Apple
# Development" certificate for this Mac, whose key is in the login keychain of the Mac's
# user. That keychain is locked to an ssh session (scripts/publish-ios.sh: the archive for
# TestFlight is signed in Apple's cloud for that reason, which a build for a device cannot
# be), and xcodebuild, finding the certificate and not its key, offers only to revoke it
# (2026-12-03). So the Mac has a second development certificate, for these builds alone,
# and a keychain that a build over ssh can open:
#   - on the Mac, ~/.config/smaltino-device/ (only its user reads it): signing.key, made
#     there and never anywhere else, and signing.csr, the request for a certificate made
#     of it; signing.cer, the certificate itself, which the owner has Apple make of that
#     request (below); keychain.password, made there, which opens
#   - ~/Library/Keychains/smaltino-device.keychain-db, with the key and the certificate in
#     it (and Apple's intermediate certificate). It is not among the user's keychains:
#     scripts/ios-device.sh puts it there for the time of a build only, so that nothing
#     else on the Mac ever comes upon it.
# The profiles (for the app, its extensions and the tests' runner, with the test iPhone in
# them) are xcodebuild's to make, through the App Store Connect API key that publish-ios.sh
# uses (-allowProvisioningUpdates -allowProvisioningDeviceRegistration), at the first
# build for the device.
#
# The certificate, by the owner, once a year (it holds a year): in a browser,
# developer.apple.com → Account → Certificates, IDs & Profiles → Certificates → "+" →
# "Apple Development" → Continue → choose ~/.config/smaltino-device/signing.csr (on the
# Mac; or its text, which this prints, saved as a file elsewhere) → Continue → Download;
# the file downloaded (development.cer) goes to ~/.config/smaltino-device/signing.cer on
# the Mac (a development.cer in the Mac's ~/Downloads that is newer than the request is
# taken from there by this). Then this, again.
set -euo pipefail
cd "$(dirname "$0")/.."
mac=${SMALTINO_MAC:-mac}

ssh -o BatchMode=yes "$mac" bash -s <<'MAC'
set -euo pipefail
dir=$HOME/.config/smaltino-device
kc=$HOME/Library/Keychains/smaltino-device.keychain-db
mkdir -p -m 700 "$dir"
cd "$dir"
umask 077
[ -s signing.key ] || openssl genrsa -out signing.key 2048 2> /dev/null
[ -s signing.csr ] || openssl req -new -key signing.key -subj "/CN=smaltino device tests" -out signing.csr
if [ ! -s signing.cer ]; then
    downloaded=$(ls -t "$HOME"/Downloads/development*.cer 2> /dev/null | head -1 || true)
    if [ -n "$downloaded" ] && [ "$downloaded" -nt signing.csr ]; then
        cp "$downloaded" signing.cer
        echo "the certificate taken from $downloaded"
    fi
fi
if [ -s signing.cer ]; then
    # Of our key, or of another: the two halves have to belong together.
    have=$(openssl x509 -inform DER -in signing.cer -noout -pubkey | openssl md5)
    mine=$(openssl rsa -in signing.key -pubout 2> /dev/null | openssl md5)
    [ "$have" = "$mine" ] || { echo "ios-device-signing: signing.cer is not of signing.key's request" >&2; exit 1; }
fi
if [ ! -s signing.cer ]; then
    echo "NOT READY: no certificate yet. The owner has Apple make one of this request (steps in scripts/ios-device-signing.sh):"
    echo "  on the Mac: $dir/signing.csr"
    cat signing.csr
    exit 3
fi
[ -s keychain.password ] || openssl rand -hex 24 > keychain.password
password=$(cat keychain.password)
[ -e "$kc" ] || security create-keychain -p "$password" "$kc"
security unlock-keychain -p "$password" "$kc"
# Never locked by time: it is out of every search but during a build.
security set-keychain-settings "$kc"
if ! security find-identity -v -p codesigning "$kc" | grep -q 'Apple Development'; then
    openssl x509 -inform DER -in signing.cer -out signing.pem
    transport=$(openssl rand -hex 12)
    openssl pkcs12 -export -inkey signing.key -in signing.pem -out signing.p12 -passout "pass:$transport"
    security import signing.p12 -k "$kc" -P "$transport" -T /usr/bin/codesign -T /usr/bin/security > /dev/null
    rm -f signing.p12 signing.pem
    # Apple's intermediate certificate, which the development certificate is signed by.
    curl -fsS https://www.apple.com/certificateauthority/AppleWWDRCAG3.cer -o wwdr.cer
    security import wwdr.cer -k "$kc" > /dev/null 2>&1 || true
    rm -f wwdr.cer
    # codesign (and Xcode's tools) may use the key without asking anyone.
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$kc" > /dev/null
fi
count=$(security find-identity -v -p codesigning "$kc" | grep -c 'Apple Development' || true)
security lock-keychain "$kc"
[ "$count" -ge 1 ] || { echo "ios-device-signing: the keychain has no valid development identity" >&2; exit 1; }
echo "READY: the keychain for the test iPhone has a development identity, until $(openssl x509 -inform DER -in signing.cer -noout -enddate | cut -d= -f2)"
MAC
