#!/usr/bin/env python3
"""Checks that the web bindings and the mobile bindings offer the same calls.

usage: check-bindings.py

Both `crates/smaltino-web/src/lib.rs` and `crates/smaltino-ffi/src/lib.rs` translate the core,
call for call, for one kind of client. A call that one of them lacks is a feature one client
cannot have, so `scripts/check.sh` fails on it. What may differ is listed here, with why.

It also checks the feature table, `docs/FEATURES.md`: every row says, for every client,
whether the feature is there.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# (type, call): why only one side has it.
ONLY_WEB = {
    ("Client", "store_name"): "the name of the browser's databases; a device has a directory",
    ("Timeline", "close"): "UniFFI gives every object a close() of its own",
    ("Call", "close"): "UniFFI gives every object a close() of its own",
    ("Client", "set_web_pusher"): "Web Push, for a browser; the app is woken through Firebase or UnifiedPush",
    # The page reaches the core only through the client, in its worker; the app calls the
    # plain functions `first_link`, `hide_selected` and `picture_for_message` of its bindings.
    ("Client", "first_link"): "the first link in what is written, a plain function in the app's bindings",
    ("Client", "hide_selected"): "the formatting bar's \"Spoiler\", a plain function in the app's bindings",
    ("Client", "picture_for_message"): "what goes of a picture in a message, a plain function in the app's bindings",
}
ONLY_MOBILE = {
    ("Client", "store_dir"): "the directory of the device's databases; a browser has names",
    # Parental control is for the app: in a browser, another browser gets around it
    # (a tester, 2026-11-15).
    ("Client", "parental"): "parental control, for the app only",
    ("Client", "set_parental_code"): "parental control, for the app only",
    ("Client", "unlock_parental"): "parental control, for the app only",
    ("Client", "lock_parental"): "parental control, for the app only",
    ("Client", "set_parental"): "parental control, for the app only",
    ("Client", "people_of_rooms"): "parental control, for the app only",
    # An app that iOS suspends closes its databases first; nothing suspends a tab that way.
    ("Client", "pause"): "letting go of the databases before the system suspends the app",
    ("Client", "resume"): "taking the databases up again after a pause",
    # A tab never makes a second client on the databases of one it has: every change of
    # account, signing in again among them, loads the page anew (web/src/App.tsx).
    ("Client", "put_away"): "closing the databases for good before a new client opens them in the same process",
    ("Client", "rings_looked_at"): "the rings still on once looked at after a resume from a pause",
    # Renewing tokens beside another process of the app on the same stores (iOS: its
    # extension for notifications); a browser's tab is one process.
    ("Client", "restore_shared"): "a session whose renewals another process shares",
    ("OAuthSignIn", "share_renewals"): "a session whose renewals another process shares",
    ("QrLogin", "share_renewals"): "a session whose renewals another process shares",
    # Read out by a voice assistant (Siri, also in the car with CarPlay); a browser has none.
    ("Client", "unread_messages"): "what waits to be read, for a voice assistant to read out",
    ("Client", "mark_notification_read"): "marking a notification read through its event; a web notification opens the room",
    # "Decline" and "Answer" on a ring's notification, in an app woken for it before its sync
    # brought the ring (iOS); the browser's notification of a ring has no actions.
    ("Client", "decline_ring_event"): "a ring declined from its notification, by its event",
    ("Client", "dismiss_ring_event"): "a ring answered from its notification, by its event",
    # What another app shared, sent to the conversations chosen; a browser receives nothing
    # from "Share" (forwarding, which the web has, is Timeline::forward_to_rooms).
    ("Client", "send_to_rooms"): "what another app shares, sent to several conversations",
    # The community rules agreed to in the app: the stores require it of a chat app, so only
    # the store builds ask (iOS, Android's Google Play build); the web app links the rules.
    ("Client", "rules_agreed"): "the community rules, asked in the store builds only",
    ("Client", "agree_to_rules"): "the community rules, asked in the store builds only",
}

# The clients a row of the feature table answers for, in the order of its columns.
CLIENTS = ("web", "Android", "iOS")


def calls(path):
    """The public functions of every exported `impl` block, as (type, name)."""
    source = (ROOT / path).read_text()
    found = set()
    for block in re.finditer(r"#\[(?:wasm_bindgen|uniffi::export)[^\]]*\]\s*impl (\w+) \{", source):
        end = source.index("\n}\n", block.end())
        for name in re.findall(r"\n    pub (?:async )?fn (\w+)", source[block.end():end]):
            found.add((block.group(1), name))
    return found


def features():
    """Complaints about rows of the feature table that leave a client out."""
    wrong = []
    for line in (ROOT / "docs/FEATURES.md").read_text().splitlines():
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        # No features: the table's heading, the line under it, and the name of a section,
        # which stands in bold with nothing beside it.
        heading = cells[0] in ("", "Feature")
        ruled = all(cell and set(cell) <= set("-:") for cell in cells)
        section = cells[0].startswith("**") and not any(cells[1:])
        if heading or ruled or section:
            continue
        # A row that is too short leaves out the clients it has no cell for.
        said = cells[1:1 + len(CLIENTS)]
        said += [""] * (len(CLIENTS) - len(said))
        for client, cell in zip(CLIENTS, said):
            if not re.match(r"(yes|no|partly|does not apply)\b", cell):
                wrong.append(f"docs/FEATURES.md: '{cells[0]}' does not say yes, no, partly or 'does not apply' for {client}")
    return wrong


def main():
    web, mobile = calls("crates/smaltino-web/src/lib.rs"), calls("crates/smaltino-ffi/src/lib.rs")
    if len(web) < 40 or len(mobile) < 40:
        sys.exit(f"found only {len(web)} web and {len(mobile)} mobile calls: has the form of the bindings changed?")
    wrong = [f"{kind}::{name} is in the web bindings only" for kind, name in sorted(web - mobile - set(ONLY_WEB))]
    wrong += [f"{kind}::{name} is in the mobile bindings only" for kind, name in sorted(mobile - web - set(ONLY_MOBILE))]
    wrong += [f"{kind}::{name} is listed as web-only and is not" for kind, name in sorted(set(ONLY_WEB) - (web - mobile))]
    wrong += [f"{kind}::{name} is listed as mobile-only and is not" for kind, name in sorted(set(ONLY_MOBILE) - (mobile - web))]
    wrong += features()
    if wrong:
        sys.exit("\n".join(wrong))
    print(f"bindings: {len(web & mobile)} calls in both")


if __name__ == "__main__":
    main()
