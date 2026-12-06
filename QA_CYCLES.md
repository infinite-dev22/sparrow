# QA cycles

## Cycle F — local AI safeguards and recent-style matching

- Replaced the blocking completion call with an async `reqwest` request on the existing worker thread. The UI races the request against a one-shot cancellation signal; canceling drops the in-flight HTTP future and closes the local Ollama connection. The preview has a **Cancel generation** action, its Close action cancels first, and Source Control panel cleanup also signals cancellation.
- Added `ai_commit::tests::cancelling_generation_closes_the_active_http_request`, which waits until the mock server receives the request, sends cancellation, asserts the request returns `Generation cancelled.`, and verifies the peer observes connection closure.
- Added a repository preference stored under `sparrow.ai-commit.enabled` in local Git config (default enabled); preview building and generation check it, and the Source Control preview can toggle it without editing tracked files. Disabling clears the pending prompt/suggestion and cancels in-flight generation.
- Added `ai_commit::tests::repository_ai_preference_defaults_on_and_persists_locally` for default, disable, and re-enable behavior in a temporary Git repository.
- Added opt-in `match-recent` style matching from up to five local subjects, with bounded output, secret redaction, and prompt-preview labeling that treats examples as untrusted style-only data; ordinary styles do not read history.
- Verification: all 10 focused `ai_commit::tests` passed; full `cargo test -p sparrow-app --locked --offline -- --quiet --test-threads=8` — 644 passed, 0 failed, 18 ignored; all 10 doctests ignored. `cargo check -p sparrow-app --locked --offline`, targeted Rust formatting, and `git diff --check` passed. `tokio` 1.38.0 was already in the lockfile; its macros feature added `tokio-macros` 2.3.0.
- Not yet verified: desktop button visibility/focus and toggling a repository preference during a live Ollama request, plus Ollama's server-side inference resource behavior. Cloud providers, streaming, and other listed F gaps remain open; see `docs/ai-commit-messages.md`.

## Cycle G0 — startup preloader audit (baseline unavailable)

- Audited `app::launch`, `AppData::create_windows`, `app/startup.rs`, `WindowTabData::new`, and the Floem event/view API. Startup currently waits for login-shell environment (3 s timeout, plus 140 ms after success), constructs the workbench, then closes the pulsing-halo startup window 90 ms later; workspace/proxy/Dart-LSP readiness is not reported to it.
- No baseline timings or interaction measurements were collected. `Xvfb`, `xvfb-run`, `xdotool`, Weston, and Cage are absent; Xwayland is present but would use the real Wayland compositor, so no desktop window was launched or captured. Floem's interactive inspector is not a deterministic automation hook; implementing Tier 4 remains the safe fallback. Future baseline requirements and G implementation steps are recorded in `OVERNIGHT_LOG.md`; all visual/performance claims remain `UNVERIFIED`.
- Verified the bundled logo's viewBox, 27 path count, 21 fill colors, and fill/stroke equality; `Colored.svg` itself was unavailable, so exact source identity remains unverified.
- H9 checkpoint is committed as `a1e17734`. A focused launcher drift test had one earlier reported failure but passed on isolated rerun; no reproducible failure remains. Documentation-only G0 updates require no test run.

## Cycle G1 — Tier 4 automation foundation (partial)

- Added the disabled-by-default `ui-automation` feature for Unix debug builds. An explicitly requested local socket is created only under a pre-existing private directory, uses mode `0600`, has bounded newline-delimited JSON requests, and is removed on app shutdown.
- The socket can dispatch to registered semantic actions and expose the attached Floem view tree; currently only the application root has semantic metadata. No app controls, deterministic clock, or PNG renderer are registered, so click/hover/type work only for future registered views and clock/capture return explicit unavailable errors.
- Focused protocol suite: `cargo test -p sparrow-app --locked --features ui-automation ui_automation::tests -- --nocapture` — 5 passed. Full feature-enabled suite: `cargo test -p sparrow-app --locked --features ui-automation -- --quiet` — 578 passed, 0 failed, 17 ignored; all 9 doctests ignored. Feature-enabled/default app checks and the root `sparrow` check with the dependency feature passed. Only the pre-existing unused `Icon::Theme` warning remains.
- No app window, screen capture, startup metric, or interaction baseline was produced. Tier 4 remains incomplete and G is still blocked on a safe, usable harness or virtual display; see `docs/ui-automation.md` and `QUESTIONS.md`.

### G1 follow-up — pinned Floem rendering support

- The pinned Floem workspace has no `test` crate. Its tiny-skia backend imports `softbuffer::Context` and `Surface`; `src/window_handle.rs` captures through the ordinary window paint lifecycle. No supported offscreen Floem view-to-PNG path was found, so Tier 2 cannot currently provide G frames or a substitute startup baseline.
- The focused launcher drift regression that previously failed once passed on isolated rerun: `cargo test -p sparrow-app --locked preview_warns_and_shows_diffs_for_hand_edited_generated_files -- --nocapture` — 1 passed. No failure is currently reproducible.
- No code or startup behavior changed, and no desktop window was launched. G remains blocked until a custom offscreen view renderer or safe virtual display is validated; all timing/visual claims remain `UNVERIFIED`.

## Cycle I0/I2 — motion audit and deterministic engine (partial)

- Static source inventory found startup halo pulsing, background-task progress animation, Flutter running-test rotation, panel-title action reveal, and floating text-field label transitions. Tooltips use a 600 ms show delay but no entrance animation. No UI motion was changed; the inventory and timer distinctions are in `docs/ui-motion.md`.
- No safe virtual display or deterministic visual harness is available, so resize/typing/scroll/idle-CPU baselines and visual acceptance were not collected. Linux portal and Windows `UISettings` reads are explicit APIs not connected to UI behavior; macOS reader work and UI integration remain gated on runtime verification and safe baselines.
- Added `sparrow-motion`, a standard-library-only workspace crate with analytic underdamped/critical/overdamped solutions, caller-injected monotonic clock, `ManualClock`, velocity-preserving retargeting, settle detection, provisional tokens, and a reduced-motion fade profile. It is not wired into app UI.
- Centralized reduced-motion resolution in `MotionSettings`: `SystemMotionPreference` distinguishes `Reduce`, `NoPreference`, and `Unavailable` (the default); explicit `Reduce` or the in-app preference selects the non-spatial fade. Linux and Windows readers are not automatically connected to this policy, and the app preference is not consumed by current animations.
- Added `ui.reduce-motion` to the generated UI settings catalog with a default of `false`. Its value is persisted but intentionally has no effect on existing animation until motion integration is justified by safe baselines; config tests cover default and explicit override.
- Platform-reader audit: XDG Desktop Portal Settings standardizes `org.freedesktop.appearance/reduced-motion` (`1` reduced, `0` no preference) but the portal is optional. This GNOME host returned `0`; its separate `enable-animations` key returned `true` and is not treated as an equivalent accessibility preference. Microsoft's `UISettings.AnimationsEnabled` is now read on demand; neither Windows runtime behavior nor the macOS reader is validated. See `docs/ui-motion.md`.
- `cargo test -p sparrow-motion --locked` — 8 passed; includes the 0.5 s / 0.7 damping reference coefficients, all damping branches, expected underdamped overshoot, retarget continuity, settling, invalid/backwards time, and reduced-motion selection across `Reduce`, `NoPreference`, `Unavailable`, and app-preference combinations. `cargo check -p sparrow-motion --locked` passed.
- `cargo check -p sparrow-app --locked` passed with only the pre-existing unused `Icon::Theme` warning. No desktop app was launched; see `docs/ui-motion.md` for limits and manual follow-up.

### I2 follow-up — on-demand Linux portal reader

- Added `sparrow-app::system_motion::read_system_motion_preference`, an async read of the XDG Desktop Portal Settings key `org.freedesktop.appearance/reduced-motion`. `1` maps to `Reduce`; `0` and unknown values map to `NoPreference`; portal connection/read errors map to `Unavailable`. It is not called during startup or wired into current animations.
- Mapping test passed for all three states and an unknown integer. The explicitly ignored live portal test was run manually and passed, reporting `NoPreference`; the host `gdbus` read returned `(<<uint32 0>>,)`. The Windows reader and Linux portal change subscription were added in follow-up checkpoints; macOS remains unimplemented.
- Full locked app suite: `cargo test -p sparrow-app --locked -- --quiet --test-threads=1` — 575 passed, 0 failed, 18 ignored; 9 doctests ignored. The initial default-parallel run timed out at six minutes during existing launcher-icon tests; the serial rerun completed in 322 seconds. `cargo check -p sparrow-app --locked` and `cargo test -p sparrow-motion --locked` passed; targeted `rustfmt --check` and `git diff --check` passed. The app check reports the pre-existing unused `Icon::Theme` warning.

### I2 follow-up — opt-in Linux portal change watcher

- Added `watch_system_motion_preference_changes`, using the pinned `ashpd 0.11` filtered `SettingChanged` stream for `org.freedesktop.appearance/reduced-motion`. It subscribes before the initial read, reports that value, then forwards each update; dropping the future stops listening. It is not called from startup and does not update `MotionSettings` or UI animations.
- Focused mapping coverage verifies `1` → `Reduce`, `0` → `NoPreference`, and a stream read/type error → `Unavailable`. `cargo test -p sparrow-app system_motion::tests -- --nocapture` passed (2 passed, 1 ignored); a live portal setting change was not triggered, so event delivery against the host remains unverified.

### I2 follow-up — on-demand Windows system animation reader

- Added the Windows-only `UISettings.AnimationsEnabled` reader. It initializes a WinRT MTA on a dedicated thread with the pinned `windows 0.62.2` `RoInitialize` binding, guarantees `RoUninitialize` with a drop guard, and maps disabled/enabled/thread-or-API failure to `Reduce`/`NoPreference`/`Unavailable`. It is not called at startup or connected to motion settings.
- Deterministic mapping coverage verifies all three outcomes; `cargo test -p sparrow-app --locked system_motion::tests -- --nocapture` passed on Linux (3 passed, 1 ignored). The Windows live test remains ignored; the Windows-target `cargo check` could not proceed because the host lacks the MSVC `lib.exe` archiver. No Windows runtime result is claimed.

### I2 follow-up — on-demand macOS system Reduce Motion reader

- Added the on-demand `NSWorkspace.accessibilityDisplayShouldReduceMotion` read. The pinned `objc2-app-kit 0.3.2` has a typed `NSWorkspace` but does not generate this accessor, so the reader dispatches Apple's documented selector through `objc2::msg_send!`; the release workflow's macOS deployment target is 11.0 and the property is available from macOS 10.12.
- Mapping coverage verifies `true` → `Reduce` and `false` → `NoPreference`. Focused motion tests passed (4 passed, 1 ignored); `cargo check -p sparrow-app --locked` passed; the serial full app suite passed (578 passed, 0 failed, 18 ignored; 9 doctests ignored). Targeted `rustfmt --check` and `git diff --check` passed; the existing unused `Icon::Theme` warning remains.
- No Apple Rust target is installed on this Linux host, so the macOS branch was not compiled or run. The ignored macOS reader test, OS-setting comparison, and AppKit change notification watcher remain outstanding; the reader is not connected to startup, `MotionSettings`, or UI animation.
- `preview_warns_and_shows_diffs_for_hand_edited_generated_files` failed once in an isolated run because the expected warning text was absent; the unchanged test passed on immediate isolated rerun and in the full serial suite. The failure was not reproduced, and no launcher-icon code was changed.

### I0 follow-up — source-level motion and timer inventory

- Rechecked explicit Floem animation APIs: three `.transition(...)` calls across two files (`widgets/panel_title_bar.rs`, `widgets/text_input.rs`) and one repeating keyframe animation (`panel/flutter_test_view/tree.rs`); background-task progress is an additional paint-only interpolation/sweep. Added the editor's configured delayed hover information and clarified which other UI surfaces have no explicit transition/keyframe call in the reviewed sources.
- Classified search/file-picker debounce, settings persistence debounce, tooltip delay, Resource Manager/Flutter Performance/Logcat/device polling, focus-after-layout, startup handoff timers, and opt-in test observation separately from animation. No UI animation was changed; the baseline gate remains.
- The earlier isolated launcher-icon drift test failure did not reproduce in five consecutive focused runs: `for attempt in 1 2 3 4 5; do cargo test -p sparrow-app --locked preview_warns_and_shows_diffs_for_hand_edited_generated_files -- --nocapture || exit; done` — 5/5 passed. No source change was indicated; `Icon::Theme` remains the pre-existing warning.
- Documentation-only update; the focused regression was run five times, while the full suite/build were not rerun. `git diff --check` passed.

### I2 follow-up — reduced-motion settings catalog

- Confirmed the Settings modal generates setting rows from `UIConfig::FIELDS`/`DESCS`; `ui.reduce-motion` is therefore exposed as a boolean under Settings > Appearance > Workbench without a bespoke control.
- Added `reduce_motion_setting_is_exposed_under_appearance_workbench` to protect its settings owner, section, and storage-only disclosure. This validates catalog wiring, not desktop rendering or persistence.
- Existing motion behavior and OS-reader wiring remain unchanged; safe performance baselines and target-platform reader checks still gate integration.

### I2 follow-up — directional token profiles

- Added explicit `MotionPhase::{Enter, Exit}` profiles. Existing `MotionToken::profile` remains entry-compatible; exit spring response and reduced-motion fade duration are provisionally 70% of entry values, with damping and settled targets unchanged.
- Added tests covering all three tokens and the reduced-fade duration. Profiles remain unconsumed by the UI; no active animation behavior or baseline claim changed.

### I2 follow-up — entry token contracts

- Added `entry_token_profiles_keep_their_documented_values` to assert the provisional `micro` (0.14 s, critical), `standard` (0.28 s, critical), and `emphasized` (0.36 s, damping ratio 0.9) profiles.
- Documented their intended frequency/surface rationale: short critical feedback for hover/press/focus, critical menu/popover motion, and a slight-overshoot emphasized profile for dialogs or panel changes. These profiles remain unconsumed pending safe baselines and visual tuning.
- Verification: `cargo test -p sparrow-motion --locked` — 11 passed, 0 failed; `cargo check -p sparrow-motion --locked`, `rustfmt --edition 2024 --check sparrow-motion/src/lib.rs`, and `git diff --check` passed. The full app suite and GUI/manual checks were not run for this engine-only increment.

### I2 follow-up — emphasized-token overshoot contract

- Added `emphasized_token_has_only_a_tiny_analytic_overshoot`, evaluating the spring at its analytically derived first peak and checking it matches the damping-ratio solution (about 0.15% over target, below a 0.2% test bound).
- This validates the current provisional profile mathematically only; it is not visual tuning or a performance claim, and the profile remains unused by UI code.
- Verification: `cargo test -p sparrow-motion --locked` — 12 passed, 0 failed; `cargo check -p sparrow-motion --locked`, targeted `rustfmt --edition 2024 --check sparrow-motion/src/lib.rs`, and `git diff --check` passed.

## Cycle A — dropdowns

- Baseline reproduction: added a focused test expecting active option B to select index 1; baseline list selection was `None` and the test failed before the fix.
- Targeted command: `cargo test -p sparrow-app popup -- --nocapture` — 11 passed, 0 failed.
- Device identity command: `cargo test -p sparrow-app device_choices_resolve_by_unique_stable_ids -- --nocapture` — 1 passed, 0 failed.
- Full app tests: `cargo test -p sparrow-app` — 472 passed, 0 failed, 17 ignored; doc tests had 0 failures and 8 ignored.
- Build check: `cargo check -p sparrow-app` — passed.
- Warning: existing unused `Icon::Theme` in `sparrow-app/src/title/branch_switcher.rs:397`.
- Tiers: Tier 1 unit tests ran. Tier 2 was not used for A and was verified later in B1. Tier 3 was unavailable because `Xvfb`, `xvfb-run`, and `xdotool` are absent; Tier 4 remains unverified.
- Manual screen flow, UI tree assertions, layout bounds, contrast, keyboard traversal, screenshots, and image review were not run; do not treat the workstream as visually accepted.

## Cycle B1 — Mobile Preview startup and renderer

- `flutter run --no-pub -d web-server --web-hostname 127.0.0.1 --web-port 0 --machine` in `/tmp/sparrow-preview-repro-Vkabrr` emitted a local `app.webLaunchUrl` and `app.started`; timeout exit 124 followed an intentional SIGINT after ready.
- `cargo test -p sparrow-app accepts_only_the_flutter_local_launch_event -- --nocapture` passed, including the actual `launched:false` JSON-array event shape.
- `cargo test -p sparrow-app captures_and_interacts_with_a_windowless_device_surface -- --ignored --nocapture` passed (1 test, 0.77s); verifies headless Chrome/CDP rendering, locale/dark-mode/viewport updates, touch and in-memory frame capture.
- Result is not reproduced on a clean sample; user-project-specific failure remains open. No UI screenshot or source-project change.

## Cycle B2/B3 — build targets and Flutter modes

- `flutter build web --release --no-pub` in the disposable scaffold passed (62.3s); Android/iOS manifests were not involved in Mobile Preview startup.
- Confirmed `flutter run -h --verbose` documents `web-server`, `--machine`, `--web-hostname`, and `--web-port`; `flutter widget-preview start --help --verbose` documents `--web-server` and `--machine`.
- Disposable widget-preview emitted the URL/started events but had no declared preview widget, so this is protocol validation rather than visual widget-preview acceptance.
- Sparrow repository contains no runnable first-party Flutter project; native manifest/permission requirements remain app-specific.

## Cycle B4/B5 — automatic and manual reload

- Server unit coverage: JSON-RPC `app.restart` fields and request IDs, app ID/result parsing, Dart-path filtering, and settings defaults/overrides.
- `SPARROW_PREVIEW_TEST_PROJECT=/tmp/sparrow-preview-repro-Vkabrr SPARROW_FLUTTER_BIN=/home/infinite/develop/flutter/bin/flutter cargo test -p sparrow-app dart_save_triggers_hot_reload_and_machine_protocol_supports_restart -- --ignored --nocapture` passed (1 test, 18.13s).
- The ignored test changed one Dart comment in the disposable app, observed an automatic non-full reload response, then observed a successful full restart; it restored the original source and stopped the process afterward.

## Cycle B6/B7 — profiles, locale, and diagnostics

- Device catalog tests validate 6 Android phones, 6 iPhones, one iPad, one Android tablet, 3 generic sizes, unique IDs, dated provenance, fold panels, tablet dimensions and invalid definitions.
- Headless CDP test confirms `fr-FR` takes effect in `Intl.NumberFormat`, alongside device scale, dark mode and touch.
- Diagnostic report unit test confirms Flutter/Dart version and useful mode/profile/viewport state while excluding project URL, raw status text, source, paths and secrets; event history is capped at 50 entries.
- No report file, screenshot file, user Flutter workspace, account, or remote service was used.

## Cycle B8 — Flutter Widget Previewer device context

- Regression test reproduced the issue before the fix: landscape iPhone 18 Pro still selected the fixed `(800, 760)`, 1× desktop viewport. Afterward it passed with `(874, 402)`, 3×, mobile/iOS context, dark mode and `fr-FR`.
- All three Mobile Preview session tests passed; the headless Chromium/CDP device-surface integration test passed.
- Full `cargo test -p sparrow-app`: 474 passed, 0 failed, 17 ignored; doc tests had 0 failures and 8 ignored. Edited-file `rustfmt --check` and `git diff --check` passed.
- No annotated Flutter sample was available for end-to-end Widget Previewer visual review; visual acceptance remains unverified.

## Final

- `cargo test -p sparrow-app`: 474 passed, 0 failed, 17 ignored; doctests: 0 failures, 8 ignored.
- `cargo check -p sparrow-app`: passed; one pre-existing unused `Icon::Theme` warning remains.
- Tier 2 headless integration ran successfully; Tier 3 Xvfb/xdotool and Tier 4 visual automation remain unavailable/unverified.

## Cycle C — VCS credentials and pull requests

- Account metadata round-trip confirms the serialized account record contains identity/provider/status/storage metadata but no token. Host parsing rejects embedded credentials and secret query parameters; remote parsing distinguishes HTTPS credentials from SSH-agent remotes.
- Local HTTP mock tests confirm authenticated requests use `Authorization: Bearer`, capture `X-OAuth-Scopes`, keep the token out of the request URL, and send POST JSON for PR creation. API errors use sanitized status/header-based messages.
- Git action tests reject credential-bearing HTTP URLs/arguments, redact userinfo/query secrets and known tokens from Git output, and resolve `fetch --all` plus remotes after option values. No real Git push/fetch was attempted.
- PR panel unit tests verify GitHub/GHES remote parsing, detail/diff/comment rendering, and local validation of required creation fields. Detail and list pagination enforce 500-item and 2,000-PR safety caps.
- `cargo test -p sparrow-app`: 492 passed, 0 failed, 17 ignored; doc tests: 0 failures, 8 ignored. Existing unused `Icon::Theme` warning remains.
- No real token, OS keyring service, private repository, Git operation over HTTPS, or desktop UI was exercised. Human verification remains required before relying on OS keyring or private remote behavior.

## Cycle F — Local AI commit messages

- Local loopback validation rejects remote endpoints and credentials; the mock Ollama server verifies `/api/tags`, `/v1/chat/completions`, model selection, bounded output tokens, and the redacted prompt body.
- Context tests cover checked added/tracked files, excluded `.env`, private-key/token/authorization redaction, path traversal rejection, diff limits, and subject cleanup. The implementation disables external diff/textconv and caps tracked Git output.
- `cargo test -p sparrow-app ai_commit -- --nocapture`: 6 passed, 0 failed. No live Ollama model or desktop interaction was used.
- `cargo test -p sparrow-app --locked -- --quiet`: 498 passed, 0 failed, 17 ignored; doc tests: 0 failures, 8 ignored. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed.
- Cloud providers, OAuth, real consent, cancellation, style matching, and per-repository disable remain partial/unimplemented; see `BUGS.md` and `QUESTIONS.md`.

## Cycle D — Resource Manager import and manifest edits

- Regression fixture uses CRLF, comments, blank lines, odd indentation, an existing scalar asset entry, and fonts; it confirms add, rename, and remove affect only intended lines and preserve the inline comment.
- Preview/apply tests confirm preview does not write, folder destinations append the source basename, application updates the file and manifest, stale manifests are rejected, and a destination occupied after preview is preserved. Flow-style asset blocks are rejected safely.
- `cargo test -p sparrow-app --locked panel::resource_manager::tests:: -- --nocapture`: 7 passed, 0 failed. `rustfmt --edition 2024 --check --config skip_children=true sparrow-app/src/panel/resource_manager/view/import_form.rs` and `git diff --check` passed.
- Initial checkpoint full validation: `cargo test -p sparrow-app --locked -- --quiet` — 503 passed, 0 failed, 17 ignored; doctests had 0 failures, 8 ignored. `cargo check -p sparrow-app --locked` passed.
- Batch extension: `cargo test -p sparrow-app --locked panel::resource_manager::tests:: -- --nocapture` — 9 passed, 0 failed. New cases verify existing targets are skipped without modification, only copied assets enter the manifest, and stale manifests prevent the batch from copying any files.
- Full app verification after batch changes: `cargo test -p sparrow-app --locked -- --quiet` — 505 passed, 0 failed, 17 ignored; doctests had 0 failures, 8 ignored. `cargo check -p sparrow-app --locked` passed.
- Drag-and-drop follow-up: focused import-form tests — 2 passed, 0 failed; full `cargo test -p sparrow-app --locked -- --quiet` — 507 passed, 0 failed, 17 ignored; doctests had 0 failures, 8 ignored. The import-form `rustfmt --check` and `git diff --check` passed.
- Keep both follow-up: `cargo test -p sparrow-app --locked panel::resource_manager::tests:: -- --nocapture` — 11 passed, 0 failed; `cargo test -p sparrow-app --locked resource_manager::view::import_form::tests -- --nocapture` — 2 passed, 0 failed; full `cargo test -p sparrow-app --locked -- --quiet` — 509 passed, 0 failed, 17 ignored; doctests: 8 ignored; `cargo check -p sparrow-app --locked` passed. Tests cover suffixing past occupied/duplicate names, manifest entries, and a collision introduced after preview. The targeted import-form formatter check passed; three existing compiler warnings remain.
- Explicit Pub Get offer follow-up: Resource Manager tests — 12 passed; import-form tests — 2 passed; full app suite — 510 passed, 0 failed, 17 ignored; doctests — 8 ignored; `cargo check -p sparrow-app --locked` passed. Tests verify the offer predicate for changed versus unchanged manifests. The UI offers the command only after a manifest-changing import and requires a click; no Flutter command or visual UI check was run. Three existing warnings remain.
- Type-aware destination follow-up: import-form tests — 4 passed; full app suite — 512 passed, 0 failed, 17 ignored; doctests — 8 ignored; `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed. Tests cover recognized extensions, homogeneous batches, mixed/unknown fallback, and preserving custom destinations. Picker/drop visual behavior remains unverified; three unrelated compiler warnings remain.
- Resolution-aware asset follow-up: the single-file and missing-base regressions failed before the scanner fix and now pass; `cargo test -p sparrow-app --locked panel::resource_manager::tests::inventory_ -- --nocapture` — 3 passed. Full `cargo test -p sparrow-app --locked -- --quiet` — 514 passed, 0 failed, 17 ignored; doctests — 9 ignored. `cargo check -p sparrow-app --locked` and `git diff --check` passed; only the pre-existing unused `Icon::Theme` warning remains. Whole-file `rustfmt --check` still reports broad module formatting drift, and visual grouping/Flutter packaging remain unverified.
- The full Resource Manager module has existing rustfmt drift; the check reported unrelated reflows across the file, so no broad formatting sweep was applied. Multi-selection UI, visual review, and actual Flutter consumption remain unverified.
- The upstream `android/ui.resourcemanager/` source could not be fetched because DNS resolution timed out; the official Android Resource Manager guide was reviewed and confirms drag-and-drop and bulk import conventions.
- No GUI drag-and-drop or conflict-choice interaction, Flutter build/pub-get, font registration, or real project test was run. Batch import offers Skip, explicit Replace with guarded Undo, and Keep both; full asset management and visual acceptance remain open; see `OVERNIGHT_LOG.md`, `BUGS.md`, and `QUESTIONS.md`.

## Cycle E — Android, Apple and Flutter Web launcher icons (partial)

- Android/adaptive checkpoint: the preview-count regression failed against the legacy-only plan (5 files rather than 11), then passed after adding `mipmap-anydpi-v26/ic_launcher.xml` and per-density foreground PNGs. The derived Android foreground uses a 66dp safe zone over white; no pixel mask preview or monochrome layer is provided.
- Web extension: standard Flutter `manifest.json` and `index.html` references opt in five Web outputs without rewriting either file. Maskable images use the existing opaque `#RRGGBB` background and a conservative 56% square inset; custom references or unsupported colors skip Web generation. Apply rechecks the Web references/background and hashes all outputs for revert safety.
- Apple extension: standard iOS/macOS `AppIcon` catalogs produce 15/7 unique PNGs at dimensions calculated from each declared size/scale. Catalog and Xcode settings stay byte-identical and are revalidated before Apply; default-on iOS alpha removal composites to opaque white, with a switch to preserve alpha. Custom catalogs are skipped, and Android is no longer mandatory for Apple-only projects.
- Backup schema version 4 records target outputs and includes Apple PNGs in checksum/drift refusal; explicit tests retain v1, v2 and v3 Android/Web compatibility.
- Focused command: `cargo test -p sparrow-app --locked panel::resource_manager::launcher_icons::tests:: -- --nocapture` — 26 passed, 0 failed. Coverage includes Android/Web/Apple dimensions, mask/alpha behavior, custom target/build-setting skipping, unsafe Apple paths, iOS-only/macOS-only projects, stale target configuration, byte-identical catalogs, apply/revert, modified-output refusal, and prior metadata versions.
- Full app suite: `cargo test -p sparrow-app --locked -- --quiet` — 540 passed, 0 failed, 17 ignored; doc tests: 9 ignored. `cargo check -p sparrow-app --locked` passes with one pre-existing unused `Icon::Theme` warning.
- `rustfmt --edition 2024 --check` passes for `launcher_icons.rs` and `launcher_icon_form.rs`; `git diff --check` passes. A broader check of `view.rs` reports pre-existing import/child-file formatting differences, so no unrelated reformat was applied.
- No GUI run, Android APK build, Flutter Web build, Xcode build, or device check was performed. Windows/Linux outputs, platform selection/missing-platform setup, iOS 18 appearances, layer editing, monochrome/themed icons, and rendered mask previews remain open; see `docs/android-launcher-icons.md`, `BUGS.md`, and `QUESTIONS.md`.

## Cycle H — shared transaction foundation

- Fresh scaffold created at `target/sparrow-splash-probe` with Flutter 3.50.0; it confirms Android's `drawable/launch_background.xml`, `drawable-v21/launch_background.xml`, and `values[-night]/styles.xml` launch-theme references; iOS `Base.lproj/LaunchScreen.storyboard` and `UILaunchStoryboardName=LaunchScreen`; and Web `index.html` with `<script src="flutter_bootstrap.js" async>`.
- Audit found no splash generator or shared change-set module. `launcher_icons.rs` currently owns preview snapshots, plan validation, backups, atomic writes/rollback, checksum-based revert, and versioned icon metadata in one large module.
- Added `project_changes.rs` as a configurable shared transaction for project-relative snapshots, stale-plan checks, backups, atomic apply/rollback, generated-file checksum verification, and revert; launcher icon apply/revert now use it while keeping version-1–4 metadata readable.
- Shared-engine regression coverage includes configurable metadata/backup paths, existing and newly created files, stale snapshots, duplicate paths, partial-apply rollback without overwriting an external change, and refusal to revert a user-edited generated file.
- `cargo test -p sparrow-app --locked panel::resource_manager:: -- --quiet`: 53 passed, 0 failed. Full app suite: 544 passed, 0 failed, 17 ignored; 9 doctests ignored. One pre-existing `Icon::Theme` dead-code warning remains.
- At this checkpoint, pre-overwrite drift warnings and diffs were still required for both tools. Cycle H2 below completed them for launcher icons and splash preview; the splash generator itself is introduced in Cycle H3.

## Cycle H2 — generated-file drift previews

- Regression test `preview_warns_and_shows_diffs_for_hand_edited_generated_files` failed before the change because the second launcher preview had no drift warning. It now edits an Android PNG and adaptive XML between generations and verifies warning text, a binary checksum/size summary, and a current-to-proposed text diff.
- Shared transaction tests: `cargo test -p sparrow-app --locked panel::resource_manager::project_changes::tests -- --nocapture` — 6 passed. They cover active-record drift reporting, deleted binary outputs, and confirm reverted records are ignored.
- Launcher icon tests: `cargo test -p sparrow-app --locked panel::resource_manager::launcher_icons::tests:: -- --nocapture` — 27 passed, including compatibility with launcher metadata versions 1–4.
- Full app suite: `cargo test -p sparrow-app --locked -- --quiet` — 547 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed; the existing unused `Icon::Theme` warning remains.
- Text diff output is bounded and shown before Apply; binary outputs report old/current/proposed SHA-256 values and byte sizes. No GUI review was possible; Cycle H3 adds splash preview integration.

## Cycle H3 — Android solid splash backgrounds (partial)

- The new Resource Manager action previews exact proposed output for the verified default Android template, then applies through `project_changes.rs` with stale-plan protection, retained backups, checksum-guarded revert, and shared generated-file drift reporting.
- Scope is deliberately limited to legacy `drawable`/`drawable-v21` backgrounds and light/night API-31 `windowSplashScreenBackground` styles. Light and optional dark opaque hex colors are supported; blank dark reuses light. Android 12+ retains the existing launcher icon; compile SDK 31+ is disclosed. iOS, Web, desktop, image/layout creator, flavor support, and rendered previews remain unsupported.
- Focused command: `cargo test -p sparrow-app --locked panel::resource_manager::splash_screens::tests -- --nocapture` — 6 passed. Coverage verifies read-only preview, invalid-color and invalid-settings rejection, optional-dark fallback, idempotent output, byte-exact apply/revert, and edited-generated-file drift preview.
- Full `cargo test -p sparrow-app --locked -- --quiet`: 553 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed; the pre-existing `Icon::Theme` dead-code warning remains.
- This Linux run did not perform a desktop GUI check, Android build, or on-device cold start; follow `docs/android-splash-backgrounds.md` for manual validation.

## Cycle H4 — iOS launch background (partial)

- Regression `preview_includes_verified_ios_launch_storyboard_background` failed before the change because the plan omitted `LaunchScreen.storyboard`; it now verifies the generated sRGB color, Sparrow marker, and preservation of the centered `LaunchImage` view.
- `cargo test -p sparrow-app --locked panel::resource_manager::splash_screens::tests -- --nocapture` — 9 passed. Coverage also confirms unmarked custom storyboard colors are refused, projects without `ios/` remain supported, and apply/revert restores every planned file byte-for-byte.
- Full `cargo test -p sparrow-app --locked -- --quiet` — 556 passed, 0 failed, 17 ignored; 9 doctests ignored. The previously reported launcher drift regression passes independently; `cargo check`, targeted formatting, and `git diff --check` pass with one pre-existing unused `Icon::Theme` warning.
- iOS support is static and limited to the standard launch storyboard using the light color in every appearance. Web is deferred because Flutter's current docs do not document a first-frame removal hook; the commonly cited event is undocumented.
- No GUI, Android/iOS build, or device acceptance was performed on this Linux host. See `docs/android-splash-backgrounds.md` for the manual matrix and remaining scope.

## Cycle H5 — platform target disclosure

- Added read-only folder detection for Android, iOS, Web, Windows, macOS, and Linux to the reviewed splash plan. The preview explicitly limits support to the verified default Android template and standard iOS launch storyboard; Web/desktop and flavor/scheme-specific output remain unsupported.
- A project without an Android folder now receives an actionable refusal that includes the detected-folder summary and states that missing platforms are not auto-added. Folder presence is explicitly not treated as platform validation.
- Regression coverage: the detected/unsupported-folder test failed before implementation and passes afterward; the missing-Android error test also passes. Focused splash tests: 11 passed.
- GUI review, native builds, and devices were not available; manually verify the project-specific checklist using `docs/android-splash-backgrounds.md`.

## Cycle H6 — app-code hand-off guidance

- Added a copyable Dart `Scaffold.backgroundColor` property generated from the current valid opaque light color; invalid values disable the copy action. Added an illustrative AndroidX `installSplashScreen` / `setKeepOnScreenCondition` Kotlin example with a readiness placeholder.
- UI and docs explicitly state these are copy-only hand-off examples: Sparrow edits no Dart/native app code, the AndroidX dependency/import and Activity integration are project-specific, and the splash should wait for meaningful work rather than an arbitrary timer. The Android reference was verified against the current Android Developers splash-screen documentation.
- Focused form tests: 3 passed, covering color formatting, invalid-color rejection, and the AndroidX lifecycle hook. `rustfmt --edition 2024` completed; the existing unused `Icon::Theme` warning remains.
- Clipboard/UI behavior, actual app integration, and native builds were not exercised; follow the H6 manual check in `docs/android-splash-backgrounds.md`.

## Cycle H7 — opt-in legacy launcher icon on splash

- Added an opt-in switch that reuses only the standard manifest's `@mipmap/ic_launcher` reference. Generated Android variants use bitmap resources for API 21–22, drawable resources for API 23–30 (including adaptive icons), and a background-only API-31 resource to avoid adding a duplicate over Android 12+'s system icon; the manifest is snapshot-checked but never changed.
- Focused splash planner tests: 16 passed, 0 failed. Full app suite: 566 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed. Coverage includes standard/custom references, stale-manifest refusal, API-specific layer outputs, option-off cleanup, backward-compatible settings, and byte-exact apply/revert; only the pre-existing unused `Icon::Theme` warning remains.
- Android builds, emulator/device behavior across API levels, visual toggle review, and clipboard/UI checks remain unverified on this Linux host; see the expanded manual matrix in `docs/android-splash-backgrounds.md`.

## Cycle H8 — deprecated metadata guard and iOS guidance

- Regression `preview_refuses_deprecated_flutter_splash_metadata_without_writing` was added first and failed because preview accepted the deprecated Android entry. The XML-aware preflight now refuses it, leaves `AndroidManifest.xml` byte-identical, and creates no `.sparrow` settings or backup files; the existing custom-icon validation remains the more specific error when that option is enabled.
- The splash form and preview now state Apple's static launch-screen guidance (mirror the first screen and avoid text) and disclose that Sparrow only changes the iOS background in this checkpoint. The manual guide links Apple's and Flutter's current guidance and describes the refusal.
- The deprecated-metadata regression failed against the unguarded planner (which returned `Ok(SplashPlan)`), then passed after the guard was restored. Focused test: 1 passed; splash suite: 17 passed, 0 failed. Full app suite: 567 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed; only the pre-existing unused `Icon::Theme` warning remains.
- GUI, Android/iOS builds, and device checks remain unverified; follow H8 in `QUESTIONS.md` and the manual checklist in `docs/android-splash-backgrounds.md`.

## Cycle H9 — optional centered iOS launch image

- Added an optional PNG chooser for the standard centered iOS `LaunchImage` view. The planner verifies `Info.plist`, storyboard centering, catalog slots, and first-use transparent placeholders; generates alpha-preserving aspect-fit 1x/2x/3x images at the verified 168×185-point template size; uses Sparrow's 1.25× heuristic for the 3x upscaling warning; and leaves `Contents.json` unchanged.
- Source bytes and the asset-catalog snapshot are checked again before Apply. Generated PNGs, storyboard mode, selected path, and managed-set state use the existing reversible transaction; Clear restores transparent slots and the centered template content mode, and repeated selection after Clear remains allowed.
- The clear-then-reselect regression failed before the persisted managed-set flag and passes afterward. Focused splash tests: 23 passed. Full `cargo test -p sparrow-app --locked -- --quiet`: 573 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed; only the pre-existing unused `Icon::Theme` warning remains.
- No GUI/artwork preview, Xcode build, iOS device check, or Android build was run. Android/Web artwork, dark iOS assets, layout controls, generated Web hooks, flavor support, and rendered platform composition remain open; see H9 in `QUESTIONS.md` and `docs/android-splash-backgrounds.md`.

### I8 follow-up — targeted warning cleanup

- Removed the never-constructed `Icon::Theme` enum case and its unreachable match arm from the branch switcher; themed icons used elsewhere continue to render through `theme_icon` directly.
- The reported launcher drift regression passed three consecutive correctly filtered runs; with the previously documented five passes, the failure remains unreproduced. Full serial app suite: 579 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked` passed without warnings, and `git diff --check` passed.
- `rustfmt --check` on the entire `branch_switcher.rs` reports broad existing formatting drift, so no unrelated file-wide reformat was applied. Safe desktop baseline, UI animation integration, and visual/performance acceptance remain unverified.
- This targeted pass is not the complete cross-workstream scenario sweep required by I8; outstanding items remain documented in their workstream records.

### I8 follow-up — Clippy blockers and available integrations

- Clippy exposed two test-fixture issues in Pub.dev coverage: the registry failure fixture discarded the socket read count, and a local solver fixture unwrapped a package after checking presence. The first now asserts bytes were received; the second binds the selected package in the condition. Both focused tests pass, including the ignored Dart-backed transitive-conflict scenario against a local registry.
- Removed an unreachable repeated `position.is_bottom()` branch in `PanelBuilder::add_general`; the earlier bottom-position branch already handles that case, so the active layout behavior is unchanged.
- Available ignored integration checks passed: headless Chromium/CDP device-surface capture and interaction, plus Flutter save-triggered hot reload and machine-protocol restart using a freshly created offline Flutter sample. The Pub.dev fixtures and renderer tests also pass individually.
- Full serial app suite: 579 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo clippy --workspace --all-targets --locked` exits successfully, though it reports a large existing lint backlog (363 `sparrow-app` library warnings and 378 test-target warnings). Targeted formatting for `sections.rs` and `git diff --check` pass; `pubdev.rs` and its solver retain pre-existing file-wide formatting drift.
- This does not complete the cross-workstream manual acceptance matrix: GUI review, safe startup/performance baselines, native builds/device checks, and several documented workstream scenarios remain unverified.

### D follow-up — guarded one-step asset import undo

- Migrated reviewed batch import apply to the shared project transaction, backing up created files and any changed `pubspec.yaml` under `.sparrow/resource-manager/import-backups/`. The Resource Manager toolbar exposes **Undo last import** for the current Sparrow session; undo restores manifest bytes and removes imported files only when generated checksums still match. A manifest-changing undo offers `flutter pub get` with explicit confirmation.
- Added regressions for byte-exact manifest restoration, removal of imported files and newly created destination directories, and refusal to revert after a user edits an imported file. Focused Resource Manager tests: 16 passed.
- Full serial app suite: 581 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check` for the import form and panel view, and `git diff --check` passed.
- Whole-file formatting check for `resource_manager.rs` still reports broad existing formatting drift, so no unrelated module-wide reformat was applied. UI/manual acceptance and automatic backup cleanup remain open; see `docs/flutter-projects-and-assets.md` and `QUESTIONS.md`.

### D follow-up — explicit reversible asset replacement

- Added explicit Replace to the batch conflict policy. Preview snapshots the existing regular file; the shared transaction refuses stale destinations, stores prior bytes for Undo, and checksum-guards restoration. Later duplicate targets within the same selection are skipped under Replace.
- Resource Manager tests: `cargo test -p sparrow-app --locked panel::resource_manager::tests:: -- --nocapture` — 19 passed, 0 failed. New cases cover byte-exact replacement Undo, refusal after a destination changes post-preview, and duplicate-name safety.
- Full serial app suite: `cargo test -p sparrow-app --locked -- --quiet --test-threads=1` — 584 passed, 0 failed, 18 ignored; all 9 doctests ignored. `cargo check -p sparrow-app --locked` and `git diff --check` passed. The targeted formatter check reported broad existing drift in `resource_manager.rs`; `import_form.rs` and `view.rs` had no reported formatting diffs.
- GUI conflict-choice/Undo behavior and automatic backup cleanup remain unverified/open; see `QUESTIONS.md`.

### D follow-up — duplicate single-file Flutter assets

- Added **Duplicate asset…** to the context menu for Flutter assets that contain exactly one file. It opens the existing reviewed import dialog targeting the asset's current folder and defaults to Keep both, retaining collision checks, `pubspec.yaml` updates, and the current-session guarded Undo.
- Resolution-variant groups intentionally do not expose Duplicate until the import planner can preserve nested scale-folder destinations for every member.
- The duplicate regression passed; `cargo test -p sparrow-app --locked panel::resource_manager::tests:: -- --nocapture` passed all 20 Resource Manager tests. Full serial suite: 585 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed.
- GUI review remains in the D human-check list; resolution-variant duplicate support and automatic backup cleanup are not implemented.

### D follow-up — reviewed single-file asset deletion

- Added **Delete asset…** only for context-menu assets with exactly one discovered file. The read-only plan verifies the file remains under `assets/`, scans bounded Dart source for literal path matches, shows up to eight truncated warning lines, and previews the exact `pubspec.yaml` diff before optional removal of a matching file-level declaration. Folder declarations are preserved; the dialog blocks deletion when the asset or edited manifest has unsaved editor changes.
- Delete and optional manifest edit use the shared project transaction and current-session Undo. Metadata distinguishes a deleted output from an empty generated file, remains compatible with prior records, and Undo refuses to overwrite a path recreated after deletion. A confirmed manifest change is the only path that offers `flutter pub get`.
- Added tests for a displayed reference warning/diff, comment-preserving exact-entry removal, byte-exact file/manifest Undo, and preservation of folder declarations. Focused deletion tests pass; the full serial app suite passed 589 tests with 18 ignored (9 ignored doctests); `cargo check -p sparrow-app --locked` passed.
- GUI review, `flutter pub get`, and testing against a real Flutter project remain outstanding; see the deletion checklist in `docs/flutter-projects-and-assets.md` and `QUESTIONS.md`.

### D follow-up — reviewed single-file asset rename

- Added **Rename asset…** for one regular Flutter asset under `assets/`; the reviewed transaction moves the bytes, updates only an exact scalar file declaration in `pubspec.yaml`, and preserves folder declarations and manifest formatting. Resolution-aware groups and structured manifest declarations are refused.
- Literal Dart path updates are opt-in. The preview labels them as best-effort, displays bounded diffs before writing, skips hidden paths and files over 256 KiB/invalid UTF-8, and refuses opted-in changes above 100 matching Dart files. Dirty open files, destination collisions, stale source/reference snapshots, and existing manifest destination entries are guarded.
- Focused rename tests: 9 passed, covering CRLF/comments, opt-in and opt-out references, exact Undo, preserved folder declarations, collision/stale checks, variants, unsafe names, bounded previews, and the scan cap. `cargo check -p sparrow-app --locked` passed.
- Full serial app suite: 598 passed, 0 failed, 18 ignored; 9 doctests ignored. GUI/real-project acceptance remains outstanding; no `flutter pub get` was run. See the updated D manual checklist in `OVERNIGHT_LOG.md` and `docs/flutter-projects-and-assets.md`.

## Cycle D — exact-target asset replacement

- Added a direct **Replace asset…** context-menu action for one discovered asset file. It requires a local source with the same extension, preserves the selected destination path, and leaves `pubspec.yaml` unchanged; batch import conflict handling remains separate.
- The plan reports old/new byte counts, snapshots both source and destination, refuses stale Apply, and uses the existing transaction for rollback and checksum-guarded current-session Undo. Resolution-variant groups do not expose the action.
- Focused command `cargo test -p sparrow-app --locked asset_replace_ -- --nocapture`: 3 passed, 0 failed. Full serial suite: 601 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed without warnings.
- GUI/manual Flutter-project acceptance remains outstanding; no package resolution was run.

### D follow-up — reviewed Flutter font registration

- Added an opt-in one-file font-registration path for `.ttf` and `.otf` imports. Family, weight (100–900 in 100-point steps), and normal/italic style are explicit; the preview surgically creates or merges a block-style `flutter.fonts` entry using the resolved destination, and refuses ambiguous layouts, duplicate family/weight/style entries, multiple selections, unsupported formats, and Android `res/` destinations.
- Font files and manifest edits use the reviewed asset transaction, source snapshot checks, guarded current-session Undo, and the existing explicit `flutter pub get` offer. Resource inventory labels now include both weight and style.
- `cargo test -p sparrow-app --locked --lib font_ -- --nocapture`: 9 passed, 0 failed. A disposable Flutter 3.50 project accepted `flutter pub get --offline` and `flutter build web --no-pub` with a real TTF and a Dart `TextStyle` reference to the registered family.
- Desktop picker/drop interaction, native platform builds, and font-specific edit/delete remain unverified or out of scope. The font sample preview is implemented, but visual GUI acceptance remains pending; see the expanded D checklist in `docs/flutter-projects-and-assets.md`.

### D follow-up — local asset containing-folder action

- Added **Open Containing Folder** and **Open with Default App** to Resource Manager context menus for local-project resources. The former opens the parent directory and does not guarantee file selection; the latter opens the first listed file with its system-associated application. Both use the existing platform opener, log launch failures, and are omitted for remote workspaces.
- Added path-guard coverage for in-project paths, remote/no-root state, outside paths, and parent-directory traversal, plus a scan-stamp regression for changed asset content. Existing two-second metadata rescans refresh previews when modification time or size changes. The real file-manager/external-app interaction remains a human-only check and was not launched during unattended testing.

### D follow-up — selected variant details and raster zoom

- Selected asset details now resolve variants from the current inventory, show extension and byte size where available, and remain scrollable as scans detect additions, modifications, and removals. A regression covers updated sizes, newly discovered variants, and deleted variants.
- Resource Manager's raster Image Viewer now renders on a transparency checkerboard and provides Fit, zoom-in, and zoom-out controls with a 25%–400% fit-relative range; large previews scroll instead of being clipped. SVGs remain vector-rendered without raster zoom controls.
- Focused zoom tests: 2 passed; the selected-variant refresh regression passed. The full serial app suite passed before the backup-lifecycle change: 620 passed, 0 failed, 18 ignored; 9 doctests ignored.
- Asset transaction backups now retain only the latest Undo; superseded backups are cleaned after a successful change and reverted backups after successful Undo. Cleanup validates expected regular files and leaves unexpected contents untouched. The post-change Resource Manager suite passed: 123 passed, 0 failed; `cargo check -p sparrow-app --locked --offline`, targeted `rustfmt --check`, and `git diff --check` passed. Manual GUI review and transparent-image visual acceptance remain outstanding.

### D follow-up — resolution-group duplication

- Added **Duplicate resolution group…** for multi-variant Flutter assets with a base file. Preview keeps each sibling `Nx` folder, finds one suffix that is unused across the whole group, registers only the new base path, and reuses the shared guarded Undo. Single-file duplication remains unchanged; groups without a base file do not offer the action.
- Regressions verify preserved base/2.0x bytes and paths, collision handling across one scale, base-only manifest registration, byte-exact Undo, and rejection when a source changes after preview.
- Full serial app suite: 624 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked --offline`, targeted rustfmt checks, and `git diff --check` passed. GUI review and real Flutter packaging remain unverified.

### E follow-up — standard Windows launcher ICO

- Added Windows output for the verified Flutter template path `windows/runner/resources/app_icon.ico` when `Runner.rc` references the default icon. Generates one multi-frame ICO with 16, 24, 32, 48, 64, 128, and 256 px PNG frames; configuration files are not changed.
- Backup metadata version 5 records the Windows output while retaining versions 1–4. Apply and Revert revalidate `Runner.rc`; custom references are skipped during preview and stale references block Apply/Revert.
- Launcher-icon tests: 32 passed, including multi-frame decode and byte-exact Revert, custom-reference skip, stale Apply/Revert refusal, and v4 backup compatibility. Full serial app suite: 629 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked --offline`, targeted Rust formatting, and `git diff --check` passed. Windows build/native launch and Linux icon output remain unverified/unsupported.

## Cycle E — Linux hicolor icon export

- Verified the Flutter Linux template has no `.desktop` file or standard icon install rule; `linux/CMakeLists.txt` provides the app ID, so Linux support follows the master prompt's export-and-instructions fallback rather than changing runner CMake/GTK files.
- Preview now stages safe-ID-derived 48×48 and 256×256 Freedesktop `hicolor` PNGs. Apply revalidates the ID; shared version-6 backup metadata includes the files and generated directories, with versions 1–5 still supported. Revert restores prior bytes/removes new files and refuses user-edited outputs; UI and guide state installation/desktop-entry wiring are manual.
- Launcher-icon module: 36 passed, including Linux dimensions, stale ID, unsafe ID, unchanged runner files, edited-output protection, and byte-safe Revert. Full serial app suite: 633 passed, 0 failed, 18 ignored; 9 doctests ignored. Locked offline app check, targeted `rustfmt --check`, and `git diff --check` passed.
- Desktop visual review remains unverified: the test process was launched with a disposable project, but Sparrow did not appear in AT-SPI and GNOME Shell denied `FocusApp`; no screenshot or input was made. The app/test copy was stopped and removed. Linux package/desktop integration and native builds were not claimed.

## Cycle H10 — Flutter Web splash output

- Added guarded Web-only and combined-platform planning for standard `web/index.html` files with exactly one `flutter_bootstrap.js` script tag. Sparrow inserts an idempotent marked HTML/CSS loading overlay before the unchanged bootstrap tag; it applies light/dark colors, respects reduced motion, and dismisses on the Flutter engine's `flutter-first-frame` event. Partial/duplicate markers, malformed/missing bootstrap scripts, invalid UTF-8, and missing index files are refused without writes.
- The optional PNG picker now applies to Web as well as iOS. Web stages the original alpha-preserving PNG at `web/sparrow_splash/splash.png`, displays it centered with contain sizing, rechecks source bytes before Apply, refuses unmanaged destination collisions, and includes clearing/Revert in the shared transaction. Preview remains read-only and base-href/bootstrap markup is preserved.
- Added Web-only preview/apply/revert/idempotency, malformed-template, outside-body, and user-owned-ID refusal, image collision, image staging, clear, and guarded Revert tests. Focused splash suite: 31 passed. Full app suite with 8 test threads: 640 passed, 0 failed, 18 ignored; 9 doctests ignored. Locked offline app check, targeted rustfmt, and `git diff --check` passed.
- Flutter 3.50 Web build with a centered PNG succeeded; headless Google Chrome loaded `sparrow_splash/splash.png` (HTTP 200) and confirmed the overlay element was removed after first frame. The first-frame event is undocumented publicly and only tested against Flutter 3.50.0. Other Flutter versions, visual UI acceptance, Android/iOS builds and devices, native rendering, and flavors/layout controls remain open. A serial app-suite rerun timed out during an unrelated launcher-icon sequence; the corresponding test passed in isolation and the bounded-parallel full suite passed.