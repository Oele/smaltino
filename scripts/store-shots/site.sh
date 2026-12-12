#!/usr/bin/env bash
# The pictures for the website, from those the other scripts took: each at most 1600 pixels on its
# longer side, in $OUT/site/web-desktop/, web-mobile/, android/ and ios/ (lib.sh says where $OUT
# is). With a folder named (STORE_SHOTS_SITE_INBOX, or the first argument), a choice of them is
# copied there too, light and dark of each app, with a README.md that says of each file what it
# shows, when it was taken and its alternative text.
#
#   scripts/store-shots/site.sh [INBOX]
. "$(dirname "$0")/lib.sh"
inbox=${1:-${STORE_SHOTS_SITE_INBOX:-}}

# from SOURCE_DIR to SITE_DIR [PREFIX]: every PNG, made at most 1600 on its longer side.
smaller() {
    local from=$1 to=$2 prefix=${3:-} shot
    [ -d "$from" ] || return 0
    mkdir -p "$to"
    for shot in "$from"/*.png; do
        [ -e "$shot" ] || continue
        magick "$shot" -resize '1600x1600>' -strip -define png:compression-level=9 "$to/$prefix$(basename "$shot")"
    done
}
rm -rf "$OUT/site"
smaller "$OUT/web/desktop" "$OUT/site/web-desktop"
smaller "$OUT/web/mobile" "$OUT/site/web-mobile"
smaller "$OUT/play/phone" "$OUT/site/android"
smaller "$OUT/appstore/iphone-6.9" "$OUT/site/ios"
smaller "$OUT/appstore/ipad-13" "$OUT/site/ios" ipad-
echo "pictures for the website: $OUT/site/"
[ -n "$inbox" ] || exit 0

mkdir -p "$inbox"
python3 - "$OUT" "$inbox" "$(basename "$OUT")" <<'EOF'
import os, shutil, subprocess, sys

out, inbox, taken = sys.argv[1:4]
site = os.path.join(out, "site")

# Of each app, the screens chosen, in light or dark: (folder, screen, look).
CHOSEN = [
    ("web-desktop", "01-conversation", "light"),
    ("web-desktop", "01-conversation", "dark"),
    ("web-desktop", "03-thread", "light"),
    ("web-desktop", "03-thread", "dark"),
    ("web-mobile", "01-room-list", "light"),
    ("web-mobile", "02-conversation", "dark"),
    ("android", "01-room-list", "light"),
    ("android", "01-room-list", "dark"),
    ("android", "02-conversation", "light"),
    ("android", "02-conversation", "dark"),
    ("android", "03-thread", "light"),
    ("android", "05-security", "dark"),
    ("ios", "01-room-list", "light"),
    ("ios", "01-room-list", "dark"),
    ("ios", "02-conversation", "light"),
    ("ios", "02-conversation", "dark"),
    ("ios", "03-thread", "dark"),
    ("ios", "ipad-02-conversation", "light"),
]
WHERE = {
    "web-desktop": ("web", "the web app in a desktop browser"),
    "web-mobile": ("web-mobile", "the web app in a phone's browser"),
    "android": ("android", "the Android app"),
    "ios": ("ios", "the iPhone app"),
}
SHOWS = {
    "01-room-list": "The list of conversations: a group planning a weekend in Lisbon, a chat with Leo, a book club, a family group and a neighbourhood's rooms, with counts of unread messages.",
    "01-conversation": "The list of conversations beside the open group chat \"Weekend in Lisbon\": photos, a poll about dinner, reactions and a voice message, end-to-end encrypted.",
    "02-conversation": "The group chat \"Weekend in Lisbon\", end-to-end encrypted: the end of a poll about dinner, a photo of a tiled street with reactions, and a voice message.",
    "02-poll": "A poll in the group chat \"Weekend in Lisbon\": where to have dinner on Saturday, with everyone's votes.",
    "03-thread": "A thread in the book club: four replies under a message about chapter 7, with reactions.",
    "04-sign-in": "The sign-in screen: server, username and password.",
    "05-security": "The account's security: this device is verified, and the message keys are backed up.",
}

lines = [
    "# Smaltino screenshots",
    "",
    f"Taken {taken} from the apps as they are, with a made-up demo account (all people, names, pictures and",
    "messages are invented; the photos are drawings and our own mosaic). Each picture is at most 1600 pixels",
    "on its longer side, PNG. Made with `scripts/store-shots/` in the smaltino repository.",
    "",
    "| File | What it shows | Alternative text |",
    "| --- | --- | --- |",
]
copied = 0
for folder, screen, look in CHOSEN:
    source = os.path.join(site, folder, f"{screen}-{look}.png")
    if not os.path.exists(source):
        print(f"not there, left out: {source}", file=sys.stderr)
        continue
    platform, app = WHERE[folder]
    device = app
    plain = screen
    if screen.startswith("ipad-"):
        platform, device, plain = "ipad", "the iPad app", screen[len("ipad-"):]
    # (On a desktop's screen and an iPad's, the list stands beside the conversation.)
    shown = "01-conversation" if platform == "ipad" and plain == "02-conversation" else plain
    name = f"smaltino-{platform}-{plain[3:]}-{look}.png"
    shutil.copyfile(source, os.path.join(inbox, name))
    size = subprocess.run(["identify", "-format", "%wx%h", source], capture_output=True, text=True).stdout
    shows = SHOWS[shown]
    alt = f"Smaltino, {device}, {look} theme. {shows}"
    lines.append(f"| `{name}` ({size}) | {device[0].upper() + device[1:]}, {look} theme. {shows.split(':')[0]}. | {alt} |")
    copied += 1
lines += ["", "The whole set (every screen, light and dark, at full size, and the store sizes) is in the smaltino lab", f"folder `.lab/storeshots/{taken}/`.", ""]
with open(os.path.join(inbox, "README.md"), "w") as f:
    f.write("\n".join(lines))
print(f"chosen for the website: {inbox}/ ({copied} pictures)")
EOF
