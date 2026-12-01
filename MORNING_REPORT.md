# Sparrow morning report · 2026-11-30

**This is an incremental handoff, not a 100% completion claim.** Checkout is `sparrow` at `d1557b24`; the current source/documentation changes remain uncommitted in the working tree. Latest validation: serial locked/offline app suite, 629 passed, 0 failed, 18 ignored; 9 doctests ignored; `cargo check -p sparrow-app --locked --offline`, targeted Rust formatting, and `git diff --check` passed. Earlier socket-denied test failures did not recur in the latest run. Git metadata was previously found read-only; no refs or commits were changed.

Resource Manager updates selected asset details on the next inventory scan, shows extension/byte count, and scrolls the variant list. Raster images open in a fit-relative zoom viewer with a transparency checkerboard. Asset-change backups are cleaned after successful Undo or when a later successful change supersedes them; unexpected backup contents are retained. Desktop visual interaction remains **UNVERIFIED**.

The raster editor supports reviewed resize, crop, rotation, flips, PNG/JPEG/WebP conversion, and 2×/3× variants. The iOS splash generator works on standard iOS-only projects. Resolution-aware asset groups with a base file can now be duplicated with scale folders preserved, a common collision-free suffix, base-only manifest registration, stale-source checks, and guarded Undo.

## Workstreams

| Workstream | Status | Evidence | Remaining work or acceptance |
|---|---|---|---|
| A · Shared dropdowns | Partial | 7 focused dropdown tests pass, including controlled selection and reopening. 16 Settings modal tests pass, covering selection, search preview, navigation, and draft bookkeeping at the logic level. | Five-screen keyboard/pointer scenarios and Settings Apply/OK/Cancel/Escape in the desktop. [Verification steps](OVERNIGHT_LOG.md#a-manual-verification-script-not-run-in-this-environment) |
| B · Flutter preview | Partial | 3 focused session tests pass. Earlier checkpoints passed headless Chromium interaction and Flutter save-reload/restart in a disposable project. The clean sample did not reproduce the original startup failure. | Native runtime behavior cannot be validated through Web preview. The affected project's failure, annotated Widget Previewer review, touch fidelity, and native-device checks remain **UNVERIFIED**. [Flutter preview guide](docs/flutter-testing.md) |
| C · VCS credentials and PRs | Partial | Secure-store integration, session fallback, HTTPS askpass and GitHub-compatible PR operations exist. Automated checks cover metadata, redaction, remote parsing and PR formatting/validation. | Live Secret Service/Keychain/Credential Manager, real GitHub/GHES private-repository PR operations, and private HTTPS Git flows need human verification. [VCS account guide](docs/version-control-accounts.md) |
| F · AI commit messages | Partial | Local Ollama flow supports previewing the redacted prompt from checked files; local fixture coverage exists. No live provider was used in this run. | OpenRouter PKCE, GitHub Models, cloud consent and key storage, streaming/cancel, and live provider checks remain outstanding. [AI commit guide](docs/ai-commit-messages.md) |
| D · Resource Manager | Partial | Reviewed import, single-file rename/replace/delete/duplicate, font registration, active-backup cleanup, selected-asset refresh, raster zoom, and resolution-group duplication have automated coverage. The full app suite passes. An earlier offline Flutter Web build passed with a real TTF. | Desktop picker/drop and visual preview acceptance, real Flutter packaging for group duplication, group delete/rename/replace, and native builds remain outstanding. [Asset guide](docs/flutter-projects-and-assets.md) |
| E · Launcher icons | Partial | Fixture coverage includes Android legacy/adaptive, seven-frame Windows ICO output for the standard Runner reference, standard iOS/macOS catalogs, Web and guarded byte-for-byte restoration. Backup versions 1–5 remain readable. | Linux output, iOS appearances, custom adaptive layers, monochrome icons, visual mask previews, and Windows/Android/Apple native installation checks remain outstanding. [Generator guide](docs/android-launcher-icons.md) |
| H · Splash generator | Partial | Fixture coverage includes standard Android background/light-dark outputs, optional legacy launcher-icon reuse, standard iOS background and optional centered image, plus guarded revert. iOS-only Apply and Revert passed a fixture test. | Separate Android/Web artwork, layout controls, custom flavors, rendered platform previews and native/real-device acceptance remain outstanding. [Splash guide](docs/android-splash-backgrounds.md) |
| G · Startup preloader | Audit only | Existing loader documented and a debug automation transport exists. No safe desktop benchmark was collected. | Redesign, focus/flash checks, slow/failure states, Settings preview, contact sheet and ten-run timings remain **UNVERIFIED**. The referenced `Colored.svg` remains unavailable at the recorded path. [Startup audit](OVERNIGHT_LOG.md#workstream-g--startup-preloader-refresh-audit-and-plan-baseline-unavailable) |
| I · Motion | Partial | All 12 deterministic engine tests pass. Earlier work added platform preference readers and the storage-only `ui.reduce-motion` setting. | UI integration, motion lab, live platform preference checks, settled-state visual parity and latency/frame/CPU budgets remain outstanding. [Motion audit](docs/ui-motion.md) |

## Screen-free verification

- **Tier 1** ran unit, state, file-transaction, and focused Settings and dropdown tests. This checks their outputs and state semantics. Native focus, rendering, clipping and pointer behavior remain **UNVERIFIED**.
- **Tier 2** headless Chromium was used for Flutter content in an earlier checkpoint. Sparrow's pinned Floem checkout had no supported headless renderer in the source investigation. No desktop golden images or contact sheets were generated.
- **Tier 3** Xvfb and xdotool were unavailable. A private headless Mutter launch stopped before compositor startup when D-Bus could not bind its private socket. There was no real desktop access, input, or capture.
- **Tier 4** the debug-only Unix-socket transport and registry exist. No app actions, deterministic clock, or PNG capture are wired for end-to-end scenarios. [Automation limitations](docs/ui-automation.md)

## Human verification and known gaps

- Run the numbered dropdown and Resource Manager checks in the overnight log, including a transparent raster viewer, selected-variant refresh, and group duplication with 2.0×/3.0× variants. Verify Apply/Undo and Flutter packaging in a disposable project.
- Use a private virtual display or integrated harness to run Settings and the wider keyboard, theme and 1×/1.5×/2× scaling matrix. Collect startup, frame-time, input latency and idle CPU measurements before changing startup animation or integrating motion.
- Verify live provider sign-ins, OS credential stores, approved private-repository operations, and native Android and Apple builds on their platforms. These platform/account checks cannot be completed in this Linux unattended run.
- See the [bug ledger](BUGS.md) for socket-denied fixtures and known issues, and [open human checks](QUESTIONS.md) for the recorded defaults and outstanding acceptance steps.

## Commands

```bash
CCACHE_DISABLE=1 cargo check --workspace --locked --offline
CCACHE_DISABLE=1 cargo clippy --workspace --all-targets --locked --offline
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline -- --test-threads=1
CCACHE_DISABLE=1 cargo test -p sparrow-motion --locked --offline
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline panel::resource_manager
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline selected_asset_details_follow_scan_updates
cargo build -p sparrow --locked
./target/debug/sparrow /path/to/disposable/flutter-project
```

Run the app command only in a desktop session or private compositor for visual acceptance. This checkpoint is an uncommitted working-tree diff; no stash, commit, branch change, or push was performed. Review `git status --short` and the focused diff before continuing.
