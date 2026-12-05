# Security regression checks

The checks below are useful when changing the handling of untrusted Matrix content,
the web push gateway or the dependencies shared between platforms.

- Run `scripts/audit-deps.py cargo` to review Rust dependency advisories. Use
  the `android` and `ios` subcommands for mobile dependencies. The script maps
  vendored Rust crates to their published versions for the audit.
- Run `cargo test -p smaltino-push --test webpush` for the Web Push gateway's
  request handling.
- The [iOS security regression tests](../ios/SmaltinoUITests/SweepTests.swift)
  exercise the app with test data. Follow the [iOS build instructions](../README.md#ios)
  and run the Smaltino UI tests on a simulator.

Use synthetic accounts and messages in public reports. Omit session credentials,
recovery keys, local paths and identifying details from logs and screenshots.
