# Overnight run log

## Parallel master-prompt follow-up

- Delegated Android themed launcher icons, Flutter splash target transactions, and live Reduce Motion to separate workstreams. Integrated the changes with Find in Files scope checks and Resource Manager picker coverage.
- Private Wayland verified the search module checkmark, filtered results, and Escape. Picker imports of TTF and JSON preserved unrelated manifest bytes, and Undo restored the original manifest. The font rendered in Sparrow. JSON import also reproduced and verified the narrow toolbar layout fix.
- The isolated app suite passed 684 tests with 18 ignored. The Sparrow and proxy dev build passed. Private Wayland exposed clipped Apply/Revert controls in both generator forms at the default window size, prompting bounded form layouts and another native check.

## Resource import, previews, and startup export follow-up

- Ran the splash artwork, launcher context previews, and fixed-time startup export in parallel with Resource Manager native testing.
- Reproduced the pinned Wayland backend's missing drop event. Verified the keyboard multi-file Browse path in private Wayland using a PNG and JSON batch, including read-only Preview, minimal manifest change, and byte-exact Undo.
- Verified the six-target launcher strip and Web-only filtering in private Wayland. Verified the Web splash layout controls in private Wayland and checked generated page geometry at two viewports with a local browser fixture. The startup review exported its two-theme contact sheet through the native Save dialog. The combined app suite finished with 692 passes, 18 ignored, and no failures after resuming the interrupted run in four isolated shards.

## Baseline

- 2026-11-25: Started from branch `sparrow`, which was 10 commits ahead of `origin/sparrow`; created `overnight/2026-11-25` without changing the existing branch.
- 2026-11-27: Continued the master-prompt work from the existing checkpoint on new branch `overnight/2026-11-27`; the previous branch remains unchanged.
- Pre-existing untracked path `scripts/wayland/` is intentionally preserved and excluded from this work.
- Tool check: Rust 1.99.1, Cargo 1.99.1, Flutter 3.50.0; Google Chrome is installed. `Xvfb`, `xvfb-run`, `xdotool`, `cargo-nextest`, and Chromium are unavailable.
- Available screen-free test tier: Tier 1 is available through Rust unit tests. Tier 2 was verified in B1 with the existing ignored headless Chrome/CDP test. Tier 3 cannot be used because Xvfb/xdotool are unavailable; Tier 4 remains unverified.

## Workstream A — dropdown selection (implemented; UI verification incomplete)

### Existing behavior

- The app has a shared controlled UI in `sparrow-app/src/widgets/dropdown.rs`. It tracks a read function through Floem's `create_updater`, creates a fresh `floem::views::list` when the overlay opens, and forwards selection through `on_accept`.
- The shared dropdown is used by settings scope, settings rows, debug thread selection, and Gradle variant selection. The Gradle selector and several other controls also keep local state and synchronize it to a backing state in callbacks.
- The pinned Floem source at `~/.cargo/git/checkouts/floem-ab9be4e01bb293da/b0a2f3e/src/views/list.rs` shows that each list owns a separate `RwSignal<Option<usize>>` initialized to `None`. Sparrow does not initialize that list selection from the dropdown's active value. Floem's `List::selection()` allows the caller to set it.
- Baseline reproduction test confirmed the list starts with no highlighted value (`None` rather than `Some(1)` for active option B); the test passed after initializing from the controlled value.
- Baseline `Dropdown::update` closed the overlay before calling `on_accept`; selection handling now commits the controlled source and registered callbacks before dismissal.

### Selection-control inventory

| Control | File | Value storage | Popup construction | Reproduces stale-selection bug? |
|---|---|---|---|---|
| Settings scope | `sparrow-app/src/settings/modal.rs` | `project_scope`; `scope_label` is derived reactively | Shared controlled dropdown | Core source/highlight behavior covered by shared tests; no screen-level test |
| Settings modal dropdown row | `sparrow-app/src/settings/modal/setting_row.rs` | Caller-provided `RwSignal<String>` | Shared controlled dropdown | Core source/highlight behavior covered by shared tests; no screen-level test |
| Settings page dropdown row | `sparrow-app/src/settings/setting_row.rs` | Local `RwSignal<String>` initialized from the settings item; callback persists config | Shared controlled dropdown | Core source/highlight behavior covered by shared tests; config persistence not UI-tested |
| Debug thread picker | `sparrow-app/src/panel/debug_inspector/frames.rs` | Local `RwSignal` initialized from the DAP thread id | Shared controlled dropdown with custom label | Core source/highlight behavior covered by shared tests; no screen-level test |
| Gradle variant picker | `sparrow-app/src/panel/logcat/view/variant.rs` | Persisted `state.variant` is now the sole selected-value signal | Shared `dropdown_with_label` inside a `dyn_container` | Shared source/highlight tests pass; Gradle integration not UI-tested |
| Project-type radio picker | `sparrow-app/src/dart/project_wizard/view.rs` and `sparrow-app/src/widgets/radio_group.rs` | `wizard.template` shared `RwSignal` | Shared themed `M3RadioGroup`; wrapping row | Migrated; three focused logic tests pass; no screen-level scenario test |
| File-picker navigation actions | `sparrow-app/src/widgets/file_picker/navigation.rs` | Actions, not a persistent selected value | Low-level `Dropdown::custom` action list | Not migrated: action menu, no selected-value state |
| Flutter device picker | `sparrow-app/src/panel/mobile_preview/view.rs`, `session.rs`, `device.rs` | `DeviceChoice::Preset(id)` / `Flexible`; `Device.id` is a stable key | Shared `dropdown_with_label`; flexible dimensions remain in the companion controls | Unique stable-ID/resolution test passes; no UI/device test |
| Run/debug configuration picker | `sparrow-app/src/title/run_config_menu.rs` | `RunDebugConfig.dap_id`; app's active index is resolved to the stable ID | Custom grouped popup with live rows and inline Run/Debug/Edit actions; cursor stores `DapId` | Reorder identity test passes; retained bespoke UI because shared dropdown cannot represent its grouped action rows; no UI scenario |
| Browser, formatter scope, Git history date, Resource Manager module, PR state/author/label filters | `sparrow-app/src/dart/run_config_view/popups.rs`, `sparrow-app/src/formatting/view.rs`, `sparrow-app/src/panel/git_history/view.rs`, `sparrow-app/src/panel/resource_manager/view.rs`, `sparrow-app/src/panel/workflow_tools/pull_requests.rs` | Browser enum, `PathBuf`, and strings held in owning signals | Shared controlled dropdown; reactive option lists use `dyn_container` | Shared behavior tests pass; no per-screen interaction tests |
| Action/context menus, including Git Actions | 27+ `ide_popout_menu`/`Menu` call sites in `sparrow-app/src` | Actions, not a persistent selected value | `popup_menu.rs` builds action menus with a local keyboard cursor | Not migrated: no persistent selection value |

### Plan

1. Add a regression test that demonstrates a newly opened controlled list has no active row even when its source value is a non-first option.
2. Extend the shared dropdown so a controlled option's stable `PartialEq` identity initializes the newly-created list selection from the current source value; do not compare display labels or use a persisted numeric index.
3. Change selection handling to invoke the callback (which writes the controlled source) before closing the popup.
4. Run the new focused test and relevant app tests, then `cargo check`; document GUI checks that cannot be run without a virtual display.

### Verification and limitations

- Confirmed root cause: each Floem `list` has its own `RwSignal<Option<usize>>`, initialized without the controlled active option. The initial focused reproducer failed (`None` versus expected `Some(1)`) before the fix.
- The shared dropdown now finds the active option by `PartialEq` identity, tracks the source signal while open and on reopen, commits the controlled signal before later callbacks and popup dismissal, and composes multiple acceptance callbacks in registration order.
- Migrated value selectors to the shared component: browser, formatter scope, Git history date, mobile preview device, Resource Manager module, pull-request state/author/label, and the Gradle variant. The Gradle selector no longer mirrors `state.variant` in a local signal.
- The run-configuration popup remains custom for its grouped entries and inline actions, but stores `DapId` for row identity, updates its list from reactive configuration data, and follows active changes. The radio group and file-picker action list remain distinct for documented semantic reasons.
- Tests: `cargo test -p sparrow-app popup -- --nocapture` (11 passed); `cargo test -p sparrow-app device_choices_resolve_by_unique_stable_ids -- --nocapture` (1 passed); full `cargo test -p sparrow-app` (472 passed, 0 failed, 17 ignored; doc tests 0 failed, 8 ignored); `cargo check -p sparrow-app` passed.
- Known warning: `sparrow-app/src/title/branch_switcher.rs:397` has an unused `Icon::Theme` variant; it is outside this workstream.
- Tier 3 GUI verification is unavailable (`Xvfb`, `xvfb-run`, `xdotool` absent). Tier 2 was not used for A, then verified with B1's headless Chrome/CDP test. Tier 4 remains unverified. No per-screen UI tree/checkmark/label test or manual five-screen script has run; A is therefore partially verified, not claimed complete.
- Review identified extra formatter-driven diffs in touched legacy Rust files; no unrelated behavioral changes were intended. The pre-existing untracked `scripts/wayland/` remains untouched.

### A manual verification script (not run in this environment)

1. In Settings, change a dropdown to its second option, close/reopen it, and verify both the label and highlighted row; change it again through its backing setting and reopen.
2. In Run/Debug Configurations, select a different configuration, reopen the chip, reorder or rename configurations, and confirm the active `DapId` row remains highlighted; test keyboard arrows and Enter.
3. In the Dart web-run dialog, change Browser from Default to Chrome and verify the current browser label and selected row persist after reopening.
4. In Git History, switch Date to Last 7 days and confirm its active row and filter value remain aligned.
5. In Resource Manager, select a module, then change the module list and verify the selected module remains represented; also test All modules.
6. In Mobile Preview, select a non-first device and Flexible device; verify the visible label, stable id, and dimension controls.
7. In Pull Requests, change state, author, and label filters and verify each selected row and query update.

### A radio-group migration follow-up — 2026-12-05

- Migrated the project-type picker, font-style selector, and asset-import conflict selector to `M3RadioGroup`; no legacy `radio_group(...)` callsites remain.
- Centralized selection commits for click and keyboard changes so `on_change` runs only when the value changes. Arrow navigation wraps; disabled groups and invalid/empty option indexes do not navigate.
- Added `widgets::radio_group::tests` for arrow-key directions/wrapping and disabled/invalid cases, no-op callback behavior, and error/disabled color resolution.
- Verification: focused radio-group tests — 3 passed; full offline app suite — 678 passed, 0 failed, 18 ignored; `cargo check -p sparrow-app --locked --offline`, targeted `rustfmt --check`, and `git diff --check` passed.
- This adds component logic coverage, not screen-level visual or keyboard acceptance; Workstream A remains partially verified.

## Workstream B1 — Mobile Preview (not reproduced)

- No Flutter application belonging to the supplied project was present, so did not run `flutter run` in the Sparrow repository. Generated an isolated default app at `/tmp/sparrow-preview-repro-Vkabrr` with `flutter create --no-pub`; resolved its 31 cached dependencies using `flutter pub get --offline`.
- Environment: Flutter 3.50.0 stable, Dart 3.14.0, Linux; Google Chrome is installed. `flutter run -h --verbose` confirms `--machine` outputs structured JSON, `--web-hostname` chooses the server host and `--web-port` accepts an explicit port (or selects one when omitted).
- Command run in the disposable app: `CI=1 FLUTTER_SUPPRESS_ANALYTICS=true timeout --signal=INT --kill-after=5s 90s flutter run --no-pub -d web-server --web-hostname 127.0.0.1 --web-port 0 --machine`.
- Captured output: `app.start` for `web-server`, local server at `http://127.0.0.1:34993`, `[ {"event":"app.webLaunchUrl","params":{"url":"http://127.0.0.1:34993","launched":false}} ]`, followed by `app.started`. The `launch_url` parser accepts this actual array event; no parser change was warranted.
- The command's exit code was 124 because `timeout` sent SIGINT after the server had reached `app.started`; this was intentional cleanup, not a Flutter startup failure. No Sparrow project files were used or changed.
- `cargo test -p sparrow-app accepts_only_the_flutter_local_launch_event -- --nocapture` passed. `cargo test -p sparrow-app captures_and_interacts_with_a_windowless_device_surface -- --ignored --nocapture` passed (1 test), verifying headless Chrome startup, CDP viewport/dark-mode changes, touch interaction, screenshot decoding in memory, and profile cleanup.
- Result: the reported Mobile Preview failure was not reproduced with a clean Flutter web app. The local sample verifies Flutter web-server startup and the isolated renderer separately, but not Sparrow's full desktop UI with a user app; retain the user report as unresolved pending a project-specific reproduction.
- No screenshot files or desktop input were created. Manual UI reproduction remains: open the isolated app in Sparrow, select Mobile Preview → Run app, then record the status text and whether the preview surface receives a frame.

## Workstream B2 — web build and permissions

- Repository audit found no first-party Flutter app, `web/index.html`, Android manifest, iOS `Info.plist`, or app assets. `sparrow-app/resources/scaffold_analyzer/pubspec.yaml` belongs to a Dart analyzer helper, not a runnable Flutter app. The only repository `Info.plist` is the Sparrow macOS bundle.
- The isolated Flutter scaffold contains `pubspec.yaml`, `web/index.html`, `web/manifest.json`, default web icons, `android/app/src/main/AndroidManifest.xml`, and `ios/Runner/Info.plist`; its `flutter.assets` section is empty/commented. `flutter build web --release --no-pub` succeeded and emitted `build/web` (62.3s); icon tree-shaking and the successful Wasm dry-run were informational.
- Initial hypothesis: Mobile Preview's current `flutter run -d web-server` path consumes the Flutter project's web target and declared web assets; it does not build or launch an APK/IPA, so Android/iOS permission manifests should not affect preview startup. Sparrow's asset indexer provides path suggestions but does not edit `pubspec.yaml` (`docs/flutter-projects-and-assets.md`).
- The wizard documents Android, iOS, Web, Linux, macOS, and Windows app targets (`docs/flutter-projects-and-assets.md`). Any native permission requirements are project/plugin-specific and cannot be inferred without the user's Flutter app; no permission or manifest change is recommended based on this repository audit.
- Still to verify against an actual reported project: presence of the Flutter web platform, declared assets/plugin web implementations, and any browser permissions or web-only startup errors. Do not treat the sample scaffold's success as proof for an arbitrary app.

## Workstream B3 — Flutter preview modes and commands

- Confirmed `flutter run -h --verbose` documents `--machine`, `--web-hostname`, `--web-port`, and the `web-server` device. `flutter widget-preview start --help --verbose` documents `--web-server` and `--machine`.
- In the disposable app, `flutter widget-preview start --web-server --machine` emitted `widget_preview.app.webLaunchUrl` and `widget_preview.started`, accepted by `launch_url`; the scaffold contained no widget-preview declaration, so the app reported completion without proving a real annotated widget preview. No widget-preview syntax or third-party integration is inferred.
- Sparrow's web-server mode renders the local URL through its built-in headless Chromium/CDP renderer. External URLs can be opened manually but are not attached to the Flutter process and therefore expose no reload controls.
- Unsupported/custom behavior: no APK/IPA build or native-device launch occurs; the Widget Previewer does not support hot reload controls; third-party web viewers are out of scope.

## Workstreams B4–B5 — hot reload, hot restart, and save-triggered reload

- Flutter `app.start` machine event supplies `appId`. Sparrow sends a JSON-RPC `app.restart` request on stdin with `fullRestart=false` for Hot reload and `true` for Hot restart, then waits for the matching response ID and reports success or the Flutter error.
- Recursive file watching is enabled only for Flutter app mode. Dart source Create/Modify/Remove events are filtered to `.dart`, skip `.git`, `.dart_tool`, and `build`, and are debounced for 350 ms. Repeated changes while a request is pending trigger a later reload; manual reload/restart cancels an already-scheduled save reload.
- Auto reload defaults on and persists under `[mobile-preview]`; the in-panel toggle updates both the preference and an active watcher. The file watcher reports setup/runtime errors in the status area.
- Verification: ignored integration test `dart_save_triggers_hot_reload_and_machine_protocol_supports_restart` modified and restored only `/tmp/sparrow-preview-repro-Vkabrr/lib/main.dart`; it observed automatic reload and a successful full restart (1 passed, 18.13s). Machine request/response, JSON-array app ID, debounce path filters, and error messages have unit coverage.
- No changes to the user project, build outputs, credentials, or remote services were involved.

## Workstream B6 — device catalog, geometry, locale, and approximations

- Replaced the inline device array with `sparrow-app/src/panel/mobile_preview/device-presets.toml`. It includes 6 Android phones, 6 iPhones, one iPad, one Android tablet, and 3 generic baselines; stable IDs; inner/cover displays; panel pixels, logical size, scale/density; platform/category; cutout; frame color/radius; status/navigation geometry; source URL/date; and separately dated Sparrow frame-estimate notes.
- The loader rejects duplicate/empty IDs, missing dated provenance, invalid dimensions, and invalid densities. Device dropdowns are grouped by platform/category and labels remain separate from identity.
- Locale options (`en-US`, `en-GB`, `fr-FR`, `de-DE`, `ja-JP`, `ar-SA`) call CDP `Emulation.setLocaleOverride`; font-scale emulation is explicitly unsupported. The headless integration test confirms `Intl.NumberFormat().resolvedOptions().locale` changes to `fr-FR` along with viewport/dark-mode state.
- The panel exposes a dismissible, persisted approximation notice, profile source/frame notes, and detailed limitations: native plugins/permissions/hardware, system fonts/rendering, safe areas, pinch gestures, font scale, and screenshot-file saving are not emulated.
- Catalog coverage, stable IDs, source dates, fold panels, tablet orientation/scale, locale defaults, invalid custom dimensions, and non-sensitive diagnostic output have unit tests.

## Workstream B7 — diagnostics and handoff

- `Copy diagnostic` reports Sparrow version, OS, Flutter/Dart runtime version (when available), preview mode, profile ID/name, viewport, locale, dark mode, auto-reload state, and up to 50 static recent events.
- It deliberately excludes project paths, local preview URLs, source files, credentials, and raw Flutter/exception output; the privacy test sets a secret-bearing URL/status and confirms neither is copied. The adjacent UI explains this before copy.
- Manual status messages identify preview startup, watcher setup, reload/restart in progress, completion, and operation failures. No log files or screenshots were generated.

## Workstream B8 — Flutter Widget Previewer device context

- The official `flutter widget-preview start --web-server --machine` path was already available, but Sparrow forced its browser to `800×760`, 1×, desktop mode regardless of the selected device. Widget mode now uses the selected profile's logical dimensions, scale, orientation, mobile touch context, iOS/Android platform hint, dark preference, and locale, matching the app-preview renderer.
- Renamed the panel heading to **Flutter Preview**, promoted **Widget Previewer**, and hide the app-only save-reload toggle while widget previews are active. Inline help and `docs/flutter-testing.md` explain Flutter's `@Preview` metadata and the reload/native-runtime limitations.
- The new viewport regression test failed before the fix with `(800, 760), 1×, desktop`; it now passes for landscape iPhone 18 Pro at `(874, 402), 3×, iOS`, with dark mode and `fr-FR` preserved.
- Verification: all three Mobile Preview session tests passed; the headless Chromium/CDP device-surface integration test passed; full `cargo test -p sparrow-app` passed (474 passed, 17 ignored); edited-file `rustfmt --check` and `git diff --check` passed.
- No annotated Flutter sample was available for end-to-end Widget Previewer visual review. The previous disposable scaffold had no `@Preview` declarations; desktop visual acceptance remains unverified.

## Final validation

- `cargo test -p sparrow-app`: 474 passed, 0 failed, 17 ignored; doc tests 0 failed, 8 ignored.
- `SPARROW_PREVIEW_TEST_PROJECT=/tmp/sparrow-preview-repro-Vkabrr SPARROW_FLUTTER_BIN=/home/infinite/develop/flutter/bin/flutter cargo test -p sparrow-app dart_save_triggers_hot_reload_and_machine_protocol_supports_restart -- --ignored --nocapture`: passed (18.13s).
- `cargo test -p sparrow-app captures_and_interacts_with_a_windowless_device_surface -- --ignored --nocapture`: passed (0.77s).
- `cargo check -p sparrow-app`: passed. Only warning is the pre-existing unused `Icon::Theme` in `sparrow-app/src/title/branch_switcher.rs:397`.
- Tier 2 headless integration is verified; Tier 3 is unavailable without Xvfb/xdotool; Tier 4 and desktop visual review remain unverified. No screenshot was saved.

## Workstream C — VCS credentials audit and plan

### Audit (before implementation)

- `sparrow-app/src/panel/workflow_tools/pull_requests.rs` derives the GitHub repository from `origin`, fetches only the first 100 PRs, and opens a selected URL in the browser. It accepts `GITHUB_TOKEN`/`GH_TOKEN` from the process environment and gives private repositories a generic error; it does not show PR details or create requests.
- `sparrow-app/src/git_actions.rs` runs reviewed Git CLI commands, including clone/fetch/pull/push, with terminal prompting disabled and no account-aware credential callback. `sparrow-proxy/src/dispatch.rs` uses libgit2 for repository inspection, not network fetch/push.
- Settings have Version Control and Git pages, but no account list, token field, secure-store status, or account actions.
- `reqwest` is already available. `git2` 0.21 is already in the workspace; no HTTP Git provider or secure credential integration is present.
- Verified `keyring` 4.2.0 via its docs.rs metadata, `cargo info`, and its downloaded `src/v1.rs`: `Entry::new`, `set_password`, `get_password`, and `delete_credential` are available. The `v1` feature selects macOS Keychain, Windows Credential Manager, and Linux Secret Service; Linux kernel-keyutils is separate and is not the selected v1 backend.

### Plan

1. Add account metadata persistence without any token field, secure-store operations on worker threads, explicit session-only in-memory fallback with a visible status, and unit tests that inspect persisted metadata and redaction. — Done.
2. Add GitHub `/user` token validation and authenticated PR listing with actionable 401/403/SSO/permission messages; keep HTTP failures sanitized and never include the bearer token in an error. — Done.
3. Feed selected HTTPS-host credentials to Git commands through a Sparrow askpass mode and child environment, never command-line arguments or `.git/config`; explain SSH remotes do not use HTTP tokens. — Done.
4. Add Version Control account controls and an inline PR-panel action to open Settings when authorization is missing. — Done.
5. Add PR pagination, details/files/comments, and user-triggered creation; run targeted/full tests and document live-only verification. — Done, with stated caps and live checks outstanding.

### Implementation and verification

- Added `keyring` 4.2.0 with the explicit `v1` backend and `zeroize`; serialized keyring operations; persisted only host, username, provider, status, storage kind, and active selection via atomic metadata writes. Replacing/removing secrets rolls metadata/secret state back on write failures where possible.
- The account form validates GitHub-compatible tokens with `GET /user`, records classic OAuth scopes only when the response exposes them, links to the host token page, supports multiple accounts per host, and provides add/replace/test/remove/select controls. Generic HTTPS accounts are deliberately not API-validated.
- If the OS store is unavailable, the default opt-in fallback is process-memory-only and clearly labeled; it can be disabled. No plaintext or passphrase-encrypted file fallback is implemented. Keychain, Credential Manager, and Secret Service are selected; Linux kernel-keyutils is not.
- Git HTTPS operations use a Sparrow `GIT_ASKPASS` entry point; keyring secrets are read in the askpass child, while explicitly accepted session-only secrets are passed only in child environment variables. Stored tokens are not placed in Git arguments, URLs, or `.git/config`; SSH remotes use the SSH agent, and Git output is sanitized before display.
- The PR panel now paginates through up to 2,000 requests, displays detail/file patches and conversation/review comments (up to 500 items for each endpoint), and creates a request only after an explicit user action. Private-repository auth failures expose an action that opens Version Control account settings.
- Focused PR tests passed (4 passed, 1 ignored); credential tests passed (11) and Git action tests passed (3). Full `cargo test -p sparrow-app` passed (492 passed, 0 failed, 17 ignored; doc tests 0 failed, 8 ignored). Local HTTP mocks verified bearer headers, scope metadata, POST JSON, and that tokens are not put in request URLs. Git unit tests cover HTTP credential rejection/output redaction and remote selection.
- No live token/account, private repository, clone, fetch, push, real remote mutation, or functioning OS credential-store interaction was used. Keyring integration, GitHub Enterprise API compatibility, and the account/PR UI still need human verification. PR merge/close controls and GitLab/Bitbucket PR APIs are not implemented; no such action existed in the prior panel.

## Workstream F — AI commit messages audit and plan

### Audit (before implementation)

- `SourceControlData` contains the commit-message `EditorData`, checked `file_diffs`, amend state, and commit status. The panel already has a commit text editor plus Commit/Commit and Push buttons.
- `commit_with_options` snapshots only checked `FileDiff` values and the current message, then runs `commit_selected` on a worker; the proxy commits only those paths. `FileDiff` contains paths/kinds, not reusable diff text.
- There is no AI provider/client, model picker, consent flow, token storage for AI, or AI settings page. `reqwest` is already available.
- Existing credential storage can safely inspire but must not reuse the VCS service/account identity for unrelated AI keys. No shared provider key will be added.
- Verified Ollama's current API docs: `GET /api/tags` lists local models; the local OpenAI-compatible endpoint is `POST /v1/chat/completions`, and local server requests do not require a key. No model will be downloaded or installed by Sparrow.

### Plan and scope

1. Build prompt context from the exact selected `FileDiff` set, exclude sensitive/generated/binary files, cap the diff, and redact secret patterns before a request.
2. Provide local Ollama, runtime model listing, click-only generation, and exact prompt preview; do not add a cloud endpoint or embed a key.
3. Keep all endpoint/settings data non-secret; add mock-server tests for local model listing/completion, invalid endpoints, output bounds, and redaction.
4. Add the commit-panel control and AI settings; leave cloud providers visibly unsupported rather than claiming the full F acceptance.

### F implementation and known gaps

- `SparrowConfig.ai_commit` provides the local endpoint, installed model, style, language, diff-size cap, exclusions, and enable flag. Settings can refresh/save model selection; the Source Control AI control lists local Ollama models, builds the preview from only checked paths, displays the exact redacted system/user prompt, and supports generated-subject edit/replace/append without committing.
- The service accepts only `localhost`, `127.0.0.1`, or `::1` over HTTP with proxies disabled. It limits the generated token count and response bytes, bounds Git diff output, disables external diff/textconv, excludes configured sensitive/generated patterns, redacts common credential/private-key forms, and re-redacts generated output. No cloud endpoint or key field is present.
- Six focused tests pass: selected paths/exclusions/redaction/capping, bounded path-scoped tracked diff and traversal rejection, private-key/authorization/key redaction, loopback-only validation, subject cleanup, and a local Ollama mock for model discovery/completion. UI visual acceptance and real Ollama execution were not available.
- Final verification: `cargo test -p sparrow-app --locked -- --quiet` passed (498 passed, 0 failed, 17 ignored; doc tests 0 failed, 8 ignored); `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed. Three existing unused-import/dead-code warnings remain in the pre-existing welcome/input/branch-switcher code.
- Still partial at this checkpoint: OpenRouter PKCE, GitHub Models, BYO/OpenAI-compatible cloud endpoints with consent/keyring, streaming, per-repository disable, recent-commit style matching, provider-specific terms, and the manual live-provider script. The panel used a blocking request that could not be interrupted. Follow-up implementation below adds cancellation and repository opt-out.

### F follow-up — cancellation and repository opt-out

- Replaced the blocking local completion request with async `reqwest` on the existing worker thread. A one-shot cancellation signal races the HTTP future; the preview's **Cancel generation**, **Close**, and Source Control panel cleanup cancel the request. A mock HTTP server confirms cancellation closes the connection.
- Added the non-secret local Git setting `sparrow.ai-commit.enabled`, defaulting to enabled. Source Control reads it before building prompt context and checks again immediately before generation; the preview can disable/re-enable the repository, and disabling clears its suggestion/context and cancels active inference.
- Added opt-in `match-recent` style matching from up to five bounded, secret-redacted local commit subjects; their exact prompt preview labels them as untrusted style-only examples, and other styles do not read history. Automated coverage checks repository opt-out, cancellation, style-mode isolation, five-subject bound, and secret redaction. Desktop UI, active Ollama behavior, OpenRouter PKCE, BYO cloud consent/key storage, streaming, provider-specific terms, and live-provider acceptance remain open. GitHub Models was retired by GitHub on July 30, 2026; see the official documentation link in `docs/ai-commit-messages.md`.

## Workstream D — Resource Manager audit and plan

### Audit

- The panel scans Flutter assets and fonts declared in `pubspec.yaml`, plus Android drawable/value resources; it provides list/grid views, filters, thumbnails, variant grouping, open/find/reveal actions, and Android resource previews.
- Existing writes include a single-file Flutter asset import, Android resource import, new Android color/string values, Android resource rename with an explicit reference preview, and file rename delegated to Project Explorer.
- Before the first import checkpoint, asset import accepted manually entered source/destination paths, rejected traversal and collisions, and added a `flutter.assets` entry. The first checkpoint added a picker and reviewable single-file preview/apply; fonts were scanned but not registered by the import path.
- Baseline `register_asset` validated with `serde_yaml` then inserted at a hard-coded indentation. A valid list with unusual indentation could become invalid YAML, and rebuilding the file normalized CRLF/no-final-newline formatting. The prior code had no D3 fixture covering add/remove/rename, comments, blank lines, unusual indentation, and an existing assets block.
- The official Android Resource Manager guide confirms drag-and-drop and bulk import conventions. The requested upstream source directory could not be fetched because DNS/network resolution timed out; no Android Studio code was copied.
- Flutter's official [asset and image guide](https://docs.flutter.dev/ui/assets/assets-and-images) confirms that listing a main asset includes its numeric-scale variants, and the main asset may be absent when variants exist.

### Plan

1. Add a failing formatting-preservation regression for an existing block-style asset list using comments, blank lines, unusual indentation, and CRLF. — Done; the baseline inserted a misindented list item and failed YAML validation.
2. Replace the line reconstruction with a surgical block-list editor for asset add/remove/rename; preserve surrounding bytes, validate the resulting YAML, and reject unsupported flow-style manifests rather than rewriting them. — Done for scalar entries in block-style `flutter.assets` lists.
3. Use the resulting helper in the asset import flow and test add/remove/rename on the same fixture. Then document which D capabilities remain incomplete and provide a short manual script. — Single-file preview/apply flow done.
4. Add multi-file selection with a safe conflict policy and tests for mixed collisions and stale manifests. — Done for previewed batch imports using default Skip, explicit Replace with guarded undo, and optional Keep both.
5. Accept local file drops in the open import form and route them through the existing reviewed batch-import flow. — Implemented; UI event routing remains a manual check.
6. Offer Keep both for existing and duplicate names using deterministic suffixes; retain Skip as the default and test collisions that appear after preview. — Implemented with `_2`, `_3`, and later suffixes before the extension.
7. After applying an import that changes `pubspec.yaml`, offer `flutter pub get` with explicit confirmation; preserve copied files on decline/failure and avoid offering it for an unchanged manifest. — Implemented; command execution and GUI confirmation remain manual checks.
8. Suggest type-specific destinations for homogeneous image/font/icon/data imports without overriding a customized destination. — Implemented using recognized extensions; mixed and unknown files retain `assets/`.
9. Include same-name resolution-aware variants when `pubspec.yaml` declares a single asset file, support a missing base when variants exist, and show scale labels. — Implemented and covered by fixture tests.

### D implementation and verification

- The import dialog has a local-file picker and a two-step Preview changes / Apply import flow. The picker now supports multiple selected files; the preview lists each resolved destination and a focused `pubspec.yaml` diff, and the exact batch plan is retained until confirmation.
- Batch conflicts default to visible, non-destructive Skip; the user can choose Replace to snapshot/backup an existing file or Keep both to import to the first free `_2`, `_3`, and later suffix. Replace skips later duplicate destinations within the same selection. The preview and manifest diff show the actual destination; Apply rechecks the manifest and target snapshots, uses the shared project transaction for atomic writes and rollback, and retains a checksum-guarded undo record. Legacy single-file helpers continue to refuse occupied destinations.
- `flutter.assets` add/remove/rename edits preserve CRLF, unrelated comments, ordering, blank lines, quotes, and unusual indentation in the regression fixture. Unsupported flow-style manifests are rejected. The helper is currently exercised for add by import; rename/remove UI integration is not yet done.
- The open import dialog accepts dropped files as well as picker selections. Repeated drop events append unique local files to the current source selection, folder drops are rejected, and the user still must preview and apply; the Floem event is stopped before the app-level handler that opens dropped files in the editor. Focused importer tests cover deduplication, folder rejection, and preserving selection/manual paths.
- After a successful import changes `pubspec.yaml`, the dialog offers `flutter pub get` with a separate confirmation action; it does not run automatically, and declining or a command failure leaves imported files in place. The action is available only when the import plan changes the manifest, and failures can be retried.
- When the destination is still the default `assets/`, homogeneous recognized files suggest `assets/images/`, `assets/fonts/`, `assets/icons/`, or `assets/data/`; mixed and unknown selections retain `assets/`, and a custom destination is not overwritten. The rule is extension-based and does not inspect file contents or register fonts.
- File-level Flutter asset declarations now discover same-name files in sibling positive numeric `Nx` scale folders and group them under the normalized base path; scale labels distinguish each file, and a missing base can still display its available variants. Font declarations do not use this expansion.
- Focused verification: `cargo test -p sparrow-app --locked panel::resource_manager::tests:: -- --nocapture` — 9 passed, 0 failed. Coverage includes surgical add/rename/remove, duplicate idempotency, flow-style rejection, read-only preview, batch skip behavior, stale-manifest rejection before copying, post-preview collision, and existing inventory/import behavior.
- Full verification after the batch extension: `cargo test -p sparrow-app --locked -- --quiet` — 505 passed, 0 failed, 17 ignored; doctests had 0 failures and 8 ignored. `cargo check -p sparrow-app --locked`, edited-dialog `rustfmt --check`, and `git diff --check` passed; the three warnings are pre-existing in `welcome.rs`, `text_input.rs`, and `branch_switcher.rs`.
- Drag-and-drop follow-up: the two focused import-form tests pass, and `cargo test -p sparrow-app --locked -- --quiet` passes with 507 passed, 0 failed, and 17 ignored (8 doctests ignored). Import-form `rustfmt --check` and `git diff --check` pass; the same three pre-existing warnings remain.
- Keep both follow-up: Resource Manager tests pass with coverage for existing `_2` names, duplicate incoming filenames, manifest registration of suffixed paths, and an occupied target created after preview; the two import-form tests, full app suite (509 passed, 17 ignored), and `cargo check -p sparrow-app --locked` pass. Keep both remains visually unverified.
- UI visual/multi-selection behavior, post-import confirmation, and actual Flutter consumption were not tested; no `flutter pub get` was run. `rustfmt --check` on the full Resource Manager module reports broad pre-existing formatting drift, so no whole-file reformat was applied.
- Type-aware destination tests pass (4 import-form tests); full verification passes with 512 tests, 0 failures, and 17 ignored (8 doctests ignored). `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` pass. Three pre-existing compiler warnings remain; picker/drop visual behavior is unverified.
- Resolution-aware single-file regression tests failed before the scanner change and now pass: `cargo test -p sparrow-app --locked panel::resource_manager::tests::inventory_ -- --nocapture` — 3 passed. Coverage includes 1.5x/2.0x/3.0x grouping, unrelated sibling exclusion, missing base fallback, and visible scale labels; visual presentation and Flutter packaging remain unverified.
- Full validation after resolution discovery: `cargo test -p sparrow-app --locked -- --quiet` — 514 passed, 0 failed, 17 ignored; doctests: 9 ignored. `cargo check -p sparrow-app --locked` and `git diff --check` passed; the existing unused `Icon::Theme` warning remains.
- Whole-file `rustfmt --check` still reports broad formatting drift in `resource_manager.rs`; no module-wide reformat was applied to avoid unrelated churn. Visual grouping and actual Flutter packaging remain unverified.

### D manual verification script (not run in this environment)

1. Open a local Flutter project in Sparrow, open Resource Manager, choose Import, and drop multiple image files onto the open import dialog; verify the destination suggests `assets/images/`. Repeat with a font, icon, data file, mixed selection, and a custom destination, then repeat using Browse. In a disposable project declaring `assets/icon.png` directly, verify `2.0x/` and `3.0x/` siblings appear under one resource with scale labels; also check the documented missing-base fallback.
2. Choose Preview changes; verify each destination and the added `flutter.assets` lines are listed, and no project file or manifest write occurs before Apply.
3. Apply the import; verify the file appears under the destination, the manifest changes once, and the Resource Manager inventory refreshes. Confirm the form offers `flutter pub get` only when the manifest changed; choose Not now and verify imported files remain. Use **Undo last import** and verify files and manifest are restored; edit an imported file first and confirm undo refuses without partial changes. Confirm undoing a manifest change offers `flutter pub get` again; explicitly run it to verify completion or retry status.
4. Repeat with an occupied destination in Skip mode; verify it is listed as skipped and preserved byte-for-byte. Then test Replace and Keep both: confirm Replace Undo restores exact prior bytes, Keep both uses the first free `_2`/`_3` suffix, and `flutter.assets` in flow style stops the import with an explanation.
5. Rename a file-declared asset and one covered by a folder declaration. Review the manifest diff and literal Dart matches with reference updates off and on; verify Preview writes nothing, Apply updates only the selected declaration and opted-in matches, and Undo restores all files byte-for-byte. Change a source or Dart file after Preview and confirm Apply refuses stale snapshots; check long lines, >100 matching files, hidden paths, large Dart files, and resolution-variant groups are handled as documented. Confirm a manifest change offers `flutter pub get` but does not run until confirmed.
6. In a disposable project, use a CRLF manifest with comments/blank lines and verify surrounding bytes stay unchanged. Then open the imported resource and check the app with Flutter.
7. Select a single-file asset and choose **Replace asset…**; preview a same-extension source with a different basename and verify only the selected destination's bytes change. Confirm the preview reports old/new sizes, `pubspec.yaml` remains byte-identical, mismatched extensions and stale source/target snapshots are refused, Undo restores the original bytes, edited replacements block Undo, and resolution-variant groups have no direct Replace action.

- Still outstanding for D: automatic backup/trash cleanup, folder registration strategy, font family/weight/style registration, resolution variants in the editor, built-in image editing, transparency checkerboard/zoom, and font preview. Session-only undo, Replace/Delete/Duplicate/Rename, type-based defaults, drag-and-drop, conflict choices, and `flutter pub get` confirmation remain unverified in the UI. No Flutter package resolution was run. See `BUGS.md` and `QUESTIONS.md`.

## Workstream E — launcher icon generator (partial checkpoint)

### Audit and plan

- The first checkpoint inspected a fresh Flutter Android scaffold: its manifest uses `@mipmap/ic_launcher` and it includes five legacy mipmap densities, but no adaptive-icon resource. The existing generator already had read-only preview, exact-byte backup, generated-file checksums, and safe revert logic for those five PNGs.
- Extend the same resource symbol with `mipmap-anydpi-v26/ic_launcher.xml`, keep legacy fallbacks, and derive one adaptive foreground from the selected PNG. Use a fixed white background and disclose that separate layer selection, pixel-level preview, and monochrome output are not part of this slice.
- Track any newly created adaptive resource directory so rollback/revert can remove it only when empty; preserve compatibility with already-saved version-1 legacy backup records.
- Add failing preview coverage, safe-zone and XML assertions, apply/revert coverage, then revise the dialog and handoff records. Keep custom manifest references and non-Android platform generation out of scope.

### Implementation

- The Resource Manager preview now lists five legacy PNGs, five adaptive foreground PNGs, and `mipmap-anydpi-v26/ic_launcher.xml`; it makes no project writes until the user applies. The manifest stays unchanged, with the standard Flutter icon reference selecting the API-26 adaptive resource and legacy raster resources serving older Android versions.
- Adaptive foreground canvases are 108dp in each density folder; the chosen image is fitted into a centered 66dp square safe zone with transparent padding. The XML references that foreground and `@android:color/white`. The UI and preview warn that this is a derived layer, there is no pixel-rendered mask preview, and no monochrome/themed layer or custom background/foreground editor is available.
- Apply metadata version 2 records generated file hashes and newly created adaptive directories; revert accepts version-1 records, restores exact previous bytes, refuses edited generated files, and removes only empty created directories. Existing custom `android:icon` and separate `android:roundIcon` references remain rejected.
- Updated `docs/android-launcher-icons.md`, Flutter asset guidance, `DECISIONS.md`, `BUGS.md`, `QUESTIONS.md`, and `QA_CYCLES.md` with the current capabilities and remaining manual checks.

### Verification and known gaps

- The new preview-count regression failed before implementation (5 files rather than 11). Eight focused generator tests pass, covering preview without writes, source warnings, legacy/adaptive dimensions, safe-zone bounds, adaptive XML, deterministic output, apply/revert restoration, stale preview, later user edits, custom manifest references, backup validation, and legacy metadata compatibility.
- Android-checkpoint validation: `cargo test -p sparrow-app --locked -- --quiet` passed with 522 passed, 0 failed, 17 ignored; doc tests: 9 ignored. `cargo check`, targeted formatting, and `git diff --check` passed; the pre-existing unused `Icon::Theme` warning remained.
- Web follow-up detects standard Flutter Web manifest/index references and adds the referenced 192/512 app icons, two maskable variants, and favicon to the same reviewed file plan. Maskable outputs use the manifest's supported opaque `#RRGGBB` background and a conservative 56% square safe inset. Custom references or unsupported colors skip Web; apply revalidates the previewed references/background, does not rewrite JSON/HTML, and records Web output paths/checksums and created directories in version-3 metadata while retaining version-1/2 compatibility.
- Fifteen focused launcher-icon tests pass, including standard Web output sizing and safe inset, custom-reference/color handling, stale configuration refusal, byte-preserving apply/revert, and edited-output refusal. Full app validation: `cargo test -p sparrow-app --locked -- --quiet` — 529 passed, 0 failed, 17 ignored; doctests: 9 ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` pass; one pre-existing unused `Icon::Theme` warning remains.
- No GUI run, `flutter build apk`, `flutter build web`, Xcode build, or device check was performed. Remaining E work includes Windows/Linux outputs, platform selection/missing-platform setup, iOS 18 appearances, separate layer editing/background selection, monochrome/themed icons, rendered mask/home-screen preview, and cross-platform acceptance. See `docs/android-launcher-icons.md`, `BUGS.md`, and `QUESTIONS.md`.

### E audit and plan — iOS/macOS icon catalogs

#### Audit

- The current Resource Manager accepts one PNG and previews/applies/reverts Android legacy/adaptive icons plus standard Flutter Web icons. Its path safety, backup checksums, rollback and metadata validation live in `launcher_icons.rs`; no platform checklist or iOS/macOS generator exists.
- The generated Flutter 3.50 scaffold at `target/sparrow-icon-probe` has `ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json` with 19 image slots (including 1024×1024 marketing), and `macos/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json` with 10 slots backed by seven unique PNG files. Both `project.pbxproj` files set `ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon` for their Runner configurations.
- Apple’s current Xcode asset-catalog guide says iOS can derive variants from one 1024×1024 source, while macOS requires each size. Flutter’s current scaffold already uses an all-sizes iOS set; preserve its filenames/entries and derive each pixel size from the existing `size` and `scale` values rather than rewriting `Contents.json`.
- The same generated scaffold’s Windows `Runner.rc` references `resources\\app_icon.ico`; the Linux runner has no corresponding standard icon resource hook. These platforms are not part of this Apple increment.
- `toggle_row` is the established accessible, reactive switch. The current machine is Linux, so Xcode/iOS/macOS builds and live device checks are unavailable; automated fixture tests can validate dimensions, alpha and reversible writes.

#### Plan (implemented; manual checks remain)

1. Parse and validate the standard iOS/macOS `AppIcon` catalog and matching Xcode build-setting name; skip nonstandard catalogs with a clear warning and leave their files untouched.
2. Generate each PNG at the pixel dimensions declared by `Contents.json`, keep that JSON byte-identical, and preserve all current Android/Web outputs. Add a visible, default-on iOS alpha-removal switch; when enabled, flatten iOS outputs onto white.
3. Extend the reversible icon metadata schema and validation to cover Apple output files while retaining prior Android-only version-1/2/3 backup compatibility. Revalidate catalog snapshots before Apply and include generated Apple files in checksum/drift refusal.
4. Add fixture coverage for iOS/macOS dimensions, iOS alpha modes, custom catalogs, stale catalog edits, idempotency, exact-byte restore, and Android/Web regressions; update UI help, decisions, QA notes and the human verification script.
5. Keep platform selection/missing-platform offers, Windows/Linux output, iOS 18 appearances, mask/home-screen preview, and actual Apple builds outside this checkpoint; report them as remaining E work.

#### Implementation and verification

- Apple targets are included only when the Flutter standard `AppIcon` filenames/idioms and Runner `ASSETCATALOG_COMPILER_APPICON_NAME` agree. Dimensions come from `Contents.json`; the catalog and project settings remain byte-identical and are revalidated before Apply. Custom targets are skipped without touching their outputs.
- iOS writes its 15 unique template images; macOS writes its seven unique images. The default-on dialog switch composites iOS pixels onto white to remove alpha; switching it off preserves source alpha with a preview warning. macOS preserves alpha.
- Apple outputs use version-4 backup metadata and the existing no-clobber/checksum/revert transaction. Android/Web versions 1–3 remain accepted, and an iOS-only project no longer requires an Android folder.
- Twenty-six focused launcher-icon tests pass; the full app suite passes with 540 passed, 0 failed, 17 ignored (9 doctests ignored). `cargo check -p sparrow-app --locked` passes; only the pre-existing unused `Icon::Theme` warning remains.
- No visual or platform build verification was possible on this Linux host. The Apple human-check steps and remaining target gaps are recorded in `docs/android-launcher-icons.md`, `BUGS.md`, and `QUESTIONS.md`.

## Workstream H — Splash screen generator audit and plan

### Audit

- No splash-specific source file, UI action, project config, or generated output exists in Sparrow. Resource Manager exposes launcher-icon generation and import actions; its icon generation is currently implemented in `resource_manager/launcher_icons.rs`.
- The existing icon planner builds `PlannedFile` snapshots and target-specific validation; its `LauncherIconPlan::apply`, backup metadata, atomic write/rollback helpers, and revert path are all icon-coupled. Revert is checksum-guarded and versioned metadata supports Android/Web/Apple history, but no generic transaction API is available to splash generation.
- A fresh Flutter 3.50 project at `target/sparrow-splash-probe` confirms the Android `drawable/launch_background.xml` and `drawable-v21/launch_background.xml` templates, both referenced from `values/styles.xml` and `values-night/styles.xml`; iOS `Base.lproj/LaunchScreen.storyboard` and `UILaunchStoryboardName=LaunchScreen` in `Info.plist`; Web `index.html` loads `flutter_bootstrap.js` asynchronously. Desktop projects have no standard splash hook in this checkpoint.
- The standard iOS storyboard uses a centered `LaunchImage` image view and white background; Android 12+ system splash configuration is not present in the default project template. Web can host a custom managed block, but its bootstrap script must remain untouched.

### Plan (current checkpoint)

1. Extract the common file transaction (relative-path snapshots, no-write preview, stale-input checks, backups, atomic apply/rollback, checksum-guarded revert) behind configurable per-tool metadata and backup locations. **Complete:** `project_changes.rs` owns the transaction and reusable prior-output drift/diff reporting.
2. Keep launcher-icon output generation and platform checks in `launcher_icons.rs`; migrate only its shared transaction operations and preserve version-1–4 backup compatibility. **Complete for icon preview:** icon apply/revert use the shared engine; the existing versioned metadata schema remains in place, and preview warns/diffs when a planned file no longer matches the recorded generated checksum.
3. Add direct shared-engine regression tests, then run all existing launcher tests and the app suite to ensure E behavior is unchanged. **Complete:** Resource Manager and full app test results are recorded below.
4. Add H1's pre-overwrite generated-file drift detection to both tools, then use the engine for the splash checkpoint and implement H2–H7 with verified template fixtures and explicit unsupported-state messaging. **Partial:** drift detection now covers launcher icons and the first Android splash-background slice uses the shared engine; iOS, Web, image/layout creator, platform detection, and the rest of H2–H7 remain.

### Current status

- The shared transaction foundation is implemented and launcher icons are migrated without changing the icon backup schema; direct tests cover apply/revert, stale plans, partial rollback, and modified-output refusal. H1 detects changes against prior generated checksums during both launcher and Android splash previews and shows bounded text diffs or binary checksum/size summaries.
- `cargo test -p sparrow-app --locked panel::resource_manager::project_changes::tests -- --nocapture`: 6 passed; launcher icon tests: 27 passed. Full `cargo test -p sparrow-app --locked -- --quiet`: 547 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check`, targeted `rustfmt --check`, and `git diff --check` passed; the pre-existing `Icon::Theme` warning remains.
- The initial splash tool supports only solid light/optional-dark backgrounds for the verified default Android template, preserving the existing launcher icon. It does not yet support iOS, Web, artwork/layout controls, rendered OS previews, platform auto-add, or flavor-specific generation; GUI, Android build/device, and cold-start validation remain outstanding.
- Cycle H3 verification: six focused splash tests passed; the full locked app suite passed (553 passed, 0 failed, 17 ignored; 9 doctests ignored). `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed; the existing unused `Icon::Theme` warning remains. No GUI, Android build, or physical-device validation was run.

## Cycle H4 — verified iOS launch background (partial)

- Audit confirmed the generated Flutter 3.50 iOS template at `target/sparrow-splash-probe`: `Info.plist` points to `LaunchScreen`, whose storyboard has one centered `LaunchImage` view and a static white sRGB root background. The Web initialization docs expose `onEntrypointLoaded`, but do not document first-frame removal; the `flutter-first-frame` event is undocumented, so Web output remains deferred.
- Added the iOS storyboard to the reviewed transaction only when an `ios/` directory exists. The planner verifies the launch reference and template marker, modifies only the root background node, preserves all other storyboard content, and rejects custom/unmanaged backgrounds. iOS uses the light color in all appearances; no dark-mode or artwork support is claimed.
- The new regression failed before implementation because the iOS storyboard was absent from the plan. Focused `splash_screens::tests` now pass (9 tests), including light-color conversion, custom storyboard rejection, Android-only compatibility, byte-exact apply/revert, idempotency, and drift review.
- Full app suite: `cargo test -p sparrow-app --locked -- --quiet` — 556 passed, 0 failed, 17 ignored; 9 doctests ignored. The earlier launcher drift regression also passes independently. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` pass; the existing unused `Icon::Theme` warning remains.
- Linux verification is static; no GUI, Android build/device, Xcode build, or iOS device check was run. Remaining H work includes Web, image/layout creator, platform checklist and missing-platform handling, rendered previews, and flavors; see `docs/android-splash-backgrounds.md`.

## Cycle H5 — platform target disclosure

- The splash preview now reports presence/absence for Android, iOS, Web, Windows, macOS, and Linux folders. It distinguishes folder detection from target validation and states that only the verified default Android template and standard iOS storyboard are supported; Web/desktop outputs and flavor/scheme-specific generation remain unsupported.
- Missing Android is rejected with a target-aware explanation; no platform is created or modified by detection. Added regressions for target reporting and missing-Android errors; the target-report regression failed before the implementation.
- Focused `splash_screens::tests`: 11 passed. `cargo check`, the full app suite, and final formatting/diff checks are pending. Manual GUI/native/device verification remains unavailable on this Linux host.

## Cycle H6 — app-code hand-off guidance

### Audit and plan

- The splash form exposes light/dark colors, a reviewed generated-file plan, apply/revert, and a general limitations notice. It does not show how to match the first Flutter frame or explain the app-code requirement for holding a native splash longer.
- Existing Sparrow copy actions use Floem's `SystemClipboard`; Android Developers documents `installSplashScreen()` before `super.onCreate` and `setKeepOnScreenCondition` for retaining the Android splash. This feature will only copy snippets; it will not change user Dart/native files.
- Add a valid-color Dart `Scaffold.backgroundColor` line and an explicitly illustrative AndroidX readiness snippet, test the formatter/validation, and update the splash manual checklist and hand-off records. Do not promise that the placeholder is directly runnable or that Sparrow offers an app-code apply flow.

### Implementation and verification

- The form now previews/copies a Dart `Color` property from the current light value and disables copying for malformed values. It also copies a Kotlin AndroidX lifecycle example whose `isAppReady` predicate and dependency/import require project-specific setup; status messages reinforce that no files changed.
- `docs/android-splash-backgrounds.md` documents the color-flash rationale, readiness guidance, official Android reference, and manual copy/no-write checks. `BUGS.md`, `DECISIONS.md`, `QUESTIONS.md`, and `QA_CYCLES.md` record the partial scope and remaining manual verification.
- Focused `cargo test -p sparrow-app --locked panel::resource_manager::view::splash_form::tests -- --nocapture`: 3 passed. `rustfmt --edition 2024` completed; one pre-existing unused `Icon::Theme` warning remains.
- Desktop clipboard interaction, visual layout, a Flutter app integration/build, and native platform behavior were not run.

## Cycle H7 — opt-in legacy launcher icon on splash

### Audit and plan

- The splash background generator retained the system icon for Android 12+ but had no way to show the same project icon in pre-12 launch drawables. The app manifest must stay unchanged, custom icon references must not be guessed, and generated outputs must remain previewable and reversible.
- Flutter launcher resources resolve to density bitmaps on older releases and can resolve to an adaptive drawable on API 26+. Android layer gravity is available starting at API 23, so a single `<bitmap>` layer is not compatible across all pre-12 resource resolutions.
- Add an off-by-default option requiring `android:icon="@mipmap/ic_launcher"`; use bitmap items for API 21–22, drawable items in `drawable-v23` for API 23–30, and a background-only `drawable-v31` variant so the Android 12 system icon is not duplicated. Snapshot the manifest and reject Apply if it changes after preview; retain marker-scoped removal and the shared transaction for opt-out/revert.

### Implementation and verification

- The form persists the option with backward-compatible settings defaults. Preview keeps `AndroidManifest.xml` read-only, rejects nonstandard icon references, checks the manifest snapshot immediately before Apply, and proposes the API-specific resource variants only when needed. Turning the option off removes only Sparrow-managed icon layers; revert restores all original bytes.
- Updated `docs/android-splash-backgrounds.md`, `BUGS.md`, `DECISIONS.md`, `QUESTIONS.md`, and `QA_CYCLES.md` with the API matrix, safety limits, test coverage, and manual acceptance steps.
- Focused `cargo test -p sparrow-app --locked panel::resource_manager::splash_screens::tests -- --nocapture`: 16 passed, 0 failed. Full `cargo test -p sparrow-app --locked -- --quiet`: 566 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed. Coverage includes API-specific outputs, standard/custom manifest references, stale-manifest refusal, disable cleanup, old settings, and byte-exact apply/revert. Only the pre-existing unused `Icon::Theme` warning remains.
- Android builds, emulator/device testing across API levels, desktop toggle/layout review, and visual confirmation that Android 12+ does not duplicate its system icon were not run on this Linux host.

## Cycle H8 — deprecated metadata guard and iOS guidance

### Audit and plan

- The generator did not inspect `AndroidManifest.xml` unless the launcher-icon option was enabled, so a project could retain Flutter's deprecated `io.flutter.embedding.android.SplashScreenDrawable` metadata unnoticed. Flutter's migration guide says the old value is unused and can cause a crash; because this tool's Android manifest is intentionally read-only, preview should refuse and require manual removal.
- The iOS form described supported files and unsupported artwork, but did not surface Apple's guidance to keep launch screens static, mirror the first app screen, and avoid text. The current generator only changes the background, so the note must not imply it builds launch artwork.

### Implementation and verification

- Added namespace-aware XML validation for the deprecated metadata. Preview refuses with a manual-removal instruction and leaves the manifest unchanged; when the optional icon is selected, the existing specific custom-reference error keeps precedence.
- Added the Apple launch-screen note to the form and preview details, and updated the splash guide with official Apple/Flutter references and a disposable-project check.
- The deprecated-metadata regression failed against the unguarded planner (which returned `Ok(SplashPlan)`), then passed after the guard was restored. Focused test: 1 passed; splash suite: 17 passed, 0 failed. Full app suite: 567 passed, 0 failed, 17 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed; only the pre-existing unused `Icon::Theme` warning remains.
- GUI, native builds, and device checks remain unverified on this Linux host; see `QUESTIONS.md` and `docs/android-splash-backgrounds.md`.

## Cycle H9 — optional centered iOS launch image

### Audit and plan

- The Flutter 3.50 scaffold at `target/sparrow-splash-probe` contains the standard `LaunchImage.imageset` with universal 1x/2x/3x PNG slots. `LaunchScreen.storyboard` declares a 168×185-point image, centers its image view with Auto Layout constraints, and uses `contentMode="center"`; the template PNGs are transparent 1×1 placeholders.
- The current splash form supports colors and the optional Android launcher icon but no artwork. The shared transaction already snapshots generated file bytes, detects later edits, and restores them on Revert.
- Add one optional PNG for the existing iOS `LaunchImage` slot only. Keep the image centered and aspect-fit, preserve alpha, derive 1x/2x/3x pixel sizes from the scaffold's 168×185-point declaration, preserve `Contents.json`, and reject non-template image-set structures. Store the selected source path with backward-compatible splash settings; preview, apply, drift checks, and Revert must include every changed image/storyboard file. Do not claim Android or Web artwork support.
- Flutter's current Web initialization docs expose `onEntrypointLoaded` but not a documented first-frame callback; the commonly used `flutter-first-frame` event is explicitly undocumented. Web output remains deferred rather than relying on that event.

### Implementation and verification

- Added the optional PNG chooser and clear action to the splash form. Preview accepts only the verified centered iOS `LaunchImage` view and standard 1x/2x/3x catalog, rejects non-placeholder first-use assets, and preserves `Contents.json`; output sizes are derived from the verified 168×185-point template image. PNG input is bounded to 25 MiB, 12,000 pixels per dimension, and 96 MiB decoded allocation; aspect-fit Lanczos resampling preserves alpha and uses Sparrow's 1.25× heuristic for the 3x softness warning.
- The plan snapshots source bytes and catalog metadata, uses the shared backup/drift/apply/revert transaction for the storyboard, generated PNGs, and `.sparrow/splash.json`, and restores transparent slots/template content mode on Clear. A persisted managed-set flag allows selecting another image after Clear; old settings without these fields still deserialize.
- The new clear-then-reselect regression failed before that flag was added and passes afterward. Focused splash suite: 23 passed; full app suite: 573 passed, 0 failed, 17 ignored (9 doctests ignored). `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` pass; only the pre-existing unused `Icon::Theme` warning remains.
- No GUI/artwork preview, Xcode build, iOS device check, or Android build was run. Android/Web artwork, iOS dark appearance/layout controls, rendered OS composition, and flavor support remain open; the manual matrix is in `docs/android-splash-backgrounds.md` and `QUESTIONS.md`.

## Cycle H9 checkpoint

- Committed the optional iOS launch-image checkpoint as `a1e17734` on `overnight/2026-11-27`. The isolated `preview_warns_and_shows_diffs_for_hand_edited_generated_files` test passed on rerun after one earlier non-reproducing failure; the full 573-test suite and `cargo check` had also passed.

## Workstream G — startup preloader refresh (audit and plan; baseline unavailable)

### Audit

- `app::launch` initializes logging, the single-instance socket, the database, global settings, and file watchers before `AppData::create_windows` registers the initial window. The startup window therefore does not appear at process start.
- `app/startup.rs` renders a 290×200 undecorated transparent window with the theme background, static bundled Sparrow SVG, and a 30 ms timer that pulses a halo size. It starts a login-shell environment read, opens the workbench on success (after an additional 140 ms) or after a 3 s timeout, and cancels pending work when closed. The new workbench view is constructed before the splash window is closed 90 ms later.
- This sequence indicates no separate configuration/plugin/workspace progress model: `WindowTabData::new` restores workspace state and starts the proxy and Dart LSP while constructing the workbench, but these milestones are not sent to the startup view. There is no first-frame-ready signal or startup timing instrumentation in the inspected paths.
- Existing motion is a pulsing halo rather than a logo animation; startup error/retry and log actions are absent. The 140 ms delay is not backed by a measured readiness requirement and must not be changed before a baseline is collected.
- `Colored.svg` is absent from the repository and `/home/infinite/Downloads/Colored.svg`. The bundled `icons/sparrow/sparrow_logo.svg` has the stated `646.164 × 656.207` viewBox, 27 path elements, 21 distinct fills, equal fill/stroke values on all paths, and an `Untitled-2` title plus metadata. It is a provisional candidate, not proven byte/geometry-identical to the missing source.
- Baseline is `UNVERIFIED`: Xvfb, `xvfb-run`, and `xdotool` are unavailable; this session is on the real Wayland desktop and the unattended protocol prohibits launching/capturing Sparrow there. No process-to-visible/workbench timings, resize frame time, editor latency, scroll smoothness, or idle CPU measurements were collected.
- Follow-up environment check: Xwayland is installed, but Xvfb, `xdotool`, Weston, and Cage are not. Using Xwayland here would still put Sparrow on the current real Wayland compositor, so it is not a safe virtual display. Floem's pinned interactive inspector can capture views for manual inspection but does not expose the requested deterministic control interface; Tier 4 must be implemented before it can serve as the fallback. No application window was launched, and no baseline or visual claims are made.

### Plan (not implemented pending baseline)

1. Establish a safe virtual-display or deterministic Tier 4 harness; record 10 cold starts and median/worst process-to-first-visible and process-to-workbench-ready times, plus resize p95 frame time, typing/scroll latency, and idle CPU. Keep the existing animation unchanged until this exists.
2. Verify whether the supplied original logo can be made available; otherwise explicitly retain the bundled SVG as the provisional source. Strip metadata only from a generated/bundled preloader copy, set a proper title, and generate facet data from SVG at build time rather than hand-copying paths.
3. Audit the pinned Floem renderer/animation APIs and run a measured rendering spike before choosing per-facet painting versus stacked views. Add a deterministic clock and pure spring/progress state tests before UI integration.
4. Model only observable startup milestones; show indeterminate progress where actual readiness is unknown. Add reduced-motion support, preview controls, failure/retry behavior, frame capture/contact sheets, and performance tests only after the baseline and renderer choice.
5. Re-run the manual baseline and acceptance matrix; report all missing OS-specific reduced-motion checks and any unavailable UI automation as `UNVERIFIED`.

## Cycle G1 — Tier 4 automation foundation (partial)

- Added `sparrow-app/src/ui_automation.rs`, gated by the non-default `ui-automation` Cargo feature, debug assertions, and Unix. `app.rs` starts its newline-delimited JSON Unix socket only when the hidden `--ui-automation-socket` option is supplied and attaches the request bridge to the workbench root.
- The socket requires a pre-existing non-symlink private parent directory (no group/other permissions), is set to mode `0600`, and is removed when Sparrow exits. Requests and typed text are bounded; malformed requests, unregistered controls, missing clock/capture handlers, and timeouts return explicit errors.
- Added protocol-only tests for command parsing, registered-action dispatch, oversized request rejection, capture-path validation, and socket-pair request/response. Focused suite: 5 passed. Full feature-enabled `sparrow-app` suite: 578 passed, 0 failed, 17 ignored; 9 doctests ignored. Feature-enabled/default `sparrow-app` checks and the root `sparrow` check with the dependency feature passed. Only the pre-existing unused `Icon::Theme` warning remains.
- `docs/ui-automation.md` documents the current state and build invocation. No component actions, deterministic clock, or PNG rendering are connected; this is not yet a usable scenario harness and produced no startup/interaction measurements. No Sparrow window was launched or captured, and all G performance and visual claims remain `UNVERIFIED`.

## Cycle G1 follow-up — verify the offscreen-rendering gap

- Inspected the pinned Floem checkout at `~/.cargo/git/checkouts/floem-ab9be4e01bb293da/b0a2f3e`. Its workspace `Cargo.toml` has no `test` member; the tiny-skia backend imports `softbuffer::Context` and `Surface`, while `src/window_handle.rs` performs capture through the normal view paint lifecycle. No supported offscreen view-to-PNG test entry point was found.
- Tier 2 offscreen rendering is therefore unavailable in this checkout as-is. The existing Tier 4 socket still has no registered app controls, deterministic clock, or capture implementation; this investigation did not launch Sparrow or touch the real desktop.
- Re-ran the earlier reported `preview_warns_and_shows_diffs_for_hand_edited_generated_files` regression in isolation: 1 passed. The earlier failure is not reproduced; the pre-existing unused `Icon::Theme` warning remains.
- Keep G's baseline and visual claims `UNVERIFIED`. Before changing the preloader, either implement and validate a truly offscreen renderer/test harness or provide a safe private virtual display; do not substitute synthetic timings for window-visible or interaction measurements.

## Workstream I — source audit and motion-engine foundation (partial)

### I0 audit

- Searched Floem transition/keyframe/animation APIs and scheduled callbacks. The source inventory in `docs/ui-motion.md` records five current visible effects: startup halo, background-task progress, running-test rotation, panel-title action reveal, and floating text-field label movement. Shared tooltips are delayed 600 ms and dismissed without an entrance/exit transition.
- Many other scheduled callbacks are focus handoffs, debounces, polling, file watching, or cleanup, not visual effects. The startup 3 s shell timeout, 140 ms success handoff, and 90 ms delayed splash close were recorded separately from readiness measurements.
- No safe display/harness exists for resize p95, typing/scroll latency, idle CPU, or startup-to-visible baselines. Current UI motion was left unchanged; all visual/performance claims remain `UNVERIFIED`.

### I2 deterministic engine

- Added dependency-free workspace crate `sparrow-motion`. It solves underdamped, critically damped, and overdamped one-dimensional springs analytically, maps response/damping ratio to the mass-1 stiffness/damping coefficients, accepts an injected monotonic clock, and includes deterministic `ManualClock` stepping.
- Retargeting advances first and preserves position/velocity; the engine settles within configurable position/velocity tolerances and reports when another frame is no longer needed. Provisional `micro` (0.14 s), `standard` (0.28 s), and `emphasized` (0.36 s, ζ=0.9) tokens resolve to a 100 ms opacity/color fade when reduced motion is requested.
- Centralized the two future reduced-motion inputs in `MotionSettings`: system or app preference selects the fade, while neither selects the token spring. Added the persisted `ui.reduce-motion` app preference, defaulting off; it is not consumed by current animations. Platform detection remains unimplemented.
- `cargo test -p sparrow-motion --locked`: 8 passed, 0 failed. Coverage includes the 0.5 s / 0.7 reference values (`k≈157.9`, `c≈17.6`), critical and overdamped no-overshoot behavior, predicted underdamped peak overshoot, retarget continuity, settle/no-more-frames, reduced-motion profiles, and invalid/backwards time. `cargo check -p sparrow-motion --locked` passed.
- `cargo test -p sparrow-app --locked reduced_motion_preference_defaults_off_and_can_be_overridden -- --nocapture`: verifies the default and an explicit setting override. Settings UI/restart persistence has not been manually exercised; see the short follow-up in `docs/ui-motion.md`.
- `cargo check -p sparrow-app --locked` passed with only the existing unused `Icon::Theme` warning. No UI dependency or animation integration was added, so no frame-time or behavior claim is made.
- Remaining I work includes safe measured baselines, platform reader implementation/runtime checks, manual verification of the persisted app setting, UI token integration, Motion Lab, frame dumps/contact sheets, perf budgets, and visual/platform verification. Token values remain unvalidated starting points; see `docs/ui-motion.md` and `QUESTIONS.md`.

### I2 follow-up — system Reduce Motion reader audit

- Verified the Linux candidate against the XDG Desktop Portal Settings documentation: its standardized `org.freedesktop.appearance/reduced-motion` value is `1` for reduced motion and `0` for no preference; the portal is optional. A read-only D-Bus query on this GNOME host returned `(<<uint32 0>>,)`. `gsettings get org.gnome.desktop.interface enable-animations` returned `true`, but that is a separate global animation switch and is not treated as the accessibility signal.
- Apple's AppKit documentation exposes `NSWorkspace.accessibilityDisplayShouldReduceMotion` plus `accessibilityDisplayOptionsDidChangeNotification`; Microsoft's WinRT documentation exposes `UISettings.AnimationsEnabled`. These are documented candidates only: neither macOS nor Windows is available for runtime verification.
- No reader or animation behavior was implemented in this audit. The motion policy now distinguishes `Reduce`, `NoPreference`, and `Unavailable`, but no platform reader feeds it; safe motion baselines and reader verification still gate UI integration.
- `docs/ui-motion.md` now includes the source links, exact Linux observations, and manual cross-platform follow-up. Documentation-only update; no tests run.

### I2 follow-up — explicit system preference states

- Replaced the motion engine's boolean system flag with `SystemMotionPreference::{Reduce, NoPreference, Unavailable}`. The default is `Unavailable`; only an explicit `Reduce` or the app preference resolves to the reduced fade. No OS reader feeds the value and no Sparrow UI animation consumes the policy.
- Expanded the deterministic reduced-motion test across all three system states and both app-setting values. `cargo test -p sparrow-motion --locked`: 8 passed; `cargo test -p sparrow-app --locked reduced_motion_preference_defaults_off_and_can_be_overridden -- --nocapture`: 1 passed; `cargo check -p sparrow-app --locked` passed with the existing unused `Icon::Theme` warning. Targeted `rustfmt --edition 2024 --check --config skip_children=true sparrow-motion/src/lib.rs` and `git diff --check` passed.
- This policy-model increment does not clear the safe-baseline gate. The Linux reader is validated on this host below; macOS/Windows reader values and change notifications, app-setting persistence review, UI integration, Motion Lab, contact sheets, and performance measurements remain outstanding.

### I2 follow-up — on-demand Linux portal reader

- Added a Linux-only asynchronous read in `sparrow-app::system_motion`, using the locked `ashpd 0.11` portal client already present through Floem. The reader distinguishes `1` (`Reduce`), `0` and unknown values (`NoPreference`), and portal/read failures (`Unavailable`); it is not invoked during startup or connected to UI motion.
- Added deterministic mapping coverage and a manually runnable ignored session-bus test. The host's portal query via `gdbus` returned `(<<uint32 0>>,)`; `cargo test -p sparrow-app system_motion::tests::reads_linux_portal_preference -- --ignored --nocapture` passed and reported `NoPreference`.
- The mapping test passed; full locked app suite passed serially: 575 passed, 0 failed, 18 ignored, with 9 doctests ignored. The first parallel attempt hit the six-minute command timeout while existing launcher-icon tests were running; the serial rerun completed in 322 seconds. `cargo check -p sparrow-app --locked` passed with the pre-existing `Icon::Theme` warning, `cargo test -p sparrow-motion --locked` passed (8 tests), and targeted `rustfmt --check` plus `git diff --check` passed.
- No portal change subscription, macOS/Windows readers, application-setting persistence review, or animation integration was added. The safe interaction/performance baseline remains unavailable, so existing UI motion stays unchanged.

### I2 follow-up — opt-in Linux portal change watcher

- Audited the pinned `ashpd 0.11` `desktop::settings::Settings` implementation. Its `receive_setting_changed_with_args` filters the documented `SettingChanged` signal by namespace and key and yields typed values, so no custom D-Bus parsing is needed.
- Added `watch_system_motion_preference_changes` in `sparrow-app/src/system_motion.rs`. It establishes the filtered subscription before reading the initial value, calls the provided callback for the initial state and each matching update, maps per-event conversion errors to `Unavailable`, and exits when the portal stream ends or the caller drops the future. It has no startup/UI caller; the portal connection remains opt-in.
- Added `futures-util` as a Linux-target dependency and a deterministic stream test for `Reduce`, `NoPreference`, and `Unavailable` event mapping. Focused `cargo test -p sparrow-app system_motion::tests -- --nocapture` passed: 2 passed, 0 failed, 1 ignored. The first run exposed one unused import, which was removed.
- A live `SettingChanged` event was not induced or observed; only the portal API contract and mapping logic are verified. No system preference is fed into `MotionSettings`; the safe UI baseline and macOS/Windows readers remain outstanding.

### I2 follow-up — on-demand Windows system animation reader

- Added a Windows-only reader for `UISettings.AnimationsEnabled`, mapping `false` to `Reduce`, `true` to `NoPreference`, and thread/apartment/API failures to `Unavailable`. It runs on a dedicated thread, explicitly initializes WinRT with the pinned `windows 0.62.2` `RoInitialize(RO_INIT_MULTITHREADED)` API, and guarantees `RoUninitialize` through a drop guard.
- The code enables only `UI_ViewManagement` and `Win32_System_WinRT`; the reader is opt-in and not connected to startup, `MotionSettings`, or UI animations. A pure mapping test runs on Linux, and the Windows live test is marked ignored for execution on an actual Windows session.
- Focused `cargo test -p sparrow-app --locked system_motion::tests -- --nocapture`: 3 passed, 0 failed, 1 ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check`, and `git diff --check` passed; only the pre-existing unused `Icon::Theme` warning remains.
- Attempted `cargo check -p sparrow-app --target x86_64-pc-windows-msvc --locked`, but the environment lacks the MSVC `lib.exe` archiver, so target compilation did not reach Sparrow's Windows code. No Windows runtime or accessibility-setting comparison was performed; see `QUESTIONS.md` and `docs/ui-motion.md`.

### I2 follow-up — on-demand macOS system Reduce Motion reader

- Added an on-demand reader for Apple's `NSWorkspace.accessibilityDisplayShouldReduceMotion` property. The pinned `objc2-app-kit 0.3.2` generated bindings omit this accessor, so a single documented selector is dispatched through `objc2::msg_send!` on the typed shared `NSWorkspace`; the release workflow targets macOS 11.0, while Apple introduced the property in macOS 10.12.
- Deterministic mapping tests verify enabled → `Reduce` and disabled → `NoPreference`. Focused motion tests: 4 passed, 1 ignored; locked app check passed; serial full app suite: 578 passed, 0 failed, 18 ignored, with 9 ignored doctests. Targeted `rustfmt --check` and `git diff --check` passed. The pre-existing unused `Icon::Theme` warning remains.
- No Apple Rust target is installed here, so the macOS-specific branch has not been compiled or run. The ignored live reader test, macOS Accessibility setting comparison, and change notifications remain unverified; no startup, policy, or UI integration was added.
- The launcher-icon hand-edited-output regression failed once during a standalone invocation, then passed on immediate rerun and in the full serial suite without a code change. Treat as not reproduced, while preserving this QA result for follow-up.

### I0 follow-up — source-level motion and timer inventory

- Rechecked the current app sources for explicit Floem transitions and keyframe/animation builders. Found three `.transition(...)` calls across two files (`widgets/panel_title_bar.rs` and `widgets/text_input.rs`), one repeating test-status keyframe (`panel/flutter_test_view/tree.rs`), and the existing paint-only task progress interpolation/sweep.
- Expanded `docs/ui-motion.md` to record delayed editor hover information, the reviewed surfaces without explicit transition/keyframe calls, and the distinction between animation and responsiveness timers (search/file-picker debounces, settings persistence, tooltip delay, service polling, focus handoffs, and startup delays). The opt-in `ui_test_guard` pulse is test instrumentation, not normal UI motion.
- Repeated the previously failing launcher-icon drift regression five times after the earlier isolated failure: all five passed. The failure remains unreproduced; no launcher code was changed. The only build warning is the pre-existing unused `Icon::Theme` variant.
- Documentation-only changes; no UI behavior, animation, or baseline claim was changed. The focused regression passed five runs; the full suite/build were not rerun. `git diff --check` passed.

### I2 follow-up — reduced-motion settings catalog

- Verified that the Settings modal builds generic rows from `UIConfig::FIELDS` and `UIConfig::DESCS`; the `ui.reduce-motion` boolean is user-configurable under Settings > Appearance > Workbench and already states that existing animations do not consume it.
- Added a catalog regression for the preference's generated field entry, page owner, section, and storage-only description. No second control was added, and no UI animation or platform-reader behavior was changed.
- The regression covers source/catalog wiring only. Desktop visual review and persistence through an actual Settings interaction remain unverified; safe performance baselines still gate motion integration.

### I2 follow-up — directional token profiles

- Added `MotionPhase::{Enter, Exit}` to the UI-independent token model. `profile()` remains backward-compatible and returns the entry profile; `profile_for(Exit, ...)` uses a provisional 0.7 response/duration scale, including a 70 ms reduced-motion fade.
- Added deterministic tests for faster exit profiles across all tokens and reduced-motion fade timing. A repository search confirmed no application code consumes these profiles, so no UI motion changed.
- This is an unvalidated starting point rather than a tuned animation claim; visual review and performance budgets remain gated on a safe baseline.

### I2 follow-up — entry token contracts

- Added regression coverage for the documented entry token values (`micro`: 0.14 s/critical; `standard`: 0.28 s/critical; `emphasized`: 0.36 s/0.9 damping ratio).
- Recorded the intended usage rationale: short, critically damped feedback for frequent hover/press/focus; critical transitions for menus/popovers; and a very small overshoot only for lower-frequency dialog/panel changes.
- The earlier 0.5 s / 0.7 Apple coefficient reference test was already present. No profile is wired into application UI, and all timing/overshoot choices remain provisional until safe visual and performance baselines are available.

### I2 follow-up — emphasized-token overshoot contract

- Added an analytic first-peak regression for the emphasized profile. At its derived peak time, the solver matches the damping-ratio overshoot formula (about 0.15%, bounded below 0.2% for this provisional token).
- This is deterministic engine verification only; the motion profile remains unconsumed, with no UI animation or visual/performance claim.
- Verification: `cargo test -p sparrow-motion --locked` — 12 passed, 0 failed; `cargo check -p sparrow-motion --locked`, targeted `rustfmt --edition 2024 --check sparrow-motion/src/lib.rs`, and `git diff --check` passed.

### I8 follow-up — targeted warning cleanup

- Removed the unused `Icon::Theme` case and its unreachable branch-switcher renderer arm. `cargo check -p sparrow-app --locked` now passes without the prior dead-code warning.
- The launcher hand-edited-output drift test passed three consecutive correctly filtered runs; combined with five earlier passes, its one reported failure remains unreproduced. Full serial app suite: 579 passed, 0 failed, 18 ignored; 9 doctests ignored. `git diff --check` passed.
- Whole-file `rustfmt --check` still reports broad pre-existing formatting drift in `branch_switcher.rs`; no unrelated reformat was applied. No UI was launched; motion integration and performance baselines remain gated on a safe display/harness.

### I8 follow-up — Clippy blockers and available integrations

- Fixed two Clippy blockers in test fixtures: the Pub.dev registry-failure server now verifies its socket read received bytes, and the local pub solver fixture binds the selected package rather than unwrapping after a presence check. The focused registry test and ignored Dart-backed local transitive-conflict test both pass.
- Removed the unreachable duplicate bottom-position fallback from `PanelBuilder::add_general`; the preceding branch already handles bottom-position sizing, so runtime layout behavior is unchanged.
- Available ignored integration checks passed: headless Chromium/CDP device-surface capture and interaction, and Flutter save-triggered hot reload plus machine-protocol restart against a fresh offline sample. The sample was disposable; the test restored its edited Dart file.
- Full serial app suite: 579 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo clippy --workspace --all-targets --locked` exits successfully but reports 363 `sparrow-app` library warnings and 378 test-target warnings, largely style lints. Targeted `sections.rs` formatting and `git diff --check` pass; broad existing formatting drift in the Pub.dev files was left untouched.
- GUI review, safe startup/performance baselines, native builds/device checks, and remaining documented workstream scenarios remain unverified; this is not the complete I8 manual acceptance sweep.

### D follow-up — guarded one-step asset import undo

- Migrated reviewed batch import apply to the shared project transaction, backing up created files and any changed `pubspec.yaml` under `.sparrow/resource-manager/import-backups/`. The Resource Manager toolbar exposes **Undo last import** for the current Sparrow session; undo restores manifest bytes and removes imported files only when generated checksums still match. A manifest-changing undo offers `flutter pub get` with explicit confirmation.
- Added regressions for byte-exact manifest restoration, removal of imported files and newly created destination directories, and refusal to revert after a user edits an imported file. Focused Resource Manager tests: 16 passed.
- Full serial app suite: 581 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted `rustfmt --check` for the import form and panel view, and `git diff --check` passed.
- Whole-file formatting check for `resource_manager.rs` still reports broad existing formatting drift, so no unrelated module-wide reformat was applied. UI/manual acceptance and automatic backup cleanup remain open; see `docs/flutter-projects-and-assets.md` and `QUESTIONS.md`.

### D follow-up — explicit reversible asset replacement

- Added **Replace** to the import conflict policy. Preview snapshots the existing regular file; Apply uses the shared project transaction to reject a changed destination and back up exact prior bytes, and Undo restores it only while the generated checksum still matches.
- Replace skips later files in the same selection that resolve to an already-planned destination, avoiding order-dependent overwrites. Skip remains the default; Keep both retains numeric suffixes.
- Added tests for byte-exact replacement Undo, stale-target refusal without manifest changes, and duplicate-name handling. Focused Resource Manager suite: 19 passed, 0 failed.
- Full serial app suite: `cargo test -p sparrow-app --locked -- --quiet --test-threads=1` — 584 passed, 0 failed, 18 ignored; all 9 doctests ignored. `cargo check -p sparrow-app --locked` and `git diff --check` passed. The targeted formatter check reports broad existing drift in `resource_manager.rs`, while `import_form.rs` and `view.rs` have no reported formatting diffs.
- GUI conflict-choice/Undo checks and automatic backup cleanup remain outstanding; see the Flutter asset guide and D human-check items.

### D follow-up — duplicate single-file Flutter assets

- Added a context-menu Duplicate action for Flutter assets with exactly one file. It reuses the reviewed batch-import preview/apply flow, targets the existing parent folder, defaults to Keep both, and therefore retains manifest editing and guarded session Undo rather than adding a second copy path.
- Resolution-variant groups do not expose Duplicate because the current import planner flattens source basenames into one destination folder; preserving group layout is deferred rather than copying an incomplete group.
- The duplicate regression passed, as did all 20 focused Resource Manager tests. Full serial app suite: 585 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted formatting checks, and `git diff --check` passed.
- The action and Undo UI still need visual review; automatic backup cleanup and variant-group duplication remain open.

### D follow-up — reviewed single-file asset deletion

- Added **Delete asset…** to context menus only for Flutter assets with exactly one file. Its read-only preview verifies the file is a regular project-local asset, shows bounded best-effort Dart literal-path matches, and displays the exact `pubspec.yaml` diff before the user may opt to remove a file-level declaration; folder declarations and unrelated comments remain intact.
- Delete and optional manifest update apply atomically through the shared transaction, with current-session Undo guarded against a recreated deleted path. The dialog refuses to delete when the asset or a manifest it would edit has unsaved editor changes, and only a confirmed manifest change offers `flutter pub get`.
- Regressions cover the reference warning and manifest diff, comment-preserving removal, byte-exact restoration of file and manifest, and refusal to remove folder declarations. The full serial app suite passed: 589 passed, 0 failed, 18 ignored; 9 doctests ignored. The focused deletion tests passed after the final preview wording update.
- No GUI review, real Flutter-project check, or `flutter pub get` was run; follow the manual deletion acceptance checklist in `docs/flutter-projects-and-assets.md`. Resolution-variant deletion remains intentionally unavailable.

### D follow-up — reviewed single-file asset rename

- Added **Rename asset…** for one regular `assets/` file. Preview moves its bytes, updates an exact scalar file entry in `pubspec.yaml` surgically, preserves folder declarations, and offers opt-in literal Dart path changes; resolution-aware groups and structured manifest entries are refused.
- Reference scanning omits hidden paths and Dart files over 256 KiB/invalid UTF-8, displays at most eight bounded diffs, and refuses opted-in changes above 100 matching Dart files. Dirty open files and stale source/reference/destination snapshots are guarded; successful changes use the shared current-session Undo and offer `flutter pub get` only after a manifest change.
- Focused rename tests: 9 passed; `cargo check -p sparrow-app --locked` passed. Tests cover CRLF/comments, opt-in/out references, bounded previews, stale/collision rejection, variant refusal, exact Undo, and the file-count cap.
- Full serial app suite: 598 passed, 0 failed, 18 ignored; 9 doctests ignored. Visual/real-project acceptance remains outstanding; no `flutter pub get` was run. Continue with the D manual checklist above.

### D follow-up — exact-target asset replacement

- Added **Replace asset…** to the context menu for a single-file Flutter asset. The reviewed import plan replaces the selected path in place from one local file with a matching extension; the preview shows source/destination and old/new byte counts, and does not change `pubspec.yaml`.
- Apply rechecks the selected source bytes and destination snapshot before using the shared project transaction. The existing Undo restores prior bytes only while the generated replacement is unchanged; resolution-variant groups remain excluded.
- Focused command `cargo test -p sparrow-app --locked asset_replace_ -- --nocapture`: 3 passed, 0 failed. Full serial app suite: 601 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked`, targeted Rust formatting, and `git diff --check` passed without warnings.
- Manual UI/Flutter-project acceptance remains outstanding; run step 7 of the D checklist above. No Flutter package resolution was run.

### D follow-up — reviewed Flutter font registration

- Added an opt-in font workflow to the Resource Manager import form for one `.ttf` or `.otf` at a time. Users specify family, weight (100–900 in 100-point steps), and normal/italic style; preview writes the resolved file path to block-style `flutter.fonts`, merging a distinct weight/style into an existing family when safe.
- Unsupported/ambiguous YAML, duplicate family weight/style pairs, multiple files, unsupported font formats, and Android `res/` destinations are refused. The source bytes are snapshotted, font copy and manifest edit share the project transaction, Undo is checksum-guarded, and `flutter pub get` remains confirmation-gated. Font inventory labels show family, weight, and style.
- Focused `font_` tests: 9 passed, 0 failed. In a disposable Flutter 3.50 Web project, offline package resolution and `flutter build web --no-pub` both passed with a real Sparrow-bundled TTF referenced from Dart.
- Picker/drop UI, native Android/iOS builds, font sample-text preview, font-specific edit/delete, and full D manual acceptance remain outstanding; see `docs/flutter-projects-and-assets.md` and `QUESTIONS.md`.

### D follow-up — local asset containing-folder action

- Added **Open Containing Folder** and **Open with Default App** to Resource Manager context menus for local-project resources. The former opens the parent directory and does not guarantee file selection; the latter opens the first listed file with its system-associated application. Both use the existing platform opener, log launch failures, and are omitted for remote workspaces.
- Added path-guard coverage for in-project paths, remote/no-root state, outside paths, and parent-directory traversal, plus a scan-stamp regression for changed asset content. Existing two-second metadata rescans refresh previews when modification time or size changes. The real file-manager/external-app interaction remains a human-only check and was not launched during this unattended run.

### D follow-up — live selected asset details (2026-11-30)

- Audit: the existing selected-resource view held the variants from the moment of selection, even though the thumbnail list already rebuilt from the current scan. Its variant row keys omitted metadata changes, and a long list had no dedicated scroll area.
- Updated `sparrow-app/src/panel/resource_manager/view.rs` to resolve the selected resource against the current inventory by module, kind, and name. Variant details include file type by extension and byte count when available. The scrollable details retain click-to-open behavior.
- `selected_asset_details_follow_scan_updates` passed against a disposable scan fixture covering resized content, a newly discovered 2.0x variant, and removal. Scroll and file opening in the desktop are pending the documented manual scenario.
- `cargo check --workspace --locked --offline` passed. `cargo test -p sparrow-motion --locked --offline` passed with 12 tests. `cargo clippy --workspace --all-targets --locked --offline` completed with warnings and reported none in the changed Resource Manager view.
- The current branch is `sparrow` at `d1557b24`, also the tip of `overnight/2026-11-29`. The checkout denied creation of `overnight/2026-11-30` because `.git` is read-only. No refs were changed, and the checkpoint remains in the working tree.
- Xvfb and xdotool were unavailable. The installed Mutter supports a headless virtual monitor, but the private D-Bus launcher and an explicit private UNIX socket both failed at bind with `Operation not permitted`. No compositor or app window was launched on the real desktop.
- Full serial app test run: 604 passed, 7 failed, 18 ignored. All seven failed tests reproduced separately at a socket bind denied by this sandbox. Six need loopback TCP and one needs a Unix-domain socket for the scaffold fixture. See QA-ENV-001 in `BUGS.md`. The failed app unit stage prevented that command from running app doctests.
- Independent focused runs from the built app test binary passed: dropdown 7, Settings modal 16, Flutter Preview session 3, Resource Manager view 2. Targeted Rust formatting and `git diff --check` passed.

### D follow-up — reviewed raster image editor

- Added **Edit image…** for a local PNG, JPEG or WebP base asset under `assets/`. The shared form previews resize, crop, rotate/flip, format conversion and 2.0×/3.0× generation on a worker before Apply.
- Preview is read-only. Geometry edits replace the base image, conversion preserves the original and registers a sibling when needed, and scale generation writes a new Flutter variant. Existing outputs are refused. The asset transaction guards on-disk snapshots and shares the existing Undo record, now serialized in-process across asset Apply and Undo.
- Image metadata is dropped, JPEG composites transparency over white, and geometry edits leave existing scale variants untouched. Flutter's official asset docs confirm the scale-subdirectory naming and bundling of variants through the base declaration. Desktop and Flutter runtime acceptance remain unverified.

### H follow-up — iOS-only splash generation

- Moved Android planning into its own helper and run it only when the Android platform exists. A standard iOS-only project now uses the existing guarded LaunchScreen planner and same Revert transaction. Projects with neither supported platform report the detected folders.
- Hidden controls follow available platform folders. iOS-only previews omit Android apply requirements and do not create Android files. Native iOS rendering and reinstall acceptance still require Xcode and a simulator or device.
- Verification: 118 Resource Manager tests passed after image editing, and 24 splash tests passed after the iOS-only change. Workspace check passed and workspace Clippy completed with existing warnings. The installed Flutter launcher could not read its help because initialization tried to write to its read-only SDK cache. No native build or desktop session was run.

### D follow-up — raster viewer, backup lifecycle, and resolution-group duplication

- Added a fit-relative raster Image Viewer with scrollable zoom (25%–400%), a transparency checkerboard, and Fit/zoom controls; SVG previews remain vector-rendered. Updated the selected asset details to reflect scan changes and show extension/size information.
- Resource Manager now removes a superseded asset-change backup only after the new transaction succeeds, and removes the active backup only after successful Undo. Cleanup validates the expected regular files and retains unexpected content.
- Added **Duplicate resolution group…** for groups with a base asset. The reviewed plan preserves sibling scale folders under one common collision-free suffix, registers only the duplicated base path, checks source snapshots before Apply, and uses the existing guarded Undo. Added tests for collision behavior, manifest scope, source drift, and byte-exact Undo.
- Verification: `cargo test -p sparrow-app --locked --offline -- --quiet --test-threads=1` — 624 passed, 0 failed, 18 ignored; 9 doctests ignored. `cargo check -p sparrow-app --locked --offline`, targeted Rust formatting, and `git diff --check` passed.
- Manual transparency/zoom review, context-menu interaction, and Flutter packaging remain outstanding; this is not full D-workstream acceptance.

### E follow-up — standard Windows launcher ICO

- Extended the cross-platform launcher planner to recognize only the standard Flutter `windows/runner/Runner.rc` reference to `resources/app_icon.ico`. A valid target receives one ICO with seven PNG frames (16/24/32/48/64/128/256 px); custom resource references are skipped and `Runner.rc` is never edited.
- Moved the launcher backup schema to version 5 with a defaulted Windows output flag; validation still accepts versions 1–4. Apply and Revert both revalidate the Windows resource reference so a stale/custom runner cannot be left pointing at a removed generated file.
- Added regressions for every ICO frame, exact-byte Revert of a replaced icon, custom-reference skip, and stale-reference Apply refusal. Linux output is still unsupported because no standard path is selected; no Windows build/runtime verification was possible.
- Verification: all 32 launcher-icon tests passed; the full serial app suite passed with 629 passed, 0 failed, and 18 ignored (9 ignored doctests). App check, targeted rustfmt, and `git diff --check` passed.

### E follow-up — Linux hicolor icon export (2026-12-01)

- Confirmed the standard Flutter Linux template declares `APPLICATION_ID` in `linux/CMakeLists.txt` but has no standard `.desktop` file or icon install rule. Following the master prompt's safe fallback, Linux output is staged for manual Freedesktop installation; Sparrow does not edit runner/CMake/GTK or invent package integration.
- Added 48×48 and 256×256 PNG outputs under `linux/icons/hicolor/<size>/apps/<APPLICATION_ID>.png`. The ID must be exactly one safe quoted CMake assignment; preview reports skipped invalid/custom projects, and Apply refuses if the ID changed after preview.
- Launcher backup metadata is version 6 with the Linux ID; versions 1–5 remain readable. The shared transaction tracks files/directories, restores prior bytes, removes newly generated empty directories, and refuses edited outputs. The panel visibly identifies the export-only/manual install behavior and exposes the full limitations in a tooltip.
- Verification: all 36 launcher-icon tests passed; the full locked offline serial app suite passed (633 passed, 0 failed, 18 ignored; 9 ignored doctests). `cargo check -p sparrow-app --locked --offline`, targeted Rust formatting, and `git diff --check` passed.
- GUI review was attempted only with a disposable copy. Sparrow was absent from AT-SPI and GNOME Shell denied `FocusApp`, so no screenshot or input was made; app processes and the copy were removed. Manual UI, Linux package integration, and native builds remain open.

### H follow-up — guarded Flutter Web splash output (2026-12-01)

- Added Web-only and Android/iOS/Web combined splash plans for standard `web/index.html`. Preview requires exactly one Flutter `flutter_bootstrap.js` script tag, inserts an idempotent Sparrow-managed overlay before it, and does not change bootstrap markup or `$FLUTTER_BASE_HREF`. Light/dark colors, reduced-motion CSS, and first-frame dismissal are generated in the managed block; malformed templates/markers are refused without writes.
- The shared optional PNG can now appear centered in the Web overlay. Source PNG bytes are checked before Apply; generated `web/sparrow_splash/splash.png` is no-clobber for unowned files, participates in the shared transaction, and is removed/restored through Clear/Revert. Existing iOS 1x/2x/3x behavior remains intact.
- Focused splash suite: 31 passed. `cargo test -p sparrow-app --locked --offline -- --quiet --test-threads=8`: 640 passed, 0 failed, 18 ignored; 9 doctests ignored. The serial rerun timed out after 1,200 seconds during a launcher-icon sequence; the corresponding test passed in isolation and the full bounded-parallel suite passed. Locked offline `cargo check`, targeted rustfmt, and `git diff --check` passed.
- A disposable Flutter 3.50 Web build with a PNG succeeded. Headless Google Chrome loaded the PNG with HTTP 200 and confirmed the overlay element was removed after first frame. `flutter-first-frame` is not a documented public loader hook; other Flutter versions still need runtime checks. Sparrow desktop visual acceptance, Android/iOS builds/device checks, flavor/layout support, and rendered native previews remain unverified.

### 2026-12-03 continuation

1. Read the master prompt and reviewed the prior workstream report. Creating `overnight/2026-12-03` failed because Git metadata is read-only. Kept the checkpoint uncommitted on `overnight/2026-12-01`.
2. Connected startup animation to the stored Reduce Motion preference and the existing platform readers. The splash stays stationary while waiting for the OS response. The workbench handoff does not wait for this lookup.
3. Added Android adaptive and Web maskable previews generated from the proposed PNG files, plus a source artwork fallback. Added a pixel-level regression for preview dimensions, corner masking, and unchanged center pixels.
4. Probed the unattended test environment. `Xvfb` and `xdotool` were absent. Private AF_UNIX and localhost TCP bind probes both returned `EPERM`. Used logic and fixture tests. The native desktop, account sign-ins, and remote repositories were untouched.
5. The final workspace check, Clippy (with repository warnings), dev build, and CLI version smoke test passed. The final targeted startup, Settings, and launcher-icon tests passed 4/4. The motion crate passed 12/12. The full app suite ran twice with 643 passes, eight failures at socket creation, and 18 ignored tests on each run. See `BUGS.md` for the blocked fixtures.

### 2026-12-03 continuation from the morning report

1. Re-read the master prompt and prior report. Private AF_UNIX and TCP listener binds were denied. An isolated user/network namespace still denied TCP bind. A dedicated runtime and config directory with the real display and session bus unset reached the private D-Bus startup, which failed to bind before headless Mutter launched. The real desktop was untouched. Git metadata also denied branch creation.
2. Audited the shared dropdown event flow. Made the value signal authoritative for labels and recomputed percentage popup width on each open. Added regression cases for rejected selection and resizing between opens.
3. Verified Flutter's machine-protocol field names against the installed tool source. The CLI help command could not update the read-only SDK cache. Added startup progress and late app-ID handling plus fake-process fixtures for startup failure, auto reload, operation ID matching, restart failure, and reaping the child.
4. Added reviewed asset-group rename, delete, duplicate, and individual variant replacement through the existing Resource Manager actions. Added fixture coverage for logical base paths, new variants, destination collisions, and byte-for-byte Undo. The first grouped-rename fixture exposed unnecessary YAML quoting. Fixed it in the shared manifest editor and reran the fixture successfully.
5. Added static launch samples from the planned output in the splash generator. The Android sample shows the background only. iOS uses the planned artwork, and Web samples both color modes with the generated layout limits.
6. Workspace check and Clippy passed with existing warnings. The focused default-feature suite passed 162 tests with one existing real-Flutter test ignored. The motion suite passed 12 tests. The full app suite passed 652 tests, with eight failures at sandbox-restricted socket creation and 18 ignored. The debug automation run reached two additional sandbox-restricted socket writes in its transport fixtures. No test skips or assertions were changed to hide those failures.

### 2026-12-03 provider and launcher continuation

1. Verified official OpenRouter OAuth, chat completion, model list, and data policy documentation. Retained the existing local provider; added selected HTTPS cloud targets using scoped OS keys, per-request approval, a cancellable completion path, model discovery, and a test prompt without repository data.
2. Added OpenRouter browser sign-in with S256, loopback state validation, manual browser-code fallback, and key removal. The focused fixtures check PKCE vectors, request sanitization, consent, cancellation, callback validation, and model discovery parsing without opening a browser or making a provider request.
3. Corrected Git remote credential routing for multiple push URLs and Git's push-default precedence. Added askpass host scoping. Disposable repository fixtures checked push and pull resolution; no real remote was used.
4. Added a launcher-platform checklist with present folders selected by default and ensured the preview transaction includes only chosen targets. A disposable Android/Web fixture verified Web-only Apply and byte-for-byte Revert with Android output untouched.
5. Rechecked isolated AF_UNIX and loopback TCP socket binding in a private namespace. Both were denied with `EPERM`. Retained the fixture path for acceptance evidence. The real desktop and accounts remained untouched.
6. Workspace check and Clippy passed with existing warnings. All 16 focused tests passed. Three scaffold subprocess assertions failed on the first broad run while the same test executable was being rebuilt. All passed in isolation and in the subsequent full run without overlapping builds. The final full app run had 666 passes, eight sandbox socket failures, and 18 ignored.
7. The checked-in `icons/sparrow/sparrow_logo.svg` matches the master prompt's viewBox and embedded title and contains 27 paths with matching fills and strokes. The separately named `Colored.svg` attachment is absent. The checked-in asset is already rendered on startup. Facet animation and visual parity remain open.

### 2026-12-03 isolated Wayland retry

1. Retried headless Mutter with fresh private XDG directories and a new session bus. D-Bus returned `Operation not permitted` during its Unix socket bind. Mutter did not open a display. No normal desktop or portal session was used.
2. Added opt-in startup markers for config load, splash layout, the workbench request, and its first full-layout paint. The startup logo and 27 source path fragments now come from the checked-in SVG. The raster fixture verifies both generated forms against the original at 1×, 2×, and 3×. Native startup timings and facet animation remain open.
3. Fixed asset grouping and raster edits when a folder higher in the path resembles a scale directory. The fixtures cover inventory identity, grouped file membership, and generated variants with Undo.
4. Added a reviewable single-item patch for existing Android 12+ light and night themes. The fixtures cover dry-run, preserving comments and custom icon references, byte-exact Revert, and rejecting duplicate background entries. Android cold-start rendering remains unverified.
5. Added expandable Flutter output and PNG export of the displayed Flutter viewport. The isolated export fixture checks pixel equality after decoding and rejects an existing filename without changing its contents. Desktop picker, keyboard, and visual acceptance remain unverified.
6. Workspace check and Clippy passed with existing warnings. The first broad run after the Android change caught an assertion tied to the former launcher-icon explanation. Updated it to verify the system splash behavior retained by the existing template. The final app run passed 673 tests, with eight fixtures blocked by private socket binding and 18 ignored. The motion crate passed all 12 tests.
7. Reran all seven focused fixtures with private XDG directories and the display and session bus unset. All passed. The dev executable built and returned `Sparrow 0.4.6+Debug.1633b9a3` from its CLI version check.

### 2026-12-03 Wayland portal and isolated QA

1. Started Sparrow in a disposable plain project with private XDG settings. The normal Wayland Remote Desktop and ScreenCast portals granted one shared window with pointer and keyboard input. Verified Flutter Preview open, Down/Enter preset selection, Escape dismissal without changing the selected device, rotation, and panel dismissal and reopening. Closed the portal session and the fixture window when finished.
2. Added Fit and manual zoom. The zoom size fixture preserves device aspect and keeps the preview scroll host within the fitted height. Hiding the panel now sends Stop to both preview servers, invalidates stale updates, and drops the renderer connection. The lifecycle fixture passes.
3. Verified Resource Manager in private Wayland. Replaced the selected 115-byte fixture with a 2,433-byte PNG and added a 2× image. Inventory updated without reselecting or clicking Refresh. Clicking the last visible variant opened its green pixels in Image Viewer. Removing it returned the inventory to one version while the same asset remained selected.
4. Scoped escalation enabled private D-Bus, Mutter, and PipeWire. Discarded the first timing attempt because it could classify a nonblack idle desktop as the app. Ten corrected runs compare sampled frames with the actual idle compositor. First changed compositor sample median/worst were 649.3/1,019.8 ms. Workbench paint median/worst were 4,317.7/4,608.5 ms.
5. Enabled only loopback in a separate network namespace and ran the eight previously blocked socket fixtures. All passed. The final complete app suite ran in that namespace with 683 passed, zero failed, and 18 ignored. Workspace check, Clippy with existing warnings, targeted formatting, build, and the CLI version smoke check passed.
6. Retested the rebuilt Flutter Preview in private Wayland. The viewport label stayed at 409 × 919 calculated dp while zoom changed from Fit to 150% and 200%. Dragging the horizontal scrollbar panned the simulated device at both zoom levels. Scrolled through ten Resource Manager versions and opened the last 9.5× entry, verifying its distinct cyan fixture pixels in Image Viewer. The motion suite passed 12 tests.

### Animated startup preloader

1. Generated the 27 intro paths and their colors and strokes from Sparrow’s checked-in SVG. The logo assembles in 720 ms, completes the light sweep by 960 ms, and settles on the original SVG. The animation runs independently of workspace readiness. The preloader switches to a slow-start notice after ten seconds.
2. Cut the splash presentation allowance from 140 ms to 34 ms. The first-workbench paint guard fills the physical surface with the theme backdrop while layout catches up. A test capture exposed a second logo during window overlap. Removed the workbench placeholder logo and stopped the splash timer after the intro settles and the workbench has been requested.
3. The final build completed two launches in each of Islands Dark and Sparrow Light at native 100% and 200% on private Mutter. All eight ran the animation and reached a full workbench. Across 808 captured samples the probe found no broad white or black frame and no return to the idle desktop during the handoff. The 200% workbench reported a 2560 × 1600 physical surface.
4. Capture-free matched benchmarks at 100% measured workbench paint at medians of 4,276.5 to 4,197.1 ms in dark mode and 4,394.0 to 4,182.3 ms in light mode. The 200% visual runs and earlier baseline runs were unpaired. Dark moved from 4,210.0 to 4,233.2 ms and light from 4,479.9 to 4,281.0 ms. The resumed auto-approval review timed out twice on the paired 200% and Reduce Motion retry; default-sandbox D-Bus still denied its socket bind.
5. Workspace check, Clippy, build, CLI version, and targeted formatting passed. The startup regression selection ran 13 passes and one ignored live Dart test. The focused logo fixture matched the settled SVG at 1×, 2×, and 3×. The Reduce Motion policy passed in fixtures, but the compositor capture attempt failed before its first idle sample.

### Startup verification follow-up

1. Completed three matched baseline and updated launch pairs in each theme at native 200%. Capture was disabled during timing. Median workbench paint improved by 55.1 ms in dark mode and 107.1 ms in light mode. The first updated dark launch was 230.6 ms slower than its paired baseline. Automatic approval review timed out twice on the additional five-pair dark-mode run starting with the baseline.
2. Enabled Sparrow’s Reduce Motion setting in a disposable dark 100% configuration. The private portal reported that the OS preference permitted animation. Sparrow showed the static SVG, emitted no `logo_animated` marker, and completed the handoff with no flash flagged in 96 samples.
3. Completed a separate capture-free 200% dark benchmark with five alternating launch pairs, starting with the saved baseline. The baseline median and worst were 4,536.3 and 4,692.1 ms. The updated median and worst were 4,483.5 and 4,529.1 ms. The first updated launch was 103.2 ms faster than its paired baseline.
4. Verified the OS Reduce Motion setting on two 100% dark launches on a private Mutter display. The portal returned `1` with Sparrow’s setting off. Both launches logged splash layout and full workbench paint without the animation marker. The capture command timed out twice in approval review and the sandbox denied the private bus socket, so this run used logs. Workspace check, Clippy with existing warnings, and 13 focused tests passed.

### Workstream A follow-up

1. Reproduced Settings mapping saved `Off` to the displayed value `Right`. Settings carried an enum declaration index into an alphabetized option list. Both Settings surfaces now carry the configured value and use it for popup selection. The Settings scope dropdown reads the existing scope signal and uses its draft-switch transaction when selected.
2. Read the pinned Floem 0.2 `List` and `Scroll` implementations. A programmatic list selection changes styling. The new deferred scroll targets the actual row when opening a popup or following a changed controlled value. Floem continues to scroll for keyboard navigation.
3. The selected 27 dropdown and Settings tests passed, including two new regressions. Private Mutter could not launch because its disposable D-Bus daemon received `EPERM` at socket bind. The pinned Floem checkout has no windowless application-test workspace member, and Xvfb and xdotool are absent. The desktop interaction script in `docs/user-acceptance-testing.md` remains open.
4. The Source Control AI model picker now commits its selected model only after saving the setting. The themed widget fixture exercises a rejected B choice followed by an accepted C choice.
5. The broad isolated app suite for the Settings checkpoint passed 678 tests with 18 ignored and the eight socket fixtures excluded under `QA-ENV-001`. After the AI model change, all 28 focused dropdown and Settings tests passed against the final sources.
6. The final workspace check, Clippy with existing warnings, offline dev build, and CLI version smoke check passed. The private network namespace could be created, but enabling loopback failed at the netlink socket, so the eight network and socket fixtures were excluded from the broad rerun.

| Additional control | File | Value storage | Popup construction | Evidence |
|---|---|---|---|---|
| AI commit model | `sparrow-app/src/panel/source_control_view.rs` | Loaded model signal, updated after saving the selected provider’s model setting | Shared transaction-controlled dropdown, rebuilt on model discovery | Rejected value fixture and successful acceptance fixture. Native scenario unverified. |
| VCS account provider | `sparrow-app/src/settings/modal/accounts.rs` | Provider draft signal | Shared dropdown with a display label per provider ID | Shared widget coverage. Native scenario unverified. |
| Mobile Preview locale | `sparrow-app/src/panel/mobile_preview/view.rs` | `session.locale` | Shared dropdown keyed by the locale value | Shared widget coverage. Native scenario unverified. |
| Asset image operation | `sparrow-app/src/panel/resource_manager/view/image_edit_form.rs` | Operation draft signal | Shared dropdown keyed by the edit variant | Shared widget coverage. Native scenario unverified. |
| Run configuration launch options and add-template menu | `sparrow-app/src/dart/run_config_view.rs`, `sparrow-app/src/dart/run_config_view/sidebar.rs` | No persistent selected value | `ModalFocus` action menu with enabled choices | Retained as an action menu. Native scenario unverified. |

### Flutter Preview lifecycle follow-up

- Returned to Workstream B after reviewing the full master prompt. App reload readiness is now independent of Widget Previewer events. The controls and command dispatch use the active preview URL and device screen. Stop retains its user-facing status.
- Added a channel-driven routing regression and extended the panel-dismissal fixture. The machine-protocol fixtures exercise the fake Flutter process. The installed SDK could not write its cache during CLI startup, and the private Wayland run stopped at the D-Bus socket bind. See the Flutter testing guide for the native scenario.

### Reviewed Flutter Web setup

- Copied the installed Flutter SDK and cached packages into a disposable directory. Verified the `create` flags with that CLI, generated the Web template, resolved its dependencies offline, and built the template for Web.
- Flutter Preview offers **Preview Web setup** when **Run app** encounters a missing Web platform. Generation is staged outside the project. Apply uses the same reviewed file transaction as Resource Manager, and Revert checks generated-file drift.
- The preview and transaction tests cover isolated SDK invocation, no writes before review, detection of stale `pubspec.yaml`, Apply, and refusal to overwrite a hand-edited Web file on Revert. The sandbox blocked private D-Bus and loopback sockets. Native controls and the live preview server remain unverified.

### AI commit provider onboarding

- Source Control now asks unconfigured users to choose local Ollama, OpenRouter, or a custom HTTPS provider before building the diff preview. It saves the provider and the first-use marker together. Existing configured providers keep their direct path to preview, and cloud sends still require the existing prompt review and approval.
- Configuration regressions cover fresh profiles, existing local and cloud setups, unknown providers, and restoration of a saved local choice. The private Wayland attempt stopped at the D-Bus socket bind. Native chooser interaction remains unverified.

### AI commit browser providers

- Added Gemini, Claude, ChatGPT models, Qwen, and DeepSeek to the first-use chooser and Settings. The five choices share the existing OpenRouter browser authorization and credential endpoint. Model discovery filters the live catalog by family, and generation and Test connection reject mismatched model IDs. Cloud prompt approval still applies.
- Offline fixtures cover the five routes and the family boundaries, including Gemini versus Gemma. The private D-Bus session and the two existing loopback HTTP fixtures failed at socket bind. Native controls and live account authorization remain unverified.
