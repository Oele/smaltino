# Feature development

The web, Android and iOS clients share the Matrix implementation. The
[feature comparison](FEATURES.md) records what each release target can do and
describes gaps and platform-specific behaviour. Use it when scoping a change
that affects more than one client.

Implement shared behaviour in the Rust core, expose it through the web and
mobile bindings, then connect it to each applicable interface. See
[Adding a feature](ARCHITECTURE.md#adding-a-feature) for the corresponding checks.
