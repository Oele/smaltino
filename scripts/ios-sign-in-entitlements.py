"""Write the main app's release entitlements and the corresponding Swift Bool for Build.swift."""
import os
import plistlib
import shutil
import sys
from pathlib import Path

configuration, output = sys.argv[1:]
source = Path("ios/Smaltino.entitlements")
verified = os.environ.get("SMALTINO_IOS_SIGN_IN_LINKS", "0")
if verified == "0":
    shutil.copyfile(source, output)
elif verified == "1":
    if configuration != "Release" or os.environ.get("SMALTINO_TEAM") != "Y5U8QWXW6P":
        sys.exit("Verified sign-in requires a Release build for the team in the site's Apple association file")
    entitlements = plistlib.loads(source.read_bytes())
    entitlements["com.apple.developer.associated-domains"] = [
        "applinks:links.smaltino.org",
        "webcredentials:links.smaltino.org",
    ]
    Path(output).write_bytes(plistlib.dumps(entitlements, sort_keys=False))
else:
    sys.exit("SMALTINO_IOS_SIGN_IN_LINKS must be 0 or 1")
print("true" if verified == "1" else "false")
