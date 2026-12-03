# Sparrow master prompt progress · 2026-12-03

**Branch `overnight/2026-12-01`.** Workspace check, Clippy, the dev build, and the CLI version check passed. Clippy reports existing warnings. The previous full app suite passed 683 tests with 18 ignored and zero failures in an isolated loopback-only network namespace. All 12 motion tests passed. The animated-preloader checkpoint passed 13 focused fixtures with one unrelated live Dart test ignored. Earlier work remains in the working tree. Git metadata in the coding sandbox is read-only.

The animated preloader now assembles Sparrow’s logo facets, sweeps the finished mark once, and hands off to the fully laid-out workbench. The earlier workstreams remain in the working tree. The master prompt still has unfinished implementation and acceptance work.

## Workstreams

| Workstream | Status | Implemented and evidence | Remaining implementation or acceptance |
|---|---|---|---|
| A · Shared dropdowns | Partial | A live GNOME Wayland portal run verified pointer open, Down/Enter selection, and Escape dismissal without changing the committed Flutter device. Prior fixtures cover the controlled label, stable IDs, and popup width after resize. | Complete the per-control audit and remaining keyboard and pointer scenarios, including Settings. [UAT](docs/user-acceptance-testing.md#2-dropdowns-and-settings) |
| B · Flutter preview | Partial | The live test verified preset selection, rotation and panel dismissal. Added Fit and manual zoom, and stopped the renderer and both Flutter preview servers on panel dismissal. Private Wayland verified horizontal panning at 150% and 200% zoom while the simulated 409 × 919 dp viewport stayed fixed. Fixtures cover aspect ratio, command delivery, renderer disconnection, stale result invalidation, and the fake Flutter lifecycle. Prior PNG export fixture remains. | Verify actual Flutter app and widget rendering, screenshot save and cancel, time-to-preview, and end-to-end child process exit on panel dismissal. Pinch and the missing-Web-platform setup action remain open. [Flutter testing](docs/flutter-testing.md) |
| C · VCS credentials and PRs | Partial | The formerly blocked authenticated GET and POST fixtures passed against in-process servers in a loopback-only network namespace. Prior disposable Git fixtures cover push URL selection and askpass host scoping. | Validate OS secure stores, real private GitHub/GHES operations, and multi-account UX. GitLab and Bitbucket PR APIs remain open. [VCS accounts](docs/version-control-accounts.md) |
| D · Resource Manager | Partial | Native private Wayland verified that a selected PNG updated from 115 to 2,433 bytes, a new 2× variant appeared, the last visible variant opened in Image Viewer with the expected green pixels, and removing the file removed its row. The same asset stayed selected throughout. A ten-version fixture also verified scrolling to the 9.5× row and opening the distinct cyan image. Existing fixtures cover grouped actions and Undo. | Verify picker/drop, font preview, and native packaging. Structured manifest declarations still require manual review. [Assets guide](docs/flutter-projects-and-assets.md) |
| E · Launcher icons | Partial | Standard Flutter outputs include Android, Web, Windows ICO, Apple catalogs, and Linux hicolor exports. The target checklist selects present platforms by default. A Web-only fixture verifies Apply and Revert while leaving the Android files alone. A pixel fixture verifies adaptive mask samples. | Live previews, home-screen and themed variants, custom adaptive layers, iOS dark/tinted appearances, missing-platform setup, platform configuration edits, and native acceptance remain open. Linux installation is manual. [Launcher icon guide](docs/android-launcher-icons.md) |
| F · AI commit messages | Partial | The formerly blocked local model discovery/completion and active HTTP cancellation fixtures passed in the loopback-only namespace. OpenRouter PKCE and custom HTTPS provider rules remain covered by fixtures. | Live browser callback, exchange and inference, OS keyring integration, and native AI UI acceptance remain unverified. Streaming, first-use chooser, and additional presets remain open. [AI commit message guide](docs/ai-commit-messages.md) |
| G · Startup preloader | Animation and visual matrix verified | Build-derived facet animation and original settled SVG. The previous 140 ms wait is now a 34 ms presentation allowance. The guard keeps the workbench on the theme backdrop through resize and avoids the duplicate logo. All eight private Wayland handoffs passed at 100% and 200% in both themes. | Matched timing and native Reduce Motion remain unverified at the remaining conditions below. The standalone review controls and simulated failure flow remain open. The checked-in logo is the source because the separately named attachment was unavailable. [Startup UAT](docs/user-acceptance-testing.md#1-startup-and-workspace-handoff) |
| H · Flutter splash generator | Partial | Existing Android 12+ themes receive a reviewed system-background patch with their icon overrides, comments, and unrelated settings preserved. Fixtures verify day/night plans, byte-exact Apply/Revert, and ambiguous-input rejection. Prior guarded iOS/Web artwork and preview coverage remains. | Native builds and cold starts, Android mask/artwork generation, platform setup, flavors, iOS dark appearance, and layout controls remain open. [Splash guide](docs/android-splash-backgrounds.md) |
| I · Motion | Partial | The spring engine passed 12 tests. The startup splash samples the OS preference at launch and uses the saved app setting. | Other transitions, live desktop preference changes, the motion lab, settled-state render parity, and latency/frame/CPU measurements remain open. [Motion guide](docs/ui-motion.md) |

## Animated startup verification

Private Mutter ran two updated launches per condition against the same disposable maximized project. The 200% monitor used a 2560 × 1600 physical mode for a 1280 × 800 logical desktop, and Sparrow reported the native scale. The probe reviewed 808 compositor samples for broad black or white frames and for a return to the idle desktop during handoff. No samples were flagged. Representative frames also showed the splash logo, themed backdrop and complete workbench in every condition. [Mutter DisplayConfig interface](https://raw.githubusercontent.com/GNOME/mutter/main/data/dbus-interfaces/org.gnome.Mutter.DisplayConfig.xml)

| Theme | Display scale | Successful handoffs | Samples with a flash |
|---|---:|---:|---:|
| Islands Dark | 100% | 2 / 2 | 0 / 231 |
| Sparrow Light | 100% | 2 / 2 | 0 / 208 |
| Islands Dark | 200% | 2 / 2 | 0 / 186 |
| Sparrow Light | 200% | 2 / 2 | 0 / 183 |

Startup timings measure process entry to Sparrow’s first full workbench paint. The matched 100% runs alternated the saved baseline and updated binaries on the same private compositor with capture disabled. The 200% figures compare separate earlier baseline and final capture runs. They can show the observed differences, with less confidence about a regression.

| Theme | Scale | Runs per build | Baseline median / worst | Updated median / worst | Comparison |
|---|---:|---:|---:|---:|---|
| Islands Dark | 100% | 10 | 4,276.5 / 4,943.6 ms | 4,197.1 / 4,787.0 ms | Matched |
| Sparrow Light | 100% | 3 | 4,394.0 / 4,431.7 ms | 4,182.3 / 4,389.4 ms | Matched |
| Islands Dark | 200% | 2 | 4,210.0 / 4,238.6 ms | 4,233.2 / 4,271.9 ms | Unpaired |
| Sparrow Light | 200% | 2 | 4,479.9 / 4,532.9 ms | 4,281.0 / 4,313.7 ms | Unpaired |

The focused startup suite passed. Native Reduce Motion still needs a rerun because the capture harness did not receive an idle frame. The automatic permission review timed out twice on the private-compositor retry for matched 200% timing and Reduce Motion. The default sandbox also denied the private D-Bus socket bind. Exact per-frame presentation timing remains unverified outside the capture sample.

## Native and isolated verification

- In the normal GNOME Wayland session the user shared one disposable Sparrow window through the Remote Desktop and ScreenCast portals. Keyboard and pointer input verified Flutter Preview open, preset selection, rotation, dismissal, reopening, and Escape. The app used private XDG configuration, data, cache, and state, and the portal session was closed afterward. [XDG Remote Desktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)
- The baseline used ten fresh process launches restoring a maximized workbench against the same disposable project, software rendering, a 1,280 × 800 private Mutter monitor, and private D-Bus and PipeWire. The first-visibility proxy was the first sampled frame that differed from the idle monitor after the splash layout event. The workbench number comes from the app's paint callback. The sampling method and shared filesystem cache are part of these results.
- All eight previously blocked socket fixtures passed in a separate network namespace with only loopback enabled, private XDG settings, and the display and session bus unset. The default sandbox still denies those socket operations. [Environment ledger](BUGS.md#qa-env-001--private-socket-binding-denied)
- The broader UI light/dark and high-DPI interaction matrix, dialog focus, native Android/iOS cold starts, live credentials and providers, Flutter app touch input, and resize/typing/scroll latency remain **UNVERIFIED**. [Desktop scenarios](docs/user-acceptance-testing.md) · [Open checks](QUESTIONS.md)

## Reproduce

```sh
CCACHE_DISABLE=1 cargo check --workspace --locked --offline
CCACHE_DISABLE=1 cargo clippy --workspace --locked --offline
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline --lib --no-run
# Use the reported test executable inside a private user and network namespace.
# Enable only lo, unset the display and session bus, and set private XDG paths.
/path/to/test-executable --test-threads=8
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline --lib -- startup assembly_uses_logo_geometry
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline --lib -- fit_and_manual_zoom closing_preview
cargo test -p sparrow-motion --locked --offline
CCACHE_DISABLE=1 cargo build -p sparrow --locked --offline
SPARROW_STARTUP_TIMING=1 ./target/debug/sparrow /absolute/path/to/disposable/flutter-project
```

The startup markers are app-side measurements. The first workbench paint callback does not measure presentation by the compositor.

Review the checkpoint with `git diff`. Since it lives in the current working tree, use the diff to identify its hunks before discarding any edits.
