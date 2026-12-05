# Device list changes after a room member joins

Synapse 1.166.0 fixed a missing device-list update after an invited user joins a
room. Smaltino's lab probe exercises both classic sync and sliding sync. Run
`scripts/probe-device-list-on-join.py` against a disposable lab homeserver.

[Synapse issue #20486](https://github.com/element-hq/synapse/issues/20486) ·
[Upstream fix](https://github.com/element-hq/synapse/pull/20487)
