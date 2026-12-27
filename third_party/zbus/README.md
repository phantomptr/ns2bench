# zbus 5.19.0, vendored with one fix

Upstream: <https://github.com/z-galaxy/zbus> (MIT). Only `src/`, `Cargo.toml` and the licence are
here; upstream's examples, tests and benchmarks, and the dev-dependencies they need, are not.

`native/Cargo.toml` redirects to this copy (`[patch.crates-io]`). Only the Linux app uses it, through
Tauri's notification and single-instance plugins. `notify-rust` uses zbus 6.9, from crates.io.

The copy and the fix come from [PS5Upload](https://github.com/phantomptr/ps5upload), compared with
crates.io's 5.19.0.

## The change: unknown header fields and flags are ignored

[RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724): a message with a header field
or a flag that zbus doesn't know was an error, which ended the connection to D-Bus. The app would then
show no notifications, and a second start would not bring the open window to the front. Upstream fixed
it in 6.9.0 (<https://github.com/z-galaxy/zbus/pull/2251>) and has no release for 5.x.

- `src/message/field_code.rs`, `fields.rs`: an unknown code is skipped; 0 stays an error.
- `src/message/header.rs`: unknown flags are left out.

Besides that, the unit tests that need a running bus or the dev-dependencies are left out, and the others
use the plain `#[test]` instead of the `test-log` crate.

Tests: `cargo test -p zbus@5.19.0 --lib unknown_field` in `native`.

Drop this copy, and the exception in `.github/workflows/security.yml`, once both plugins use zbus 6.9 or
later (<https://github.com/tauri-apps/plugins-workspace/issues/3716>), or a fixed 5.x is released.
