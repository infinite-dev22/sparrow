# Sparrow progress report · 2026-12-01

**Incremental progress only; this is not a 100% completion claim.** The checkout is on `overnight/2026-12-01` at `e397a1fd` (`feat(startup): redesign splash screen and startup handoff`). Linux launcher-icon export and this Web splash checkpoint are uncommitted; no push is requested or performed. Latest verification: the bounded-parallel app suite passed 640 tests, 0 failed, 18 ignored (9 doctests ignored); `cargo check`, targeted formatting, and `git diff --check` passed. A serial rerun timed out during an unrelated launcher-icon sequence; the blocking test passed in isolation and the bounded-parallel suite completed successfully. These automated results do not constitute desktop visual acceptance, and the startup redesign has no dedicated UI test or recorded visual review.

The new startup screen adds larger branding, an animated halo/progress indicator, status text, shell-environment readiness handling with the existing three-second fallback, and cancellable/idempotent cleanup. It has not been visually accepted or measured; its animation currently does not consume the stored Reduce Motion preference. The XDG ScreenCast portal delivered a frame during a Sparrow launch, but RemoteDesktop keyboard input was denied, so no interactive UAT or verified visual review was completed; temporary captures were removed.

Resource Manager now includes reviewed asset import/conflict choices and Undo, single-file rename/replace/delete/duplicate, font registration, image editing, raster zoom/checkerboard, live variant details, and resolution-group duplication. Launcher generation now includes Linux 48×48/256×256 `hicolor` exports for a safe `APPLICATION_ID`; Linux desktop-entry and package installation remain manual. Splash generation now supports the standard Flutter Web entry page with a transactional light/dark loading overlay and optional centered PNG, in addition to Android/iOS outputs. These are implementation checkpoints, not a claim that every workflow or platform is complete.

## Workstreams

| Workstream | Status | Evidence | Remaining work or acceptance |
|---|---|---|---|
| A · Shared dropdowns | Partial | Controlled selection/reopen logic and Settings modal state have focused automated coverage. | Keyboard/pointer behavior across five screens and Settings Apply/OK/Cancel/Escape need desktop UAT. [UAT](docs/user-acceptance-testing.md#2-dropdowns-and-settings) |
| B · Flutter preview | Partial | Headless Chromium/CDP interaction and save-triggered reload/restart passed in disposable-project tests; the clean sample did not reproduce the reported failure. | Test with a real project, especially the affected project if available; widget previews need a project with `@Preview` declarations. This is a web preview, not native runtime. [Guide](docs/flutter-testing.md) |
| C · VCS credentials and PRs | Partial | Secure-store integration, HTTPS askpass, redaction, and GitHub-compatible PR operations have automated coverage. | Live credential stores, private GitHub/GHES flows, and account UX remain human checks; merge/close and GitLab/Bitbucket PR APIs are not implemented. [Guide](docs/version-control-accounts.md) |
| D · Resource Manager | Partial | Reviewed import/conflict/Undo, single-file operations, font registration, image editing, raster zoom, live variant details, and resolution-group duplication have automated coverage. A disposable Flutter Web build with a registered TTF passed earlier. | Desktop picker/drop, image/font preview UX, real project packaging, and native builds remain open. Rename/delete/direct replace are limited to single-file assets. [Guide](docs/flutter-projects-and-assets.md) |
| E · Launcher icons | Partial | Android, Windows ICO, Apple catalogs, Web, and Linux `hicolor` exports are covered by fixture tests; Linux checkpoint records launcher tests passing and backup schema v6 with v1–5 compatibility. | Linux export is not installed or wired into a desktop entry. iOS appearances, custom adaptive layers, monochrome icons, rendered mask previews, and native/device acceptance remain open. [Guide](docs/android-launcher-icons.md) |
| F · AI commit messages | Partial | Local Ollama path previews redacted context from checked files; no live provider was used. | OpenRouter, GitHub Models, BYO cloud consent/storage, cancellation/streaming, per-repo disable, and live provider checks are outstanding. [Guide](docs/ai-commit-messages.md) |
| G · Startup preloader | Prototype implemented; acceptance pending | New branded startup view includes animation, status, shell readiness and timeout fallback, with cancellable timers and idempotent cleanup. | No dedicated startup regression/UI review, safe visual benchmark, slow/failure-state test, or ten-run timing report. Reduce Motion is not wired to this startup animation; source logo identity is provisional because `Colored.svg` was unavailable. [UAT](docs/user-acceptance-testing.md#1-startup-and-workspace-handoff) |
| H · Splash generator | Partial | Android/iOS remain transactional; Web-only and combined plans generate a managed CSS overlay with light/dark colors, reduced-motion handling, optional centered PNG, guarded Apply/Clear/Revert, and preserved bootstrap markup. All 31 focused splash tests pass; a Flutter 3.50.0 Web build with PNG passed a headless Chrome first-frame check. | The `flutter-first-frame` hook is undocumented publicly and only validated on Flutter 3.50.0. Web/device visual review, other Flutter versions, Android/iOS builds and devices, Android artwork, iOS dark appearance, flavor/layout controls, and rendered previews remain open. [Guide](docs/android-splash-backgrounds.md) |
| I · Motion | Partial | The deterministic spring engine has 12 tests; Linux/Windows/macOS preference readers and a storage-only `ui.reduce-motion` setting exist. | UI motion integration, live OS validation, motion lab, settled-state parity, and latency/frame/CPU budgets remain outstanding. [Guide](docs/ui-motion.md) |

## Desktop-access and verification status

- Automated unit/state/file-transaction checks are available; the latest full app suite passed 640 tests, with 18 ignored and 9 ignored doctests, using 8 test threads. The serial rerun timed out during an unrelated launcher-icon sequence; its blocking test passed in isolation. Locked offline `cargo check`, targeted formatting, and `git diff --check` passed.
- Headless Chromium/CDP validates the Flutter web surface, not Sparrow's native desktop rendering. The pinned Floem checkout has no supported offscreen view-to-PNG path; the debug Unix socket is not yet a usable end-to-end scenario harness. [Automation limits](docs/ui-automation.md)
- An XDG ScreenCast frame was captured, but remote keyboard input was denied and no interactive desktop acceptance was completed. Temporary capture files were removed. Startup visuals, focus, clipping, pointer behavior, and measured performance remain **UNVERIFIED**.

## Requested user acceptance

- Please run the prioritized checklist in [User Acceptance Testing](docs/user-acceptance-testing.md) using a disposable Flutter project. It covers the startup handoff, dropdowns/autosave, Mobile Preview, Resource Manager, launcher icons, and splash generation, with optional VCS/AI and platform-specific checks.
- Record each scenario as **PASS**, **FAIL**, **BLOCKED**, or **NOT TESTED**. Include exact steps, expected vs. actual behavior, Sparrow/OS/Flutter versions, and a screenshot or short recording when useful; redact project paths, tokens, and private repository data.
- Human checks should focus first on startup appearance/handoff, dropdown interactions, and the Resource Manager preview/apply/Undo flows. Do not treat Linux icon staging as installed integration, or Web preview as native-device validation.
- See the [bug ledger](BUGS.md) and [open human checks](QUESTIONS.md) for known limits and platform-dependent follow-up.

## Commands

```bash
CCACHE_DISABLE=1 cargo check --workspace --locked --offline
CCACHE_DISABLE=1 cargo clippy --workspace --all-targets --locked --offline
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline -- --test-threads=1
CCACHE_DISABLE=1 cargo test -p sparrow-motion --locked --offline
cargo build -p sparrow --locked --offline
./target/debug/sparrow /absolute/path/to/disposable/flutter-project
```

Run the app command in your desktop session for UAT. This report does not claim that visual or native acceptance is complete. Linux launcher export and Web splash changes remain uncommitted; no push was performed.
