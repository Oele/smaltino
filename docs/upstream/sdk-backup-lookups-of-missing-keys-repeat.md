# A key the backup does not have is asked for again at every start

A missing room key can trigger the same backup lookup each time a device restarts.
The vendored SDK limits repeat requests for keys the backup did not contain.
The fault tests in [the core](../../crates/smaltino-core/tests/faults.rs) cover
client behaviour across restarts. See [the vendor notes](../../vendor/README.md)
for how the lookup result is stored and when a client can try again.
