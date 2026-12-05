# Notification settings can read as before right after a change

An in-flight sync can briefly return the old notification settings after the homeserver has accepted an update. The [notification settings code](../../crates/smaltino-core/src/hearing.rs) waits for the expected local state before showing the updated setting.
