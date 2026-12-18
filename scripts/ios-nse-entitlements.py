"""Write the notification extension's entitlements, and say whether they claim filtering.

The extension (ios/SmaltinoNotifications) shows nothing at all for a push the app would say
nothing of (parental control, a room set to be quiet, a deleted message: see
ios/Shared/NotificationFilter.swift). iOS lets it do so only with the managed entitlement
com.apple.developer.usernotifications.filtering ("Notification (NSE) Filtering"), which Apple
granted for the App ID net.oele.smaltino.notifications and which is ticked on that App ID in
the developer portal. A build claims it unless SMALTINO_IOS_NSE_FILTERING=0: the way out for
signing that does not have it (a profile from before it was ticked, another team). Such a
build shows those pushes as they came, as a bare "New message".

Prints "true" or "false", for the Swift that tells the extension and the UI tests whether the
build claims it (scripts/build-ios.sh writes `Filtering.claimed` and
`Build.notificationFiltering`).

    python3 scripts/ios-nse-entitlements.py OUTPUT
"""
import os
import plistlib
import sys
from pathlib import Path

KEY = "com.apple.developer.usernotifications.filtering"

(output,) = sys.argv[1:]
source = Path("ios/SmaltinoNotifications.entitlements")
filtering = os.environ.get("SMALTINO_IOS_NSE_FILTERING", "1")
if filtering not in ("0", "1"):
    sys.exit("SMALTINO_IOS_NSE_FILTERING must be 0 or 1")

entitlements = plistlib.loads(source.read_bytes())
if KEY in entitlements:
    sys.exit(f"{source} must not claim {KEY} itself: SMALTINO_IOS_NSE_FILTERING decides")
if filtering == "1":
    entitlements[KEY] = True
Path(output).write_bytes(plistlib.dumps(entitlements, sort_keys=False))
print("true" if filtering == "1" else "false")
