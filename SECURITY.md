# Security

Smaltino holds people's conversations and the keys that encrypt them. If you find a way to
read or forge what someone sends, to get at their keys or their session, or to make one of
the apps do something its user did not ask for, please report it privately so that it can
be fixed before it is known.

**How:** use "Report a vulnerability" under the Security tab of this repository on GitHub
(private vulnerability reporting). Say what you did, what happened, and which app (web,
Android or iOS) and version or commit you tried it on; a message or request that shows it is
the best report. If you cannot use GitHub, write to hello@smaltino.org and say that it is
about security; don't put the details in that first mail.

**What it covers:** the three apps and their shared core in this repository, the push
gateway (`crates/smaltino-push`), and `links.smaltino.org`: the sign-in return address and the page for links to rooms.
A fault in a homeserver belongs with that server's project; a fault in the Matrix Rust SDK
belongs with that project, and is passed on to it if it reaches us first.

**What to expect:** an answer within a week. This is a small project without a security
team, and its code is written by AI agents with a maintainer, so a fix may take longer than
that; you will be told what is being done. Reports are credited in the fix unless you would
rather not be named.

Only the latest release of each app and the latest commit on `main` are maintained.
