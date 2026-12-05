# `Account::add_recent_emoji` fails for an account that has no recent emoji yet

A new account has no recent emoji account-data event. The client treats that case as an empty list when writing the first entry. The [core implementation](../../crates/smaltino-core/src/recent_emoji.rs) also keeps the counts synchronised across devices.
