"""Write the main app's entitlements and the corresponding Swift Bool for Build.swift.

SMALTINO_IOS_SIGN_IN_LINKS=1 opts a Release build in to the HTTPS sign-in: the app claims
links.smaltino.org's universal links and its web credentials, and Build.verifiedSignIn is true.
SMALTINO_IOS_APP_LINKS=1 claims the universal links alone, in any configuration, and leaves
sign-in as it is: the development build that scripts/ios-device.sh puts on a test device, so
that iOS hands it a link to a room on that host. Both need the team that the site's Apple
association names.
"""
import os
import plistlib
import shutil
import sys
from pathlib import Path

SITE = "links.smaltino.org"
TEAM = "Y5U8QWXW6P"

configuration, output = sys.argv[1:]
source = Path("ios/Smaltino.entitlements")
verified = os.environ.get("SMALTINO_IOS_SIGN_IN_LINKS", "0")
app_links = os.environ.get("SMALTINO_IOS_APP_LINKS", "0")
if verified not in ("0", "1"):
    sys.exit("SMALTINO_IOS_SIGN_IN_LINKS must be 0 or 1")
if app_links not in ("0", "1"):
    sys.exit("SMALTINO_IOS_APP_LINKS must be 0 or 1")
if verified == "1" and (configuration != "Release" or os.environ.get("SMALTINO_TEAM") != TEAM):
    sys.exit("Verified sign-in requires a Release build for the team in the site's Apple association file")
if app_links == "1" and os.environ.get("SMALTINO_TEAM") != TEAM:
    sys.exit(f"SMALTINO_IOS_APP_LINKS=1 requires SMALTINO_TEAM={TEAM}, the team in the site's Apple "
             "association file (set SMALTINO_IOS_APP_LINKS=0 to build without the links)")

domains = []
if verified == "1" or app_links == "1":
    domains.append(f"applinks:{SITE}")
if verified == "1":
    domains.append(f"webcredentials:{SITE}")
if domains:
    entitlements = plistlib.loads(source.read_bytes())
    entitlements["com.apple.developer.associated-domains"] = domains
    Path(output).write_bytes(plistlib.dumps(entitlements, sort_keys=False))
else:
    shutil.copyfile(source, output)
print("true" if verified == "1" else "false")
