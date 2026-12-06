# Local UI automation (development feature)

The opt-in `ui-automation` Cargo feature adds a newline-delimited JSON control socket to debug builds on Unix. It is disabled by default, is not compiled into release builds, and does not use OS-level mouse, keyboard, or screen-capture automation.

Build with:

```sh
mkdir -p target/ui-automation
chmod 700 target/ui-automation
cargo run -p sparrow --features sparrow-app/ui-automation -- --ui-automation-socket target/ui-automation/control.sock
```

The socket is created only when the hidden CLI option is supplied, requires an existing parent directory with no group/other permissions, gets mode `0600`, and is removed when Sparrow exits. Each connection carries one JSON request and receives one JSON response. Requests are limited to 64 KiB, typed text to 16 KiB, clock advances to 10 minutes, and UI responses time out after five seconds.

The current protocol accepts these operations:

```json
{"request_id":1,"op":"dump_tree"}
{"request_id":2,"op":"click","view_id":"<view-id>"}
{"request_id":3,"op":"hover","view_id":"<view-id>","hovered":true}
{"request_id":4,"op":"type","view_id":"<view-id>","text":"sample"}
{"request_id":5,"op":"advance_clock","time_ms":100}
{"request_id":6,"op":"capture_png","path":"target/ui-automation/frame.png"}
```

## Current scope

- `dump_tree` exposes the attached Floem view hierarchy, view IDs, parent relationships, bounds, and any semantic role/text/state registered by a component. Currently only the application root has semantic metadata.
- `click`, `hover`, and `type` dispatch only to views with a registered automation action. No application controls are registered yet.
- `advance_clock` and `capture_png` require a registered handler; Sparrow does not currently register either, so these operations return an explicit error. No screenshot is written by the current implementation.
- This is a Tier 4 transport and registry foundation, **not yet a usable scenario harness**. It cannot provide G-workstream frame captures or startup/interaction measurements. No real desktop or display server should be used as a substitute for the missing safe test tiers.
- The pinned Floem checkout has no `test` workspace member or supported offscreen view-to-PNG entry point. Its tiny-skia backend uses softbuffer surfaces, and Floem's inspector capture follows the normal window paint lifecycle. Tier 2 therefore remains unavailable without a separately validated offscreen renderer; the socket foundation does not change that limitation.

Protocol-only regression tests, which do not start Sparrow or create a window, can be run with:

```sh
cargo test -p sparrow-app --locked --features ui-automation ui_automation::tests
```